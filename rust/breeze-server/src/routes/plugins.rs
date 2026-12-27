//! 插件与在线代理 API。
//!
//! Web 瘦客户端不需要自己跑 QJS：把插件脚本装到服务端，调用与图片都由这里
//! 代理，返回值直接是 JSON / 图片字节。

use anyhow::anyhow;
use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::db::plugins::{self, InstallRequest, PluginPatch};
use crate::error::{ApiError, ApiResult};
use crate::services::image;
use crate::services::image_store::{DEFAULT_TIMEOUT_MS, ImageError, ImageRequest};
use crate::state::AppState;

/// `GET /api/v1/plugins?includeDeleted=false`
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListQuery {
    #[serde(default)]
    pub include_deleted: bool,
}

pub async fn list(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> ApiResult<Json<Value>> {
    let items = plugins::list(&state.db, query.include_deleted)?;
    Ok(Json(json!({
        "items": items,
        "count": items.len(),
    })))
}

/// `POST /api/v1/plugins/install`
pub async fn install(
    State(state): State<AppState>,
    Json(request): Json<InstallRequest>,
) -> ApiResult<Json<Value>> {
    if request.uuid.trim().is_empty() {
        return Err(ApiError::bad_request("uuid is required"));
    }
    let info = if request.script.trim().is_empty() {
        Map::new()
    } else {
        match state.plugins.inspect_script(&request.script).await {
            Ok(Value::Object(mut info)) => match info.remove("data") {
                Some(Value::Object(data)) => data,
                _ => info,
            },
            Ok(_) => Map::new(),
            Err(error) => {
                tracing::warn!("failed to read info of plugin {}: {error:#}", request.uuid);
                Map::new()
            }
        }
    };
    let info = plugins::install(&state.db, &request, info)?;
    state.plugins.drop_runtime(request.uuid.trim()).await;
    Ok(Json(json!({ "plugin": info })))
}

/// `PATCH /api/v1/plugins/{uuid}`
pub async fn patch(
    State(state): State<AppState>,
    Path(uuid): Path<String>,
    Json(patch): Json<PluginPatch>,
) -> ApiResult<Json<Value>> {
    let info = plugins::patch(&state.db, &uuid, &patch)?;
    // 脚本 / 启用状态 / 调试地址任一变化都要释放 runtime：
    // 否则下一次调用可能还在跑旧 bundle（调试地址换了尤其明显）。
    let debug_changed = patch.debug.is_some() || patch.debug_url.is_some();
    if patch.script.is_some() || patch.is_enabled == Some(false) || debug_changed {
        state.plugins.drop_runtime(&uuid).await;
    }
    Ok(Json(json!({ "plugin": info })))
}

/// `DELETE /api/v1/plugins/{uuid}`（软删除 + 释放 runtime）
pub async fn delete(
    State(state): State<AppState>,
    Path(uuid): Path<String>,
) -> ApiResult<Json<Value>> {
    if !plugins::soft_delete(&state.db, &uuid)? {
        return Err(ApiError::not_found(format!("unknown plugin {uuid}")));
    }
    state.plugins.drop_runtime(&uuid).await;
    Ok(Json(json!({ "deleted": true, "uuid": uuid })))
}

/// `GET /api/v1/plugins/{uuid}/config`
pub async fn get_config(
    State(state): State<AppState>,
    Path(uuid): Path<String>,
) -> ApiResult<Json<Value>> {
    ensure_plugin(&state, &uuid)?;
    Ok(Json(
        json!({ "config": plugins::config_get(&state.db, &uuid)? }),
    ))
}

/// `PUT /api/v1/plugins/{uuid}/config`
pub async fn put_config(
    State(state): State<AppState>,
    Path(uuid): Path<String>,
    Json(body): Json<Value>,
) -> ApiResult<Json<Value>> {
    ensure_plugin(&state, &uuid)?;
    // 支持 `{ "config": {...} }` 与直接传对象两种写法。
    let config = match body {
        Value::Object(ref map) if map.contains_key("config") => map
            .get("config")
            .cloned()
            .unwrap_or(Value::Object(Map::new())),
        other => other,
    };
    let saved = plugins::config_put(&state.db, &uuid, &config)
        .map_err(|error| ApiError::bad_request(error.to_string()))?;
    Ok(Json(json!({ "config": saved })))
}

/// `POST /api/v1/plugins/{uuid}/call`
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallRequest {
    pub fn_path: String,
    #[serde(default)]
    pub args: Value,
    #[serde(default)]
    pub runtime_name: Option<String>,
}

pub async fn call(
    State(state): State<AppState>,
    Path(uuid): Path<String>,
    Json(request): Json<CallRequest>,
) -> ApiResult<Response> {
    let fn_path = request.fn_path.trim();
    if fn_path.is_empty() {
        return Err(ApiError::bad_request("fnPath is required"));
    }
    ensure_plugin(&state, &uuid)?;
    let runtime_name = request
        .runtime_name
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| uuid.clone());

    let bytes = state
        .plugins
        .call_raw(&uuid, &runtime_name, fn_path, &args_of(&request.args), "")
        .await
        .map_err(|error| {
            let error = ApiError::internal(anyhow!(error.to_string()));
            source_failed(&state, &uuid, fn_path, error)
        })?;

    // 二进制（Uint8Array）直接透传，JSON 则保持 application/json。
    if let Ok(value) = serde_json::from_slice::<Value>(&bytes) {
        return Ok(Json(json!({
            "source": uuid,
            "fnPath": fn_path,
            "data": value,
        }))
        .into_response());
    }
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], bytes).into_response())
}

/// `GET|POST /api/v1/plugins/{uuid}/image` 的参数。
///
/// 字段与 App 的 `getCachePicture` 一一对应。GET 供 `<img>` / `NetworkImage`
/// 直接使用，此时 `extern` 是 JSON 文本；POST 时可以直接传对象。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageParams {
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub comic_id: String,
    #[serde(default)]
    pub chapter_id: String,
    #[serde(default)]
    pub storage_chapter_id: String,
    /// `page` / `cover` / `creator` 等，与 Dart `PictureType` 同名；缺省按正文页。
    #[serde(default)]
    pub picture_type: Option<String>,
    #[serde(default, rename = "extern")]
    pub extern_data: Value,
    #[serde(default)]
    pub use_plugin: Option<bool>,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub runtime_name: Option<String>,
}

pub async fn image_get(
    State(state): State<AppState>,
    Path(uuid): Path<String>,
    Query(params): Query<ImageParams>,
) -> ApiResult<Response> {
    proxy_image(state, uuid, params).await
}

pub async fn image_post(
    State(state): State<AppState>,
    Path(uuid): Path<String>,
    Json(params): Json<ImageParams>,
) -> ApiResult<Response> {
    proxy_image(state, uuid, params).await
}

async fn proxy_image(state: AppState, uuid: String, params: ImageParams) -> ApiResult<Response> {
    let extern_data = match params.extern_data {
        Value::String(text) if text.trim().is_empty() => Value::Null,
        Value::String(text) => serde_json::from_str(&text)
            .map_err(|error| ApiError::bad_request(format!("invalid extern: {error}")))?,
        other => other,
    };
    let request = ImageRequest {
        runtime_name: params
            .runtime_name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| uuid.clone()),
        source: uuid,
        url: params.url,
        path: params.path,
        comic_id: params.comic_id,
        chapter_id: params.chapter_id,
        storage_chapter_id: params.storage_chapter_id,
        is_page: params.picture_type.is_none_or(|kind| kind == "page"),
        extern_data,
        use_plugin: params.use_plugin.unwrap_or(true),
        timeout_ms: params.timeout_ms.unwrap_or(DEFAULT_TIMEOUT_MS),
    };
    let bytes = state
        .images
        .read(&request)
        .await
        .map_err(|error| source_failed(&state, &request.source, "image", error.into()))?;

    let content_type = image::detect_content_type(&bytes);
    Ok((
        [
            (header::CONTENT_TYPE, content_type),
            // 图片需要登录才能看，不允许共享缓存（反代 / CDN）留存。
            (header::CACHE_CONTROL, "private, max-age=604800"),
        ],
        bytes,
    )
        .into_response())
}

/// `POST /api/v1/plugins/{uuid}/image/sizes` 里的一张图。
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageSizeItem {
    pub path: String,
    pub comic_id: String,
    #[serde(default)]
    pub chapter_id: String,
    #[serde(default)]
    pub storage_chapter_id: String,
}

#[derive(Debug, Deserialize)]
pub struct ImageSizesRequest {
    pub items: Vec<ImageSizeItem>,
}

/// 批量读取已存在服务端的图片尺寸：`{"sizes":[[宽,高],null,...]}`，与请求同序。
pub async fn image_sizes(
    State(state): State<AppState>,
    Path(uuid): Path<String>,
    Json(request): Json<ImageSizesRequest>,
) -> ApiResult<Json<Value>> {
    let requests = request
        .items
        .into_iter()
        .map(|item| ImageRequest {
            source: uuid.clone(),
            path: item.path,
            comic_id: item.comic_id,
            chapter_id: item.chapter_id,
            storage_chapter_id: item.storage_chapter_id,
            ..ImageRequest::default()
        })
        .collect();
    let sizes = state.images.stored_sizes(requests).await?;
    Ok(Json(json!({ "sizes": sizes })))
}

/// 记下是哪个漫画源、做什么时出错，管理页面的「最近的错误」靠它定位。
fn source_failed(state: &AppState, uuid: &str, action: &str, error: ApiError) -> ApiError {
    if matches!(error, ApiError::NotFound(_)) {
        return error;
    }
    let plugin = plugins::get(&state.db, uuid).ok().flatten();
    let name = plugin.map_or_else(|| uuid.to_string(), |plugin| plugin.name);
    let message = error.message();
    // 插件抛出的错误常是一段 JSON，日志里只留给人看的那句。
    let detail = serde_json::from_str::<Value>(&message).ok();
    let detail = detail.as_ref().and_then(|json| json["message"].as_str());
    tracing::warn!("{name} {action}: {}", detail.unwrap_or(&message));
    ApiError::Reasoned {
        status: error.status(),
        reason: "source_failed",
        message,
    }
}

impl From<ImageError> for ApiError {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::NotFound(message) => Self::NotFound(message),
            ImageError::Upstream(message) | ImageError::Empty(message) => Self::Upstream(message),
            ImageError::Internal(error) => Self::Internal(error),
        }
    }
}

/// `args` 缺省时补 `extern`，与 App 侧 `callUnifiedComicPlugin` 的载荷一致。
fn args_of(args: &Value) -> Value {
    match args {
        Value::Null => json!({ "extern": {} }),
        Value::Object(map) if !map.contains_key("extern") => {
            let mut map = map.clone();
            map.insert("extern".to_string(), json!({}));
            Value::Object(map)
        }
        other => other.clone(),
    }
}

fn ensure_plugin(state: &AppState, uuid: &str) -> ApiResult<()> {
    let info = plugins::get(&state.db, uuid)?
        .ok_or_else(|| ApiError::not_found(format!("unknown plugin {uuid}")))?;
    if info.is_deleted {
        return Err(ApiError::not_found(format!("plugin {uuid} is deleted")));
    }
    Ok(())
}
