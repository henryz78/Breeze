//! 网页端文件接口：读写、目录操作、解压、备份打包与越界防护。

mod common;

use std::io::Write;

use axum::Router;
use axum::http::{Method, StatusCode};
use breeze_server::app;
use serde_json::{Value, json};

async fn operate(router: &Router, operation: &str, body: Value) -> common::ApiResponse {
    common::post(router, &format!("/api/v1/files/{operation}"), body).await
}

async fn write(router: &Router, path: &str, content: &str) {
    let uri = format!("/api/v1/files/content?path={path}");
    let response = common::call_raw(router, Method::PUT, &uri, &[], Some(content)).await;
    assert_eq!(
        response.status,
        StatusCode::NO_CONTENT,
        "{}",
        response.text()
    );
}

async fn read(router: &Router, path: &str) -> common::ApiResponse {
    common::get(router, &format!("/api/v1/files/content?path={path}")).await
}

async fn exists(router: &Router, path: &str) -> bool {
    let response = operate(router, "stat", json!({ "path": path })).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    !response.json()["entry"].is_null()
}

#[tokio::test]
async fn large_files_can_be_uploaded_in_parts() {
    let router = app(common::state());
    let put = async |offset: u64, content: &str| {
        let uri = format!("/api/v1/files/content?path=/cache/up/a.zip&offset={offset}");
        common::call_raw(&router, Method::PUT, &uri, &[], Some(content))
            .await
            .status
    };
    assert_eq!(put(4, "late").await, StatusCode::NOT_FOUND);
    assert_eq!(put(0, "abcd").await, StatusCode::NO_CONTENT);
    assert_eq!(put(4, "ef").await, StatusCode::NO_CONTENT);
    // 重传同一块不会写出多余内容；漏传会被拒绝。
    assert_eq!(put(4, "e").await, StatusCode::NO_CONTENT);
    assert_eq!(put(6, "g").await, StatusCode::CONFLICT);
    assert_eq!(read(&router, "/cache/up/a.zip").await.text(), "abcde");
}

#[tokio::test]
async fn files_can_be_written_listed_moved_and_deleted() {
    let router = app(common::state());
    write(&router, "/cache/work/a/1.txt", "one").await;
    write(&router, "/cache/work/a/1.txt", "one again").await;
    write(&router, "/cache/work/2.txt", "two").await;

    let entry = operate(&router, "stat", json!({ "path": "/cache/work/a/1.txt" })).await;
    assert_eq!(entry.json()["entry"]["type"], json!("file"));
    assert_eq!(entry.json()["entry"]["size"], json!(9));

    let part = common::get(
        &router,
        "/api/v1/files/content?path=/cache/work/a/1.txt&offset=4&length=2",
    )
    .await;
    assert_eq!(part.text(), "ag");

    let paths = |response: common::ApiResponse| {
        let mut paths: Vec<String> = response.json()["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["path"].as_str().unwrap().to_string())
            .collect();
        paths.sort();
        paths
    };
    let direct = operate(&router, "list", json!({ "path": "/cache/work" })).await;
    assert_eq!(paths(direct), ["/cache/work/2.txt", "/cache/work/a"]);
    let all = json!({ "path": "/cache/work", "recursive": true });
    assert_eq!(
        paths(operate(&router, "list", all).await),
        ["/cache/work/2.txt", "/cache/work/a", "/cache/work/a/1.txt"]
    );

    let copy = json!({ "path": "/cache/work/a/1.txt", "to": "/downloads/copied.txt" });
    assert_eq!(operate(&router, "copy", copy).await.status, StatusCode::OK);
    let rename = json!({ "path": "/cache/work", "to": "/cache/moved" });
    assert_eq!(
        operate(&router, "rename", rename).await.status,
        StatusCode::OK
    );
    assert_eq!(
        read(&router, "/downloads/copied.txt").await.text(),
        "one again"
    );
    assert_eq!(read(&router, "/cache/moved/2.txt").await.text(), "two");
    assert!(!exists(&router, "/cache/work").await);

    let not_empty = operate(&router, "delete", json!({ "path": "/cache/moved" })).await;
    assert_eq!(not_empty.status, StatusCode::CONFLICT);
    for path in ["/cache/moved", "/downloads"] {
        let request = json!({ "path": path, "recursive": true });
        assert_eq!(
            operate(&router, "delete", request).await.status,
            StatusCode::OK
        );
    }
    assert!(!exists(&router, "/downloads/copied.txt").await);
    assert!(exists(&router, "/downloads").await, "根目录要保留");
    assert_eq!(
        read(&router, "/downloads/copied.txt").await.status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn paths_outside_the_two_directories_are_rejected() {
    let state = common::state();
    let data_dir = state.config.data_dir.clone();
    let router = app(state.clone());
    let database = state.config.database_path();
    let name = database.file_name().unwrap().to_str().unwrap();
    for path in [
        "",
        "/",
        "/etc/passwd",
        "cache/a.txt",
        "/downloads-other/a",
        &format!("/downloads/../{name}"),
        &format!("/cache/../../{name}"),
        "/cache//etc/passwd",
    ] {
        let response = operate(&router, "stat", json!({ "path": path })).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{path}");
    }
    // 解压内容可能带符号链接。
    #[cfg(unix)]
    {
        let workspace = data_dir.join("temp/files");
        std::os::unix::fs::symlink(&database, workspace.join("link.jpg")).unwrap();
        std::os::unix::fs::symlink(&data_dir, workspace.join("dir")).unwrap();
        for path in ["/cache/link.jpg", &format!("/cache/dir/{name}")] {
            assert_eq!(read(&router, path).await.status, StatusCode::BAD_REQUEST);
        }
        let listed = operate(&router, "list", json!({ "path": "/cache" })).await;
        assert_eq!(listed.json()["entries"], json!([]));
    }
}

#[tokio::test]
async fn archives_are_extracted_and_backups_round_trip() {
    let state = common::state();
    let workspace = state.config.temp_root().join("files");
    let router = app(state);

    let mut writer = zip::ZipWriter::new(std::fs::File::create(workspace.join("b.cbz")).unwrap());
    writer
        .start_file("第1话/1.jpg", zip::write::SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"image").unwrap();
    writer.finish().unwrap();
    let extract = json!({ "path": "/cache/b.cbz", "to": "/cache/out" });
    let response = operate(&router, "extract-comic", extract).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert_eq!(
        std::fs::read(workspace.join("out/第1话/1.jpg")).unwrap(),
        b"image"
    );

    // 损坏的压缩包：报错里只出现客户端看到的路径。
    write(&router, "/cache/bad.cbz", "not an archive").await;
    let extract = json!({ "path": "/cache/bad.cbz", "to": "/cache/bad" });
    let response = operate(&router, "extract-comic", extract).await;
    assert_eq!(response.status, StatusCode::BAD_REQUEST);
    let real = workspace.to_string_lossy().into_owned();
    assert!(!response.text().contains(&real), "{}", response.text());

    write(&router, "/cache/data/config.json", "{\"version\":\"1\"}").await;
    write(&router, "/downloads/f_1/page", "page").await;
    let create =
        json!({ "path": "/cache/b.zip", "dataDir": "/cache/data", "downloadDir": "/downloads" });
    let response = operate(&router, "create-backup", create).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    let config = operate(&router, "backup-config", json!({ "path": "/cache/b.zip" })).await;
    assert_eq!(config.json()["config"], json!("{\"version\":\"1\"}"));
    let extract = json!({ "path": "/cache/b.zip", "to": "/cache/restored" });
    operate(&router, "extract-backup", extract).await;
    assert_eq!(
        read(&router, "/cache/restored/downloads/f_1/page")
            .await
            .text(),
        "page"
    );

    // 导出文件下载一次后自动清理。
    let once = "/api/v1/files/content?path=/cache/b.zip&name=Breeze-export-1.zip&once=true";
    let response = common::get(&router, once).await;
    assert_eq!(response.status, StatusCode::OK);
    assert!(response.body.starts_with(b"PK"));
    assert_eq!(
        response.headers["content-disposition"],
        "attachment; filename=\"Breeze-export-1.zip\""
    );
    assert!(!exists(&router, "/cache/b.zip").await);

    write(&router, "/cache/broken.zip", "not a zip").await;
    let broken = operate(
        &router,
        "backup-config",
        json!({ "path": "/cache/broken.zip" }),
    )
    .await;
    assert_eq!(broken.status, StatusCode::BAD_REQUEST);
}
