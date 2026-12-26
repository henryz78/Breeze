//! 已下载漫画的读取（`UnifiedComicDownload`）。
//!
//! 行格式与 App 完全一致，写入见 [`crate::services::download_worker`]，
//! 章节 id 的解析规则见 [`crate::download_model`]。

use anyhow::Result;
use serde::Serialize;
use serde_json::{Value, json};

use crate::db::Db;
use crate::download_model::{Chapter, stored_chapters, text};

pub const TABLE: &str = "UnifiedComicDownload";

/// 章节里的一页。
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PageRecord {
    /// 页序号，从 0 开始。
    pub index: u32,
    pub name: String,
    /// 图片原始地址。
    pub url: String,
    /// 落盘文件名（计算资产路径用）。
    pub path: String,
}

/// 一个已下载章节。
#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterRecord {
    #[serde(flatten)]
    pub chapter: Chapter,
    pub pages: Vec<PageRecord>,
    /// 数据库里的原始记录，导出时原样写回。
    #[serde(skip)]
    pub stored: Value,
}

impl ChapterRecord {
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    pub fn from_stored(stored: &Value) -> Self {
        Self {
            chapter: Chapter::from_stored(stored),
            stored: stored.clone(),
            pages: stored["images"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
                .map(|(index, image)| PageRecord {
                    index: index as u32,
                    name: text(image.get("name")),
                    url: text(image.get("url")),
                    path: text(image.get("path")),
                })
                .collect(),
        }
    }
}

/// 一本已下载漫画。
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ComicRecord {
    pub source: String,
    pub comic_id: String,
    pub title: String,
    pub description: String,
    pub cover: Value,
    pub creator: Value,
    pub title_meta: Value,
    pub metadata: Value,
    pub total_views: i64,
    pub total_likes: i64,
    pub total_comments: i64,
    pub is_favourite: bool,
    pub is_liked: bool,
    pub allow_comment: bool,
    pub allow_like: bool,
    pub allow_favorite: bool,
    pub allow_download: bool,
    pub chapters: Vec<ChapterRecord>,
    pub detail: Value,
    pub storage_root: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub downloaded_at: i64,
}

impl ComicRecord {
    pub fn total_pages(&self) -> usize {
        self.chapters.iter().map(ChapterRecord::page_count).sum()
    }
}

/// `uniqueKey` 与 Dart 侧 `buildDownloadTaskKey` 一致：`"{source}:{comicId}"`。
pub fn unique_key(source: &str, comic_id: &str) -> String {
    format!("{}:{}", source.trim(), comic_id.trim())
}

/// 列表（不带 `chapters` / `detailJson` 大字段）。
///
/// 返回的行保留字段名（camelCase），并补一个 `chapterCount` / `pageCount`
/// 便于书架直接显示，不必再拉详情。
pub fn list_light(db: &Db, limit: usize, offset: usize) -> Result<Vec<Value>> {
    let rows = db.rows(
        &format!(
            "SELECT \"id\",\"uniqueKey\",\"source\",\"comicId\",\"title\",\"description\",\
             \"storageRoot\",\"createdAt\",\"updatedAt\",\"downloadedAt\",\"totalViews\",\
             \"totalLikes\",\"totalComments\",\"isFavourite\",\"isLiked\",\"allowComment\",\
             \"allowLike\",\"allowFavorite\",\"allowDownload\",\"cover\",\"creator\",\
             \"titleMeta\",\"metadata\",\"chapters\" \
             FROM \"{TABLE}\" WHERE \"deleted\" = 0 \
             ORDER BY \"downloadedAt\" DESC, \"id\" DESC LIMIT ? OFFSET ?"
        ),
        &[json!(limit as i64), json!(offset as i64)],
    )?;
    Ok(rows
        .into_iter()
        .map(|mut row| {
            let chapters = chapters_of(&row);
            let chapter_count = chapters.len();
            let page_count: usize = chapters.iter().map(ChapterRecord::page_count).sum();
            if let Some(map) = row.as_object_mut() {
                map.remove("chapters");
                map.insert("chapterCount".to_string(), json!(chapter_count));
                map.insert("pageCount".to_string(), json!(page_count));
            }
            row
        })
        .collect())
}

/// 按 source + comicId 读一本（含章节与详情）。
pub fn get(db: &Db, source: &str, comic_id: &str) -> Result<Option<ComicRecord>> {
    let Some(row) = db.row(
        &format!("SELECT * FROM \"{TABLE}\" WHERE \"uniqueKey\" = ? AND \"deleted\" = 0"),
        &[Value::String(unique_key(source, comic_id))],
    )?
    else {
        return Ok(None);
    };
    Ok(Some(record_from_row(row)?))
}

/// 单章（含分页与资产路径）。
pub fn get_chapter(
    db: &Db,
    source: &str,
    comic_id: &str,
    chapter_key: &str,
) -> Result<Option<(ComicRecord, ChapterRecord)>> {
    let Some(record) = get(db, source, comic_id)? else {
        return Ok(None);
    };
    let Some(chapter) = record
        .chapters
        .iter()
        .find(|record| record.chapter.matches(chapter_key))
        .cloned()
    else {
        return Ok(None);
    };
    Ok(Some((record, chapter)))
}

fn record_from_row(row: Value) -> Result<ComicRecord> {
    let text = |key: &str| -> String {
        row.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    let number = |key: &str| -> i64 { row.get(key).and_then(Value::as_i64).unwrap_or_default() };
    let flag = |key: &str| -> bool { number(key) != 0 };
    let json_value = |key: &str| -> Value {
        row.get(key)
            .and_then(Value::as_str)
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .unwrap_or(Value::Null)
    };

    Ok(ComicRecord {
        source: text("source"),
        comic_id: text("comicId"),
        title: text("title"),
        description: text("description"),
        cover: json_value("cover"),
        creator: json_value("creator"),
        title_meta: json_value("titleMeta"),
        metadata: json_value("metadata"),
        total_views: number("totalViews"),
        total_likes: number("totalLikes"),
        total_comments: number("totalComments"),
        is_favourite: flag("isFavourite"),
        is_liked: flag("isLiked"),
        allow_comment: flag("allowComment"),
        allow_like: flag("allowLike"),
        allow_favorite: flag("allowFavorite"),
        allow_download: flag("allowDownload"),
        chapters: chapters_of(&row),
        detail: json_value("detailJson"),
        storage_root: text("storageRoot"),
        created_at: number("createdAt"),
        updated_at: number("updatedAt"),
        downloaded_at: number("downloadedAt"),
    })
}

fn chapters_of(row: &Value) -> Vec<ChapterRecord> {
    stored_chapters(row)
        .iter()
        .map(ChapterRecord::from_stored)
        .collect()
}

#[cfg(test)]
mod tests {
    use breeze_core::db::repos;

    use super::*;
    use crate::test_support::temp_db;

    #[test]
    fn reads_rows_in_the_app_format() {
        let (db, path) = temp_db("downloads_read");
        repos::downloads::put(
            db.handle(),
            &json!({
                "uniqueKey": "bika:comic-1",
                "source": "bika",
                "comicId": "comic-1",
                "title": "Comic One",
                "description": "",
                "storageRoot": "",
                "cover": "{}",
                "creator": "{}",
                "titleMeta": "[]",
                "metadata": "[]",
                "chapters": json!([{
                    "id": "dir-1", "name": "Chapter 1", "order": 1,
                    "logicalKey": "ch-1", "taskChapterId": "req-1",
                    "storageChapterId": "dir-1",
                    "images": [{ "id": "1", "name": "1.webp", "path": "1.webp", "url": "u" }],
                }]).to_string(),
                "detailJson": "{}",
            }),
        )
        .unwrap();

        let loaded = get(&db, "bika", "comic-1").unwrap().unwrap();
        assert_eq!(loaded.title, "Comic One");
        assert_eq!(loaded.total_pages(), 1);

        for key in ["ch-1", "req-1", "1"] {
            let (_, chapter) = get_chapter(&db, "bika", "comic-1", key).unwrap().unwrap();
            assert_eq!(chapter.chapter.storage_id, "dir-1");
            assert_eq!(chapter.pages[0].path, "1.webp");
        }

        let light = list_light(&db, 10, 0).unwrap();
        assert_eq!(light[0]["chapterCount"], json!(1));
        assert_eq!(light[0]["pageCount"], json!(1));
        assert!(light[0].get("chapters").is_none());

        db.close().unwrap();
        let _ = std::fs::remove_file(path);
    }
}
