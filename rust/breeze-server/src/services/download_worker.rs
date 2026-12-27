//! 下载队列与后台 worker。
//!
//! 队列就是 SQLite 的 `DownloadTask` 表，一行一章，格式与 App 相同：
//! - Web 端直接往表里写任务，服务端收到表变更后开始下载，浏览器关掉也不影响；
//! - 进程重启后中断的任务自动续下，已落盘的图片直接复用；
//! - 完成后按 App 的格式写 `UnifiedComicDownload` 与书架链接。
//!
//! 任务串行执行（与 App 一致，图源对并发比较敏感），章内图片按插件声明的并发下载。
//!
//! `/downloads/tasks` 接口按「整本漫画」展示任务，由同一本漫画的各章聚合而来。
//!
//! 部署成「下载到本机」时队列不再下载，改用 [`device_download`]。

mod device_download;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use breeze_core::db::{repos, sql};
use breeze_core::{paths, qjs};
use futures_util::{StreamExt, stream};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{Mutex, Notify, RwLock, Semaphore, watch};

use crate::db::Db;
use crate::db::download_tasks::{self, TaskRow};
use crate::db::downloads::unique_key;
use crate::db::plugins::{self, now_millis};
use crate::download_model::{
    self, Chapter, ChapterContent, ExistingDownload, Page, SaveChapter, TaskPayload,
};
use crate::events::EventBus;
use crate::services::image_store::{
    DEFAULT_TIMEOUT_MS, ImageError, ImageRequest, ImageStore, write_file,
};
use crate::services::plugin_runtime::PluginService;
use crate::services::settings::SettingsService;
use crate::services::sync_service::{ensure_device_id, load_global_setting};
use device_download::DeviceDownload;

/// 首次失败后最多静默重试的次数，与 App 一致。
const SILENT_RETRIES: usize = 3;
const RETRY_DELAY: Duration = Duration::from_secs(1);
/// 图片并发：插件没声明时用默认值，声明了也限制在合理范围内。
const DEFAULT_CONCURRENCY: usize = 5;
const MAX_CONCURRENCY: usize = 32;
/// 进度落库间隔：攒够张数或时间到了才写，避免高频写库。
const CHECKPOINT_IMAGES: usize = 10;
const CHECKPOINT_INTERVAL: Duration = Duration::from_secs(3);
/// 部署成「下载到本机」时，服务端下载的报错。
const SERVER_DOWNLOADS_DISABLED: &str = "downloads to the server are disabled";
/// 删除下载前等待正在下载的任务停下的最长时间。
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// 任务状态（整本漫画视角）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TaskStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl TaskStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running)
    }
}

/// 一本漫画的任务视图。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskView {
    pub key: String,
    pub source: String,
    pub comic_id: String,
    pub title: String,
    pub chapters: Vec<String>,
    pub status: TaskStatus,
    pub done_chapters: usize,
    pub total_chapters: usize,
    pub pages_done: usize,
    pub error: Option<String>,
    /// 入队时间；服务重启前入队的任务没有这项信息，为 0。
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
}

/// 按漫画入队的请求。
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EnqueueRequest {
    /// 插件 uuid，同时也是 QJS runtime 名与 `source`。
    #[serde(alias = "uuid", alias = "from", alias = "pluginId")]
    pub source: String,
    #[serde(alias = "comic_id", alias = "id")]
    pub comic_id: String,
    #[serde(default)]
    pub title: Option<String>,
    /// 只下载这些章节 key；空表示全部。
    #[serde(default)]
    pub chapters: Vec<String>,
}

/// 删除单章的结果。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeleteChapterOutcome {
    ChapterDeleted,
    /// 删的是最后一章，整本下载已一并删除。
    WholeComicDeleted,
    NotFound,
}

/// 已接受、正在取详情展开成逐章任务的整本请求。
#[derive(Clone, Debug)]
struct Expansion {
    id: u64,
    source: String,
    comic_id: String,
    title: String,
    chapters: Vec<String>,
    error: Option<String>,
    created_at: i64,
}

#[derive(Clone, Copy, Debug, Default)]
struct TaskTimes {
    created_at: i64,
    started_at: Option<i64>,
    finished_at: Option<i64>,
}

/// 一次章节下载里不变的部分。
struct Job {
    id: i64,
    source: String,
    chapter: Chapter,
    /// 插件任务组：每次尝试都不同，取消旧的不会误伤重新开始的。
    group: String,
    retry_forever: bool,
    /// 本章已落盘（或正要落盘）的图片；进度落库有间隔，取消时以这里为准。
    files: std::sync::Mutex<Vec<String>>,
}

enum PageOutcome {
    Reused,
    Downloaded,
    /// 图源明确没有这张图：记为跳过，不算失败。
    Skipped,
}

struct Inner {
    db: Db,
    plugins: Arc<PluginService>,
    images: Arc<ImageStore>,
    events: Arc<EventBus>,
    root: PathBuf,
    device_id: String,
    expansions: Mutex<HashMap<String, Expansion>>,
    times: std::sync::Mutex<HashMap<String, TaskTimes>>,
    sequence: AtomicU64,
    /// `DownloadTask` 表有变化。
    wake: Arc<Notify>,
    /// 正在下载的任务 id，0 表示空闲。
    running: watch::Sender<i64>,
    /// 写文件时持有读锁；取消后拿到写锁即说明没有写到一半的图片。
    writes: Arc<RwLock<()>>,
    /// 设置了下载只存到用户的设备时，拒绝在服务端落盘。
    settings: Arc<SettingsService>,
    /// 已准备好、等浏览器来取的本机下载。
    device_downloads: std::sync::Mutex<HashMap<String, Arc<DeviceDownload>>>,
    device_slots: Semaphore,
}

/// 下载服务句柄（clone 廉价）。
#[derive(Clone)]
pub struct DownloadService {
    inner: Arc<Inner>,
}

impl DownloadService {
    /// 创建服务并启动 worker。
    pub fn new(
        db: Db,
        plugins: Arc<PluginService>,
        images: Arc<ImageStore>,
        events: Arc<EventBus>,
        downloads_root: impl Into<PathBuf>,
        settings: Arc<SettingsService>,
    ) -> Result<Self> {
        let wake = Arc::new(Notify::new());
        let on_change = Arc::clone(&wake);
        sql::get(db.handle())?
            .bus
            .add_listener(Box::new(move |tables: Vec<String>| {
                if tables.iter().any(|table| table == download_tasks::TABLE) {
                    on_change.notify_one();
                }
            }));
        let inner = Arc::new(Inner {
            device_id: ensure_device_id(&db)?,
            db,
            plugins,
            images,
            events,
            root: downloads_root.into(),
            expansions: Mutex::default(),
            times: std::sync::Mutex::default(),
            sequence: AtomicU64::new(1),
            wake,
            running: watch::Sender::new(0),
            writes: Arc::default(),
            settings,
            device_downloads: std::sync::Mutex::default(),
            device_slots: Semaphore::new(device_download::MAX_IMAGES),
        });
        tokio::spawn(Arc::clone(&inner).run_queue());
        Ok(Self { inner })
    }

    // ---------------- 整本漫画视角的接口 ----------------

    /// 入队。章节信息（目录 id、图源附带参数）需要先取详情，在后台完成。
    pub async fn submit(&self, request: EnqueueRequest) -> Result<TaskView> {
        let inner = &self.inner;
        if inner.settings.current().download_to_device {
            bail!(SERVER_DOWNLOADS_DISABLED);
        }
        let (source, comic_id) = inner.check_request(&request)?;

        let key = task_key(&source, &comic_id);
        let mut expansions = inner.expansions.lock().await;
        if let Some(existing) = expansions.get_mut(&key)
            && existing.error.is_none()
        {
            // 整本请求天然覆盖具体章节，任一侧是整本时都不用改。
            if !existing.chapters.is_empty() {
                for chapter in &request.chapters {
                    if !existing.chapters.contains(chapter) {
                        existing.chapters.push(chapter.clone());
                    }
                }
            }
        } else {
            let rows = download_tasks::list_of_comic(&inner.db, &source, &comic_id)?;
            let active: Vec<String> = rows
                .iter()
                .filter(|row| row.is_active())
                .filter_map(|row| row.payload.as_ref().map(TaskPayload::chapter_key))
                .collect();
            let covered = !active.is_empty()
                && request
                    .chapters
                    .iter()
                    .all(|chapter| active.contains(chapter));
            if !covered {
                let title = request.title.as_deref().map(str::trim).unwrap_or_default();
                inner.start_expansion(
                    &mut expansions,
                    key.clone(),
                    Expansion {
                        id: 0,
                        source,
                        comic_id: comic_id.clone(),
                        title: if title.is_empty() { &comic_id } else { title }.to_string(),
                        chapters: request.chapters,
                        error: None,
                        created_at: now_millis(),
                    },
                );
            }
        }
        let view = inner
            .view(&key, expansions.get(&key))?
            .context("download task vanished")?;
        drop(expansions);
        inner.events.publish("download.task", json!(view));
        Ok(view)
    }

    pub async fn list(&self) -> Result<Vec<TaskView>> {
        let expansions = self.inner.expansions.lock().await;
        let rows = download_tasks::list(&self.inner.db)?;
        let mut keys: Vec<String> = Vec::new();
        let mut grouped: HashMap<String, Vec<TaskRow>> = HashMap::new();
        for row in rows {
            let Some(key) = row.payload.as_ref().map(comic_task_key) else {
                continue;
            };
            if !grouped.contains_key(&key) {
                keys.push(key.clone());
            }
            grouped.entry(key).or_default().push(row);
        }
        for key in expansions.keys() {
            if !grouped.contains_key(key) {
                keys.push(key.clone());
            }
        }
        Ok(keys
            .iter()
            .filter_map(|key| {
                let rows = grouped.get(key).map(Vec::as_slice).unwrap_or_default();
                self.inner.build_view(key, rows, expansions.get(key))
            })
            .collect())
    }

    /// 取消一本漫画的全部未完成任务；没有未完成任务时原样返回。
    pub async fn cancel(&self, key: &str) -> Result<TaskView> {
        let mut expansions = self.inner.expansions.lock().await;
        let mut view = self
            .inner
            .view(key, expansions.get(key))?
            .with_context(|| format!("unknown download task {key}"))?;
        if !view.status.is_active() {
            return Ok(view);
        }
        expansions.remove(key);
        let ids: Vec<i64> = self
            .inner
            .rows_of_key(key)?
            .iter()
            .filter(|row| !row.is_completed)
            .map(|row| row.id)
            .collect();
        drop(expansions);
        self.cancel_ids(&ids).await?;
        view.status = TaskStatus::Cancelled;
        view.finished_at = Some(now_millis());
        self.inner.events.publish("download.task", json!(view));
        Ok(view)
    }

    /// 重跑一本已结束的任务：有失败的章节只重试失败的，否则全部重下。
    pub async fn retry(&self, key: &str) -> Result<TaskView> {
        let inner = &self.inner;
        let mut expansions = inner.expansions.lock().await;
        let view = inner
            .view(key, expansions.get(key))?
            .with_context(|| format!("unknown download task {key}"))?;
        if view.status.is_active() {
            bail!("download task {key} is still active");
        }
        if let Some(mut expansion) = expansions.remove(key) {
            expansion.error = None;
            inner.start_expansion(&mut expansions, key.to_string(), expansion);
        }
        let rows = inner.rows_of_key(key)?;
        let only_failed = rows.iter().any(TaskRow::is_failed);
        for row in rows {
            if only_failed && !row.is_failed() {
                continue;
            }
            if let Some(mut payload) = row.payload {
                payload.requeue("retry");
                let status = inner.texts().waiting;
                download_tasks::requeue(&inner.db, row.id, &payload, status)?;
            }
        }
        let view = inner
            .view(key, expansions.get(key))?
            .with_context(|| format!("unknown download task {key}"))?;
        drop(expansions);
        inner.events.publish("download.task", json!(view));
        Ok(view)
    }

    /// 移除已结束的任务记录（不影响磁盘文件）。
    pub async fn remove(&self, key: &str) -> Result<bool> {
        let mut expansions = self.inner.expansions.lock().await;
        let Some(view) = self.inner.view(key, expansions.get(key))? else {
            return Ok(false);
        };
        if view.status.is_active() {
            bail!("download task {key} is still active; cancel it first");
        }
        expansions.remove(key);
        for row in self.inner.rows_of_key(key)? {
            download_tasks::remove_idle(&self.inner.db, row.id)?;
        }
        self.inner.lock_times().remove(key);
        Ok(true)
    }

    // ---------------- 单章任务与下载库 ----------------

    /// 取消指定的未完成任务：排队 / 失败的直接删除，下载中的通知 worker 停止。
    pub async fn cancel_ids(&self, ids: &[i64]) -> Result<usize> {
        let mut running = Vec::new();
        let mut cancelled = 0;
        // 先摘掉排队的，避免停掉当前这章之后马上又开始下一章。
        for id in ids {
            let Some(row) = download_tasks::get(&self.inner.db, *id)? else {
                continue;
            };
            if row.is_completed {
                continue;
            }
            cancelled += 1;
            if row.is_downloading || !download_tasks::remove_idle(&self.inner.db, *id)? {
                running.push(*id);
            } else {
                self.inner.discard_files(&row).await;
            }
        }
        for id in running {
            let status = self.inner.texts().cancelling;
            download_tasks::mark_cancelling(&self.inner.db, id, status)?;
        }
        Ok(cancelled)
    }

    /// 删除整本下载：任务、记录、书架链接与文件。返回是否真的删了东西。
    pub async fn delete_comic(&self, source: &str, comic_id: &str) -> Result<bool> {
        let inner = &self.inner;
        inner
            .expansions
            .lock()
            .await
            .remove(&task_key(source, comic_id));
        let ids: Vec<i64> = download_tasks::list_of_comic(&inner.db, source, comic_id)?
            .iter()
            .filter(|row| !row.is_completed)
            .map(|row| row.id)
            .collect();
        self.cancel_ids(&ids).await?;
        // 下载中的那章收尾之后才能删，否则它会把记录重新写回来。
        let mut running = inner.running.subscribe();
        tokio::time::timeout(STOP_TIMEOUT, running.wait_for(|id| !ids.contains(id)))
            .await
            .context("the running download did not stop in time")??;

        let removed = repos::download_tasks::remove_download_record_with_links(
            inner.db.handle(),
            &unique_key(source, comic_id),
            &inner.device_id,
        )?;
        let directory = paths::comic_dir(&inner.root, source, comic_id);
        let had_files = match tokio::fs::remove_dir_all(&directory).await {
            Ok(()) => true,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to remove {}", directory.display()));
            }
        };
        Ok(removed || had_files)
    }

    /// 删除一章；该章还有未完成任务时报错。
    pub async fn delete_chapter(
        &self,
        source: &str,
        comic_id: &str,
        chapter_key: &str,
    ) -> Result<DeleteChapterOutcome> {
        let inner = &self.inner;
        let pending = download_tasks::list_of_comic(&inner.db, source, comic_id)?
            .into_iter()
            .filter(|row| !row.is_completed)
            .filter_map(|row| row.payload)
            .any(|payload| Chapter::from_ref(&payload.chapter_ref).matches(chapter_key));
        if pending {
            bail!("chapter {chapter_key} still has an unfinished download task");
        }

        let key = unique_key(source, comic_id);
        let Some(record) = repos::downloads::get_by_key(inner.db.handle(), &key)? else {
            return Ok(DeleteChapterOutcome::NotFound);
        };
        let Some((removed, record)) =
            download_model::remove_chapter(&record, chapter_key, now_millis())
        else {
            return Ok(DeleteChapterOutcome::NotFound);
        };
        if download_model::stored_chapters(&record).is_empty() {
            self.delete_comic(source, comic_id).await?;
            return Ok(DeleteChapterOutcome::WholeComicDeleted);
        }
        repos::downloads::put(inner.db.handle(), &record)?;
        let storage_id = Chapter::from_stored(&removed).storage_id;
        let names = removed["images"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|image| download_model::text(image.get("path")))
            .collect();
        inner
            .delete_images(source, comic_id, &storage_id, names)
            .await;
        Ok(DeleteChapterOutcome::ChapterDeleted)
    }
}

/// 整本任务 key：`{source}:{comicId}`，只保留路径安全字符。
pub fn task_key(source: &str, comic_id: &str) -> String {
    let raw = format!("{}:{}", source.trim(), comic_id.trim());
    raw.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | ':') {
                ch
            } else {
                '_'
            }
        })
        .collect()
}

fn comic_task_key(payload: &TaskPayload) -> String {
    task_key(&payload.from, &payload.comic_id)
}

impl Inner {
    // ---------------- 整本请求 ----------------

    /// 确认插件可用，返回去掉空白的（图源，漫画 id）。
    fn check_request(&self, request: &EnqueueRequest) -> Result<(String, String)> {
        let source = request.source.trim().to_string();
        let comic_id = request.comic_id.trim().to_string();
        if source.is_empty() || comic_id.is_empty() {
            bail!("source and comicId are required");
        }
        let info =
            plugins::get(&self.db, &source)?.with_context(|| format!("unknown plugin {source}"))?;
        if info.is_deleted {
            bail!("plugin {source} is deleted");
        }
        if !info.is_enabled {
            bail!("plugin {source} is disabled");
        }
        Ok((source, comic_id))
    }

    fn start_expansion(
        self: &Arc<Self>,
        expansions: &mut HashMap<String, Expansion>,
        key: String,
        mut expansion: Expansion,
    ) {
        expansion.id = self.sequence.fetch_add(1, Ordering::Relaxed);
        self.lock_times().insert(
            key.clone(),
            TaskTimes {
                created_at: expansion.created_at,
                ..TaskTimes::default()
            },
        );
        let id = expansion.id;
        let source = expansion.source.clone();
        let comic_id = expansion.comic_id.clone();
        expansions.insert(key.clone(), expansion);

        let inner = Arc::clone(self);
        tokio::spawn(async move {
            let detail = inner.fetch_detail(&source, &comic_id, "").await;
            let mut expansions = inner.expansions.lock().await;
            // 期间被取消或被新的请求取代。
            let Some(expansion) = expansions
                .get(&key)
                .filter(|expansion| expansion.id == id)
                .cloned()
            else {
                return;
            };
            match detail.and_then(|detail| inner.enqueue_chapters(&expansion, &detail)) {
                Ok(()) => {
                    expansions.remove(&key);
                }
                Err(error) => {
                    tracing::warn!("failed to expand download task {key}: {error:#}");
                    if let Some(expansion) = expansions.get_mut(&key) {
                        expansion.error = Some(format!("{error:#}"));
                    }
                }
            }
            inner.publish_view(&key, expansions.get(&key));
        });
    }

    fn enqueue_chapters(&self, expansion: &Expansion, detail: &Value) -> Result<()> {
        let mut refs = download_model::chapter_refs(detail);
        if !expansion.chapters.is_empty() {
            refs.retain(|chapter| {
                let chapter = Chapter::from_ref(chapter);
                expansion.chapters.iter().any(|key| chapter.matches(key))
            });
        }
        if refs.is_empty() {
            bail!(
                "none of the requested chapters exist in {}",
                expansion.comic_id
            );
        }
        let existing: HashMap<String, TaskRow> =
            download_tasks::list_of_comic(&self.db, &expansion.source, &expansion.comic_id)?
                .into_iter()
                .filter(|row| !row.is_completed)
                .filter_map(|row| Some((row.payload.as_ref()?.task_key(), row)))
                .collect();
        let status = self.texts().waiting;
        let mut payloads = Vec::new();
        for chapter in refs {
            let mut payload = TaskPayload::new(
                &expansion.source,
                &expansion.comic_id,
                &expansion.title,
                chapter,
            );
            match existing.get(&payload.task_key()) {
                None => {
                    let cover = &detail["comicInfo"]["cover"];
                    payload.cover_url = download_model::text(cover.get("url"));
                    payload.cover_path = download_model::text(cover.get("path"));
                    payloads.push(payload);
                }
                Some(row) if row.is_failed() => {
                    if let Some(mut payload) = row.payload.clone() {
                        payload.requeue("retry");
                        download_tasks::requeue(&self.db, row.id, &payload, status)?;
                    }
                }
                Some(_) => {}
            }
        }
        download_tasks::insert_queued(&self.db, &payloads, status)
    }

    fn rows_of_key(&self, key: &str) -> Result<Vec<TaskRow>> {
        let mut rows = download_tasks::list(&self.db)?;
        rows.retain(|row| {
            row.payload
                .as_ref()
                .is_some_and(|payload| comic_task_key(payload) == key)
        });
        Ok(rows)
    }

    fn view(&self, key: &str, expansion: Option<&Expansion>) -> Result<Option<TaskView>> {
        Ok(self.build_view(key, &self.rows_of_key(key)?, expansion))
    }

    fn build_view(
        &self,
        key: &str,
        rows: &[TaskRow],
        expansion: Option<&Expansion>,
    ) -> Option<TaskView> {
        let payloads: Vec<&TaskPayload> =
            rows.iter().filter_map(|row| row.payload.as_ref()).collect();
        let (source, comic_id, title) = match (payloads.first(), expansion) {
            (Some(first), _) => (&first.from, &first.comic_id, &first.comic_name),
            (None, Some(pending)) => (&pending.source, &pending.comic_id, &pending.title),
            (None, None) => return None,
        };
        let mut chapters: Vec<String> = payloads
            .iter()
            .map(|payload| payload.chapter_key())
            .collect();
        for chapter in expansion.iter().flat_map(|pending| &pending.chapters) {
            if !chapters.contains(chapter) {
                chapters.push(chapter.clone());
            }
        }
        let expanding = expansion.is_some_and(|pending| pending.error.is_none());
        let status = if rows.iter().any(|row| row.is_downloading) {
            TaskStatus::Running
        } else if expanding || rows.iter().any(TaskRow::is_active) {
            TaskStatus::Queued
        } else if expansion.is_some() || rows.iter().any(TaskRow::is_failed) {
            TaskStatus::Failed
        } else {
            TaskStatus::Completed
        };
        let error = payloads
            .iter()
            .filter(|payload| payload.state_code == "failed")
            .map(|payload| payload.last_error_message.clone())
            .next()
            .or_else(|| expansion.and_then(|pending| pending.error.clone()));
        let times = self.lock_times().get(key).copied().unwrap_or_default();
        Some(TaskView {
            key: key.to_string(),
            source: source.clone(),
            comic_id: comic_id.clone(),
            title: title.clone(),
            chapters,
            status,
            done_chapters: rows.iter().filter(|row| row.is_completed).count(),
            total_chapters: rows.len(),
            pages_done: payloads
                .iter()
                .map(|payload| payload.completed_images)
                .sum(),
            error,
            created_at: times.created_at,
            started_at: times.started_at,
            finished_at: times.finished_at.filter(|_| !status.is_active()),
        })
    }

    fn lock_times(&self) -> std::sync::MutexGuard<'_, HashMap<String, TaskTimes>> {
        self.times.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn publish_view(&self, key: &str, expansion: Option<&Expansion>) {
        match self.view(key, expansion) {
            Ok(Some(view)) => self.events.publish("download.task", json!(view)),
            Ok(None) => {}
            Err(error) => tracing::warn!("failed to build download task view {key}: {error:#}"),
        }
    }

    // ---------------- 队列 ----------------

    async fn run_queue(self: Arc<Self>) {
        if let Err(error) = self.recover().await {
            tracing::warn!("failed to resume interrupted downloads: {error:#}");
        }
        loop {
            match download_tasks::next_runnable(&self.db) {
                Ok(Some(row)) => {
                    self.running.send_replace(row.id);
                    if let Err(error) = self.process(row).await {
                        // 数据库暂时写不进去（磁盘满等）：等一会再试。
                        tracing::error!("download queue error: {error:#}");
                        tokio::time::sleep(CHECKPOINT_INTERVAL).await;
                    }
                    self.running.send_replace(0);
                }
                Ok(None) => self.wake.notified().await,
                Err(error) => {
                    tracing::error!("failed to read the download queue: {error:#}");
                    tokio::time::sleep(CHECKPOINT_INTERVAL).await;
                }
            }
        }
    }

    /// 收拾上次退出时留下的任务。
    async fn recover(&self) -> Result<()> {
        let (interrupted, cancelled) = download_tasks::list_interrupted(&self.db)?;
        for row in &interrupted {
            if let Some(mut payload) = row.payload.clone() {
                payload.requeue("resume");
                download_tasks::resume(&self.db, row.id, &payload)?;
            } else {
                download_tasks::remove(&self.db, row.id)?;
            }
        }
        if !interrupted.is_empty() {
            tracing::info!("resuming {} interrupted download(s)", interrupted.len());
        }
        for row in &cancelled {
            download_tasks::remove(&self.db, row.id)?;
            self.discard_files(row).await;
        }
        Ok(())
    }

    async fn process(self: &Arc<Self>, row: TaskRow) -> Result<()> {
        let Some(mut payload) = row.payload.clone() else {
            tracing::warn!("dropping download task {} without payload", row.id);
            return download_tasks::remove(&self.db, row.id);
        };
        payload.state_code = "running".to_string();
        payload.phase_code = "preparingRuntime".to_string();
        payload.attempt += 1;
        payload.last_error_code.clear();
        payload.last_error_message.clear();
        if !download_tasks::claim(&self.db, row.id, &payload, self.texts().started)? {
            return Ok(());
        }

        let key = comic_task_key(&payload);
        let name = payload.display_name();
        {
            let mut times = self.lock_times();
            let times = times.entry(key.clone()).or_default();
            times.started_at.get_or_insert_with(now_millis);
        }
        self.publish_progress(row.id, &payload, self.texts().started, None);
        self.publish_task(&key).await;

        let settings = load_global_setting(&self.db).unwrap_or_default();
        let job = Arc::new(Job {
            id: row.id,
            source: payload.from.trim().to_string(),
            chapter: Chapter::from_ref(&payload.chapter_ref),
            group: format!(
                "{}#{}",
                payload.task_key(),
                self.sequence.fetch_add(1, Ordering::Relaxed)
            ),
            retry_forever: settings["retryDownloadUntilSuccess"] == json!(true),
            files: std::sync::Mutex::default(),
        });

        // 网页直接写任务表，也可能有切换设置之前没下完的任务，所以在这里拦。
        let outcome = if self.settings.current().download_to_device {
            Some(Err(anyhow!(SERVER_DOWNLOADS_DISABLED)))
        } else {
            tokio::select! {
                result = self.download_chapter(&job, &mut payload) => Some(result),
                () = self.wait_until_cancelled(row.id) => None,
            }
        };
        if !matches!(outcome, Some(Ok(()))) {
            // 停掉插件里还在跑的请求，并等写到一半的图片写完。
            if let Err(error) =
                qjs::qjs_cancel_tasks_by_group(job.source.clone(), job.group.clone()).await
            {
                tracing::debug!("failed to cancel plugin tasks of {name}: {error:#}");
            }
            drop(self.writes.write().await);
        }

        let finished = match &outcome {
            Some(Ok(())) => {
                payload.state_code = "completed".to_string();
                payload.phase_code = "completed".to_string();
                payload.completed_images = payload.total_images;
                payload.image_paths.clear();
                download_tasks::complete(&self.db, row.id, &payload, self.texts().completed)?
            }
            Some(Err(error)) => {
                payload.state_code = "failed".to_string();
                payload.phase_code = "retryWaiting".to_string();
                payload.last_error_code = "DownloadFailed".to_string();
                payload.last_error_message = format!("{error:#}");
                download_tasks::fail(&self.db, row.id, &payload, self.texts().failed)?
            }
            None => false,
        };
        if finished {
            match outcome {
                Some(Err(error)) => tracing::warn!("download {name} failed: {error:#}"),
                _ => tracing::info!("download {name} completed"),
            }
        } else {
            tracing::info!("download {name} cancelled");
            payload.state_code = "cancelled".to_string();
            payload
                .image_paths
                .append(&mut job.files.lock().unwrap_or_else(PoisonError::into_inner));
            download_tasks::remove(&self.db, row.id)?;
            let row = TaskRow {
                payload: Some(payload.clone()),
                ..row
            };
            self.discard_files(&row).await;
        }
        if let Some(times) = self.lock_times().get_mut(&key) {
            times.finished_at = Some(now_millis());
        }
        let percent = (payload.state_code == "completed").then_some(100);
        let text = match payload.state_code.as_str() {
            "completed" => self.texts().completed,
            "failed" => self.texts().failed,
            _ => self.texts().cancelling,
        };
        self.publish_progress(row.id, &payload, text, percent);
        self.publish_task(&key).await;

        if payload.state_code == "completed" && settings["keepDownloadHistory"] == json!(false) {
            download_tasks::clear_completed(&self.db)?;
        }
        Ok(())
    }

    /// 任务被取消或删除时返回。
    async fn wait_until_cancelled(&self, id: i64) {
        loop {
            self.wake.notified().await;
            if matches!(download_tasks::is_running(&self.db, id), Ok(false)) {
                return;
            }
        }
    }

    async fn publish_task(&self, key: &str) {
        let expansions = self.expansions.lock().await;
        self.publish_view(key, expansions.get(key));
    }

    /// 单章实时进度：只走事件，不写库。
    fn publish_progress(&self, id: i64, payload: &TaskPayload, text: &str, percent: Option<usize>) {
        self.events.publish(
            "download.chapter",
            json!({
                "taskId": id,
                "source": payload.from,
                "comicId": payload.comic_id,
                "chapterKey": payload.chapter_key(),
                "name": payload.display_name(),
                "state": payload.state_code,
                "message": text,
                "percent": percent,
                "completedImages": payload.completed_images,
                "totalImages": payload.total_images,
                "error": payload.last_error_message,
            }),
        );
    }

    // ---------------- 单章下载 ----------------

    async fn download_chapter(
        self: &Arc<Self>,
        job: &Arc<Job>,
        payload: &mut TaskPayload,
    ) -> Result<()> {
        let mut comic_id = payload.comic_id.trim().to_string();
        let handle = self.db.handle();
        let record_key = unique_key(&job.source, &comic_id);
        let existing = repos::downloads::get_detail_json(handle, &record_key)?
            .map(|detail| ExistingDownload::from_detail_json(&detail));
        // 这次选了别的文件夹：先把已有链接搬过去，不等整章下完。
        if existing.is_some()
            && let Some(path) = payload.target_folder_paths.first()
        {
            let target = download_tasks::folder_sync_id(&self.db, path)?;
            if target.is_some() || path.trim().is_empty() {
                repos::download_tasks::relocate_download_links(
                    handle,
                    &record_key,
                    target.as_deref(),
                    &self.device_id,
                )?;
            }
        }

        let existing = existing.unwrap_or_default();
        let (detail, catalog) = match existing.detail.clone() {
            Some(detail) if existing.catalog_contains(&job.chapter) => (detail, existing.catalog),
            Some(detail) => {
                // 本章不在目录快照里说明快照过期；刷新失败不影响下载。
                let catalog = match self.fetch_detail(&job.source, &comic_id, &job.group).await {
                    Ok(fresh) => Some(download_model::chapter_catalog(&fresh)),
                    Err(error) => {
                        tracing::warn!("failed to refresh chapter catalog: {error:#}");
                        existing.catalog
                    }
                };
                (detail, catalog)
            }
            None => {
                self.enter_phase(job, payload, "fetchingComicInfo", self.texts().comic_info)?;
                let mut detail = self
                    .retry(job, || {
                        self.fetch_detail(&job.source, &comic_id, &job.group)
                    })
                    .await?;
                let canonical_id = download_model::text(detail["comicInfo"].get("id"));
                if !canonical_id.is_empty() {
                    comic_id = canonical_id;
                }
                self.enter_phase(job, payload, "downloadingCover", self.texts().cover)?;
                self.download_cover(job, &comic_id, &mut detail).await;
                let catalog = download_model::chapter_catalog(&detail);
                (detail, Some(catalog))
            }
        };

        payload.completed_images = 0;
        payload.reused_images = 0;
        payload.total_images = 0;
        self.enter_phase(
            job,
            payload,
            "fetchingChapterInfo",
            self.texts().chapter_info,
        )?;
        let content = self
            .retry(job, || self.fetch_chapter(job, &comic_id))
            .await
            .with_context(|| format!("failed to load chapter {}", job.chapter.title))?;
        if content.pages.is_empty() {
            bail!("chapter {} has no images", job.chapter.title);
        }

        payload.total_images = content.pages.len();
        self.enter_phase(
            job,
            payload,
            "downloadingChapter",
            &self.texts().progress(0),
        )?;
        let skipped_paths = self
            .download_pages(job, payload, &comic_id, &content)
            .await?;

        payload.phase_code = "committingChapter".to_string();
        self.checkpoint(job, payload, &self.texts().progress(100))?;
        let save = SaveChapter {
            storage_root: paths::comic_dir(&self.root, &job.source, &comic_id)
                .to_string_lossy()
                .into_owned(),
            source: job.source.clone(),
            comic_id,
            detail,
            catalog,
            chapter: job.chapter.clone(),
            content,
            skipped_paths,
        };
        let inner = Arc::clone(self);
        let folders = payload.target_folder_paths.clone();
        // 章节多的漫画记录有几 MB，编解码放到 blocking 线程池。
        tokio::task::spawn_blocking(move || inner.save_chapter(&save, &folders))
            .await
            .context("save task failed")?
    }

    async fn download_pages(
        self: &Arc<Self>,
        job: &Arc<Job>,
        payload: &mut TaskPayload,
        comic_id: &str,
        content: &ChapterContent,
    ) -> Result<Vec<String>> {
        let concurrency = self.download_concurrency(&job.source).await;
        let chapter_id = if content.ep_id.is_empty() {
            &job.chapter.request_id
        } else {
            &content.ep_id
        };
        let requests: Vec<ImageRequest> = content
            .pages
            .iter()
            .map(|page| page_request(job, comic_id, chapter_id, page))
            .collect();
        let mut downloads = stream::iter(requests)
            .map(|request| {
                let inner = Arc::clone(self);
                let job = Arc::clone(job);
                async move {
                    let outcome = inner.download_page(&job, &request).await?;
                    anyhow::Ok((request.path, outcome))
                }
            })
            .buffer_unordered(concurrency);

        let mut paths = Vec::with_capacity(content.pages.len());
        let mut skipped = Vec::new();
        let mut reported = 0;
        let mut saved_images = 0;
        let mut saved_at = tokio::time::Instant::now();
        while let Some(result) = downloads.next().await {
            let (path, outcome) = result?;
            payload.completed_images += 1;
            match outcome {
                PageOutcome::Reused => payload.reused_images += 1,
                PageOutcome::Downloaded => {}
                PageOutcome::Skipped => skipped.push(path.clone()),
            }
            paths.push(path);

            let done = payload.completed_images;
            let percent = done * 100 / payload.total_images;
            if percent > reported {
                reported = percent;
                let text = self.texts().progress(percent);
                self.publish_progress(job.id, payload, &text, Some(percent));
            }
            if done == payload.total_images
                || done - saved_images >= CHECKPOINT_IMAGES
                || saved_at.elapsed() >= CHECKPOINT_INTERVAL
            {
                saved_images = done;
                saved_at = tokio::time::Instant::now();
                payload.image_paths.clone_from(&paths);
                self.checkpoint(job, payload, &self.texts().progress(percent))?;
                let key = comic_task_key(payload);
                if let Some(view) = self.view(&key, None)? {
                    self.events.publish("download.progress", json!(view));
                }
            }
        }
        Ok(skipped)
    }

    async fn download_page(&self, job: &Job, request: &ImageRequest) -> Result<PageOutcome> {
        let target = self.images.downloaded_path(request)?;
        if request.is_page {
            job.files
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(request.path.clone());
        }
        if is_non_empty_file(&target).await {
            return Ok(PageOutcome::Reused);
        }
        let result = self
            .retry(job, || async {
                let Some(bytes) = self.load_image(job, request).await? else {
                    return Ok(false);
                };
                // 取消时这个 future 会被直接丢弃，写入放到独立任务里才能写完整。
                let guard = Arc::clone(&self.writes).read_owned().await;
                let target = target.clone();
                tokio::spawn(async move {
                    let _guard = guard;
                    write_file(&target, bytes).await
                })
                .await
                .context("write task failed")??;
                Ok(true)
            })
            .await
            .with_context(|| format!("failed to download image {}", request.url))?;
        Ok(if result {
            PageOutcome::Downloaded
        } else {
            PageOutcome::Skipped
        })
    }

    /// 取一张图片，刚看过的直接用缓存；图源明确没有这张图时为 `None`。
    async fn load_image(&self, job: &Job, request: &ImageRequest) -> Result<Option<Vec<u8>>> {
        if let Some(bytes) = self.images.read_cached(request).await {
            return Ok(Some(bytes));
        }
        match self.images.fetch_in_group(request, &job.group).await {
            Ok(bytes) => Ok(Some(bytes)),
            Err(ImageError::NotFound(_) | ImageError::Empty(_)) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    /// 封面失败不影响下载章节：图源没有封面时清空引用，暂时取不到则保留在线地址。
    async fn download_cover(&self, job: &Job, comic_id: &str, detail: &mut Value) {
        let outcome = match cover_request(job, comic_id, detail) {
            Some(request) => self.download_page(job, &request).await,
            None => Ok(PageOutcome::Skipped),
        };
        match outcome {
            Ok(PageOutcome::Skipped) => {
                let cover = &mut detail["comicInfo"]["cover"];
                cover["url"] = json!("");
                cover["path"] = json!("");
                cover["extern"]["path"] = json!("");
            }
            Ok(_) => {}
            Err(error) => tracing::warn!("failed to download cover of {comic_id}: {error:#}"),
        }
    }

    async fn fetch_detail(&self, source: &str, comic_id: &str, group: &str) -> Result<Value> {
        let args = json!({ "comicId": comic_id, "extern": {} });
        let response = self
            .plugins
            .call_json(source, source, "getComicDetail", &args, group)
            .await
            .context("getComicDetail failed")?;
        let normal = response
            .get("data")
            .and_then(|data| data.get("normal"))
            .or_else(|| response.get("normal"))
            .context("getComicDetail returned no data.normal")?;
        download_model::normalize_detail(normal)
    }

    async fn fetch_chapter(&self, job: &Job, comic_id: &str) -> Result<ChapterContent> {
        let request_id = &job.chapter.request_id;
        let mut extern_data = job.chapter.extern_data.clone();
        extern_data.insert("chapterId".to_string(), json!(request_id));
        let args = json!({
            "comicId": comic_id,
            "chapterId": request_id,
            "extern": extern_data,
        });
        let response = self
            .plugins
            .call_json(&job.source, &job.source, "getChapter", &args, &job.group)
            .await?;
        Ok(ChapterContent::from_response(&response))
    }

    /// 插件声明的图片并发（`{concurrency}` / `{value}`，可再套一层 `data`）。
    async fn download_concurrency(&self, source: &str) -> usize {
        let response = self
            .plugins
            .call_json(source, source, "getDownloadConcurrency", &json!({}), "")
            .await
            .unwrap_or_default();
        [&response, &response["data"]]
            .into_iter()
            .flat_map(|value| [value.get("concurrency"), value.get("value")])
            .find_map(|value| download_model::text(value).parse::<usize>().ok())
            .map_or(DEFAULT_CONCURRENCY, |value| value.clamp(1, MAX_CONCURRENCY))
    }

    /// 失败后按 App 的规则重试：默认静默 3 次，开启「持续重试」时直到成功或取消。
    async fn retry<T, F, Fut>(&self, job: &Job, mut action: F) -> Result<T>
    where
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<T>>,
    {
        let mut attempt = 0;
        loop {
            match action().await {
                Ok(value) => return Ok(value),
                Err(error) if !job.retry_forever && attempt >= SILENT_RETRIES => return Err(error),
                Err(error) => {
                    attempt += 1;
                    tracing::debug!("download attempt {attempt} failed, retrying: {error:#}");
                    tokio::time::sleep(RETRY_DELAY).await;
                }
            }
        }
    }

    fn enter_phase(
        &self,
        job: &Job,
        payload: &mut TaskPayload,
        phase: &str,
        text: &str,
    ) -> Result<()> {
        payload.phase_code = phase.to_string();
        self.checkpoint(job, payload, text)?;
        self.publish_progress(job.id, payload, text, None);
        Ok(())
    }

    fn checkpoint(&self, job: &Job, payload: &TaskPayload, text: &str) -> Result<()> {
        if !download_tasks::checkpoint(&self.db, job.id, payload, text)? {
            bail!("download task was cancelled");
        }
        Ok(())
    }

    fn save_chapter(&self, save: &SaveChapter, folders: &[String]) -> Result<()> {
        let mut targets = Vec::new();
        for path in folders {
            if path.trim().is_empty() {
                targets.push(None);
            } else if let Some(id) = download_tasks::folder_sync_id(&self.db, path.trim())? {
                targets.push(Some(id));
            }
        }
        if targets.is_empty() && !folders.is_empty() {
            // 选好的文件夹在下载期间被删光了，退回根目录。
            targets.push(None);
        }
        let handle = self.db.handle();
        let key = unique_key(&save.source, &save.comic_id);
        let existing = repos::downloads::get_by_key(handle, &key)?;
        let record = download_model::build_record(save, existing.as_ref(), now_millis());
        repos::download_tasks::save_download_record_with_links(
            handle,
            &record,
            &key,
            &targets,
            &self.device_id,
        )?;
        Ok(())
    }

    // ---------------- 清理 ----------------

    /// 删除被取消任务已下载的图片；该章之前已经下载完成过则保留。
    async fn discard_files(&self, row: &TaskRow) {
        let Some(payload) = &row.payload else {
            return;
        };
        let chapter = Chapter::from_ref(&payload.chapter_ref);
        let key = unique_key(&payload.from, &payload.comic_id);
        let record = match repos::downloads::get_by_key(self.db.handle(), &key) {
            Ok(record) => record,
            Err(error) => {
                tracing::warn!("keeping files of a cancelled download: {error:#}");
                return;
            }
        };
        if let Some(record) = &record {
            let already_downloaded = download_model::stored_chapters(record)
                .iter()
                .any(|stored| Chapter::from_stored(stored).is_same(&chapter));
            if already_downloaded {
                return;
            }
        } else if let Ok(rows) =
            download_tasks::list_of_comic(&self.db, &payload.from, &payload.comic_id)
            && rows.iter().all(|other| other.is_completed)
        {
            // 既没有下载记录也没有别的任务：封面等也不再需要。
            let directory = paths::comic_dir(&self.root, &payload.from, &payload.comic_id);
            let _ = tokio::fs::remove_dir_all(directory).await;
            return;
        }
        self.delete_images(
            &payload.from,
            &payload.comic_id,
            &chapter.storage_id,
            payload.image_paths.clone(),
        )
        .await;
    }

    /// 逐张删除：目录可能被多个章节共享，不能整个删掉；空目录顺手清理。
    async fn delete_images(
        &self,
        source: &str,
        comic_id: &str,
        storage_id: &str,
        names: Vec<String>,
    ) {
        for name in names.iter().filter(|name| !name.trim().is_empty()) {
            let path =
                match paths::download_asset_path(&self.root, source, comic_id, storage_id, name) {
                    Ok(path) => path,
                    Err(_) => continue,
                };
            if let Err(error) = tokio::fs::remove_file(&path).await
                && error.kind() != std::io::ErrorKind::NotFound
            {
                tracing::warn!("failed to delete {}: {error}", path.display());
            }
        }
        // `remove_dir` 只删得掉空目录。
        let chapter_dir = paths::chapter_dir(&self.root, source, comic_id, storage_id);
        let _ = tokio::fs::remove_dir(chapter_dir).await;
        let _ = tokio::fs::remove_dir(paths::comic_dir(&self.root, source, comic_id)).await;
    }

    fn texts(&self) -> &'static StatusTexts {
        let locale = load_global_setting(&self.db)
            .ok()
            .and_then(|setting| setting["locale"].as_str().map(str::to_string));
        match locale {
            Some(locale) if locale.starts_with("en") => &STATUS_EN,
            _ => &STATUS_ZH,
        }
    }
}

fn page_request(job: &Job, comic_id: &str, chapter_id: &str, page: &Page) -> ImageRequest {
    ImageRequest {
        source: job.source.clone(),
        runtime_name: job.source.clone(),
        url: page.url.clone(),
        path: page.path.clone(),
        comic_id: comic_id.to_string(),
        chapter_id: chapter_id.to_string(),
        storage_chapter_id: job.chapter.storage_id.clone(),
        is_page: true,
        extern_data: Value::Object(page.extern_data.clone()),
        use_plugin: true,
        timeout_ms: DEFAULT_TIMEOUT_MS,
    }
}

/// 封面的图片请求；详情里没有封面时为 `None`。
fn cover_request(job: &Job, comic_id: &str, detail: &Value) -> Option<ImageRequest> {
    let cover = &detail["comicInfo"]["cover"];
    let page = Page {
        path: [cover.get("path"), cover["extern"].get("path")]
            .into_iter()
            .map(download_model::text)
            .find(|path| !path.is_empty())
            .unwrap_or_default(),
        url: download_model::text(cover.get("url")),
        extern_data: cover["extern"].as_object().cloned().unwrap_or_default(),
        ..Page::default()
    };
    if page.path.is_empty() || page.url.is_empty() {
        return None;
    }
    Some(ImageRequest {
        storage_chapter_id: String::new(),
        is_page: false,
        ..page_request(job, comic_id, "", &page)
    })
}

async fn is_non_empty_file(path: &std::path::Path) -> bool {
    tokio::fs::metadata(path)
        .await
        .is_ok_and(|metadata| metadata.is_file() && metadata.len() > 0)
}

/// 写进任务行的状态文案，与 `lib/i18n` 的 `download.*` 一致。
///
/// App 直接显示 `status` 列，所以要按用户的界面语言写。
struct StatusTexts {
    waiting: &'static str,
    started: &'static str,
    comic_info: &'static str,
    cover: &'static str,
    chapter_info: &'static str,
    progress_prefix: &'static str,
    cancelling: &'static str,
    completed: &'static str,
    failed: &'static str,
}

impl StatusTexts {
    fn progress(&self, percent: usize) -> String {
        format!("{}{percent}%", self.progress_prefix)
    }
}

const STATUS_ZH: StatusTexts = StatusTexts {
    waiting: "等待中",
    started: "开始下载...",
    comic_info: "获取漫画信息中...",
    cover: "下载封面中...",
    chapter_info: "获取章节信息中...",
    progress_prefix: "当前章节下载进度: ",
    cancelling: "取消中...",
    completed: "下载完成",
    failed: "下载失败",
};

const STATUS_EN: StatusTexts = StatusTexts {
    waiting: "Waiting",
    started: "Start downloading...",
    comic_info: "Fetching comic info...",
    cover: "Downloading cover...",
    chapter_info: "Fetching chapter info...",
    progress_prefix: "Current chapter download progress: ",
    cancelling: "Cancelling...",
    completed: "Download complete",
    failed: "Download failed",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_key_is_route_safe() {
        assert_eq!(task_key("bika", "comic-1"), "bika:comic-1");
        assert_eq!(task_key("a/b", "c d"), "a_b:c_d");
    }
}
