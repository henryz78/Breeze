//! Web 端静态文件（`flutter build web` 的产物）。

use std::path::Path;

use axum::Router;
use axum::http::{HeaderName, HeaderValue, Response, StatusCode, header};
use tower::ServiceBuilder;
use tower_http::services::fs::ServeFileSystemResponseBody;
use tower_http::services::{ServeDir, ServeFile};
use tower_http::set_header::SetResponseHeaderLayer;

/// COOP / COEP 用于开启 Flutter 的多线程渲染，页面只加载同源资源，不受其限制。
const HEADERS: [(HeaderName, HeaderValue); 4] = [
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
    // 构建产物的文件名不带 hash，所以每次都让浏览器确认是否有新版本（没变时 304）；
    // 回退字体的路径自带版本号，可以一直缓存。没有打包字体时返回 404，
    // 启动脚本据此改用默认的字体地址。
    let router = Router::new()
        .nest_service(
            "/fonts",
            ServiceBuilder::new()
                .layer(cache_control("public, max-age=31536000, immutable"))
                .service(ServeDir::new(web_dir.join("fonts"))),
        )
        .fallback_service(
            ServiceBuilder::new()
                .layer(cache_control("no-cache"))
                .service(files),
        );
    HEADERS.into_iter().fold(router, |router, (name, value)| {
        router.layer(SetResponseHeaderLayer::overriding(name, value))
    })
}

/// 只给成功的响应加缓存头，避免浏览器长期记住 404。
fn cache_control(
    value: &'static str,
) -> SetResponseHeaderLayer<
    impl Fn(&Response<ServeFileSystemResponseBody>) -> Option<HeaderValue> + Clone,
> {
    SetResponseHeaderLayer::overriding(
        header::CACHE_CONTROL,
        move |response: &Response<ServeFileSystemResponseBody>| {
            let ok =
                response.status().is_success() || response.status() == StatusCode::NOT_MODIFIED;
            Some(HeaderValue::from_static(if ok {
                value
            } else {
                "no-store"
            }))
        },
    )
}
