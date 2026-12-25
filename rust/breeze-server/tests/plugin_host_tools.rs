//! 插件宿主工具：客户端上报的版本与语言时区、插件提示转发。

mod common;

use axum::http::{Method, StatusCode};
use breeze_server::app;
use serde_json::{Value, json};

const SCRIPT: &str = r#"
const call = async (name, ...args) => {
  const raw = await bridge.call(name, ...args);
  return typeof raw === "string" ? JSON.parse(raw) : raw;
};
module.exports = {
  version: () => call("dart.getAppVersion"),
  locale: () => call("dart.getLocaleInfo"),
  toast: async () => {
    await bridge.call("flutter.showToast", "plugin", JSON.stringify({ message: "saved", level: "success" }));
    return {};
  },
};
"#;

#[tokio::test]
async fn host_tools_answer_with_client_info_and_forward_toasts() {
    let state = common::state();
    let uuid = "it-host-tools-uuid";
    common::install_script(&state, uuid, SCRIPT).await;
    let router = app(state.clone());

    let info = json!({
        "appVersion": "9.8.7",
        "locale": { "language": "en", "locale": "en-US", "timeZone": "Asia/Shanghai" },
    });
    let response = common::call(
        &router,
        Method::PUT,
        "/api/v1/runtime/client-info",
        Some(info),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::NO_CONTENT,
        "{}",
        response.text()
    );

    let run = async |name: &str| -> Value {
        let response = common::post(
            &router,
            &format!("/api/v1/plugins/{uuid}/call"),
            json!({ "fnPath": name, "args": {} }),
        )
        .await;
        assert_eq!(response.status, StatusCode::OK, "{}", response.text());
        response.json()["data"].clone()
    };
    assert_eq!(run("version").await, json!("9.8.7"));
    let locale = run("locale").await;
    assert_eq!(locale["language"], json!("en"));
    assert_eq!(locale["timeZone"], json!("Asia/Shanghai"));

    let mut events = state.events.subscribe();
    run("toast").await;
    let toast = loop {
        let event = events.recv().await.unwrap();
        if event.kind == "plugin.toast" {
            break event.data;
        }
    };
    assert_eq!(toast, json!({ "message": "saved", "level": "success" }));
}
