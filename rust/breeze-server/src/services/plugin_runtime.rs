//! 插件运行时服务：按需安装 bundle、跑 `init`、转发调用与图片拉取。
//!
//! 每次调用前都确认「runtime 里装的 bundle 与库里的 script revision 一致」，
//! 插件升级 / 重新安装后旧 runtime 会被自动替换，不会出现「脚本换了但还在跑
//! 旧代码」的情况。
//!
//! 调试模式（`debug = true` 且填了 `debugUrl`）走远端 bundle：脚本由服务端
//! 通过全局 HTTP 配置（代理 / DoH / TLS）抓取，拉取失败时回退数据库里的脚本，
//! 与 Dart 侧 `_resolveBundleJs` 的降级顺序一致。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use breeze_core::qjs::{self, QjsRuntimeBuilder};
use serde_json::Value;
use serde_json::json;
use tokio::sync::{Mutex, RwLock};

use crate::db::Db;
use crate::db::plugins;
use crate::services::plugin_fetch;

/// 调试 bundle 的缓存时长。
///
/// 调试期脚本会被频繁改动，缓存只用来吸收同一批调用里的重复请求，
/// 因此保持一个很短的窗口。
const DEBUG_BUNDLE_TTL: Duration = Duration::from_secs(5);

/// `getInfo` 一次性解析使用的 runtime 名（与 Dart `callGetInfoByGlobalQjs` 同源语义）。
const INSPECT_RUNTIME: &str = "plugin_inspect";

/// 插件声明「图片需要禁漫反混淆」的函数名，返回裸 `true` 才算数。
const JM_CHECK_FN: &str = "isJm";

/// 一次图片拉取的参数。
#[derive(Clone, Copy, Debug)]
pub struct ImageFetch<'a> {
    pub uuid: &'a str,
    pub runtime_name: &'a str,
    pub url: &'a str,
    /// 插件给这张图附带的参数（部分图源靠它换取真实地址），原样透传。
    pub extern_data: &'a Value,
    pub timeout_ms: u64,
    pub task_group: &'a str,
}

/// 一次图片拉取的结果。
#[derive(Clone, Debug)]
pub struct FetchedImage {
    pub bytes: Vec<u8>,
    pub status_code: Option<u16>,
}

impl FetchedImage {
    /// 图源明确表示资源不存在：重试没有意义（与 App 的判定一致）。
    pub fn is_not_found(&self) -> bool {
        matches!(self.status_code, Some(404 | 422))
    }

    /// 图源返回的错误状态码（404 / 422 见 [`Self::is_not_found`]）。
    pub fn error_status(&self) -> Option<u16> {
        self.status_code
            .filter(|status| !(200..300).contains(status))
    }
}

/// `init` 的执行状态。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InitState {
    Running,
    Done,
    /// 失败不记忆：下一次调用会重试。
    Failed,
}

/// 已安装 runtime 的状态。
#[derive(Clone, Debug)]
struct RuntimeState {
    revision: String,
    init: InitState,
}

/// 单个 runtime 的状态槽。
///
/// 使用者在整个调用期间持有它的 `Arc`，[`PluginService::release_idle`] 据此判断
/// runtime 是否还在用。
#[derive(Debug, Default)]
struct RuntimeSlot {
    /// 安装过程持有写锁，天然合并并发首调，又不会让一个插件的编译挡住其它插件。
    state: RwLock<Option<RuntimeState>>,
}

#[derive(Debug)]
struct RuntimeEntry {
    slot: Arc<RuntimeSlot>,
    last_used: Instant,
}

/// 调试 bundle 的短期缓存。
#[derive(Clone, Debug)]
struct DebugBundle {
    script: String,
    fetched_at: Instant,
}

/// 插件运行时服务。
#[derive(Debug)]
pub struct PluginService {
    db: Db,
    runtimes: Mutex<HashMap<String, RuntimeEntry>>,
    debug_bundles: Mutex<HashMap<String, DebugBundle>>,
    /// `isJm()` 探测结果，按「runtime + revision」记忆。
    jm_checks: Mutex<HashMap<String, bool>>,
}

impl PluginService {
    pub fn new(db: Db) -> Self {
        Self {
            db,
            runtimes: Mutex::new(HashMap::new()),
            debug_bundles: Mutex::new(HashMap::new()),
            jm_checks: Mutex::new(HashMap::new()),
        }
    }

    pub fn db(&self) -> &Db {
        &self.db
    }

    /// 登记一次使用；返回的 `Arc` 要一直持有到调用结束。
    async fn use_runtime(&self, runtime_name: &str) -> Arc<RuntimeSlot> {
        let mut runtimes = self.runtimes.lock().await;
        let entry = runtimes
            .entry(runtime_name.to_string())
            .or_insert_with(|| RuntimeEntry {
                slot: Arc::default(),
                last_used: Instant::now(),
            });
        entry.last_used = Instant::now();
        Arc::clone(&entry.slot)
    }

    /// 释放超过 `idle` 没有用过的 runtime，返回释放的个数；下次调用时会自动重新加载。
    ///
    /// 每个 runtime 常驻约 5 MB，装了很多插件时这是服务端内存的大头。
    pub async fn release_idle(&self, idle: Duration) -> usize {
        // 全程持锁：避免刚重新加载的 runtime 被这里误删。
        let mut runtimes = self.runtimes.lock().await;
        let names: Vec<String> = runtimes
            .iter()
            .filter(|(_, entry)| {
                Arc::strong_count(&entry.slot) == 1 && entry.last_used.elapsed() >= idle
            })
            .map(|(name, _)| name.clone())
            .collect();
        for name in &names {
            runtimes.remove(name);
            drop_qjs_runtime(name).await;
        }
        names.len()
    }

    /// 确认 runtime 已加载当前脚本，并在后台跑 `init`。
    ///
    /// `init` 只做 URL 测速 / 登录预热，与 App 一样不阻塞、失败也不影响实际调用。
    /// 返回本次使用的 runtime（持有到调用结束）与 script revision。
    async fn ensure_ready(
        &self,
        uuid: &str,
        runtime_name: &str,
    ) -> Result<(Arc<RuntimeSlot>, String)> {
        let info =
            plugins::get(&self.db, uuid)?.with_context(|| format!("unknown plugin {uuid}"))?;
        if info.is_deleted {
            bail!("plugin {uuid} is deleted");
        }
        let slot = self.use_runtime(runtime_name).await;
        // 最常见的情形：脚本没变。只比对 revision，不必每次调用都读出整份脚本。
        if !info.debug
            && slot.state.read().await.as_ref().is_some_and(|state| {
                state.revision == info.script_revision && state.init != InitState::Failed
            })
        {
            return Ok((slot, info.script_revision));
        }

        let (script, revision) = self.resolve_bundle(&info, uuid).await?;
        if script.trim().is_empty() {
            bail!("plugin {uuid} has no script");
        }
        // 快路径：已有 runtime、revision 一致且 init 不需要重试。
        if slot
            .state
            .read()
            .await
            .as_ref()
            .is_some_and(|state| state.revision == revision && state.init != InitState::Failed)
        {
            return Ok((slot, revision));
        }

        let mut state = slot.state.write().await;
        if !state
            .as_ref()
            .is_some_and(|state| state.revision == revision)
        {
            QjsRuntimeBuilder::new(runtime_name)
                .filesystem(false)
                .bundle(uuid, script)
                .build()
                .await
                .with_context(|| format!("failed to install bundle for plugin {uuid}"))?;
            *state = Some(RuntimeState {
                revision: revision.clone(),
                init: InitState::Failed,
            });
        }
        if let Some(state) = state.as_mut()
            && state.init == InitState::Failed
        {
            state.init = InitState::Running;
            tokio::spawn(run_init(
                Arc::clone(&slot),
                uuid.to_string(),
                runtime_name.to_string(),
                revision.clone(),
            ));
        }
        drop(state);
        Ok((slot, revision))
    }

    /// 解析本次要加载的脚本与 revision。
    ///
    /// - 调试模式且填了 `debugUrl`：先用服务端抓到的远端 bundle；
    /// - 抓取失败 / 内容为空：退回数据库里的脚本（与 Dart 侧一致）；
    /// - `revision` 为 `debug:<hash>` 时不会与库里的 revision 撞车。
    async fn resolve_bundle(
        &self,
        info: &plugins::PluginInfo,
        uuid: &str,
    ) -> Result<(String, String)> {
        if info.debug
            && let Some(url) = info
                .debug_url
                .as_deref()
                .map(str::trim)
                .filter(|url| !url.is_empty())
        {
            match self.debug_bundle(url).await {
                Ok(script) if !script.trim().is_empty() => {
                    let revision = format!("debug:{}", plugins::script_revision(&script));
                    tracing::debug!("plugin {uuid} 使用调试 bundle: {url}");
                    return Ok((script, revision));
                }
                Ok(_) => tracing::warn!("plugin {uuid} 的调试 bundle 为空，回退数据库: {url}"),
                Err(error) => {
                    tracing::warn!("plugin {uuid} 拉取调试 bundle 失败，回退数据库: {error:#}");
                }
            }
        }

        let script = plugins::script_source(&self.db, uuid)?.unwrap_or_default();
        let revision = if info.script_revision.is_empty() {
            plugins::script_revision(&script)
        } else {
            info.script_revision.clone()
        };
        Ok((script, revision))
    }

    /// 取调试 bundle（按 URL 短缓存，失败不写入缓存）。
    async fn debug_bundle(&self, url: &str) -> Result<String> {
        if let Some(cached) = self.debug_bundles.lock().await.get(url) {
            if cached.fetched_at.elapsed() < DEBUG_BUNDLE_TTL {
                return Ok(cached.script.clone());
            }
        }

        let script = plugin_fetch::fetch_plugin_bundle(url).await?;
        self.debug_bundles.lock().await.insert(
            url.to_string(),
            DebugBundle {
                script: script.clone(),
                fetched_at: Instant::now(),
            },
        );
        Ok(script)
    }

    /// 用一次性的 runtime 跑插件 `getInfo`，返回解析后的 JSON。
    ///
    /// 客户端安装 / 更新插件时需要先知道 uuid 与版本；Web 瘦客户端没有本地
    /// QJS，这一步同样由服务端代跑（不落库，空闲后释放）。
    pub async fn inspect_script(&self, script: &str) -> Result<Value> {
        let trimmed = script.trim();
        if trimmed.is_empty() {
            bail!("script is required");
        }
        let _in_use = self.use_runtime(INSPECT_RUNTIME).await;
        let raw = qjs::qjs_task_call(
            INSPECT_RUNTIME.to_string(),
            String::new(),
            true,
            Some(trimmed.to_string()),
            None,
            "getInfo".to_string(),
            "{}".to_string(),
        )
        .await
        .with_context(|| "插件 getInfo 执行失败")?;

        let text = String::from_utf8_lossy(&raw).to_string();
        serde_json::from_str::<Value>(&text)
            .with_context(|| format!("插件 getInfo 返回的不是 JSON: {text}"))
    }

    /// 调用插件函数，返回原始字节（JSON 或二进制）。
    pub async fn call(
        &self,
        uuid: &str,
        runtime_name: &str,
        fn_path: &str,
        args: &Value,
        task_group: &str,
    ) -> Result<Vec<u8>> {
        self.call_raw(uuid, runtime_name, fn_path, args, task_group)
            .await
            .with_context(|| format!("plugin {uuid} call {fn_path} failed"))
    }

    /// 与 [`Self::call`] 相同，但错误保持插件抛出的原文。
    ///
    /// 客户端要从原文里识别「需要登录」之类的结构化错误，不能加前缀。
    pub async fn call_raw(
        &self,
        uuid: &str,
        runtime_name: &str,
        fn_path: &str,
        args: &Value,
        task_group: &str,
    ) -> Result<Vec<u8>> {
        let _in_use = self.ensure_ready(uuid, runtime_name).await?;
        qjs::qjs_task_call(
            runtime_name.to_string(),
            task_group.to_string(),
            false,
            None,
            None,
            fn_path.to_string(),
            args.to_string(),
        )
        .await
    }

    /// 调用插件函数并把返回值当 JSON 解析。
    pub async fn call_json(
        &self,
        uuid: &str,
        runtime_name: &str,
        fn_path: &str,
        args: &Value,
        task_group: &str,
    ) -> Result<Value> {
        let bytes = self
            .call(uuid, runtime_name, fn_path, args, task_group)
            .await?;
        let text = String::from_utf8_lossy(&bytes);
        let value: Value = serde_json::from_str(&text)
            .with_context(|| format!("plugin {uuid} {fn_path} did not return JSON: {text}"))?;
        Ok(value)
    }

    /// 通过插件拉取一张图片的原始字节。
    ///
    /// 图源返回的 HTTP 状态码由 [`FetchedImage`] 带出，不在这里转成错误：
    /// 「不存在」与「暂时失败」对调用方是两种处理方式。
    pub async fn fetch_image(&self, request: ImageFetch<'_>) -> Result<FetchedImage> {
        let ImageFetch {
            uuid,
            runtime_name,
            url,
            extern_data,
            timeout_ms,
            task_group,
        } = request;
        let _in_use = self.ensure_ready(uuid, runtime_name).await?;

        let mut extern_data = extern_data.as_object().cloned().unwrap_or_default();
        extern_data
            .entry("priority")
            .or_insert_with(|| Value::from(0));
        if !task_group.is_empty() {
            extern_data.insert("taskGroupKey".to_string(), Value::from(task_group));
        }
        let args = json!({
            "url": url,
            "timeoutMs": timeout_ms,
            "extern": extern_data,
        });
        let raw = qjs::qjs_fetch_image(
            runtime_name.to_string(),
            task_group.to_string(),
            false,
            None,
            None,
            "fetchImageBytes".to_string(),
            args.to_string(),
        )
        .await
        .with_context(|| format!("plugin {uuid} fetchImageBytes failed for {url}"))?;

        let result = qjs::decode_fetch_image_result(&raw)
            .with_context(|| format!("failed to decode fetchImageBytes result for {url}"))?;
        let image = FetchedImage {
            bytes: result.bytes,
            status_code: result.status_code,
        };
        if let Some(error) = result.error
            && !image.is_not_found()
        {
            bail!("fetchImageBytes error for {url}: {error}");
        }
        Ok(image)
    }

    /// 该插件的正文图片是否需要禁漫反混淆：`uuid 命中 || isJm() === true`。
    ///
    /// 插件没实现 `isJm` 时调用会抛错，这是常态，一律视为 false。
    pub async fn needs_deobfuscation(&self, uuid: &str, runtime_name: &str) -> bool {
        if uuid == breeze_core::builtin_plugins::JM_PLUGIN_UUID {
            return true;
        }
        let Ok((_in_use, revision)) = self.ensure_ready(uuid, runtime_name).await else {
            return false;
        };
        let key = format!("{runtime_name}::{revision}");
        if let Some(cached) = self.jm_checks.lock().await.get(&key) {
            return *cached;
        }
        let is_jm = self
            .call_json(uuid, runtime_name, JM_CHECK_FN, &json!({}), "")
            .await
            .is_ok_and(|value| value == Value::Bool(true));
        self.jm_checks.lock().await.insert(key, is_jm);
        is_jm
    }

    /// 释放 runtime（插件被删除 / 升级时使用）。
    pub async fn drop_runtime(&self, runtime_name: &str) {
        self.runtimes.lock().await.remove(runtime_name);
        drop_qjs_runtime(runtime_name).await;
    }

    /// 插件的 `getInfo` 内容（`getInfoJson` 解析结果）。
    pub fn plugin_info(&self, uuid: &str) -> Result<Value> {
        Ok(plugins::get(&self.db, uuid)?
            .map(|info| info.info)
            .unwrap_or(Value::Null))
    }
}

async fn drop_qjs_runtime(runtime_name: &str) {
    if let Err(error) = qjs::qjs_drop_runtime(runtime_name.to_string()).await {
        tracing::debug!("drop qjs runtime {runtime_name} failed: {error}");
    }
}

/// 后台执行一次 `init`；runtime 期间被换掉时丢弃结果。
async fn run_init(slot: Arc<RuntimeSlot>, uuid: String, runtime_name: String, revision: String) {
    let result = qjs::qjs_task_call(
        runtime_name,
        String::new(),
        false,
        None,
        None,
        "init".to_string(),
        "{}".to_string(),
    )
    .await;
    let outcome = match result {
        Ok(_) => InitState::Done,
        Err(error) if is_missing_function(&error) => {
            tracing::debug!("plugin {uuid} has no init()");
            InitState::Done
        }
        Err(error) => {
            tracing::warn!("plugin {uuid} init failed (calls are not affected): {error:#}");
            InitState::Failed
        }
    };
    if let Some(state) = slot.state.write().await.as_mut()
        && state.revision == revision
    {
        state.init = outcome;
    }
}

/// 插件没有导出被调用的函数。
///
/// 真正的原因通常裹在错误链里层，且运行时与 JS 引擎的措辞不同，
/// 因此检查整条错误链。
fn is_missing_function(error: &anyhow::Error) -> bool {
    let text = format!("{error:#}").to_lowercase();
    text.contains("not a function") || text.contains("is not function")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_function_detection() {
        let error = anyhow::anyhow!("TypeError: init is not a function");
        assert!(is_missing_function(&error));
        let wrapped = anyhow::anyhow!("target is not function: init; type=undefined")
            .context("qjs task failed");
        assert!(is_missing_function(&wrapped));
        assert!(!is_missing_function(&anyhow::anyhow!("network down")));
    }
}
