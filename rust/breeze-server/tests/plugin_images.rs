//! 图片代理与插件运行时的兼容行为：extern 透传、缓存、反混淆判定、init 容错。

mod common;

use axum::http::StatusCode;
use breeze_server::app;
use common::ImageSource;
use serde_json::json;

fn plugin_script(init: &str, extra: &str) -> String {
    format!(
        r#"
{init}
async function getInfo() {{ return {{ name: 'p', uuid: 'p', version: '1' }}; }}
async function echo(args) {{ return args; }}
async function fetchImageBytes(args) {{
  const response = await fetch(args.extern.realUrl || args.url);
  if (!response.ok) return {{ httpStatusCode: response.status }};
  return new Uint8Array(await response.arrayBuffer());
}}
{extra}
module.exports = {{ getInfo, echo, fetchImageBytes, ...exportsExtra }};
"#
    )
}

const NO_EXTRA: &str = "const exportsExtra = {};";

#[tokio::test]
async fn init_failure_does_not_break_calls() {
    let broken_init = "async function init() { throw new Error('speed test failed'); }";
    for (uuid, init, extra) in [
        ("no-init", "", NO_EXTRA),
        ("broken-init", broken_init, "const exportsExtra = { init };"),
    ] {
        let state = common::state();
        common::install_script(&state, uuid, &plugin_script(init, extra)).await;
        let router = app(state);
        for _ in 0..2 {
            let response = common::post(
                &router,
                &format!("/api/v1/plugins/{uuid}/call"),
                json!({ "fnPath": "echo", "args": { "a": 1 } }),
            )
            .await;
            assert_eq!(
                response.status,
                StatusCode::OK,
                "{uuid}: {}",
                response.text()
            );
            assert_eq!(response.json()["data"]["a"], json!(1));
        }
    }
}

#[tokio::test]
async fn large_plugin_bundles_can_be_installed() {
    let state = common::state();
    let script = format!(
        "{}\n// {}",
        plugin_script("", NO_EXTRA),
        "x".repeat(6 * 1024 * 1024)
    );
    common::install_script(&state, "large", &script).await;
}

#[tokio::test]
async fn images_get_extern_and_are_cached_by_path() {
    let source = ImageSource::spawn().await;
    let state = common::state();
    common::install_script(&state, "img", &plugin_script("", NO_EXTRA)).await;
    let router = app(state);
    let request = |signature: &str| {
        json!({
            "url": format!("{}/missing/x.png?sign={signature}", source.base),
            "path": "x.png", "comicId": "c", "chapterId": "1", "pictureType": "page",
            "extern": { "realUrl": format!("{}/ok/x.png", source.base) },
        })
    };
    // 签名每次不同，但同一个 path 只回源一次；并发请求也会合并。
    let (first, second) = tokio::join!(
        common::post(&router, "/api/v1/plugins/img/image", request("1")),
        common::post(&router, "/api/v1/plugins/img/image", request("2")),
    );
    assert_eq!(first.status, StatusCode::OK, "{}", first.text());
    assert_eq!(first.body, second.body);
    assert_eq!(source.hits("/ok/x.png"), 1);
    let cache_control = first.headers["cache-control"].to_str().unwrap();
    assert!(cache_control.contains("private"), "{cache_control}");

    let missing = common::post(
        &router,
        "/api/v1/plugins/img/image",
        json!({ "url": format!("{}/missing/y.png", source.base), "path": "y.png", "comicId": "c" }),
    )
    .await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    let broken = common::post(
        &router,
        "/api/v1/plugins/img/image",
        json!({ "url": format!("{}/flaky/z.png", source.base), "path": "z.png", "comicId": "c" }),
    )
    .await;
    assert_eq!(broken.status, StatusCode::BAD_GATEWAY);
}

#[tokio::test]
async fn icons_load_without_the_plugin_runtime() {
    let source = ImageSource::spawn().await;
    let router = app(common::state());
    let uri = format!(
        "/api/v1/plugins/not-installed/image?url={}/ok/icon.png&path=icon.png\
         &pictureType=avatar&usePlugin=false",
        source.base
    );
    let response = common::get(&router, &uri).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
}
