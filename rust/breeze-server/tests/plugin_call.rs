//! QJS 插件调用与图片代理（含本地 mock 图源）。

mod common;

use std::time::Duration;

use axum::http::StatusCode;
use breeze_server::app;
use serde_json::json;

#[tokio::test]
async fn plugin_call_get_info_returns_json() {
    let state = common::state();
    let router = app(state.clone());
    let uuid = "it-call-uuid";
    let (base, handle) = common::spawn_image_server().await;
    common::install_test_plugin(&state, uuid, &base).await;

    let response = common::post(
        &router,
        &format!("/api/v1/plugins/{uuid}/call"),
        json!({ "fnPath": "getInfo", "args": {} }),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    let body = response.json();
    assert_eq!(body["source"], json!(uuid));
    assert_eq!(body["fnPath"], json!("getInfo"));
    assert_eq!(body["data"]["name"], json!("Test Plugin"));
    assert_eq!(body["data"]["uuid"], json!(uuid));

    handle.abort();
}

#[tokio::test]
async fn plugin_call_get_comic_detail_passes_args() {
    let state = common::state();
    let router = app(state.clone());
    let uuid = "it-detail-uuid";
    let (base, handle) = common::spawn_image_server().await;
    common::install_test_plugin(&state, uuid, &base).await;

    let response = common::post(
        &router,
        &format!("/api/v1/plugins/{uuid}/call"),
        json!({ "fnPath": "getComicDetail", "args": { "comicId": "comic-42" } }),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    let body = response.json();
    assert_eq!(
        body["data"]["data"]["normal"]["comicInfo"]["id"],
        json!("comic-42")
    );
    assert_eq!(body["data"]["data"]["normal"]["eps"][0]["id"], json!("ch1"));

    handle.abort();
}

/// 空闲的插件会被释放，下次调用时自动重新加载；正在用的不受影响。
#[tokio::test]
async fn idle_plugins_are_released_and_reloaded_on_demand() {
    let state = common::state();
    let router = app(state.clone());
    let uuid = "it-idle-uuid";
    let (base, handle) = common::spawn_image_server().await;
    let script = common::test_plugin_script(uuid, &base).replace(
        "module.exports = {",
        "let calls = 0;\nmodule.exports = {\n  count: async () => ({ calls: ++calls }),\n  \
         slow: async () => { await new Promise((r) => setTimeout(r, 800)); return { ok: true }; },",
    );
    common::install_script(&state, uuid, &script).await;
    let uri = format!("/api/v1/plugins/{uuid}/call");
    let call = |name: &str| common::post(&router, &uri, json!({ "fnPath": name, "args": {} }));

    assert_eq!(call("count").await.json()["data"]["calls"], json!(1));
    assert_eq!(state.plugins.release_idle(Duration::from_secs(60)).await, 0);
    assert_eq!(call("count").await.json()["data"]["calls"], json!(2));

    let (slow, _) = tokio::join!(call("slow"), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        state.plugins.release_idle(Duration::ZERO).await
    });
    assert_eq!(slow.status, StatusCode::OK, "{}", slow.text());
    assert_eq!(call("count").await.json()["data"]["calls"], json!(3));

    assert_eq!(state.plugins.release_idle(Duration::ZERO).await, 1);
    assert_eq!(call("count").await.json()["data"]["calls"], json!(1));

    handle.abort();
}

#[tokio::test]
async fn plugin_call_unknown_function_is_500_with_message() {
    let state = common::state();
    let router = app(state.clone());
    let uuid = "it-missing-fn-uuid";
    let (base, handle) = common::spawn_image_server().await;
    common::install_test_plugin(&state, uuid, &base).await;

    let response = common::post(
        &router,
        &format!("/api/v1/plugins/{uuid}/call"),
        json!({ "fnPath": "doesNotExist", "args": {} }),
    )
    .await;
    assert_eq!(response.status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(response.json()["error"]["message"].is_string());

    handle.abort();
}

#[tokio::test]
async fn image_proxy_returns_png_bytes() {
    let state = common::state();
    let router = app(state.clone());
    let uuid = "it-image-uuid";
    let (base, handle) = common::spawn_image_server().await;
    common::install_test_plugin(&state, uuid, &base).await;

    let url = format!("{base}/img/proxy.png");
    let encoded = url.replace(':', "%3A").replace('/', "%2F");
    let response = common::get(
        &router,
        &format!("/api/v1/plugins/{uuid}/image?url={encoded}"),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert_eq!(response.headers.get("content-type").unwrap(), "image/png");
    assert!(response.body.starts_with(&[0x89, 0x50, 0x4E, 0x47]));

    // POST 形式等价
    let posted = common::post(
        &router,
        &format!("/api/v1/plugins/{uuid}/image"),
        json!({ "url": url }),
    )
    .await;
    assert_eq!(posted.status, StatusCode::OK);
    assert_eq!(posted.body, response.body);

    handle.abort();
}
