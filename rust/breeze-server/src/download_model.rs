//! 下载章节、详情与落库记录的纯数据规则（无 IO）。
//!
//! 与 App 的 `DownloadChapterAdapter` / `comic_download_task.dart` 逐条对齐：
//! 服务端写出的 `UnifiedComicDownload` 行必须能被 App 原样读取，反之亦然。

use anyhow::{Context, Result};
use breeze_core::paths::normalize_stored_asset_path;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// 写进 `detailJson.extern.version` 的格式版本，与 Dart `mainVersion` 一致。
const MAIN_VERSION: &str = "v2";
/// `UnifiedComicDownload.schemaVersion`。
const RECORD_SCHEMA_VERSION: i64 = 2;
/// 下载任务 payload 版本，与 Dart `currentDownloadTaskSchemaVersion` 一致。
const TASK_SCHEMA_VERSION: i64 = 3;

/// 任务引用的章节（Dart `DownloadChapterTaskRef`）。
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ChapterRef {
    pub chapter_id: String,
    pub request_id: String,
    pub storage_chapter_id: String,
    pub logical_key: String,
    pub title: String,
    pub group_title: String,
    pub order: i64,
    #[serde(rename = "extern")]
    pub extern_data: Map<String, Value>,
}

/// 单章下载任务的 payload（Dart `DownloadTaskJson`）。
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskPayload {
    pub from: String,
    pub comic_id: String,
    #[serde(default)]
    pub comic_name: String,
    pub chapter_ref: ChapterRef,
    #[serde(default = "task_schema_version")]
    pub schema_version: i64,
    #[serde(default = "queued_state")]
    pub state_code: String,
    #[serde(default)]
    pub phase_code: String,
    #[serde(default)]
    pub completed_images: usize,
    #[serde(default)]
    pub reused_images: usize,
    #[serde(default)]
    pub total_images: usize,
    #[serde(default)]
    pub image_paths: Vec<String>,
    #[serde(default)]
    pub attempt: i64,
    #[serde(default)]
    pub last_error_code: String,
    #[serde(default)]
    pub last_error_message: String,
    /// 完成后要挂到的文件夹：空 = 未指定，`[""]` = 根目录，`["/a/b"]` = 子文件夹。
    #[serde(default)]
    pub target_folder_paths: Vec<String>,
    #[serde(default)]
    pub cover_url: String,
    #[serde(default)]
    pub cover_path: String,
}

fn task_schema_version() -> i64 {
    TASK_SCHEMA_VERSION
}

fn queued_state() -> String {
    "queued".to_string()
}

impl TaskPayload {
    pub fn new(from: &str, comic_id: &str, comic_name: &str, chapter_ref: ChapterRef) -> Self {
        Self {
            from: from.to_string(),
            comic_id: comic_id.to_string(),
            comic_name: comic_name.to_string(),
            chapter_ref,
            schema_version: TASK_SCHEMA_VERSION,
            state_code: queued_state(),
            phase_code: String::new(),
            completed_images: 0,
            reused_images: 0,
            total_images: 0,
            image_paths: Vec::new(),
            attempt: 0,
            last_error_code: String::new(),
            last_error_message: String::new(),
            target_folder_paths: Vec::new(),
            cover_url: String::new(),
            cover_path: String::new(),
        }
    }

    /// 章节逻辑身份：`logicalKey > chapterId > requestId > order`。
    pub fn chapter_key(&self) -> String {
        Chapter::from_ref(&self.chapter_ref).id
    }

    /// `{from}:{comicId}:{chapterKey}`，只做整体比较，从不切分。
    pub fn task_key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.from.trim(),
            self.comic_id.trim(),
            self.chapter_key()
        )
    }

    /// 通知与列表里显示的名字：漫画名 + 章节名。
    pub fn display_name(&self) -> String {
        let title = self.chapter_ref.title.trim();
        if title.is_empty() {
            self.comic_name.clone()
        } else {
            format!("{} {title}", self.comic_name)
        }
    }

    /// 清掉上一次的进度与错误，重新排队。
    pub fn requeue(&mut self, phase: &str) {
        self.state_code = queued_state();
        self.phase_code = phase.to_string();
        self.completed_images = 0;
        self.reused_images = 0;
        self.total_images = 0;
        self.last_error_code.clear();
        self.last_error_message.clear();
    }
}

/// 三个章节 id 已经按优先级规则解析完毕的章节（Dart `DownloadChapter`）。
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    /// 匹配用 id（历史、选中、跳章）。
    pub id: String,
    /// 调用插件 `getChapter` 用的 id。
    pub request_id: String,
    /// 本地目录用的 id；多个章节可能共享（如 EH 的 "Gallery"），不能用来判同。
    pub storage_id: String,
    pub title: String,
    pub group_title: String,
    pub order: i64,
    #[serde(rename = "extern")]
    pub extern_data: Map<String, Value>,
}

impl Chapter {
    fn resolve(
        ids: [&str; 3],
        request_id: &str,
        storage_id: &str,
        order: i64,
    ) -> (String, String, String) {
        let id = first_non_empty(&ids)
            .map(str::to_string)
            .unwrap_or_else(|| order.to_string());
        let request_id = first_non_empty(&[request_id]).unwrap_or(&id).to_string();
        let storage_id = first_non_empty(&[storage_id])
            .map(str::to_string)
            .unwrap_or_else(|| format!("{:x}", md5::compute(id.trim().as_bytes())));
        (id, request_id, storage_id)
    }

    /// 来自下载任务引用。
    pub fn from_ref(chapter: &ChapterRef) -> Self {
        let (id, request_id, storage_id) = Self::resolve(
            [
                &chapter.logical_key,
                &chapter.chapter_id,
                &chapter.request_id,
            ],
            &chapter.request_id,
            &chapter.storage_chapter_id,
            chapter.order,
        );
        Self {
            id,
            request_id,
            storage_id,
            title: chapter.title.trim().to_string(),
            group_title: chapter.group_title.trim().to_string(),
            order: chapter.order,
            extern_data: chapter.extern_data.clone(),
        }
    }

    /// 来自下载库里存的章节，兼容三代数据：
    ///
    /// 1. 只有 `id`：它同时是匹配 / 请求 / 目录 id；
    /// 2. 有 `logicalKey` / `taskChapterId` 但没有 `storageChapterId` 字段：
    ///    此时 `id` 是目录 id；
    /// 3. 字段齐全。
    pub fn from_stored(stored: &Value) -> Self {
        let field = |key: &str| text(stored.get(key));
        let logical_key = field("logicalKey");
        let raw_id = field("id");
        let task_id = field("taskChapterId");
        let raw_request = field("requestId");
        let raw_storage = field("storageChapterId");
        let order = int(stored.get("order"), 1);
        let is_legacy = logical_key.is_empty()
            && raw_request.is_empty()
            && task_id.is_empty()
            && raw_storage.is_empty();

        let request_id = if !raw_request.is_empty() {
            raw_request.clone()
        } else if !task_id.is_empty() {
            task_id.clone()
        } else if is_legacy {
            raw_id.clone()
        } else {
            String::new()
        };
        let storage_id = if !raw_storage.is_empty() {
            raw_storage
        } else if stored.get("storageChapterId").is_none() || is_legacy {
            raw_id.clone()
        } else {
            String::new()
        };
        let fallback = first_non_empty(&[&task_id, &raw_request]).unwrap_or_default();
        let (id, request_id, storage_id) = Self::resolve(
            [&logical_key, &raw_id, fallback],
            &request_id,
            &storage_id,
            order,
        );
        Self {
            id,
            request_id,
            storage_id,
            title: field("name"),
            group_title: field("groupTitle"),
            order,
            extern_data: Map::new(),
        }
    }

    /// `target` 可以是匹配 id、请求 id 或 order 的字符串形式。
    pub fn matches(&self, target: &str) -> bool {
        let target = target.trim();
        !target.is_empty()
            && (self.id == target || self.request_id == target || self.order.to_string() == target)
    }

    /// 是否同一章：只比匹配 / 请求 id，不看 order 与目录 id。
    pub fn is_same(&self, other: &Self) -> bool {
        [&self.id, &self.request_id]
            .into_iter()
            .any(|id| !id.is_empty() && (*id == other.id || *id == other.request_id))
    }
}

/// 章节里的一张图（Dart `UnifiedPluginChapterDoc`）。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    pub id: String,
    pub name: String,
    pub path: String,
    pub url: String,
    pub extern_data: Map<String, Value>,
}

/// `getChapter` 的结果。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChapterContent {
    pub ep_id: String,
    pub ep_name: String,
    pub pages: Vec<Page>,
}

impl ChapterContent {
    /// 解析 `getChapter` 响应：`data.chapter` 优先，`pages` 优先于 `docs`。
    pub fn from_response(response: &Value) -> Self {
        let empty = Value::Null;
        let chapter = match response.get("data").filter(|data| !is_empty_object(data)) {
            Some(data) => data.get("chapter"),
            None => response.get("chapter"),
        }
        .unwrap_or(&empty);
        let list = |key: &str| {
            chapter
                .get(key)
                .and_then(Value::as_array)
                .filter(|items| !items.is_empty())
        };
        let mut pages: Vec<Page> = list("pages")
            .or_else(|| list("docs"))
            .map(|items| {
                items
                    .iter()
                    .map(|item| Page {
                        id: text(item.get("id")),
                        name: text(non_null(item, "name").or_else(|| item.get("originalName"))),
                        path: text(item.get("path")),
                        url: text(non_null(item, "url").or_else(|| item.get("fileServer"))),
                        extern_data: object(item.get("extern")),
                    })
                    .collect()
            })
            .unwrap_or_default();
        disambiguate_paths(&mut pages);
        Self {
            ep_id: text(non_null(chapter, "id").or_else(|| chapter.get("epId"))),
            ep_name: text(non_null(chapter, "name").or_else(|| chapter.get("epName"))),
            pages,
        }
    }
}

/// 保证每张图都有自己的文件名：没有 path 时用 url；同章里不同图撞名时加页序号。
fn disambiguate_paths(pages: &mut [Page]) {
    let mut used = std::collections::HashMap::<String, String>::new();
    for (index, page) in pages.iter_mut().enumerate() {
        if page.path.is_empty() {
            page.path = page.url.clone();
        }
        if page.path.is_empty() {
            continue;
        }
        let normalized = normalized_path(&page.path);
        match used.get(&normalized) {
            Some(url) if *url != page.url => page.path = format!("{index}-{}", page.path),
            Some(_) => continue,
            None => {}
        }
        used.insert(normalized_path(&page.path), page.url.clone());
    }
}

/// 把插件返回的 `data.normal` 收敛成 App 模型 `NormalComicAllInfo` 的 JSON。
///
/// 插件可能漏字段或把 id 写成数字，App 读取时会直接抛错，所以在落库前补齐。
pub fn normalize_detail(normal: &Value) -> Result<Value> {
    let info = normal
        .get("comicInfo")
        .filter(|info| info.is_object())
        .context("plugin detail has no comicInfo")?;
    let flag =
        |key: &str, fallback: bool| normal.get(key).and_then(Value::as_bool).unwrap_or(fallback);
    let creator = info.get("creator").unwrap_or(&Value::Null);
    Ok(json!({
        "comicInfo": {
            "id": text(info.get("id")),
            "title": raw_text(info.get("title")),
            "titleMeta": list(info.get("titleMeta"), normalize_action_item),
            "creator": {
                "id": text(creator.get("id")),
                "name": raw_text(creator.get("name")),
                "avatar": normalize_image(creator.get("avatar")),
                "onTap": object(creator.get("onTap")),
                "extern": object(creator.get("extern")),
            },
            "description": raw_text(info.get("description")),
            "cover": normalize_image(info.get("cover")),
            "metadata": list(info.get("metadata"), |item| json!({
                "type": raw_text(item.get("type")),
                "name": raw_text(item.get("name")),
                "value": list(item.get("value"), normalize_action_item),
            })),
            "extern": object(info.get("extern")),
        },
        "preview": object(normal.get("preview")),
        "eps": list(normal.get("eps"), |ep| json!({
            "id": text(ep.get("id")),
            "name": raw_text(ep.get("name")),
            "order": int(ep.get("order"), 0),
            "requestId": text(ep.get("requestId")),
            "storageChapterId": text(ep.get("storageChapterId")),
            "logicalKey": text(ep.get("logicalKey")),
            "groupTitle": text(ep.get("groupTitle")),
            "extern": object(ep.get("extern")),
        })),
        "recommend": [],
        "totalViews": int(normal.get("totalViews"), 0),
        "totalLikes": int(normal.get("totalLikes"), 0),
        "totalComments": int(normal.get("totalComments"), 0),
        "isFavourite": flag("isFavourite", false),
        "isLiked": flag("isLiked", false),
        "allowComments": flag("allowComments", false),
        "allowLike": flag("allowLike", false),
        "allowCollected": flag("allowCollected", false),
        "allowDownload": flag("allowDownload", true),
        "allowCommentsReason": raw_text(normal.get("allowCommentsReason")),
        "allowLikeReason": raw_text(normal.get("allowLikeReason")),
        "allowCollectedReason": raw_text(normal.get("allowCollectedReason")),
        "allowDownloadReason": raw_text(normal.get("allowDownloadReason")),
        "extern": object(normal.get("extern")),
    }))
}

fn normalize_action_item(item: &Value) -> Value {
    json!({
        "name": raw_text(item.get("name")),
        "onTap": object(item.get("onTap")),
        "onLongPress": item.get("onLongPress").filter(|value| value.is_string()),
        "extern": object(item.get("extern")),
    })
}

fn normalize_image(image: Option<&Value>) -> Value {
    let image = image.unwrap_or(&Value::Null);
    json!({
        "id": text(image.get("id")),
        "url": text(image.get("url")),
        "name": raw_text(image.get("name")),
        "path": text(image.get("path")),
        "extern": object(image.get("extern")),
    })
}

/// 详情里的可下载章节；一章都没有时按 App 的做法把整本当成一章。
pub fn chapter_refs(detail: &Value) -> Vec<ChapterRef> {
    let info = &detail["comicInfo"];
    let comic_id = text(info.get("id"));
    let mut refs: Vec<ChapterRef> = detail["eps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|ep| ChapterRef {
            chapter_id: first_non_empty(&[&text(ep.get("id")), &comic_id])
                .unwrap_or_default()
                .to_string(),
            request_id: text(ep.get("requestId")),
            storage_chapter_id: text(ep.get("storageChapterId")),
            logical_key: text(ep.get("logicalKey")),
            title: text(ep.get("name")),
            group_title: text(ep.get("groupTitle")),
            order: int(ep.get("order"), 0),
            extern_data: object(ep.get("extern")),
        })
        .collect();
    if refs.is_empty() {
        return vec![ChapterRef {
            order: comic_id.parse().unwrap_or(1),
            title: text(info.get("title")),
            chapter_id: comic_id,
            ..ChapterRef::default()
        }];
    }
    if refs.iter().all(|chapter| chapter.order > 0) {
        refs.sort_by_key(|chapter| chapter.order);
    }
    refs
}

/// 全量章节目录快照（只含身份与顺序），离线时详情页靠它排序。
pub fn chapter_catalog(detail: &Value) -> Vec<Value> {
    detail["eps"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|ep| {
            json!({
                "id": ep["id"],
                "logicalKey": ep["logicalKey"],
                "requestId": ep["requestId"],
                "order": ep["order"],
                "name": ep["name"],
                "groupTitle": ep["groupTitle"],
            })
        })
        .collect()
}

/// 已有下载记录里与续下有关的部分。
#[derive(Clone, Debug, Default)]
pub struct ExistingDownload {
    /// 去掉 `downloadChapters` 的详情；记录缺失或损坏时为空，需要重新拉详情。
    pub detail: Option<Value>,
    pub catalog: Option<Vec<Value>>,
}

impl ExistingDownload {
    pub fn from_detail_json(detail_json: &str) -> Self {
        let Ok(mut detail) = serde_json::from_str::<Value>(detail_json) else {
            return Self::default();
        };
        let mut catalog = None;
        if let Some(extern_data) = detail.get_mut("extern").and_then(Value::as_object_mut) {
            extern_data.remove("downloadChapters");
            catalog = extern_data
                .get("chapterCatalog")
                .and_then(Value::as_array)
                .filter(|items| !items.is_empty())
                .cloned();
        }
        Self {
            detail: normalize_detail(&detail).ok(),
            catalog,
        }
    }

    /// 目录快照里有没有这一章；没有说明快照过期。
    pub fn catalog_contains(&self, chapter: &Chapter) -> bool {
        self.catalog.iter().flatten().any(|entry| {
            let id = text(entry.get("id"));
            let logical_key = text(entry.get("logicalKey"));
            let request_id = text(entry.get("requestId"));
            [logical_key, id, request_id]
                .iter()
                .any(|key| !key.is_empty() && (*key == chapter.id || *key == chapter.request_id))
        })
    }
}

/// 一次章节落库的输入。
#[derive(Clone, Debug)]
pub struct SaveChapter {
    pub source: String,
    pub comic_id: String,
    pub storage_root: String,
    pub detail: Value,
    pub catalog: Option<Vec<Value>>,
    pub chapter: Chapter,
    pub content: ChapterContent,
    /// 图源明确不存在而跳过的图片路径。
    pub skipped_paths: Vec<String>,
}

/// 把新章节并进已有记录，生成完整的 `UnifiedComicDownload` 模型 JSON。
pub fn build_record(input: &SaveChapter, existing: Option<&Value>, now_ms: i64) -> Value {
    let mut chapters = existing.map(stored_chapters).unwrap_or_default();
    let stored = build_stored_chapter(&input.chapter, &input.content, &input.skipped_paths);
    match chapters
        .iter()
        .position(|item| stored_matches(item, &input.chapter))
    {
        Some(index) => chapters[index] = stored,
        None => chapters.push(stored),
    }
    chapters.sort_by_key(|chapter| int(chapter.get("order"), 1));

    let mut detail = input.detail.clone();
    detail["recommend"] = json!([]);
    detail["extern"]["version"] = json!(MAIN_VERSION);
    if let Some(catalog) = &input.catalog {
        detail["extern"]["chapterCatalog"] = json!(catalog);
    }
    write_chapters(&mut detail, &chapters);

    let info = &detail["comicInfo"];
    let mut cover = normalize_stored_image(&info["cover"]);
    if text(cover.get("path")).is_empty()
        && let Some(old) = existing.and_then(|row| json_column(row, "cover"))
    {
        cover = normalize_stored_image(&normalize_image(Some(&old)));
    }
    let mut creator = info["creator"].clone();
    creator["avatar"] = normalize_stored_image(&creator["avatar"]);
    let metadata: Vec<Value> = info["metadata"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let values: Vec<Value> = item["value"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|value| text(value.get("name")))
                .filter(|name| !name.is_empty())
                .map(|name| json!({ "name": name }))
                .collect();
            (!values.is_empty())
                .then(|| json!({ "type": item["type"], "name": item["name"], "value": values }))
        })
        .collect();

    // 用户改过的标题 / 封面优先于图源数据。
    let title_override = existing
        .map(|row| text(row.get("titleOverride")))
        .filter(|title| !title.is_empty());
    let cover_override = existing.and_then(|row| json_column(row, "coverOverride"));

    json!({
        "id": existing.and_then(|row| row["id"].as_i64()).unwrap_or(0),
        "uniqueKey": format!("{}:{}", input.source, input.comic_id),
        "source": input.source,
        "comicId": input.comic_id,
        "title": title_override.clone().map_or_else(|| info["title"].clone(), Value::from),
        "description": info["description"],
        "storageRoot": input.storage_root,
        "createdAt": existing.map_or_else(|| json!(now_ms), |row| row["createdAt"].clone()),
        "updatedAt": now_ms,
        "downloadedAt": now_ms,
        "deleted": false,
        "schemaVersion": RECORD_SCHEMA_VERSION,
        "totalViews": detail["totalViews"],
        "totalLikes": detail["totalLikes"],
        "totalComments": detail["totalComments"],
        "isFavourite": detail["isFavourite"],
        "isLiked": detail["isLiked"],
        "allowComment": detail["allowComments"],
        "allowLike": detail["allowLike"],
        "allowFavorite": detail["allowCollected"],
        "allowDownload": detail["allowDownload"],
        "cover": cover_override.as_ref().unwrap_or(&cover).to_string(),
        "creator": creator.to_string(),
        "titleMeta": info["titleMeta"].to_string(),
        "metadata": Value::from(metadata).to_string(),
        "chapters": Value::from(chapters).to_string(),
        "detailJson": detail.to_string(),
        "titleOverride": title_override,
        "coverOverride": cover_override.map(|cover| cover.to_string()),
    })
}

/// 从记录里移除一章，返回被移除的章节与更新后的记录。
///
/// 记录里没有这一章时返回 `None`。
pub fn remove_chapter(record: &Value, chapter_key: &str, now_ms: i64) -> Option<(Value, Value)> {
    let mut chapters = stored_chapters(record);
    let index = chapters
        .iter()
        .position(|stored| Chapter::from_stored(stored).matches(chapter_key))?;
    let removed = chapters.remove(index);
    let mut record = record.clone();
    if let Some(mut detail) = json_column(&record, "detailJson")
        && detail["extern"].is_object()
    {
        write_chapters(&mut detail, &chapters);
        record["detailJson"] = json!(detail.to_string());
    }
    record["chapters"] = json!(Value::from(chapters).to_string());
    record["updatedAt"] = json!(now_ms);
    Some((removed, record))
}

/// 已存章节：`chapters` 列没有图片时退回 `detailJson.extern.downloadChapters`。
pub fn stored_chapters(record: &Value) -> Vec<Value> {
    let main = json_column(record, "chapters")
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default();
    let main: Vec<Value> = main
        .into_iter()
        .filter(Value::is_object)
        .map(upgrade_stored_chapter)
        .collect();
    let has_images = |chapter: &Value| {
        chapter["images"]
            .as_array()
            .is_some_and(|images| !images.is_empty())
    };
    if main.iter().any(has_images) {
        return main;
    }
    let from_detail = json_column(record, "detailJson")
        .and_then(|detail| detail["extern"]["downloadChapters"].as_array().cloned())
        .unwrap_or_default();
    if from_detail.is_empty() {
        main
    } else {
        from_detail
    }
}

/// 早期服务端写的行用 `key / title / pages`，转换成 App 的章节格式。
fn upgrade_stored_chapter(chapter: Value) -> Value {
    if chapter.get("images").is_some() || chapter.get("pages").is_none() {
        return chapter;
    }
    let key = text(chapter.get("key"));
    let images = list(chapter.get("pages"), |page| {
        let path = first_non_empty(&[
            &text(page.get("assetKey")),
            &text(page.get("path")),
            &text(page.get("url")),
        ])
        .unwrap_or_default()
        .to_string();
        json!({ "id": path, "name": path, "path": path, "url": page["url"], "extern": {} })
    });
    json!({
        "id": key,
        "name": chapter["title"],
        "order": chapter["order"],
        "logicalKey": key,
        "taskChapterId": key,
        "storageChapterId": key,
        "groupTitle": "",
        "images": images,
    })
}

/// 用这些章节替换详情里的章节列表。
pub fn write_chapters(detail: &mut Value, chapters: &[Value]) {
    detail["eps"] = chapters
        .iter()
        .map(|chapter| {
            let field = |key: &str| text(chapter.get(key));
            let storage_id = field("storageChapterId");
            json!({
                "id": field("logicalKey"),
                "name": field("name"),
                "order": int(chapter.get("order"), 1),
                "requestId": field("taskChapterId"),
                "storageChapterId": if storage_id.is_empty() { field("id") } else { storage_id },
                "logicalKey": field("logicalKey"),
                "groupTitle": field("groupTitle"),
                "extern": {},
            })
        })
        .collect();
    detail["extern"]["downloadChapters"] = json!(chapters);
}

/// 章节在下载库与导出包里的格式。
pub fn build_stored_chapter(
    chapter: &Chapter,
    content: &ChapterContent,
    skipped_paths: &[String],
) -> Value {
    let skipped: Vec<String> = skipped_paths
        .iter()
        .map(|path| normalized_path(path))
        .collect();
    let images: Vec<Value> = content
        .pages
        .iter()
        .map(|page| {
            let path = normalized_path(&page.path);
            let mut extern_data = page.extern_data.clone();
            if skipped.contains(&path) {
                extern_data.insert("downloadSkipped".to_string(), json!(true));
            }
            json!({
                "id": image_id(page, &content.ep_id),
                "name": image_name(page),
                "path": path,
                "url": page.url,
                "extern": extern_data,
            })
        })
        .collect();
    json!({
        "id": chapter.storage_id,
        "name": if chapter.title.is_empty() { &content.ep_name } else { &chapter.title },
        "order": chapter.order,
        "logicalKey": chapter.id,
        "taskChapterId": chapter.request_id,
        "storageChapterId": chapter.storage_id,
        "groupTitle": chapter.group_title,
        "images": images,
    })
}

/// 章节身份只认 logical / request 系 id；纯老数据才退回 `id`。
fn stored_matches(stored: &Value, selected: &Chapter) -> bool {
    let logical_key = text(stored.get("logicalKey"));
    let task_id = text(stored.get("taskChapterId"));
    let mut identity: Vec<String> = [logical_key, task_id]
        .into_iter()
        .filter(|key| !key.is_empty())
        .collect();
    if identity.is_empty() && text(stored.get("storageChapterId")).is_empty() {
        identity.push(text(stored.get("id")));
    }
    identity
        .iter()
        .any(|key| !key.is_empty() && (*key == selected.id || *key == selected.request_id))
}

fn image_id(page: &Page, ep_id: &str) -> String {
    if !page.id.is_empty() {
        return page.id.clone();
    }
    let candidate = first_non_empty(&[&page.path, &page.name]).unwrap_or_default();
    let base = base_name(candidate);
    let stem = base.rsplit_once('.').map_or(base, |(stem, _)| stem);
    if stem.is_empty() {
        return format!("{ep_id}_0");
    }
    normalized_path(stem)
}

fn image_name(page: &Page) -> String {
    first_non_empty(&[&page.name, base_name(&page.path)])
        .unwrap_or("asset.bin")
        .to_string()
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or_default().trim()
}

/// 图片的 `path` 与 `extern.path` 统一成落盘文件名。
fn normalize_stored_image(image: &Value) -> Value {
    let mut image = image.clone();
    let path = [text(image.get("path")), text(image["extern"].get("path"))]
        .iter()
        .find(|path| !path.is_empty())
        .map(|path| normalized_path(path))
        .unwrap_or_default();
    image["path"] = json!(path);
    image["extern"]["path"] = json!(path);
    image
}

/// 落盘文件名；空路径保持为空。
pub fn normalized_path(path: &str) -> String {
    normalize_stored_asset_path(path).unwrap_or_default()
}

/// 记录里的 JSON 文本列。
fn json_column(record: &Value, key: &str) -> Option<Value> {
    record
        .get(key)
        .and_then(Value::as_str)
        .filter(|raw| !raw.trim().is_empty())
        .and_then(|raw| serde_json::from_str(raw).ok())
        .filter(|value: &Value| !value.is_null())
}

fn is_empty_object(value: &Value) -> bool {
    value.as_object().is_none_or(Map::is_empty)
}

fn non_null<'a>(value: &'a Value, key: &str) -> Option<&'a Value> {
    value.get(key).filter(|value| !value.is_null())
}

/// Dart `value?.toString() ?? ''`。
fn raw_text(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(other) => other.to_string(),
    }
}

/// 同 [`raw_text`]，并去掉首尾空白。
pub fn text(value: Option<&Value>) -> String {
    raw_text(value).trim().to_string()
}

fn int(value: Option<&Value>, fallback: i64) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|number| number as i64))
            .unwrap_or(fallback),
        Some(Value::String(text)) => text.trim().parse().unwrap_or(fallback),
        _ => fallback,
    }
}

fn object(value: Option<&Value>) -> Map<String, Value> {
    value
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn list(value: Option<&Value>, map: impl Fn(&Value) -> Value) -> Vec<Value> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|item| item.is_object())
        .map(map)
        .collect()
}

fn first_non_empty<'a>(values: &[&'a str]) -> Option<&'a str> {
    values
        .iter()
        .map(|value| value.trim())
        .find(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detail() -> Value {
        normalize_detail(&json!({
            "comicInfo": {
                "id": 42,
                "title": "漫画",
                "cover": { "url": "https://x/c.jpg", "path": "a/c.jpg" },
                "metadata": [
                    { "type": "tag", "name": "标签", "value": [{ "name": "热血" }, { "name": " " }] },
                    { "type": "tag", "name": "空", "value": [] },
                ],
            },
            "eps": [
                { "id": "b", "name": "第二话", "order": 2 },
                { "id": "a", "name": "第一话", "order": 1, "extern": { "token": "t" } },
            ],
        }))
        .unwrap()
    }

    fn save(chapter: Chapter, paths: &[&str]) -> SaveChapter {
        SaveChapter {
            source: "src".to_string(),
            comic_id: "42".to_string(),
            storage_root: "/root".to_string(),
            detail: detail(),
            catalog: Some(chapter_catalog(&detail())),
            chapter,
            content: ChapterContent {
                ep_id: "a".to_string(),
                ep_name: "插件章节名".to_string(),
                pages: paths
                    .iter()
                    .map(|path| Page {
                        path: path.to_string(),
                        url: format!("https://x/{path}"),
                        ..Page::default()
                    })
                    .collect(),
            },
            skipped_paths: vec!["p/2.jpg".to_string()],
        }
    }

    fn chapter(id: &str, order: i64) -> Chapter {
        Chapter::from_ref(&ChapterRef {
            chapter_id: id.to_string(),
            order,
            ..ChapterRef::default()
        })
    }

    #[test]
    fn chapter_ids_follow_app_priority() {
        let from_ref = Chapter::from_ref(&ChapterRef {
            chapter_id: "chapter".to_string(),
            request_id: "request".to_string(),
            logical_key: "logical".to_string(),
            ..ChapterRef::default()
        });
        assert_eq!(from_ref.id, "logical");
        assert_eq!(from_ref.request_id, "request");
        // 没有显式目录 id 时取 md5(id)，与 Dart `_hashForPath` 一致。
        assert_eq!(from_ref.storage_id, "78ae2000a3964dd5a903ab9fc5f460f8");

        let bare = chapter("", 7);
        assert_eq!((bare.id.as_str(), bare.request_id.as_str()), ("7", "7"));
    }

    #[test]
    fn stored_chapters_of_every_generation_resolve() {
        let legacy = Chapter::from_stored(&json!({ "id": "ep1", "name": "1", "order": 1 }));
        assert_eq!(
            (&*legacy.id, &*legacy.request_id, &*legacy.storage_id),
            ("ep1", "ep1", "ep1")
        );
        let middle = Chapter::from_stored(&json!({
            "id": "Gallery", "logicalKey": "chunk-1", "taskChapterId": "req-1",
        }));
        assert_eq!(
            (&*middle.id, &*middle.request_id, &*middle.storage_id),
            ("chunk-1", "req-1", "Gallery")
        );
        let current = Chapter::from_stored(&json!({
            "id": "x", "logicalKey": "chunk-1", "taskChapterId": "req-1",
            "storageChapterId": "Gallery",
        }));
        assert_eq!(current.storage_id, "Gallery");
    }

    #[test]
    fn detail_is_completed_to_the_app_shape() {
        let detail = detail();
        assert_eq!(detail["comicInfo"]["id"], json!("42"));
        assert_eq!(detail["comicInfo"]["creator"]["avatar"]["url"], json!(""));
        assert_eq!(detail["allowDownload"], json!(true));
        let refs = chapter_refs(&detail);
        assert_eq!(refs[0].chapter_id, "a");
        assert_eq!(refs[0].extern_data["token"], json!("t"));
        assert!(normalize_detail(&json!({})).is_err());
    }

    #[test]
    fn comic_without_chapters_becomes_a_single_chapter() {
        let detail = normalize_detail(&json!({ "comicInfo": { "id": "9", "title": "短篇" } }));
        let refs = chapter_refs(&detail.unwrap());
        assert_eq!(refs.len(), 1);
        assert_eq!((refs[0].chapter_id.as_str(), refs[0].order), ("9", 9));
        assert_eq!(refs[0].title, "短篇");
    }

    #[test]
    fn record_merges_chapters_and_keeps_user_overrides() {
        let first = build_record(&save(chapter("b", 2), &["p/1.jpg", "p/2.jpg"]), None, 100);
        let images = stored_chapters(&first)[0]["images"].clone();
        assert_eq!(images[0]["path"], json!("p_1.jpg"));
        assert_eq!(images[0]["id"], json!("1"));
        assert_eq!(images[0]["name"], json!("1.jpg"));
        assert!(images[0]["extern"].get("downloadSkipped").is_none());
        assert_eq!(images[1]["extern"]["downloadSkipped"], json!(true));
        assert_eq!(
            serde_json::from_str::<Value>(first["metadata"].as_str().unwrap()).unwrap(),
            json!([{ "type": "tag", "name": "标签", "value": [{ "name": "热血" }] }])
        );

        let mut existing = first;
        existing["id"] = json!(5);
        existing["titleOverride"] = json!("我的标题");
        let second = build_record(&save(chapter("a", 1), &["1.jpg"]), Some(&existing), 200);
        assert_eq!(second["id"], json!(5));
        assert_eq!(second["title"], json!("我的标题"));
        assert_eq!(second["createdAt"], json!(100));
        let chapters = stored_chapters(&second);
        let ids: Vec<&Value> = chapters.iter().map(|item| &item["logicalKey"]).collect();
        assert_eq!(ids, [&json!("a"), &json!("b")]);
        assert_eq!(chapters[0]["name"], json!("插件章节名"));

        // 重新下载同一章是替换而不是追加。
        let third = build_record(
            &save(chapter("a", 1), &["1.jpg", "2.jpg"]),
            Some(&second),
            300,
        );
        assert_eq!(stored_chapters(&third).len(), 2);

        let (removed, rest) = remove_chapter(&third, "a", 400).unwrap();
        assert_eq!(removed["logicalKey"], json!("a"));
        assert_eq!(stored_chapters(&rest).len(), 1);
        let detail = json_column(&rest, "detailJson").unwrap();
        assert_eq!(detail["eps"].as_array().unwrap().len(), 1);
        assert_eq!(
            detail["extern"]["chapterCatalog"].as_array().unwrap().len(),
            2
        );
        assert!(remove_chapter(&rest, "missing", 400).is_none());
    }

    #[test]
    fn existing_download_reports_stale_catalog() {
        let record = build_record(&save(chapter("a", 1), &["1.jpg"]), None, 1);
        let existing = ExistingDownload::from_detail_json(record["detailJson"].as_str().unwrap());
        let detail = existing.detail.as_ref().unwrap();
        assert!(detail["extern"].get("downloadChapters").is_none());
        assert!(existing.catalog_contains(&chapter("b", 2)));
        assert!(!existing.catalog_contains(&chapter("c", 3)));
        assert!(
            ExistingDownload::from_detail_json("{broken")
                .detail
                .is_none()
        );
    }

    #[test]
    fn chapter_response_prefers_pages_and_separates_colliding_names() {
        let content = ChapterContent::from_response(&json!({
            "data": { "chapter": {
                "epId": 12,
                "docs": [{ "url": "unused" }],
                "pages": [
                    { "url": "https://x/a/1.jpg", "path": "1.jpg", "extern": { "k": 1 } },
                    { "url": "https://x/b/1.jpg", "path": "1.jpg" },
                    { "url": "https://x/c.jpg" },
                ],
            }},
        }));
        assert_eq!(content.ep_id, "12");
        let paths: Vec<&str> = content.pages.iter().map(|page| &*page.path).collect();
        assert_eq!(paths, ["1.jpg", "1-1.jpg", "https://x/c.jpg"]);
        assert_eq!(content.pages[0].extern_data["k"], json!(1));
    }

    #[test]
    fn rows_written_by_the_old_server_stay_readable() {
        let record = json!({ "chapters": json!([{
            "key": "ch1", "title": "一", "order": 1,
            "pages": [{ "index": 0, "url": "u", "path": "1.png", "assetKey": "0-1.png" }],
        }]).to_string() });
        let chapters = stored_chapters(&record);
        assert_eq!(chapters[0]["logicalKey"], json!("ch1"));
        assert_eq!(chapters[0]["images"][0]["path"], json!("0-1.png"));
    }
}
