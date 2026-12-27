//! 口味：用户说过的长期偏好，加上从收藏和阅读记录里统计出来的喜好。

use std::collections::{HashMap, HashSet};

use anyhow::Result;
use breeze_core::db::{plugin_config, repos};
use serde_json::{Value, json};

use crate::db::Db;
use crate::services::ai_find::{ShownComic, array_of, clip, name_of, tags_of, text_of};

/// 与客户端的 `AiTaste` 一致：借用插件配置表，会随备份导出。
const CONFIG: &str = "breeze.ai_taste";
const NOTES_KEY: &str = "notes";
const MAX_NOTES: usize = 1000;
/// 少于这么多部时看不出口味。
const MIN_COMICS: usize = 3;

/// 用户的长期偏好，每行一条；用户可以自己改。
pub fn notes(db: &Db) -> Result<String> {
    let notes = plugin_config::load_value(db.handle(), CONFIG, NOTES_KEY, "")?;
    Ok(clip(notes.as_str().unwrap_or_default().trim(), MAX_NOTES))
}

/// 记下一条偏好；已经有了或放不下时返回 `false`。
pub fn remember(db: &Db, note: &str) -> Result<bool> {
    let note = clip(note.trim(), 100).replace('\n', " ");
    let notes = notes(db)?;
    let length = notes.chars().count() + note.chars().count();
    if note.is_empty() || notes.contains(&note) || length >= MAX_NOTES {
        return Ok(false);
    }
    let notes = format!("{notes}\n{note}");
    let value = json!(notes.trim()).to_string();
    plugin_config::save_value(db.handle(), CONFIG, NOTES_KEY, &value)?;
    Ok(true)
}

/// 收藏和看过的漫画，以及从中统计出的标签和作者；`sources` 是漫画源的编号和名称。
pub fn reading(db: &Db, sources: &[(String, String)]) -> Result<(Value, Vec<ShownComic>)> {
    let favorites = repos::favorites::list_active(db.handle())?;
    let histories = repos::histories::list_active(db.handle(), false, None, None)?;
    let mut seen = HashSet::new();
    let mut known = Vec::new();
    let mut tags = HashMap::new();
    let mut authors = HashMap::new();
    let mut comics = Vec::new();
    // 收藏按新到旧，与历史一致；收藏过的权重更高。
    let favorites = favorites.iter().rev().map(|comic| (comic, 2));
    for (comic, weight) in favorites.chain(histories.iter().map(|comic| (comic, 1))) {
        let source = text_of(comic.get("source")).to_string();
        let id = text_of(comic.get("comicId")).to_string();
        if !seen.insert(format!("{source}:{id}")) {
            continue;
        }
        let source_name = sources
            .iter()
            .find(|(uuid, _)| *uuid == source)
            .map(|(_, name)| name);
        known.push(ShownComic { source, id });
        // 点开就退出的不算喜欢。
        let number = |key: &str| comic.get(key).and_then(Value::as_i64).unwrap_or(0);
        if weight == 1 && number("chapterOrder") <= 1 && number("pageIndex") <= 2 {
            continue;
        }
        // 这一列存的是 JSON 文本。
        let text = text_of(comic.get("metadata"));
        let metadata: Value = serde_json::from_str(text).unwrap_or_default();
        let info = json!({ "metadata": metadata });
        let own_tags = tags_of(&info);
        for tag in &own_tags {
            *tags.entry(tag.clone()).or_insert(0) += weight;
        }
        for author in authors_of(&info) {
            *authors.entry(author).or_insert(0) += weight;
        }
        let title = clip(text_of(comic.get("title")), 60);
        comics.push(json!({
            "title": title,
            "favorite": weight == 2,
            "source": source_name,
            "tags": own_tags.iter().take(6).collect::<Vec<_>>(),
        }));
    }
    if comics.len() < MIN_COMICS {
        let note = "收藏和看过的漫画太少，看不出口味";
        return Ok((json!({ "note": note, "comics": comics }), known));
    }
    let count = comics.len();
    comics.truncate(30);
    let profile = json!({
        "count": count,
        "tags": top(tags, 30),
        "authors": top(authors, 10),
        "comics": comics,
    });
    Ok((profile, known))
}

fn authors_of(info: &Value) -> Vec<String> {
    array_of(info.get("metadata"))
        .iter()
        .filter(|entry| {
            let kind = text_of(entry.get("type"));
            kind.contains("author") || kind.contains("artist")
        })
        .flat_map(|entry| array_of(entry.get("value")))
        .map(|value| name_of(value).trim().to_string())
        .filter(|name| !name.is_empty() && name != "N/A")
        .collect()
}

/// 出现最多的几个，写成「名称×次数」。
fn top(counts: HashMap<String, i32>, limit: usize) -> Vec<String> {
    let mut counts: Vec<(String, i32)> = counts.into_iter().collect();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
        .into_iter()
        .take(limit)
        .map(|(name, count)| format!("{name}×{count}"))
        .collect()
}
