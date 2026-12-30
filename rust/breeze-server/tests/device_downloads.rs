//! 下载到本机：边取图边打包，服务端磁盘上不留文件；与下载到服务端二选一。

mod common;

use std::path::Path;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, StatusCode};
use breeze_server::app;
use breeze_server::state::AppState;
use serde_json::{Value, json};
use tower::ServiceExt;

const PREPARE: &str = "/api/v1/downloads/device";

fn device_state() -> AppState {
    common::state_with(|config| {
        let target = ("BREEZE_DOWNLOAD_TARGET".to_string(), "device".to_string());
        config.options.extend([target]);
    })
}

/// 准备一次下载，返回下载地址。
async fn prepare(router: &Router, uuid: &str, chapters: &[&str]) -> String {
    let body = json!({ "source": uuid, "comicId": "comic-1", "chapters": chapters });
    let response = common::post(router, PREPARE, body).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    format!("{PREPARE}/{}", response.json()["id"].as_str().unwrap())
}

fn is_empty(dir: &Path) -> bool {
    std::fs::read_dir(dir).unwrap().next().is_none()
}

#[tokio::test]
async fn streams_a_zip_without_touching_the_disk() {
    let state = device_state();
    let (base, server) = common::spawn_image_server().await;
    let uuid = "it-device-uuid";
    common::install_test_plugin(&state, uuid, &base).await;
    let router = app(state.clone());

    let url = prepare(&router, uuid, &[]).await;
    let response = common::get(&router, &url).await;
    assert_eq!(response.status, StatusCode::OK, "{}", response.text());
    assert_eq!(response.headers["content-type"], "application/zip");
    assert_eq!(response.headers["x-accel-buffering"], "no");
    let disposition = response.headers["content-disposition"].to_str().unwrap();
    assert!(disposition.contains("Test Comic.zip"), "{disposition}");

    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(response.body)).unwrap();
    let mut names: Vec<String> = archive.file_names().map(str::to_string).collect();
    names.sort();
    let expected = [
        "1.Chapter One/1.png",
        "1.Chapter One/2.png",
        "2.Chapter Two/1.png",
        "2.Chapter Two/2.png",
        "comic_info.json",
        "processed_comic_info.json",
    ];
    assert_eq!(names, expected);
    let info = archive.by_name("processed_comic_info.json").unwrap();
    let info: Value = serde_json::from_reader(info).unwrap();
    assert_eq!(info["extern"]["source"], json!(uuid));
    assert_eq!(info["eps"][1]["name"], json!("2.Chapter Two"));
    let chapter = &info["extern"]["downloadChapters"][1];
    assert_eq!(chapter["logicalKey"], json!("ch2"));
    assert_eq!(chapter["images"][1]["path"], json!("2.png"));

    // 只选一章；同一个编号可以重复下载。
    let url = prepare(&router, uuid, &["ch2"]).await;
    for _ in 0..2 {
        let response = common::get(&router, &url).await;
        let archive = zip::ZipArchive::new(std::io::Cursor::new(response.body)).unwrap();
        assert!(archive.file_names().any(|name| name == "Chapter Two/1.png"));
        assert!(!archive.file_names().any(|name| name.contains("One")));
    }

    assert!(is_empty(&state.config.downloads_root()));
    assert!(is_empty(&state.config.cache_root()));
    server.abort();
}

#[tokio::test]
async fn streams_frames_for_the_browser_library() {
    let state = device_state();
    let (base, server) = common::spawn_image_server().await;
    let uuid = "it-device-frames-uuid";
    common::install_test_plugin(&state, uuid, &base).await;
    let router = app(state);

    let request = json!({ "source": uuid, "comicId": "comic-1" });
    let prepared = common::post(&router, PREPARE, request).await.json();
    assert_eq!(prepared["source"], json!(uuid));
    assert_eq!(prepared["comicId"], json!("comic-1"));
    assert_eq!(prepared["title"], json!("Test Comic"));
    assert_eq!(prepared["chapters"][1]["id"], json!("ch2"));
    assert_eq!(prepared["chapters"][1]["title"], json!("Chapter Two"));

    let id = prepared["id"].as_str().unwrap();
    let response = common::get(&router, &format!("{PREPARE}/{id}?format=frames")).await;
    let content_type = &response.headers["content-type"];
    assert_eq!(content_type, "application/octet-stream");
    let mut rest = &response.body[..];
    let mut next = || {
        let (length, tail) = rest.split_first_chunk::<4>()?;
        let (part, tail) = tail.split_at(u32::from_be_bytes(*length) as usize);
        rest = tail;
        Some(part.to_vec())
    };
    let mut names = Vec::new();
    while let Some(name) = next() {
        let content = next().unwrap();
        assert!(!content.is_empty());
        names.push(String::from_utf8(name).unwrap());
    }
    let expected = [
        "pages.json",
        "1.Chapter One/1.png",
        "1.Chapter One/2.png",
        "pages.json",
        "2.Chapter Two/1.png",
        "2.Chapter Two/2.png",
        "comic_info.json",
        "processed_comic_info.json",
    ];
    assert_eq!(names, expected);
    server.abort();
}

#[tokio::test]
async fn only_the_configured_target_is_available() {
    let state = device_state();
    let uuid = "it-device-only-uuid";
    common::install_test_plugin(&state, uuid, "http://127.0.0.1:1").await;
    let router = app(state.clone());

    let status = common::get(&router, "/api/v1/auth/status").await.json();
    assert_eq!(status["downloadToDevice"], json!(true));
    let request = json!({ "source": uuid, "comicId": "comic-1", "chapters": ["ch1"] });
    let refused = common::post(&router, "/api/v1/downloads/tasks", request.clone()).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);

    // 网页是直接写任务表的，绕过上面的接口也不能落盘。
    let payload = json!({
        "from": uuid, "comicId": "comic-1", "comicName": "Test Comic",
        "chapterRef": { "chapterId": "ch1", "title": "Chapter One", "order": 1 },
    });
    let task = json!({
        "comicId": "comic-1", "comicName": "Test Comic", "isCompleted": false,
        "isDownloading": false, "status": "等待中", "dbTaskInfoStr": payload.to_string(),
    });
    let args = json!({ "args": { "recordJson": task.to_string() } });
    let created = common::post(&router, "/api/v1/db/db_download_tasks_put", args).await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.text());
    let task = common::wait_for_task(&router, &format!("{uuid}:comic-1")).await;
    assert_eq!(task["status"], json!("failed"), "{task}");
    assert!(is_empty(&state.config.downloads_root()));

    let missing = json!({ "source": uuid, "comicId": "comic-1", "chapters": ["ch1", "gone"] });
    let missing = common::post(&router, PREPARE, missing).await;
    assert_eq!(missing.status, StatusCode::BAD_REQUEST);
    let unknown = common::get(&router, &format!("{PREPARE}/nope")).await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);

    // 默认部署反过来：只能下载到服务端。
    let refused = common::post(&app(common::state()), PREPARE, request).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn a_broken_chapter_aborts_the_response() {
    let state = device_state();
    let (base, server) = common::spawn_image_server().await;
    let uuid = "it-device-broken-uuid";
    let head = "async function getChapter(args) {";
    let broken = format!("{head} if (args.chapterId === 'ch2') throw new Error('broken');");
    let script = common::test_plugin_script(uuid, &base).replace(head, &broken);
    common::install_script(&state, uuid, &script).await;
    let router = app(state);

    let url = prepare(&router, uuid, &[]).await;
    let request = Request::get(url).body(Body::empty()).unwrap();
    let response = router.oneshot(request).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    // 给出一个看似完整的压缩包比报错更糟。
    let body = axum::body::to_bytes(response.into_body(), usize::MAX).await;
    assert!(body.is_err());
    server.abort();
}
