//! 单章下载队列：任务由 `DownloadTask` 表驱动，落库格式与 App 一致。

mod common;

use axum::Router;
use axum::http::StatusCode;
use breeze_core::paths;
use breeze_server::app;
use breeze_server::state::AppState;
use common::ImageSource;
use serde_json::{Value, json};

const COMIC: &str = "comic-1";

/// 章节里的图片由章节 `extern.images` 决定，借此验证 extern 会原样传给插件。
///
/// QJS runtime 按插件 uuid 在进程内共享，所以每个测试用自己的 uuid。
fn plugin_script(uuid: &str, base: &str) -> String {
    format!(
        r#"
async function getInfo() {{ return {{ name: 'queue', uuid: '{uuid}', version: '1' }}; }}
async function getDownloadConcurrency() {{ return {{ data: {{ concurrency: 2 }} }}; }}
async function getComicDetail(args) {{
  return {{ data: {{ normal: {{
    comicInfo: {{
      id: args.comicId, title: '漫画', description: '简介',
      cover: {{ id: 'c', name: 'c', url: '{base}/ok/cover.png', path: 'cover.png' }},
      titleMeta: [], metadata: [],
    }},
    eps: [
      {{ id: 'c1', requestId: 'r1', storageChapterId: 'Gallery', name: '第一话', order: 1,
         extern: {{ images: ['ok/1.png', 'missing/2.png', 'flaky/3.png'] }} }},
      {{ id: 'c2', name: '第二话', order: 2, extern: {{ images: ['slow/1.png'] }} }},
    ],
  }} }} }};
}}
async function getChapter(args) {{
  if (args.chapterId !== args.extern.chapterId) throw new Error('chapterId mismatch');
  return {{ data: {{ chapter: {{
    id: '77', name: args.chapterId,
    pages: args.extern.images.map((path) => ({{
      url: '{base}/' + path, path, extern: {{ token: args.chapterId }},
    }})),
  }} }} }};
}}
async function fetchImageBytes(args) {{
  const response = await fetch(args.url);
  if (!response.ok) return {{ httpStatusCode: response.status }};
  return new Uint8Array(await response.arrayBuffer());
}}
module.exports = {{ getInfo, getDownloadConcurrency, getComicDetail, getChapter, fetchImageBytes }};
"#
    )
}

fn task(
    uuid: &str,
    id: &str,
    request_id: &str,
    order: i64,
    images: &[&str],
    folders: &[&str],
) -> Value {
    let payload = json!({
        "from": uuid, "comicId": COMIC, "comicName": "漫画", "schemaVersion": 3,
        "stateCode": "queued", "targetFolderPaths": folders,
        "chapterRef": {
            "chapterId": id, "requestId": request_id, "storageChapterId": "Gallery",
            "logicalKey": "", "title": format!("第{order}话"), "groupTitle": "", "order": order,
            "extern": { "images": images },
        },
    });
    json!({
        "comicId": COMIC, "comicName": "漫画", "isCompleted": false, "isDownloading": false,
        "status": "等待中", "dbTaskInfoStr": payload.to_string(),
    })
}

async fn rpc(router: &Router, name: &str, args: Value) -> Value {
    let response = common::post(
        router,
        &format!("/api/v1/db/{name}"),
        json!({ "args": args }),
    )
    .await;
    if response.status == StatusCode::NO_CONTENT {
        return Value::Null;
    }
    assert_eq!(
        response.status,
        StatusCode::OK,
        "{name}: {}",
        response.text()
    );
    response.json()
}

/// 与 Web 端一样直接写任务表。
async fn enqueue(router: &Router, task: Value) -> i64 {
    rpc(
        router,
        "db_download_tasks_put",
        json!({ "recordJson": task.to_string() }),
    )
    .await
    .as_i64()
    .unwrap()
}

async fn task_row(router: &Router, id: i64) -> Option<(Value, Value)> {
    let row = rpc(router, "db_download_tasks_get_by_id", json!({ "id": id })).await;
    let payload = serde_json::from_str(row["dbTaskInfoStr"].as_str()?).unwrap();
    Some((row, payload))
}

async fn wait_for_state(router: &Router, id: i64, state: &str) -> (Value, Value) {
    common::wait_until(&format!("task {id} to be {state}"), || async {
        task_row(router, id)
            .await
            .is_some_and(|(_, payload)| payload["stateCode"] == state)
    })
    .await;
    task_row(router, id).await.unwrap()
}

async fn record(router: &Router, uuid: &str) -> Value {
    rpc(
        router,
        "db_downloads_get_by_key",
        json!({ "uniqueKey": format!("{uuid}:{COMIC}") }),
    )
    .await
}

async fn active_links(router: &Router, uuid: &str) -> Vec<Value> {
    rpc(
        router,
        "db_links_list_active_by_comic",
        json!({ "comicUniqueKey": format!("{uuid}:{COMIC}"), "typeData": "download" }),
    )
    .await
    .as_array()
    .cloned()
    .unwrap()
}

fn page_file(state: &AppState, uuid: &str, name: &str) -> std::path::PathBuf {
    paths::download_asset_path(&state.config.downloads_root(), uuid, COMIC, "Gallery", name)
        .unwrap()
}

async fn setup(uuid: &str) -> (AppState, Router, ImageSource) {
    let source = ImageSource::spawn().await;
    let state = common::state();
    common::install_script(&state, uuid, &plugin_script(uuid, &source.base)).await;
    let router = app(state.clone());
    (state, router, source)
}

#[tokio::test]
async fn chapter_task_is_saved_in_the_app_format() {
    let uuid = "queue-save";
    let (state, router, source) = setup(uuid).await;
    let images = ["ok/1.png", "missing/2.png", "flaky/3.png"];
    let id = enqueue(&router, task(uuid, "c1", "r1", 1, &images, &[])).await;
    let (row, payload) = wait_for_state(&router, id, "completed").await;
    assert_eq!(row["isCompleted"], json!(true));
    assert_eq!(row["status"], json!("下载完成"));
    assert_eq!(payload["completedImages"], json!(3));

    // 失败的图静默重试；404 不重试也不算失败。
    assert_eq!(source.hits("/flaky/3.png"), 2);
    assert_eq!(source.hits("/missing/2.png"), 1);

    let record = record(&router, uuid).await;
    assert_eq!(record["schemaVersion"], json!(2));
    let chapters: Value = serde_json::from_str(record["chapters"].as_str().unwrap()).unwrap();
    assert_eq!(chapters[0]["id"], json!("Gallery"));
    assert_eq!(chapters[0]["logicalKey"], json!("c1"));
    assert_eq!(chapters[0]["taskChapterId"], json!("r1"));
    let stored = &chapters[0]["images"];
    assert_eq!(stored[0]["path"], json!("ok_1.png"));
    assert_eq!(stored[0]["extern"], json!({ "token": "r1" }));
    assert_eq!(stored[1]["extern"]["downloadSkipped"], json!(true));
    let detail: Value = serde_json::from_str(record["detailJson"].as_str().unwrap()).unwrap();
    assert_eq!(
        detail["extern"]["chapterCatalog"].as_array().unwrap().len(),
        2
    );
    assert_eq!(detail["eps"].as_array().unwrap().len(), 1);

    assert!(page_file(&state, uuid, "ok/1.png").is_file());
    assert!(page_file(&state, uuid, "flaky/3.png").is_file());
    let cover =
        paths::download_asset_path(&state.config.downloads_root(), uuid, COMIC, "", "cover.png");
    assert!(cover.unwrap().is_file());

    let links = active_links(&router, uuid).await;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["folderSyncId"], Value::Null);

    // 看图时直接用已下载的文件，不再回源。
    let uri = format!(
        "/api/v1/plugins/{uuid}/image?url={}/ok/1.png&path=ok/1.png&comicId={COMIC}\
         &chapterId=77&storageChapterId=Gallery&pictureType=page",
        source.base
    );
    assert_eq!(common::get(&router, &uri).await.status, StatusCode::OK);
    assert_eq!(source.hits("/ok/1.png"), 1);

    // 离线阅读靠它提前排版；没下载过的图返回 null，顺序与请求一致。
    let page = |path: &str| {
        json!({
            "path": path, "comicId": COMIC, "chapterId": "77", "storageChapterId": "Gallery",
        })
    };
    let sizes = common::post(
        &router,
        &format!("/api/v1/plugins/{uuid}/image/sizes"),
        json!({ "items": [page("missing/2.png"), page("ok/1.png")] }),
    )
    .await;
    assert_eq!(sizes.json(), json!({ "sizes": [null, [1, 1]] }));

    // 「整本」下载接口会补上剩下的章节。
    let created = common::post(
        &router,
        "/api/v1/downloads/tasks",
        json!({ "source": uuid, "comicId": COMIC, "chapters": ["nope"] }),
    )
    .await;
    assert_eq!(created.status, StatusCode::ACCEPTED);
    let failed = common::wait_for_task(&router, &format!("{uuid}:{COMIC}")).await;
    assert_eq!(failed["status"], json!("failed"), "{failed}");
}

#[tokio::test]
async fn cancelling_a_running_chapter_cleans_up_and_continues_the_queue() {
    let uuid = "queue-cancel";
    let (state, router, source) = setup(uuid).await;
    let slow = enqueue(
        &router,
        task(uuid, "c2", "", 2, &["ok/a.png", "slow/1.png"], &[]),
    )
    .await;
    let next = enqueue(&router, task(uuid, "c1", "r1", 1, &["ok/1.png"], &[])).await;
    common::wait_until("the slow image request", || async {
        source.hits("/slow/1.png") == 1 && page_file(&state, uuid, "ok/a.png").is_file()
    })
    .await;
    assert_eq!(
        task_row(&router, slow).await.unwrap().0["isDownloading"],
        json!(true)
    );

    let response = common::post(
        &router,
        "/api/v1/downloads/queue/cancel",
        json!({ "ids": [slow] }),
    )
    .await;
    assert_eq!(response.json()["cancelled"], json!(1));

    wait_for_state(&router, next, "completed").await;
    assert!(task_row(&router, slow).await.is_none());
    assert!(!page_file(&state, uuid, "ok/a.png").is_file());
    assert!(page_file(&state, uuid, "ok/1.png").is_file());
}

#[tokio::test]
async fn interrupted_task_resumes_after_restart_and_reuses_files() {
    let uuid = "queue-resume";
    let source = ImageSource::spawn().await;
    let first = common::state();
    common::install_script(&first, uuid, &plugin_script(uuid, &source.base)).await;
    // 旧服务在测试里不会真的退出：先跑完一个任务，确认它的启动恢复已经结束，
    // 不会和「重启后」的服务抢下面的任务。
    let done = enqueue(
        &app(first.clone()),
        task(uuid, "c3", "", 3, &["ok/0.png"], &[]),
    )
    .await;
    wait_for_state(&app(first.clone()), done, "completed").await;
    // 模拟下载到一半时进程被杀：任务停在「下载中」，第一张图已经落盘。
    let mut interrupted = task(uuid, "c1", "r1", 1, &["ok/1.png", "ok/2.png"], &[]);
    interrupted["isDownloading"] = json!(true);
    let id = enqueue(&app(first.clone()), interrupted).await;
    paths::write_bytes_atomically(&page_file(&first, uuid, "ok/1.png"), common::TEST_PNG).unwrap();

    let restarted = AppState::new(common::config(&first.config.data_dir)).unwrap();
    let router = app(restarted);
    let (_, payload) = wait_for_state(&router, id, "completed").await;
    assert_eq!(payload["reusedImages"], json!(1));
    assert_eq!(source.hits("/ok/1.png"), 0);
    assert_eq!(source.hits("/ok/2.png"), 1);
}

#[tokio::test]
async fn target_folder_is_respected_and_history_can_be_disabled() {
    let uuid = "queue-folder";
    let (state, router, _source) = setup(uuid).await;
    let folder = json!({
        "uniqueKey": "|热血|download", "name": "热血", "typeData": "download",
        "versionVectorJson": "{}", "createdAt": 1, "updatedAt": 1, "deletedAt": null,
        "syncId": "folder-1",
    });
    rpc(
        &router,
        "db_folders_put",
        json!({ "recordJson": folder.to_string() }),
    )
    .await;

    let first = enqueue(
        &router,
        task(uuid, "c1", "r1", 1, &["ok/1.png"], &["/热血"]),
    )
    .await;
    wait_for_state(&router, first, "completed").await;
    let links = active_links(&router, uuid).await;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["folderSyncId"], json!("folder-1"));

    // 再次下载时改选根目录：链接跟着搬走；关闭历史后任务记录直接消失。
    rpc(
        &router,
        "db_user_settings_put_global_data",
        json!({ "data": json!({ "keepDownloadHistory": false }).to_string() }),
    )
    .await;
    let second = enqueue(&router, task(uuid, "c3", "", 3, &["ok/3.png"], &[""])).await;
    common::wait_until("history to be cleared", || async {
        task_row(&router, second).await.is_none()
    })
    .await;
    let links = active_links(&router, uuid).await;
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["folderSyncId"], Value::Null);

    // 两章共用目录：删一章不影响另一章。
    let uri = format!("/api/v1/downloads/comics/{uuid}/{COMIC}/chapters/c1");
    let deleted = common::delete(&router, &uri).await;
    assert_eq!(deleted.json()["wholeComicDeleted"], json!(false));
    assert!(!page_file(&state, uuid, "ok/1.png").is_file());
    assert!(page_file(&state, uuid, "ok/3.png").is_file());

    // 删掉最后一章等于删除整本，书架链接一并移除。
    let uri = format!("/api/v1/downloads/comics/{uuid}/{COMIC}/chapters/c3");
    let deleted = common::delete(&router, &uri).await;
    assert_eq!(deleted.json()["wholeComicDeleted"], json!(true));
    assert_eq!(record(&router, uuid).await, Value::Null);
    assert!(active_links(&router, uuid).await.is_empty());
}
