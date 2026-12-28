//! 管理页面：运行状态、AI 用量、登录的设备、服务器设置与清空数据。

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{Extensions, HeaderMap, StatusCode};
use breeze_core::db::repos::sync_backup;
use serde_json::{Value, json};

use crate::config::check_option;
use crate::error::{ApiError, ApiResult};
use crate::routes::auth::{PasswordRequest, visitor};
use crate::services::{ai_models, ai_usage, memory, recent_errors, storage};
use crate::state::AppState;

/// `GET /api/v1/admin`
pub async fn overview(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let space = |(used, total): (u64, u64)| json!({ "usedBytes": used, "totalBytes": total });
    let disk = storage::disk_space(&state.config.data_dir)
        .map(|(free, total)| (total.saturating_sub(free), total));
    Ok(Json(json!({
        "uptimeSecs": state.uptime_secs(),
        "memory": memory::usage().map(space),
        "disk": disk.map(space),
        "settings": state.settings.describe(),
        "aiUsage": ai_usage::recent(&state.db)?,
        "sessions": state.auth.sessions(&headers),
        "errors": recent_errors::list(),
    })))
}

/// `PUT /api/v1/admin/settings`：`{环境变量名: 新值}`，值为 `null` 时恢复部署时的值。
pub async fn put_settings(
    State(state): State<AppState>,
    Json(changes): Json<BTreeMap<String, Option<String>>>,
) -> ApiResult<Json<Value>> {
    for (name, value) in &changes {
        check_option(name, value.as_deref().unwrap_or_default())
            .map_err(|error| ApiError::bad_request_with("invalid_setting", format!("{error:#}")))?;
    }
    state.settings.apply(changes)?;
    Ok(Json(state.settings.describe()))
}

/// `GET /api/v1/admin/ai-models`：用填好的接口地址和密钥拉取服务商的模型。
pub async fn ai_models(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    let base_url = state.settings.option("BREEZE_AI_BASE_URL");
    if base_url.is_empty() {
        let message = "BREEZE_AI_BASE_URL is empty";
        return Err(ApiError::bad_request_with("ai_not_configured", message));
    }
    let api_key = state.settings.option("BREEZE_AI_KEY");
    let models = ai_models::list(&base_url, &api_key).await;
    let models = models.map_err(|error| ApiError::Upstream(format!("{error:#}")))?;
    Ok(Json(json!({ "models": models })))
}

/// `DELETE /api/v1/admin/sessions/{id}`：让一台设备退出登录。
pub async fn sign_out(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> ApiResult<StatusCode> {
    if !state.auth.revoke(&id)? {
        return Err(ApiError::not_found("session not found"));
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /api/v1/admin/reset`：清空所有数据，要再输一次密码。
///
/// 密码、登录的设备与这里的服务器设置保留。
pub async fn reset(
    State(state): State<AppState>,
    extensions: Extensions,
    headers: HeaderMap,
    Json(request): Json<PasswordRequest>,
) -> ApiResult<StatusCode> {
    if state.auth.is_required() {
        let visitor = visitor(&state, &extensions, &headers);
        state.auth.check(request.password, visitor.ip).await?;
    }
    let device_id = state.sync.device_id();
    sync_backup::restore_backup_data(state.db.handle(), None, true, device_id)?;
    // 应用的设置固定在 id=1，只能清空，不能删行。
    state.db.execute(
        "UPDATE \"UserSetting\" SET \"globalSettingData\" = NULL, \
         \"bikaSettingData\" = NULL, \"jmSettingData\" = NULL, \"jmJwt\" = ''",
        &[],
    )?;
    storage::clear_files((*state.config).clone()).await?;
    tracing::info!("all data has been cleared");
    Ok(StatusCode::NO_CONTENT)
}
