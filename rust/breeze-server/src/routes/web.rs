//! Web 端静态文件（`flutter build web` 的产物）。

use std::path::Path;

use axum::Router;
use axum::http::{HeaderName, HeaderValue, header};
use tower::ServiceBuilder;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

/// 构建产物的文件名不带 hash，所以每次都让浏览器确认是否有新版本（没变时 304）；
/// COOP / COEP 用于开启 Flutter 的多线程渲染，页面只加载同源资源，不受其限制。
const HEADERS: [(HeaderName, HeaderValue); 5] = [
    (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
    (
        HeaderName::from_static("cross-origin-opener-policy"),
        HeaderValue::from_static("same-origin"),
    ),
    (
        HeaderName::from_static("cross-origin-embedder-policy"),
        HeaderValue::from_static("require-corp"),
    ),
    (header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")),
    (
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    ),
];

/// 前端路由的地址没有对应文件，统一返回 `index.html`。
pub fn router(web_dir: &Path) -> Router {
    let index = web_dir.join("index.html");
    let files = ServeDir::new(web_dir)
        .precompressed_br()
        .precompressed_gzip()
        .fallback(
            ServeFile::new(index)
                .precompressed_br()
                .precompressed_gzip(),
        );
    HEADERS.into_iter().fold(
        Router::new().fallback_service(ServiceBuilder::new().service(files)),
        |router, (name, value)| router.layer(SetResponseHeaderLayer::overriding(name, value)),
    )
}
