//! 登录接口与全局访问控制。

use std::net::{IpAddr, SocketAddr};

use axum::Json;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{Extensions, HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::error::{ApiError, ApiResult};
use crate::services::auth::{LoginError, Visitor, device_of, session_cookie, token_of};
use crate::state::AppState;

/// 不登录也能访问的接口。
const PUBLIC_PATHS: [&str; 5] = [
    "/api/v1/health",
    "/api/v1/auth/status",
    "/api/v1/auth/setup",
    "/api/v1/auth/login",
    "/api/v1/auth/logout",
];

/// 所有 `/api` 请求都经过这里：先拒绝其它网站发起的请求，再检查登录。
pub async fn guard(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if is_cross_site(request.headers()) {
        return ApiError::Reasoned {
            status: StatusCode::FORBIDDEN,
            reason: "cross_site",
            message: "cross-site requests are not allowed".to_string(),
        }
        .into_response();
    }
    let is_public = PUBLIC_PATHS.contains(&request.uri().path());
    if !is_public && !state.auth.is_authorized(request.headers()) {
        return unauthorized("auth_required", "login required").into_response();
    }
    next.run(request).await
}

/// 是否由其它网站的页面发起。
///
/// `Sec-Fetch-Site` 由浏览器填写、页面改不了，也不受反代改写 `Host` 影响；
/// 局域网 http 访问时浏览器不发它，退回比较 `Origin` 与 `Host`。
/// 原生 App 与命令行两者都没有，正常放行。
fn is_cross_site(headers: &HeaderMap) -> bool {
    let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    if let Some(site) = text("sec-fetch-site") {
        return !matches!(site, "same-origin" | "none");
    }
    let Some(origin) = text("origin") else {
        return false;
    };
    let origin_host = origin.split_once("://").map(|(_, host)| host);
    let host = text("x-forwarded-host").or_else(|| text("host"));
    origin_host.is_none() || origin_host != host
}

/// `GET /api/v1/auth/status`：登录页据此决定显示设置密码、登录还是直接进入。
pub async fn status(State(state): State<AppState>, headers: HeaderMap) -> Response {
    let authenticated = state.auth.is_authorized(&headers);
    let settings = state.settings.current();
    let body = Json(json!({
        "required": state.auth.is_required(),
        "configured": state.auth.is_configured(),
        "managed": state.auth.is_managed(),
        "authenticated": authenticated,
        "downloadToDevice": settings.download_to_device,
        "aiEnabled": settings.ai.is_some(),
    }));
    // 顺便续期浏览器里的 Cookie，常用的设备不会掉登录。
    match token_of(&headers) {
        Some(token) if authenticated && headers.contains_key(header::COOKIE) => (
            [(header::SET_COOKIE, session_cookie(token, &headers))],
            body,
        )
            .into_response(),
        _ => body.into_response(),
    }
}

#[derive(Deserialize)]
pub struct PasswordRequest {
    pub password: String,
}

/// `POST /api/v1/auth/setup`：首次启动时设置密码。
pub async fn setup(
    State(state): State<AppState>,
    extensions: Extensions,
    headers: HeaderMap,
    Json(request): Json<PasswordRequest>,
) -> ApiResult<Response> {
    if state.auth.is_configured() {
        return Err(ApiError::conflict_with(
            "already_configured",
            "the password has already been set",
        ));
    }
    let token = state
        .auth
        .setup(request.password, &visitor(&state, &extensions, &headers))
        .await
        .map_err(|error| ApiError::bad_request_with("invalid_password", format!("{error:#}")))?;
    Ok(session_response(&token, &headers))
}

/// `POST /api/v1/auth/login`
pub async fn login(
    State(state): State<AppState>,
    extensions: Extensions,
    headers: HeaderMap,
    Json(request): Json<PasswordRequest>,
) -> ApiResult<Response> {
    let token = state
        .auth
        .login(request.password, &visitor(&state, &extensions, &headers))
        .await?;
    Ok(session_response(&token, &headers))
}

/// `POST /api/v1/auth/logout`
pub async fn logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    state.auth.logout(&headers)?;
    let cookie = session_cookie("", &headers);
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

/// `POST /api/v1/auth/password`：修改密码，其它设备需要重新登录。
pub async fn change_password(
    State(state): State<AppState>,
    extensions: Extensions,
    headers: HeaderMap,
    Json(request): Json<ChangePasswordRequest>,
) -> ApiResult<Response> {
    if state.auth.is_managed() {
        return Err(ApiError::conflict_with(
            "managed_password",
            "the password is set by BREEZE_PASSWORD",
        ));
    }
    if request.new_password.chars().count() < crate::services::auth::MIN_PASSWORD_LENGTH {
        return Err(ApiError::bad_request_with(
            "invalid_password",
            "the new password is too short",
        ));
    }
    let token = state
        .auth
        .change_password(
            request.current_password,
            request.new_password,
            &visitor(&state, &extensions, &headers),
        )
        .await?;
    Ok(session_response(&token, &headers))
}

/// 浏览器用 Cookie，原生 App 从响应体取令牌。
fn session_response(token: &str, headers: &HeaderMap) -> Response {
    // 浏览器脚本用不到令牌，不返回给它。
    let is_browser = headers.contains_key("origin") || headers.contains_key("sec-fetch-site");
    let body = if is_browser {
        json!({ "ok": true })
    } else {
        json!({ "ok": true, "token": token })
    };
    (
        [
            (header::SET_COOKIE, session_cookie(token, headers)),
            (header::CACHE_CONTROL, "no-store".to_string()),
        ],
        Json(body),
    )
        .into_response()
}

pub(super) fn visitor(state: &AppState, extensions: &Extensions, headers: &HeaderMap) -> Visitor {
    Visitor {
        ip: client_ip(state, extensions, headers),
        device: device_of(headers),
    }
}

fn client_ip(state: &AppState, extensions: &Extensions, headers: &HeaderMap) -> Option<IpAddr> {
    if state.config.trust_proxy
        && let Some(ip) = forwarded_ip(headers)
    {
        return Some(ip);
    }
    extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|info| info.0.ip())
}

/// 取最后一个地址：它由离服务端最近的代理写入，前面的可能是访客自己填的。
fn forwarded_ip(headers: &HeaderMap) -> Option<IpAddr> {
    let value = headers.get_all("x-forwarded-for").iter().next_back()?;
    let nearest = value.to_str().ok()?.rsplit(',').next()?;
    nearest.trim().parse().ok()
}

fn unauthorized(reason: &'static str, message: &str) -> ApiError {
    ApiError::Reasoned {
        status: StatusCode::UNAUTHORIZED,
        reason,
        message: message.to_string(),
    }
}

impl From<LoginError> for ApiError {
    fn from(error: LoginError) -> Self {
        match error {
            LoginError::WrongPassword => unauthorized("wrong_password", "wrong password"),
            LoginError::TooManyAttempts => Self::Reasoned {
                status: StatusCode::TOO_MANY_REQUESTS,
                reason: "too_many_attempts",
                message: "too many failed attempts, try again later".to_string(),
            },
            LoginError::NotConfigured => {
                Self::conflict_with("not_configured", "the password has not been set")
            }
            LoginError::Internal(error) => Self::Internal(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_cross_site_requests() {
        let check = |pairs: &[(&'static str, &str)]| {
            let headers: HeaderMap = pairs
                .iter()
                .map(|(name, value)| (name.parse().unwrap(), value.parse().unwrap()))
                .collect::<HeaderMap>();
            is_cross_site(&headers)
        };
        assert!(!check(&[]));
        assert!(!check(&[
            ("origin", "http://nas:8080"),
            ("host", "nas:8080")
        ]));
        assert!(check(&[
            ("origin", "http://evil.test"),
            ("host", "nas:8080")
        ]));
        assert!(check(&[("origin", "null"), ("host", "nas:8080")]));
        // 反代改写了 Host，但浏览器确认是同源。
        assert!(!check(&[
            ("origin", "https://comic.test"),
            ("host", "breeze:8080"),
            ("sec-fetch-site", "same-origin"),
        ]));
        assert!(check(&[("sec-fetch-site", "cross-site")]));
        assert!(check(&[("sec-fetch-site", "same-site")]));
    }
}
