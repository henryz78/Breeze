//! 健康检查。

use axum::Json;
use axum::extract::State;
use axum::http::HeaderMap;
use serde_json::{Value, json};

use crate::error::ApiResult;
use crate::state::AppState;

/// `GET /api/v1/health`：无需登录（容器健康检查用），但只有登录后才返回服务器路径。
pub async fn health(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let schema_version = state.db.schema_version().unwrap_or(0);
    let mut body = json!({
        "status": "ok",
        "version": env!("CARGO_PKG_VERSION"),
        "schemaVersion": schema_version,
        "uptimeSecs": state.uptime_secs(),
    });
    if state.auth.is_authorized(&headers) {
        body["dataDir"] = json!(state.config.data_dir.to_string_lossy());
        body["downloadsRoot"] = json!(state.config.downloads_root().to_string_lossy());
    }
    Ok(Json(body))
}
