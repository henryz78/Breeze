//! `DownloadTask`：下载队列任务表，以及「下载记录 + 根目录链接」的原子落库。

use anyhow::{Context, Result};
use rusqlite::Connection;
use serde_json::{Map, Value};

use crate::db::repos;
use crate::db::row::{self, ColumnKind, EntitySpec};
use crate::db::sql;

/// 表与列描述（列顺序 = INSERT 顺序）。
pub const SPEC: EntitySpec = EntitySpec {
    table: "DownloadTask",
    columns: &[
        ("isDownloading", ColumnKind::Bool),
        ("comicId", ColumnKind::Text),
        ("comicName", ColumnKind::Text),
        ("isCompleted", ColumnKind::Bool),
        ("status", ColumnKind::Text),
        ("dbTaskInfoStr", ColumnKind::JsonText),
    ],
};

/// `ComicFolderType.download.name`。
const TYPE_DOWNLOAD: &str = "download";

pub fn get_by_id(handle: i64, id: i64) -> Result<Option<Value>> {
    repos::get_by_id(handle, &SPEC, id)
}

pub fn get_all(handle: i64) -> Result<Vec<Value>> {
    repos::get_all(handle, &SPEC)
}

pub fn list_incomplete(handle: i64) -> Result<Vec<Value>> {
    repos::select_models(
        handle,
        &SPEC,
        "SELECT * FROM \"DownloadTask\" WHERE \"isCompleted\"=0 ORDER BY \"id\"",
        &[],
    )
}

pub fn list_completed(handle: i64) -> Result<Vec<Value>> {
    repos::select_models(
        handle,
        &SPEC,
        "SELECT * FROM \"DownloadTask\" WHERE \"isCompleted\"=1 ORDER BY \"id\"",
        &[],
    )
}

pub fn list_by_comic_id(handle: i64, comic_id: &str) -> Result<Vec<Value>> {
    repos::select_models(
        handle,
        &SPEC,
        "SELECT * FROM \"DownloadTask\" WHERE \"comicId\"=? ORDER BY \"id\"",
        &[Value::from(comic_id)],
    )
}

pub fn count(handle: i64) -> Result<i64> {
    repos::count(handle, "SELECT COUNT(*) AS c FROM \"DownloadTask\"", &[])
}

/// 未完成任务数（`isCompleted = 0`），下载队列长度用。
pub fn count_incomplete(handle: i64) -> Result<i64> {
    repos::count(
        handle,
        "SELECT COUNT(*) AS c FROM \"DownloadTask\" WHERE \"isCompleted\"=0",
        &[],
    )
}

pub fn put(handle: i64, record: &Value) -> Result<i64> {
    repos::put(handle, &SPEC, record)
}

pub fn put_many(handle: i64, records: &[Value]) -> Result<Vec<i64>> {
    repos::put_many(handle, &SPEC, records)
}

pub fn remove_by_id(handle: i64, id: i64) -> Result<u64> {
    repos::delete(handle, SPEC.table, Some("\"id\"=?"), &[Value::from(id)])
}

pub fn remove_by_ids(handle: i64, ids: &[i64]) -> Result<u64> {
    if ids.is_empty() {
        return Ok(0);
    }
    let params = ids.iter().copied().map(Value::from).collect::<Vec<_>>();
    repos::delete(
        handle,
        SPEC.table,
        Some(&format!("\"id\" IN ({})", row::in_placeholders(ids.len()))),
        &params,
    )
}

pub fn remove_all(handle: i64) -> Result<u64> {
    repos::delete(handle, SPEC.table, None, &[])
}

/// 下载记录 + 根目录下载链接同事务提交，返回记录主键。
///
/// 下载完成时两者必须原子落库：记录写成功但链接缺失会让书架看不到这本下载，
/// 链接写成功但记录缺失则是悬空链接。链接已存在且未软删除时不动它
/// （与 `ComicLinkService.addComic` 一致）。
pub fn save_download_record_with_root_link(
    handle: i64,
    record: &Value,
    link_unique_key: &str,
    link_comic_key: &str,
    device_id: &str,
) -> Result<i64> {
    sql::in_transaction(handle, |conn| {
        let record_id = repos::conn_put(conn, &repos::downloads::SPEC, record)?;
        let now = record_updated_at(record)?;
        conn_ensure_link(conn, link_unique_key, link_comic_key, None, device_id, now)?;
        Ok(record_id)
    })
}

/// 下载记录 + 用户选择的目标文件夹链接同事务提交，返回记录主键。
///
/// 与 Dart `saveDownloadRecordWithLinks` 同义：`targets` 非空时只保证这些位置
/// 有链接（`None` 表示根目录）；为空时已有有效链接就不动，否则补根目录链接。
pub fn save_download_record_with_links(
    handle: i64,
    record: &Value,
    comic_key: &str,
    targets: &[Option<String>],
    device_id: &str,
) -> Result<i64> {
    sql::in_transaction(handle, |conn| {
        let record_id = repos::conn_put(conn, &repos::downloads::SPEC, record)?;
        let now = record_updated_at(record)?;
        if targets.is_empty() {
            if conn_active_links(conn, comic_key)?.is_empty() {
                conn_ensure_folder_link(conn, comic_key, None, device_id, now)?;
            }
        } else {
            for target in targets {
                conn_ensure_folder_link(conn, comic_key, target.as_deref(), device_id, now)?;
            }
        }
        Ok(record_id)
    })
}

/// 已有下载改选了别的文件夹：把全部有效链接换成目标位置的一条。
///
/// 没有有效链接，或已经在目标位置时什么都不做；返回是否真的搬了。
pub fn relocate_download_links(
    handle: i64,
    comic_key: &str,
    target: Option<&str>,
    device_id: &str,
) -> Result<bool> {
    sql::in_transaction(handle, |conn| {
        let active = conn_active_links(conn, comic_key)?;
        let Some(first) = active.first() else {
            return Ok(false);
        };
        let current = first
            .get("folderSyncId")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if current == target.unwrap_or_default() {
            return Ok(false);
        }
        let now = row::now_millis();
        conn_tombstone_links(conn, active, device_id, now)?;
        conn_ensure_folder_link(conn, comic_key, target, device_id, now)?;
        Ok(true)
    })
}

/// 删除整本下载：移除记录并给全部下载链接打墓碑（同步需要墓碑）。
pub fn remove_download_record_with_links(
    handle: i64,
    comic_key: &str,
    device_id: &str,
) -> Result<bool> {
    sql::in_transaction(handle, |conn| {
        let removed = repos::conn_execute(
            conn,
            "DELETE FROM \"UnifiedComicDownload\" WHERE \"uniqueKey\"=?",
            &[Value::from(comic_key)],
        )?;
        let active = conn_active_links(conn, comic_key)?;
        conn_tombstone_links(conn, active, device_id, row::now_millis())?;
        Ok(removed > 0)
    })
}

fn record_updated_at(record: &Value) -> Result<i64> {
    Ok(record
        .get("updatedAt")
        .map(|value| row::to_db_value(value, ColumnKind::Date))
        .transpose()?
        .and_then(|value| value.as_i64())
        .unwrap_or_else(row::now_millis))
}

fn conn_active_links(conn: &Connection, comic_key: &str) -> Result<Vec<Map<String, Value>>> {
    repos::conn_rows(
        conn,
        "SELECT * FROM \"ComicLink\" WHERE \"typeData\"=? AND \"deletedAt\" IS NULL \
         AND \"comicUniqueKey\"=? ORDER BY \"createdAt\" ASC, \"id\" ASC",
        &[Value::from(TYPE_DOWNLOAD), Value::from(comic_key)],
    )
}

fn conn_tombstone_links(
    conn: &Connection,
    links: Vec<Map<String, Value>>,
    device_id: &str,
    now: i64,
) -> Result<()> {
    for mut link in links {
        let vector = repos::bump_version_vector(link.get("versionVectorJson"), device_id);
        link.insert("deletedAt".to_string(), Value::from(now));
        link.insert("updatedAt".to_string(), Value::from(now));
        link.insert("versionVectorJson".to_string(), Value::from(vector));
        repos::conn_put(conn, &repos::links::SPEC, &Value::Object(link))?;
    }
    Ok(())
}

fn conn_ensure_folder_link(
    conn: &Connection,
    comic_key: &str,
    folder_sync_id: Option<&str>,
    device_id: &str,
    now: i64,
) -> Result<()> {
    let folder = folder_sync_id.filter(|id| !id.is_empty());
    let unique_key = format!("{comic_key}|{}|{TYPE_DOWNLOAD}", folder.unwrap_or_default());
    conn_ensure_link(conn, &unique_key, comic_key, folder, device_id, now)
}

/// 创建链接；已有墓碑时复活（重置创建时间并推进版本向量），有效链接不动。
fn conn_ensure_link(
    conn: &Connection,
    unique_key: &str,
    comic_key: &str,
    folder_sync_id: Option<&str>,
    device_id: &str,
    now: i64,
) -> Result<()> {
    let existing = repos::conn_rows(
        conn,
        "SELECT * FROM \"ComicLink\" WHERE \"uniqueKey\"=? LIMIT 1",
        &[Value::from(unique_key)],
    )?
    .into_iter()
    .next();

    match existing {
        None => {
            let mut version = Map::new();
            version.insert(device_id.to_string(), Value::from(1));
            repos::conn_execute(
                conn,
                &repos::links::SPEC.insert_sql(),
                &[
                    Value::from(unique_key),
                    Value::from(TYPE_DOWNLOAD),
                    Value::Object(version),
                    Value::Null,
                    Value::from(now),
                    Value::from(now),
                    Value::from(comic_key),
                    folder_sync_id.map_or(Value::Null, Value::from),
                ],
            )
            .context("insert download shelf link")?;
        }
        Some(mut link) => {
            if link.get("deletedAt").is_some_and(|value| !value.is_null()) {
                let vector = repos::bump_version_vector(link.get("versionVectorJson"), device_id);
                link.insert("deletedAt".to_string(), Value::Null);
                link.insert("createdAt".to_string(), Value::from(now));
                link.insert("updatedAt".to_string(), Value::from(now));
                link.insert("versionVectorJson".to_string(), Value::from(vector));
                repos::conn_put(conn, &repos::links::SPEC, &Value::Object(link))?;
            }
        }
    }
    Ok(())
}
