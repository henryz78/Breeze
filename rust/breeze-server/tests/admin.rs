//! 管理页面的接口：服务器设置、登录的设备、AI 用量与清空数据。

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use breeze_server::state::AppState;
use breeze_server::{Config, app};
use common::ApiResponse;
use serde_json::{Value, json};

const ADMIN: &str = "/api/v1/admin";
const SETTINGS: &str = "/api/v1/admin/settings";
const PASSWORD: &str = "correct horse";

fn deployed(options: &[(&str, &str)]) -> Config {
    let state = common::state_with(|config| {
        let options = options
            .iter()
            .map(|(name, value)| (name.to_string(), value.to_string()));
        config.options.extend(options);
    });
    (*state.config).clone()
}

async fn ai_enabled(router: &Router) -> Value {
    let status = common::get(router, "/api/v1/auth/status").await;
    status.json()["aiEnabled"].clone()
}

#[tokio::test]
async fn edited_settings_apply_at_once_and_survive_restarts() {
    let config = deployed(&[
        ("BREEZE_AI_BASE_URL", "https://ai.test/v1"),
        ("BREEZE_AI_MODEL", "old-model"),
        ("BREEZE_AI_KEY", "deployed-secret"),
    ]);
    let state = AppState::new(config.clone()).unwrap();
    let router = app(state.clone());
    assert_eq!(ai_enabled(&router).await, true);

    let changes = json!({
        "BREEZE_AI_MODEL": " new-model ",
        "BREEZE_TAVILY_KEY": "typed-secret",
        "BREEZE_DOWNLOAD_TARGET": "device",
        "BREEZE_CACHE_LIMIT_MB": "64",
    });
    let saved = common::put(&router, SETTINGS, changes).await;
    assert_eq!(saved.status, StatusCode::OK, "{}", saved.text());
    let current = state.settings.current();
    let ai = current.ai.as_ref().unwrap();
    assert_eq!(ai.model, "new-model");
    assert_eq!(ai.api_key, "deployed-secret");
    assert_eq!(ai.tavily_key.as_deref(), Some("typed-secret"));
    assert!(current.download_to_device);
    assert_eq!(current.cache_limit, Some(64 * 1024 * 1024));

    // 重启后仍然有效，密钥从不返回。
    let router = app(AppState::new(config.clone()).unwrap());
    let overview = common::get(&router, ADMIN).await;
    assert_eq!(overview.status, StatusCode::OK, "{}", overview.text());
    assert!(!overview.text().contains("secret"));
    let settings = &overview.json()["settings"];
    let model = json!({ "filled": true, "edited": true, "value": "new-model" });
    assert_eq!(settings["BREEZE_AI_MODEL"], model);
    let key = json!({ "filled": true, "edited": false });
    assert_eq!(settings["BREEZE_AI_KEY"], key);

    // 恢复部署时的值；清空则是关掉。
    let changes = json!({ "BREEZE_AI_MODEL": null, "BREEZE_AI_KEY": "" });
    let saved = common::put(&router, SETTINGS, changes).await.json();
    assert_eq!(saved["BREEZE_AI_MODEL"]["value"], "old-model");
    assert_eq!(saved["BREEZE_AI_KEY"]["filled"], false);
    assert_eq!(ai_enabled(&router).await, false);
}

#[tokio::test]
async fn invalid_settings_change_nothing() {
    let state = common::state();
    let router = app(state.clone());
    for changes in [
        json!({ "BREEZE_CACHE_LIMIT_MB": "64", "BREEZE_DOWNLOAD_TARGET": "phone" }),
        json!({ "BREEZE_CACHE_LIMIT_MB": "64", "BREEZE_PASSWORD": "x" }),
    ] {
        let response = common::put(&router, SETTINGS, changes).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST);
        assert_eq!(response.json()["error"]["reason"], "invalid_setting");
    }
    assert_eq!(state.settings.current().cache_limit, None);
}

async fn send(
    router: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> ApiResponse {
    common::call_raw(router, method, uri, headers, Some(&body.to_string())).await
}

#[tokio::test]
async fn devices_can_be_signed_out_and_reset_needs_the_password() {
    let config = Config::new("127.0.0.1", 0, common::state().config.data_dir.clone());
    let router = app(AppState::new(config).unwrap());
    let mut tokens = Vec::new();
    for (action, device) in [("setup", "Phone"), ("login", "Laptop")] {
        let uri = format!("/api/v1/auth/{action}");
        let body = json!({ "password": PASSWORD });
        let headers = [("user-agent", device)];
        let response = send(&router, Method::POST, &uri, &headers, body).await;
        let token = response.json()["token"].as_str().unwrap().to_string();
        tokens.push(format!("Bearer {token}"));
    }
    let phone = [("authorization", tokens[0].as_str())];
    let laptop = [("authorization", tokens[1].as_str())];
    let anonymous = send(&router, Method::GET, ADMIN, &[], Value::Null).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    let overview = send(&router, Method::GET, ADMIN, &laptop, Value::Null).await;
    let sessions = overview.json()["sessions"].clone();
    let sessions = sessions.as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    let find = |device: &str| {
        let found = sessions.iter().find(|session| session["device"] == device);
        found.unwrap().clone()
    };
    assert_eq!(find("Laptop")["current"], true);
    assert_eq!(find("Phone")["current"], false);
    let id = find("Phone")["id"].as_str().unwrap().to_string();
    let uri = format!("{ADMIN}/sessions/{id}");
    let removed = send(&router, Method::DELETE, &uri, &laptop, Value::Null).await;
    assert_eq!(removed.status, StatusCode::NO_CONTENT);
    let phone = send(&router, Method::GET, ADMIN, &phone, Value::Null).await;
    assert_eq!(phone.status, StatusCode::UNAUTHORIZED);

    let uri = format!("{ADMIN}/reset");
    let wrong = json!({ "password": "wrong horse" });
    let rejected = send(&router, Method::POST, &uri, &laptop, wrong).await;
    assert_eq!(rejected.json()["error"]["reason"], "wrong_password");
    let right = json!({ "password": PASSWORD });
    let done = send(&router, Method::POST, &uri, &laptop, right).await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text());
}

#[tokio::test]
async fn reset_clears_data_and_files_but_keeps_server_settings() {
    let state = common::state();
    common::install_test_plugin(&state, "it-reset-uuid", "http://127.0.0.1:9").await;
    let router = app(state.clone());
    let favorite = json!({
        "uniqueKey": "bika:reset",
        "source": "bika",
        "comicId": "reset",
        "title": "测试漫画",
        "createdAt": 1_700_000_000_000i64,
        "updatedAt": 1_700_000_000_000i64,
        "deleted": false,
    });
    let saved = common::put(&router, "/api/v1/favorites/bika:reset", favorite).await;
    assert!(saved.status.is_success(), "{}", saved.text());
    let changes = json!({ "BREEZE_CACHE_LIMIT_MB": "64" });
    common::put(&router, SETTINGS, changes).await;
    let sql = "INSERT OR REPLACE INTO \"UserSetting\" (\"id\", \"globalSettingData\") VALUES (1, '{}')";
    state.db.execute(sql, &[]).unwrap();
    let file = state.config.downloads_root().join("page.png");
    std::fs::write(&file, b"x").unwrap();

    let uri = format!("{ADMIN}/reset");
    let done = common::post(&router, &uri, json!({ "password": "" })).await;
    assert_eq!(done.status, StatusCode::NO_CONTENT, "{}", done.text());
    let favorites = common::get(&router, "/api/v1/favorites").await.json();
    assert_eq!(favorites["items"], json!([]));
    let plugins = common::get(&router, "/api/v1/plugins").await.text();
    assert!(!plugins.contains("it-reset-uuid"), "{plugins}");
    let settings = "SELECT \"globalSettingData\" FROM \"UserSetting\"";
    let row = state.db.row(settings, &[]).unwrap().unwrap();
    assert_eq!(row["globalSettingData"], Value::Null);
    assert!(!file.exists());
    assert!(state.config.downloads_root().is_dir());
    let limit = state.settings.current().cache_limit;
    assert_eq!(limit, Some(64 * 1024 * 1024));
}
