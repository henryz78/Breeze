//! 图片读取：已下载资产 → 磁盘缓存 → 在线拉取。
//!
//! 与 App 的 `getCachePicture` 保持同一套顺序、路径布局与反混淆条件，
//! 因此离线阅读、封面缓存、禁漫还原在 Web 上与原版一致。
//!
//! 缓存布局与下载目录相同（`<cache>/f_<source>/f_<comic>/f_<chapter>/f_<file>`），
//! 键取插件给出的 `path` 而不是 `url`：图源的 URL 常带会过期的签名。

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};

use anyhow::{Context, Result};
use breeze_core::paths;
use serde_json::Value;
use tokio::sync::Mutex;

use crate::config::Config;
use crate::services::plugin_fetch;
use crate::services::plugin_runtime::{FetchedImage, ImageFetch, PluginService};

/// 图片拉取默认超时，与 App 一致。
pub const DEFAULT_TIMEOUT_MS: u64 = 30_000;

/// 不经插件直接抓取时的 UA（插件图标），与 App 一致。
const DIRECT_USER_AGENT: &str = "Breeze/1.0";

/// 一次图片读取请求。
#[derive(Clone, Debug, Default)]
pub struct ImageRequest {
    pub source: String,
    pub runtime_name: String,
    pub url: String,
    /// 插件给出的稳定路径；为空时退回用 `url` 作缓存键。
    pub path: String,
    pub comic_id: String,
    pub chapter_id: String,
    /// 下载资产使用的章节目录 id；为空时同 `chapter_id`。
    pub storage_chapter_id: String,
    /// 是否是正文页（只有正文页才需要反混淆）。
    pub is_page: bool,
    pub extern_data: Value,
    /// `false` 时不经过插件运行时（插件未安装 / 已禁用时也要能显示图标）。
    pub use_plugin: bool,
    pub timeout_ms: u64,
}

impl ImageRequest {
    fn effective_chapter_id(&self) -> &str {
        if self.storage_chapter_id.is_empty() {
            &self.chapter_id
        } else {
            &self.storage_chapter_id
        }
    }

    fn asset_name(&self) -> &str {
        if self.path.trim().is_empty() {
            self.url.trim()
        } else {
            self.path.trim()
        }
    }

    fn asset_path(&self, root: &Path) -> Result<PathBuf> {
        paths::download_asset_path(
            root,
            &self.source,
            &self.comic_id,
            self.effective_chapter_id(),
            self.asset_name(),
        )
    }
}

/// 图片读取失败的原因。
#[derive(Debug)]
pub enum ImageError {
    /// 图源明确返回不存在，或没有任何可用来源。
    NotFound(String),
    /// 图源返回了其它错误状态码。
    Upstream(String),
    /// 图源返回了空内容。
    Empty(String),
    Internal(anyhow::Error),
}

impl From<anyhow::Error> for ImageError {
    fn from(error: anyhow::Error) -> Self {
        Self::Internal(error)
    }
}

impl From<ImageError> for anyhow::Error {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::NotFound(message)
            | ImageError::Upstream(message)
            | ImageError::Empty(message) => anyhow::anyhow!(message),
            ImageError::Internal(error) => error,
        }
    }
}

/// 图片读取服务。
#[derive(Debug)]
pub struct ImageStore {
    plugins: Arc<PluginService>,
    downloads_root: PathBuf,
    cache_root: PathBuf,
    /// 同一张图的并发请求只拉取一次。
    inflight: Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>,
}

impl ImageStore {
    pub fn new(config: &Config, plugins: Arc<PluginService>) -> Self {
        Self {
            plugins,
            downloads_root: config.downloads_root(),
            cache_root: config.cache_root(),
            inflight: Mutex::new(HashMap::new()),
        }
    }

    /// 读取一张图片（字节已经还原，可直接展示）。
    pub async fn read(&self, request: &ImageRequest) -> Result<Vec<u8>, ImageError> {
        if let Some(bytes) = self.read_downloaded(request).await? {
            return Ok(bytes);
        }
        let cache_path = request.asset_path(&self.cache_root)?;
        if let Some(bytes) = read_non_empty(&cache_path).await {
            return Ok(bytes);
        }
        if request.url.trim().is_empty() {
            return Err(ImageError::NotFound("image url is empty".to_string()));
        }

        let gate = self.gate(&cache_path).await;
        let _guard = gate.lock().await;
        // 等锁期间另一个请求可能已经写好缓存。
        if let Some(bytes) = read_non_empty(&cache_path).await {
            return Ok(bytes);
        }

        let bytes = self.fetch(request).await?;
        if let Err(error) = write_file(&cache_path, bytes.clone()).await {
            // 缓存写不进去（磁盘满）不应该影响看图。
            tracing::warn!("failed to cache image {}: {error:#}", request.url);
        }
        Ok(bytes)
    }

    /// 只看下载目录；下载 worker 复用同一布局。
    async fn read_downloaded(&self, request: &ImageRequest) -> Result<Option<Vec<u8>>> {
        if request.comic_id.is_empty() || request.path.trim().is_empty() {
            return Ok(None);
        }
        Ok(read_non_empty(&self.downloaded_path(request)?).await)
    }

    /// 这张图下载后的落盘位置。
    pub fn downloaded_path(&self, request: &ImageRequest) -> Result<PathBuf> {
        request.asset_path(&self.downloads_root)
    }

    /// 缓存命中时直接取用（下载时复用刚看过的图片）。
    pub async fn read_cached(&self, request: &ImageRequest) -> Option<Vec<u8>> {
        let path = request.asset_path(&self.cache_root).ok()?;
        read_non_empty(&path).await
    }

    /// 已经在服务端（下载目录或缓存）的图片尺寸；没有的为 `None`，不触发拉取。
    ///
    /// 阅读器用它在图片加载前就排好版，避免加载后跳动。
    pub async fn stored_sizes(
        &self,
        requests: Vec<ImageRequest>,
    ) -> Result<Vec<Option<(u32, u32)>>> {
        let candidates: Vec<Vec<PathBuf>> = requests
            .iter()
            .map(|request| {
                [&self.downloads_root, &self.cache_root]
                    .into_iter()
                    .filter_map(|root| request.asset_path(root).ok())
                    .collect()
            })
            .collect();
        tokio::task::spawn_blocking(move || {
            candidates
                .iter()
                .map(|paths| {
                    paths
                        .iter()
                        .find_map(|path| breeze_core::decode::image_dimensions(path))
                })
                .collect()
        })
        .await
        .context("read image sizes failed")
    }

    /// 在线拉取并按需反混淆，不写缓存。
    pub async fn fetch(&self, request: &ImageRequest) -> Result<Vec<u8>, ImageError> {
        self.fetch_in_group(request, "").await
    }

    /// 同 [`Self::fetch`]，归入可整组取消的任务组（下载用）。
    pub async fn fetch_in_group(
        &self,
        request: &ImageRequest,
        task_group: &str,
    ) -> Result<Vec<u8>, ImageError> {
        let url = request.url.trim();
        let image = if request.use_plugin {
            self.plugins
                .fetch_image(ImageFetch {
                    uuid: &request.source,
                    runtime_name: &request.runtime_name,
                    url,
                    extern_data: &request.extern_data,
                    timeout_ms: request.timeout_ms,
                    task_group,
                })
                .await?
        } else {
            let headers = [("user-agent".to_string(), DIRECT_USER_AGENT.to_string())];
            let outcome = plugin_fetch::fetch_once(url, &headers, request.timeout_ms).await?;
            FetchedImage {
                bytes: outcome.bytes,
                status_code: Some(outcome.status),
            }
        };

        if image.is_not_found() {
            return Err(ImageError::NotFound(format!("image not found: {url}")));
        }
        if let Some(status) = image.error_status() {
            return Err(ImageError::Upstream(format!("HTTP {status}: {url}")));
        }
        if image.bytes.is_empty() {
            return Err(ImageError::Empty(format!("empty image: {url}")));
        }

        let needs_deobfuscation = request.is_page
            && request.use_plugin
            && self
                .plugins
                .needs_deobfuscation(&request.source, &request.runtime_name)
                .await;
        if !needs_deobfuscation {
            return Ok(image.bytes);
        }
        let chapter_id = request.chapter_id.trim().parse::<i32>().unwrap_or(0);
        let page_url = url.to_string();
        let bytes = tokio::task::spawn_blocking(move || {
            breeze_core::decode::deobfuscate_image_bytes(image.bytes, chapter_id, &page_url)
        })
        .await
        .context("deobfuscate task failed")?
        .with_context(|| format!("failed to deobfuscate image {url}"))?;
        Ok(bytes)
    }

    /// 取得某个缓存文件的单飞锁，并顺手清掉已经没人用的锁。
    async fn gate(&self, path: &Path) -> Arc<Mutex<()>> {
        let mut inflight = self.inflight.lock().await;
        if let Some(gate) = inflight.get(path).and_then(Weak::upgrade) {
            return gate;
        }
        inflight.retain(|_, gate| gate.strong_count() > 0);
        let gate = Arc::new(Mutex::new(()));
        inflight.insert(path.to_path_buf(), Arc::downgrade(&gate));
        gate
    }
}

/// 读取文件；不存在、读不了或为空都算没有。
async fn read_non_empty(path: &Path) -> Option<Vec<u8>> {
    tokio::fs::read(path)
        .await
        .ok()
        .filter(|bytes| !bytes.is_empty())
}

/// 原子写文件（阻塞 IO 放到 blocking 线程池）。
pub async fn write_file(path: &Path, bytes: Vec<u8>) -> Result<()> {
    let path = path.to_path_buf();
    tokio::task::spawn_blocking(move || paths::write_bytes_atomically(&path, &bytes))
        .await
        .context("write task failed")?
}
