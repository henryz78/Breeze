//! 数据库 RPC：读写、事务与错误。

mod common;

use axum::http::StatusCode;
use breeze_server::app;
use serde_json::{Value, json};

#[tokio::test]
async fn unknown_functions_and_bad_arguments_are_rejected() {
    let router = app(common::state());
    for name in ["db_execute", "db_open", "nope"] {
        let response = common::post(&router, &format!("/api/v1/db/{name}"), json!({})).await;
        assert_eq!(response.status, StatusCode::NOT_FOUND, "{name}");
    }
    let response = common::post(
        &router,
        "/api/v1/db/db_downloads_get_by_key",
        json!({ "args": { "uniqueKey": 5 } }),
    )
    .await;
    assert_eq!(
        response.status,
        StatusCode::BAD_REQUEST,
        "{}",
        response.text()
    );
}

#[tokio::test]
async fn transactions_commit_and_roll_back() {
    let router = app(common::state());
    let setting = |handle: Value, value: &str| json!({ "handle": handle, "args": { "data": json!({ "v": value }).to_string() } });
    let put = "/api/v1/db/db_user_settings_put_global_data";
    let get = "/api/v1/db/db_user_settings_get_global_data";

    let tx = common::post(
        &router,
        "/api/v1/db/db_begin",
        json!({ "args": { "write": true } }),
    )
    .await
    .json();
    let response = common::post(&router, put, setting(tx.clone(), "rolled-back")).await;
    assert!(response.status.is_success(), "{}", response.text());
    let rolled = common::post(&router, "/api/v1/db/db_rollback", json!({ "handle": tx })).await;
    assert!(rolled.status.is_success(), "{}", rolled.text());
    let missing = common::post(&router, get, json!({})).await;
    assert!(!missing.text().contains("rolled-back"));

    let tx = common::post(
        &router,
        "/api/v1/db/db_begin",
        json!({ "args": { "write": true } }),
    )
    .await
    .json();
    common::post(&router, put, setting(tx.clone(), "saved")).await;
    common::post(&router, "/api/v1/db/db_commit", json!({ "handle": tx })).await;
    assert_eq!(
        common::post(&router, get, json!({})).await.json()["v"],
        json!("saved")
    );

    // 已结束的事务句柄不能再用。
    let stale = common::post(&router, put, setting(tx, "stale")).await;
    assert_eq!(stale.status, StatusCode::CONFLICT);
}
