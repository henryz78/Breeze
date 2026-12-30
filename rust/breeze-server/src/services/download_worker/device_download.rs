//! 下载到本机：边从图源取图，边打包成 ZIP 传给浏览器，不写服务端磁盘。
//!
//! 分两步：先取详情、选好章节，得到一个编号；浏览器再用编号打开下载地址。
//! 导出包与「导出漫画」同格式，可以再导入 App。

use std::collections::HashMap;
use std::io;
use std::sync::atomic::Ordering;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result, anyhow, bail};
use axum::body::Bytes;
use breeze_core::qjs;
use futures_util::{StreamExt, stream};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

use super::{DownloadService, EnqueueRequest, Inner, Job, cover_request, page_request};
use crate::db::downloads::ChapterRecord;
use crate::db::plugins::now_millis;
use crate::download_model::{self, Chapter, normalized_path, text};
use crate::services::export::{
    ExportEntry, ExportSource, chapter_folder, image_extension, info_entries, page_name,
    safe_entry_name, stream_frames, stream_zip,
};
use crate::services::image_store::ImageRequest;

/// 编号的有效期。期间可以重复使用：下载工具会重新请求同一个地址。
const EXPIRES_AFTER_MS: i64 = 60 * 60 * 1000;

/// 所有本机下载合计同时取图的张数：一次选很多本时不至于把图源压垮。
pub(super) const MAX_IMAGES: usize = 8;

type EntrySender = mpsc::Sender<io::Result<ExportEntry>>;

/// 一次准备好的下载。
pub(super) struct DeviceDownload {
    created_at: i64,
    source: String,
    comic_id: String,
    detail: Value,
    /// 按序号排好；导出包里的目录名由这个顺序决定。
    chapters: Vec<Chapter>,
}

impl DeviceDownload {
    /// 不带扩展名的文件名：只有一章时带上章节名。
    fn file_name(&self) -> String {
        let title = text(self.detail["comicInfo"].get("title"));
        let name = match self.chapters.as_slice() {
            [chapter] if !chapter.title.is_empty() && chapter.title != title => {
                format!("{title} {}", chapter.title)
            }
            _ => title,
        };
        safe_entry_name(&name, &self.comic_id)
    }
}

impl DownloadService {
    /// 取详情并选好章节，返回下载编号，以及包里依次有哪些章节。`chapters` 为空表示整本。
    pub async fn prepare_device_download(&self, request: EnqueueRequest) -> Result<Value> {
        let inner = &self.inner;
        if !inner.settings.current().download_to_device {
            bail!("downloads to the device are disabled");
        }
        let (source, mut comic_id) = inner.check_request(&request)?;
        let detail = inner.fetch_detail(&source, &comic_id, "").await?;
        let mut chapters: Vec<Chapter> = download_model::chapter_refs(&detail)
            .iter()
            .map(Chapter::from_ref)
            .collect();
        let keys: Vec<&str> = request.chapters.iter().map(|key| key.trim()).collect();
        if !keys.is_empty() {
            chapters.retain(|chapter| keys.contains(&chapter.id.as_str()));
        }
        // 少了章节就报错，不能悄悄给一个不完整的包。
        if chapters.is_empty() || chapters.len() < keys.len() {
            bail!("some of the requested chapters do not exist in {comic_id}");
        }
        chapters.sort_by_key(|chapter| chapter.order);
        let canonical_id = text(detail["comicInfo"].get("id"));
        if !canonical_id.is_empty() {
            comic_id = canonical_id;
        }

        let now = now_millis();
        let sequence = inner.sequence.fetch_add(1, Ordering::Relaxed);
        let id = format!("{now}-{sequence}");
        let download = DeviceDownload {
            created_at: now,
            source,
            comic_id,
            detail,
            chapters,
        };
        let prepared = json!({
            "id": id,
            "source": download.source,
            "comicId": download.comic_id,
            "title": text(download.detail["comicInfo"].get("title")),
            "chapters": download.chapters,
        });
        let mut downloads = inner
            .device_downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        downloads.retain(|_, download| now - download.created_at < EXPIRES_AFTER_MS);
        downloads.insert(id, Arc::new(download));
        Ok(prepared)
    }

    /// 开始传输，返回（不带扩展名的文件名，字节流）；编号无效时为 `None`。
    /// `as_frames` 为真时不打包成 ZIP，见 [`stream_frames`]。
    pub fn stream_to_device(
        &self,
        id: &str,
        as_frames: bool,
    ) -> Option<(String, ReceiverStream<io::Result<Bytes>>)> {
        let download = self
            .inner
            .device_downloads
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .cloned()?;
        let name = download.file_name();
        // 容量 1：浏览器收得慢时停下来等，图片不会堆在内存里。
        let (sender, mut receiver) = mpsc::channel(1);
        let inner = Arc::clone(&self.inner);
        tokio::spawn(async move {
            let sequence = inner.sequence.fetch_add(1, Ordering::Relaxed);
            let group = format!("device#{sequence}");
            let result = tokio::select! {
                result = inner.send_entries(&download, &group, as_frames, &sender) => result,
                () = sender.closed() => Err(anyhow!("the client disconnected")),
            };
            let Err(error) = result else {
                return;
            };
            tracing::warn!("download to device failed: {error:#}");
            // 响应已经开始，只能中断连接，让浏览器把这次下载标为失败。
            let _ = sender
                .send(Err(io::Error::other(format!("{error:#}"))))
                .await;
            // 停掉插件里还在跑的请求。
            let source = download.source.clone();
            if let Err(error) = qjs::qjs_cancel_tasks_by_group(source, group).await {
                tracing::debug!("failed to cancel plugin tasks: {error:#}");
            }
        });
        let entries = std::iter::from_fn(move || receiver.blocking_recv());
        let stream = if as_frames {
            stream_frames(entries)
        } else {
            stream_zip(entries)
        };
        Some((name, stream))
    }
}

impl Inner {
    /// 依次产生封面、各章图片，最后是两份 JSON（图片的扩展名要取到图才知道）。
    async fn send_entries(
        self: &Arc<Self>,
        download: &DeviceDownload,
        group: &str,
        as_frames: bool,
        entries: &EntrySender,
    ) -> Result<()> {
        let concurrency = self.download_concurrency(&download.source).await;
        let mut extensions: HashMap<(String, String), String> = HashMap::new();
        let mut stored = Vec::new();
        for (index, chapter) in download.chapters.iter().enumerate() {
            let job = Arc::new(Job {
                id: 0,
                source: download.source.clone(),
                chapter: chapter.clone(),
                group: group.to_string(),
                // 「持续重试」会让响应一直挂着，这里不用。
                retry_forever: false,
                files: std::sync::Mutex::default(),
            });
            // 封面取不到不影响下载章节。
            if index == 0
                && let Some(request) = cover_request(&job, &download.comic_id, &download.detail)
                && let Ok(Some(bytes)) = self.fetch_page(&job, &request).await
            {
                let extension = image_extension(&request.path, &bytes);
                send_file(entries, format!("cover.{extension}"), bytes).await?;
            }

            let content = self
                .retry(&job, || self.fetch_chapter(&job, &download.comic_id))
                .await
                .with_context(|| format!("failed to load chapter {}", chapter.title))?;
            let count = content.pages.len();
            if count == 0 {
                bail!("chapter {} has no images", chapter.title);
            }
            // 浏览器据此显示百分比；ZIP 里不需要。
            if as_frames {
                let info = json!({ "count": count }).to_string();
                send_file(entries, "pages.json".to_string(), info.into_bytes()).await?;
            }
            let chapter_id = if content.ep_id.is_empty() {
                &chapter.request_id
            } else {
                &content.ep_id
            };
            let requests: Vec<ImageRequest> = content
                .pages
                .iter()
                .map(|page| page_request(&job, &download.comic_id, chapter_id, page))
                .collect();
            let mut images = stream::iter(requests)
                .map(|request| {
                    let inner = Arc::clone(self);
                    let job = Arc::clone(&job);
                    // 独立任务：浏览器收得慢时也能取完，不会一直占着名额挡住别的下载。
                    tokio::spawn(async move {
                        let bytes = inner.fetch_page(&job, &request).await?;
                        anyhow::Ok((request.path, bytes))
                    })
                })
                .buffered(concurrency)
                .enumerate();

            let folder = chapter_folder(chapter, index, download.chapters.len());
            let mut skipped = Vec::new();
            while let Some((page, result)) = images.next().await {
                let (path, bytes) = result??;
                let Some(bytes) = bytes else {
                    skipped.push(path);
                    continue;
                };
                let extension = image_extension(&path, &bytes);
                let name = page_name(page, count, &extension);
                let key = (chapter.storage_id.clone(), normalized_path(&path));
                extensions.insert(key, extension);
                send_file(entries, format!("{folder}/{name}"), bytes).await?;
            }
            if skipped.len() == count {
                bail!("no image of chapter {} is available", chapter.title);
            }
            let record = download_model::build_stored_chapter(chapter, &content, &skipped);
            stored.push(record);
        }

        let mut detail = download.detail.clone();
        let catalog = download_model::chapter_catalog(&detail);
        detail["recommend"] = json!([]);
        detail["extern"]["chapterCatalog"] = json!(catalog);
        download_model::write_chapters(&mut detail, &stored);
        let records: Vec<ChapterRecord> = stored.iter().map(ChapterRecord::from_stored).collect();
        let records: Vec<&ChapterRecord> = records.iter().collect();
        let infos = info_entries(&download.source, &detail, &records, |chapter, path| {
            let key = (chapter.to_string(), path.to_string());
            extensions.get(&key).cloned()
        });
        for entry in infos {
            send(entries, entry).await?;
        }
        Ok(())
    }

    async fn fetch_page(&self, job: &Job, request: &ImageRequest) -> Result<Option<Vec<u8>>> {
        let _slot = self.device_slots.acquire().await?;
        self.retry(job, || self.load_image(job, request))
            .await
            .with_context(|| format!("failed to download image {}", request.url))
    }
}

async fn send_file(entries: &EntrySender, name: String, bytes: Vec<u8>) -> Result<()> {
    let source = ExportSource::Bytes(bytes);
    send(entries, ExportEntry { name, source }).await
}

async fn send(entries: &EntrySender, entry: ExportEntry) -> Result<()> {
    entries
        .send(Ok(entry))
        .await
        .map_err(|_| anyhow!("the client disconnected"))
}
