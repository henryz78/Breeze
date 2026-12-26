//! 密码登录、会话、跨站请求防护与 Web 静态文件。

mod common;

use std::time::Duration;

use axum::Router;
use axum::http::{Method, StatusCode};
use breeze_server::state::AppState;
use breeze_server::{Config, app};
use common::ApiResponse;
use futures_util::StreamExt;
use serde_json::{Value, json};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const PASSWORD: &str = "correct horse";

fn secure_config() -> Config {
    Config::new("127.0.0.1", 0, common::state().config.data_dir.clone())
}

async fn send(
    router: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> ApiResponse {
    let text = (!body.is_null()).then(|| body.to_string());
    common::call_raw(router, method, uri, headers, text.as_deref()).await
}

async fn post(router: &Router, uri: &str, headers: &[(&str, &str)], body: Value) -> ApiResponse {
    send(router, Method::POST, uri, headers, body).await
}

async fn list_plugins(router: &Router, headers: &[(&str, &str)]) -> StatusCode {
    send(router, Method::GET, "/api/v1/plugins", headers, Value::Null)
        .await
        .status
}

fn cookie_of(response: &ApiResponse) -> String {
    let cookie = response.headers["set-cookie"].to_str().unwrap();
    cookie.split(';').next().unwrap().to_string()
}

#[tokio::test]
async fn first_visit_sets_the_password_and_sessions_survive_restart() {
    let config = secure_config();
    let router = app(AppState::new(config.clone()).unwrap());

    for uri in ["/api/v1/plugins", "/api/v1/ws", "/api/v1/nope"] {
        let response = send(&router, Method::GET, uri, &[], Value::Null).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(response.json()["error"]["reason"], json!("auth_required"));
    }
    let health = common::get(&router, "/api/v1/health").await;
    assert_eq!(health.status, StatusCode::OK);
    assert!(health.json().get("dataDir").is_none());
    let status = common::get(&router, "/api/v1/auth/status").await.json();
    assert_eq!(status["configured"], json!(false));

    let setup = "/api/v1/auth/setup";
    let short = post(&router, setup, &[], json!({ "password": "1234567" })).await;
    assert_eq!(short.status, StatusCode::BAD_REQUEST);
    let browser = [("origin", "http://nas"), ("host", "nas")];
    let created = post(&router, setup, &browser, json!({ "password": PASSWORD })).await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.text());
    assert!(created.json().get("token").is_none());
    let raw_cookie = created.headers["set-cookie"].to_str().unwrap();
    assert!(raw_cookie.contains("HttpOnly") && raw_cookie.contains("SameSite=Strict"));
    let cookie = cookie_of(&created);
    let again = post(&router, setup, &[], json!({ "password": "another one" })).await;
    assert_eq!(again.status, StatusCode::CONFLICT);

    let restarted = app(AppState::new(config.clone()).unwrap());
    assert_eq!(
        list_plugins(&restarted, &[("cookie", &cookie)]).await,
        StatusCode::OK
    );
    // 磁盘上既没有密码也没有令牌原文。
    let stored = std::fs::read_to_string(config.data_dir.join("auth.json")).unwrap();
    assert!(!stored.contains(PASSWORD));
    assert!(!stored.contains(cookie.split_once('=').unwrap().1));

    let logout = "/api/v1/auth/logout";
    post(&restarted, logout, &[("cookie", &cookie)], Value::Null).await;
    assert_eq!(
        list_plugins(&restarted, &[("cookie", &cookie)]).await,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn native_clients_use_a_bearer_token_and_password_changes_revoke_it() {
    let router = app(AppState::new(secure_config()).unwrap());
    let body = json!({ "password": PASSWORD });
    let first = post(&router, "/api/v1/auth/setup", &[], body.clone()).await;
    let second = post(&router, "/api/v1/auth/login", &[], body).await;
    let bearer =
        |response: &ApiResponse| format!("Bearer {}", response.json()["token"].as_str().unwrap());
    let (first, second) = (bearer(&first), bearer(&second));
    for token in [&first, &second] {
        let status = list_plugins(&router, &[("authorization", token)]).await;
        assert_eq!(status, StatusCode::OK);
    }

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(axum::serve(listener, router.clone()).into_future());
    let connect = |token: Option<String>| async move {
        let mut request = format!("ws://{addr}/api/v1/ws")
            .into_client_request()
            .unwrap();
        if let Some(token) = token {
            let headers = request.headers_mut();
            headers.insert("authorization", token.parse().unwrap());
        }
        tokio_tungstenite::connect_async(request).await
    };
    assert!(connect(None).await.is_err());
    let (mut ws, _) = connect(Some(first.clone())).await.unwrap();
    ws.next().await.unwrap().unwrap();

    let changed = post(
        &router,
        "/api/v1/auth/password",
        &[("authorization", &second)],
        json!({ "currentPassword": PASSWORD, "newPassword": "battery staple" }),
    )
    .await;
    assert_eq!(changed.status, StatusCode::OK, "{}", changed.text());
    for token in [&first, &second] {
        let status = list_plugins(&router, &[("authorization", token)]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
    let closed = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(message)) = ws.next().await {
            if message.is_close() {
                break;
            }
        }
    });
    assert!(closed.await.is_ok(), "失效会话的 WebSocket 应当断开");
    let old = json!({ "password": PASSWORD });
    let rejected = post(&router, "/api/v1/auth/login", &[], old).await;
    assert_eq!(rejected.json()["error"]["reason"], json!("wrong_password"));
    server.abort();
}

#[tokio::test]
async fn repeated_failures_are_throttled() {
    let config = Config {
        password: Some(PASSWORD.to_string()),
        ..secure_config()
    };
    let router = app(AppState::new(config).unwrap());
    let login = "/api/v1/auth/login";
    for _ in 0..10 {
        let response = post(&router, login, &[], json!({ "password": "guess" })).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED);
    }
    let blocked = post(&router, login, &[], json!({ "password": PASSWORD })).await;
    assert_eq!(blocked.status, StatusCode::TOO_MANY_REQUESTS);
}

#[tokio::test]
async fn throttling_uses_the_visitor_address_only_behind_a_trusted_proxy() {
    let guess = async |router: &Router, forwarded: &str| {
        let headers = [("x-forwarded-for", forwarded)];
        let body = json!({ "password": "guess" });
        post(router, "/api/v1/auth/login", &headers, body)
            .await
            .status
    };
    for (trust_proxy, other_visitor) in [
        (true, StatusCode::UNAUTHORIZED),
        (false, StatusCode::TOO_MANY_REQUESTS),
    ] {
        let config = Config {
            password: Some(PASSWORD.to_string()),
            trust_proxy,
            ..secure_config()
        };
        let router = app(AppState::new(config).unwrap());
        for _ in 0..10 {
            let status = guess(&router, "203.0.113.1").await;
            assert_eq!(status, StatusCode::UNAUTHORIZED);
        }
        // 自己在前面添加地址绕不过限制。
        let forged = guess(&router, "198.51.100.9, 203.0.113.1").await;
        assert_eq!(forged, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(guess(&router, "203.0.113.2").await, other_visitor);
    }
}

#[tokio::test]
async fn password_from_the_environment_overrides_the_stored_one() {
    let mut config = secure_config();
    let router = app(AppState::new(config.clone()).unwrap());
    let body = json!({ "password": PASSWORD });
    let cookie = cookie_of(&post(&router, "/api/v1/auth/setup", &[], body).await);

    // 密码没变：会话保留；变了：旧会话全部失效，且不能在网页里改。
    for (password, expected) in [
        (PASSWORD, StatusCode::OK),
        ("from the env", StatusCode::UNAUTHORIZED),
    ] {
        config.password = Some(password.to_string());
        let router = app(AppState::new(config.clone()).unwrap());
        let status = list_plugins(&router, &[("cookie", &cookie)]).await;
        assert_eq!(status, expected, "{password}");
    }
    config.password = Some("short".to_string());
    assert!(AppState::new(config).is_err());
}

#[tokio::test]
async fn other_sites_cannot_send_requests() {
    // 即使关闭了登录，其它网站的页面也不能借用户的浏览器访问。
    let router = app(common::state());
    let evil = [("origin", "http://evil.test"), ("host", "nas:8080")];
    assert_eq!(list_plugins(&router, &evil).await, StatusCode::FORBIDDEN);
    let own = [("origin", "http://nas:8080"), ("host", "nas:8080")];
    let response = send(&router, Method::GET, "/api/v1/plugins", &own, Value::Null).await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(!response.headers.contains_key("access-control-allow-origin"));
}

#[tokio::test]
async fn web_files_are_public_and_unknown_paths_open_the_app() {
    let mut config = secure_config();
    let web = config.data_dir.join("web");
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("index.html"), "<html>breeze</html>").unwrap();
    std::fs::write(web.join("main.wasm"), "raw").unwrap();
    std::fs::create_dir_all(web.join("fonts/noto/v1")).unwrap();
    std::fs::write(web.join("fonts/noto/v1/a.woff2"), "font").unwrap();
    std::fs::write(web.join("main.wasm.br"), "compressed").unwrap();
    config.web_dir = Some(web);
    let router = app(AppState::new(config).unwrap());

    for uri in ["/", "/comic/1"] {
        let page = common::get(&router, uri).await;
        assert_eq!(page.status, StatusCode::OK);
        assert_eq!(page.text(), "<html>breeze</html>");
        assert_eq!(page.headers["cache-control"], "no-cache");
        assert_eq!(page.headers["cross-origin-embedder-policy"], "require-corp");
    }
    let br = [("accept-encoding", "gzip, br")];
    let wasm = send(&router, Method::GET, "/main.wasm", &br, Value::Null).await;
    assert_eq!(wasm.text(), "compressed");
    assert_eq!(wasm.headers["content-type"], "application/wasm");
    let modified = wasm.headers["last-modified"].to_str().unwrap();
    let since = [("if-modified-since", modified)];
    let cached = send(&router, Method::GET, "/main.wasm", &since, Value::Null).await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
    // 字体可以一直缓存；没有的字体要如实返回 404，不能给出首页。
    let font = common::get(&router, "/fonts/noto/v1/a.woff2").await;
    assert_eq!(font.text(), "font");
    assert!(
        font.headers["cache-control"]
            .to_str()
            .unwrap()
            .contains("immutable")
    );
    let missing = common::get(&router, "/fonts/available").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.headers["cache-control"], "no-store");
    // 接口不会落到首页，也不能跳出静态目录。
    let api = common::get(&router, "/api/v1/plugins").await;
    assert_eq!(api.status, StatusCode::UNAUTHORIZED);
    let escaped = common::get(&router, "/../auth.json").await;
    assert_eq!(escaped.text(), "<html>breeze</html>");
}

/// 部署包里的大文件只有压缩版，不支持压缩的客户端也要能拿到原文。
#[tokio::test]
async fn compressed_only_files_work_for_every_client() {
    const GZIPPED_ENGINE: &[u8] = &[
        31, 139, 8, 0, 0, 0, 0, 0, 2, 255, 75, 205, 75, 207, 204, 75, 5, 0, 141, 26, 168, 232, 6,
        0, 0, 0,
    ];
    let mut config = secure_config();
    let web = config.data_dir.join("web");
    std::fs::create_dir_all(&web).unwrap();
    std::fs::write(web.join("index.html"), "<html></html>").unwrap();
    std::fs::write(web.join("engine.wasm.gz"), GZIPPED_ENGINE).unwrap();
    config.web_dir = Some(web);
    let router = app(AppState::new(config).unwrap());

    for accept in ["gzip, deflate", "gzip, deflate, br"] {
        let headers = [("accept-encoding", accept)];
        let response = send(&router, Method::GET, "/engine.wasm", &headers, Value::Null).await;
        assert_eq!(response.headers["content-encoding"], "gzip");
        assert_eq!(response.body, GZIPPED_ENGINE);
    }
    for headers in [&[][..], &[("accept-encoding", "identity")]] {
        let response = send(&router, Method::GET, "/engine.wasm", headers, Value::Null).await;
        assert!(!response.headers.contains_key("content-encoding"));
        assert_eq!(response.headers["content-type"], "application/wasm");
        assert_eq!(response.text(), "engine");
    }
}

#[tokio::test]
async fn json_responses_are_compressed() {
    let router = app(common::state());
    let gzip = [("accept-encoding", "gzip")];
    let uri = "/api/v1/collections";
    let response = send(&router, Method::GET, uri, &gzip, Value::Null).await;
    assert_eq!(response.headers["content-encoding"], "gzip");
}
