//! 路由装配。
//!
//! 业务端点都在 `/api/v1` 下，统一经过 [`auth::guard`]：除健康检查与登录接口外
//! 都要求登录，并拒绝其它网站的页面发起的请求（含 WebSocket 握手）。网页与接口
//! 同源，因此不需要也不开放 CORS。
//!
//! 其余路径交给 [`web`] 返回 Web 端静态文件。

pub mod admin;
pub mod ai;
pub mod auth;
pub mod backup;
pub mod db_rpc;
mod db_rpc_table;
pub mod downloads;
pub mod events;
pub mod files;
pub mod health;
pub mod plugin_proxy;
pub mod plugins;
pub mod runtime;
pub mod storage;
pub mod sync;
pub mod userdata;
pub mod web;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::{HeaderValue, header};
use axum::middleware::from_fn_with_state;
use axum::routing::{any, delete, get, patch, post, put};
use serde_json::json;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

use crate::error::ApiError;
use crate::state::AppState;

/// 请求体上限：备份导入会整体上传全库 JSON，留足余量。
const MAX_BODY_BYTES: usize = 512 * 1024 * 1024;

/// 构造完整路由。
pub fn router(state: AppState) -> Router {
    let api = Router::new()
        .route("/api/v1/health", get(health::health))
        // 登录
        .route("/api/v1/auth/status", get(auth::status))
        .route("/api/v1/auth/setup", post(auth::setup))
        .route("/api/v1/auth/login", post(auth::login))
        .route("/api/v1/auth/logout", post(auth::logout))
        .route("/api/v1/auth/password", post(auth::change_password))
        // 插件与在线代理
        .route("/api/v1/plugins", get(plugins::list))
        .route("/api/v1/plugins/install", post(plugins::install))
        .route(
            "/api/v1/plugins/{uuid}",
            patch(plugins::patch).delete(plugins::delete),
        )
        .route(
            "/api/v1/plugins/{uuid}/config",
            get(plugins::get_config).put(plugins::put_config),
        )
        .route("/api/v1/plugins/{uuid}/call", post(plugins::call))
        .route(
            "/api/v1/plugins/{uuid}/image",
            get(plugins::image_get).post(plugins::image_post),
        )
        .route(
            "/api/v1/plugins/{uuid}/image/sizes",
            post(plugins::image_sizes),
        )
        // 插件远端抓取代理（C/S 模式下客户端不直连第三方）
        .route("/api/v1/plugins/fetch-url", post(plugin_proxy::fetch_url))
        .route("/api/v1/plugins/cloud-list", get(plugin_proxy::cloud_list))
        .route(
            "/api/v1/plugins/check-update",
            post(plugin_proxy::check_update),
        )
        .route("/api/v1/plugins/inspect", post(plugin_proxy::inspect))
        // AI 找漫画
        .route("/api/v1/ai/models", get(ai::models))
        .route("/api/v1/ai/find", post(ai::find))
        .route("/api/v1/ai/review", post(ai::review))
        // 管理页面
        .route("/api/v1/admin", get(admin::overview))
        .route("/api/v1/admin/settings", put(admin::put_settings))
        .route("/api/v1/admin/ai-models", get(admin::ai_models))
        .route("/api/v1/admin/sessions/{id}", delete(admin::sign_out))
        .route("/api/v1/admin/reset", post(admin::reset))
        // 服务端存储统计与缓存清理
        .route("/api/v1/storage/stats", get(storage::stats))
        .route("/api/v1/storage/clear-cache", post(storage::clear_cache))
        // 运行时网络配置
        .route(
            "/api/v1/runtime/network",
            get(runtime::get_network).put(runtime::put_network),
        )
        .route("/api/v1/runtime/client-info", put(runtime::put_client_info))
        .route("/api/v1/runtime/decompress", post(runtime::decompress))
        .route("/api/v1/runtime/log", post(runtime::forward_log))
        // 下载库
        .route("/api/v1/downloads/comics", get(downloads::list_comics))
        .route(
            "/api/v1/downloads/comics/{source}/{comic_id}",
            get(downloads::get_comic).delete(downloads::delete_comic),
        )
        .route(
            "/api/v1/downloads/comics/{source}/{comic_id}/chapters/{chapter_key}",
            get(downloads::get_chapter).delete(downloads::delete_chapter),
        )
        .route(
            "/api/v1/downloads/comics/{source}/{comic_id}/export",
            get(downloads::export_comic),
        )
        .route("/api/v1/downloads/assets", get(downloads::asset))
        // 下载到本机
        .route("/api/v1/downloads/device", post(downloads::prepare_device))
        .route(
            "/api/v1/downloads/device/{id}",
            get(downloads::stream_device),
        )
        // 下载队列
        .route(
            "/api/v1/downloads/queue/cancel",
            post(downloads::cancel_queue),
        )
        .route(
            "/api/v1/downloads/tasks",
            get(downloads::list_tasks).post(downloads::create_task),
        )
        .route(
            "/api/v1/downloads/tasks/{task_key}",
            delete(downloads::delete_task),
        )
        .route(
            "/api/v1/downloads/tasks/{task_key}/cancel",
            post(downloads::cancel_task),
        )
        .route(
            "/api/v1/downloads/tasks/{task_key}/retry",
            post(downloads::retry_task),
        )
        // 云同步（C/S 模式下由服务端执行 WebDAV / S3 同步）
        .route("/api/v1/sync/status", get(sync::status))
        .route("/api/v1/sync/run", post(sync::run))
        // 数据备份导出 / 导入
        .route("/api/v1/backup/export", get(backup::export))
        .route("/api/v1/backup/import", post(backup::import))
        // 实时事件（WebSocket 订阅）
        .route("/api/v1/ws", get(events::ws))
        // 数据库 RPC：Web 端与 App 共用同一份仓库实现
        .route("/api/v1/db/{name}", post(db_rpc::call))
        // 文件操作：Web 端的导入、编辑与备份
        .route("/api/v1/files/content", get(files::read).put(files::write))
        .route("/api/v1/files/{operation}", post(files::operate))
        // 用户数据：静态路由优先于 `{collection}`，不会互相抢
        .route("/api/v1/collections", get(collections))
        .route("/api/v1/{collection}", get(userdata::list))
        .route(
            "/api/v1/{collection}/{key}",
            get(userdata::get)
                .put(userdata::upsert)
                .delete(userdata::delete),
        );

    let api = api
        .route("/api/{*path}", any(unknown_endpoint))
        // 插件 bundle 与备份都可能超过 axum 默认的 2MB。
        .layer(DefaultBodyLimit::max(MAX_BODY_BYTES))
        .layer(from_fn_with_state(state.clone(), auth::guard))
        .layer(json_compression());
    let web = state.config.web_dir.as_deref().map(web::router);
    let router = match web {
        Some(web) => api.with_state(state).merge(web),
        None => api.with_state(state),
    };
    router
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(TraceLayer::new_for_http())
}

async fn unknown_endpoint() -> ApiError {
    ApiError::not_found("unknown endpoint")
}

/// 压缩 JSON 响应；图片、压缩包等二进制内容已经压缩过，跳过。
fn json_compression() -> CompressionLayer<impl Predicate + Clone> {
    CompressionLayer::new().compress_when(
        DefaultPredicate::new()
            .and(NotForContentType::const_new("application/octet-stream"))
            .and(NotForContentType::const_new("application/zip"))
            .and(NotForContentType::const_new("application/vnd")),
    )
}

/// 表清单（便于 Web 客户端自省）。
async fn collections() -> axum::Json<serde_json::Value> {
    axum::Json(json!({ "collections": userdata::collections() }))
}
