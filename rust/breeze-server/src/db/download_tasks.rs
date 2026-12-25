//! 下载队列表 `DownloadTask` 的状态迁移。
//!
//! 这张表由服务端 worker 与各端 App 共同读写，因此每次迁移都是带条件的单条
//! SQL：条件不成立（任务已被取消 / 删除）时返回 `false`，不会把旧状态写回去。

use anyhow::Result;
use breeze_core::db::repos;
use serde_json::{Value, json};

use crate::db::Db;
use crate::download_model::TaskPayload;

pub const TABLE: &str = "DownloadTask";

/// 从 payload 里取 `stateCode`；payload 损坏时为空串。
const STATE_CODE: &str = "COALESCE(CASE WHEN json_valid(\"dbTaskInfoStr\") \
     THEN json_extract(\"dbTaskInfoStr\", '$.stateCode') END, '')";

/// 一行任务。
#[derive(Clone, Debug)]
pub struct TaskRow {
    pub id: i64,
    pub comic_id: String,
    pub is_completed: bool,
    pub is_downloading: bool,
    /// 损坏或缺失时为空。
    pub payload: Option<TaskPayload>,
}

impl TaskRow {
    fn from_model(row: &Value) -> Self {
        let flag = |key: &str| match row.get(key) {
            Some(Value::Bool(flag)) => *flag,
            Some(Value::Number(number)) => number.as_i64() != Some(0),
            _ => false,
        };
        Self {
            id: row["id"].as_i64().unwrap_or_default(),
            comic_id: row["comicId"].as_str().unwrap_or_default().to_string(),
            is_completed: flag("isCompleted"),
            is_downloading: flag("isDownloading"),
            payload: row["dbTaskInfoStr"]
                .as_str()
                .and_then(|raw| serde_json::from_str(raw).ok()),
        }
    }

    pub fn is_failed(&self) -> bool {
        self.payload
            .as_ref()
            .is_some_and(|payload| payload.state_code == "failed")
    }

    /// 排队中或下载中。
    pub fn is_active(&self) -> bool {
        !self.is_completed && !self.is_failed()
    }
}

fn select(db: &Db, condition: &str, params: &[Value]) -> Result<Vec<TaskRow>> {
    let rows = db.rows(
        &format!("SELECT * FROM \"{TABLE}\" WHERE {condition}"),
        params,
    )?;
    Ok(rows.iter().map(TaskRow::from_model).collect())
}

pub fn list(db: &Db) -> Result<Vec<TaskRow>> {
    select(db, "1=1 ORDER BY \"id\"", &[])
}

pub fn list_of_comic(db: &Db, source: &str, comic_id: &str) -> Result<Vec<TaskRow>> {
    let mut rows = select(
        db,
        "\"comicId\" = ? ORDER BY \"id\"",
        &[Value::from(comic_id)],
    )?;
    rows.retain(|row| {
        row.payload
            .as_ref()
            .is_some_and(|payload| payload.from == source)
    });
    Ok(rows)
}

pub fn get(db: &Db, id: i64) -> Result<Option<TaskRow>> {
    Ok(select(db, "\"id\" = ?", &[json!(id)])?.into_iter().next())
}

/// 队首：最早入队、未失败、没在下载的任务。
pub fn next_runnable(db: &Db) -> Result<Option<TaskRow>> {
    let condition = format!(
        "\"isCompleted\" = 0 AND \"isDownloading\" = 0 AND {STATE_CODE} <> 'failed' \
         ORDER BY \"id\" LIMIT 1"
    );
    Ok(select(db, &condition, &[])?.into_iter().next())
}

/// 单事务批量入队。
pub fn insert_queued(db: &Db, payloads: &[TaskPayload], status: &str) -> Result<()> {
    if payloads.is_empty() {
        return Ok(());
    }
    let records: Vec<Value> = payloads
        .iter()
        .map(|payload| {
            json!({
                "comicId": payload.comic_id,
                "comicName": payload.comic_name,
                "isCompleted": false,
                "isDownloading": false,
                "status": status,
                "dbTaskInfoStr": encode(payload),
            })
        })
        .collect();
    repos::download_tasks::put_many(db.handle(), &records)?;
    Ok(())
}

/// 任务是否仍在由 worker 执行（没有被取消 / 删除）。
pub fn is_running(db: &Db, id: i64) -> Result<bool> {
    Ok(db
        .row(
            &format!(
                "SELECT 1 AS \"ok\" FROM \"{TABLE}\" \
                 WHERE \"id\" = ? AND \"isCompleted\" = 0 AND \"isDownloading\" = 1"
            ),
            &[json!(id)],
        )?
        .is_some())
}

/// 排队 → 下载中。
pub fn claim(db: &Db, id: i64, payload: &TaskPayload, status: &str) -> Result<bool> {
    transition(
        db,
        id,
        payload,
        status,
        "\"isDownloading\" = 1",
        "\"isCompleted\" = 0 AND \"isDownloading\" = 0",
    )
}

/// 下载中的进度检查点。
pub fn checkpoint(db: &Db, id: i64, payload: &TaskPayload, status: &str) -> Result<bool> {
    transition(db, id, payload, status, "\"isDownloading\" = 1", RUNNING)
}

pub fn complete(db: &Db, id: i64, payload: &TaskPayload, status: &str) -> Result<bool> {
    let set = "\"isDownloading\" = 0, \"isCompleted\" = 1";
    transition(db, id, payload, status, set, RUNNING)
}

pub fn fail(db: &Db, id: i64, payload: &TaskPayload, status: &str) -> Result<bool> {
    transition(db, id, payload, status, "\"isDownloading\" = 0", RUNNING)
}

/// 已结束（失败 / 完成）的任务重新排队。
pub fn requeue(db: &Db, id: i64, payload: &TaskPayload, status: &str) -> Result<bool> {
    transition(
        db,
        id,
        payload,
        status,
        "\"isCompleted\" = 0",
        "\"isDownloading\" = 0",
    )
}

const RUNNING: &str = "\"isCompleted\" = 0 AND \"isDownloading\" = 1";

fn transition(
    db: &Db,
    id: i64,
    payload: &TaskPayload,
    status: &str,
    set: &str,
    guard: &str,
) -> Result<bool> {
    let changes = db.execute(
        &format!(
            "UPDATE \"{TABLE}\" SET \"status\" = ?, \"dbTaskInfoStr\" = ?, {set} \
             WHERE \"id\" = ? AND {guard}"
        ),
        &[json!(status), json!(encode(payload)), json!(id)],
    )?;
    Ok(changes > 0)
}

/// 标记取消：worker 看到后停止下载、清理文件并删除记录。
pub fn mark_cancelling(db: &Db, id: i64, status: &str) -> Result<bool> {
    let changes = db.execute(
        &format!(
            "UPDATE \"{TABLE}\" SET \"status\" = ?, \"isDownloading\" = 0, \"isCompleted\" = 1 \
             WHERE \"id\" = ? AND {RUNNING}"
        ),
        &[json!(status), json!(id)],
    )?;
    Ok(changes > 0)
}

/// 删除没在下载的任务；下载中的返回 `false`。
pub fn remove_idle(db: &Db, id: i64) -> Result<bool> {
    let changes = db.execute(
        &format!("DELETE FROM \"{TABLE}\" WHERE \"id\" = ? AND \"isDownloading\" = 0"),
        &[json!(id)],
    )?;
    Ok(changes > 0)
}

pub fn remove(db: &Db, id: i64) -> Result<()> {
    repos::download_tasks::remove_by_id(db.handle(), id)?;
    Ok(())
}

/// 清掉已完成任务的历史记录（不影响已下载的文件）。
pub fn clear_completed(db: &Db) -> Result<()> {
    db.execute(
        &format!(
            "DELETE FROM \"{TABLE}\" WHERE \"isCompleted\" = 1 AND {STATE_CODE} = 'completed'"
        ),
        &[],
    )?;
    Ok(())
}

/// 上次退出时没收尾的任务：下载中断的，以及标记了取消但还没清理的。
pub fn list_interrupted(db: &Db) -> Result<(Vec<TaskRow>, Vec<TaskRow>)> {
    let interrupted = select(db, RUNNING, &[])?;
    let cancelled = select(
        db,
        &format!("\"isCompleted\" = 1 AND {STATE_CODE} <> 'completed'"),
        &[],
    )?;
    Ok((interrupted, cancelled))
}

/// 中断的任务放回队列，保留已下载进度。
pub fn resume(db: &Db, id: i64, payload: &TaskPayload) -> Result<()> {
    db.execute(
        &format!(
            "UPDATE \"{TABLE}\" SET \"isDownloading\" = 0, \"dbTaskInfoStr\" = ? WHERE \"id\" = ?"
        ),
        &[json!(encode(payload)), json!(id)],
    )?;
    Ok(())
}

fn encode(payload: &TaskPayload) -> String {
    // 只含字符串、整数与 JSON 值，序列化不会失败。
    serde_json::to_string(payload).unwrap_or_default()
}

/// 下载文件夹路径（`/a/b`）对应的 `syncId`；不存在或已删除时为空。
pub fn folder_sync_id(db: &Db, path: &str) -> Result<Option<String>> {
    let mut parent = String::new();
    for name in path.split('/').filter(|name| !name.is_empty()) {
        let key = format!("{parent}|{name}|download");
        let Some(folder) = repos::folders::get_by_unique_key(db.handle(), &key)? else {
            return Ok(None);
        };
        if !folder["deletedAt"].is_null() {
            return Ok(None);
        }
        parent = folder["syncId"].as_str().unwrap_or_default().to_string();
    }
    Ok((!parent.is_empty()).then_some(parent))
}
