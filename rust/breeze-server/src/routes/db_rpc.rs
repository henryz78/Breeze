//! 数据库 RPC：把 `breeze_core::db::repos` 按函数名暴露给 Web 端。
//!
//! App 的数据库业务全部在 `breeze_core::db::repos`，Dart 侧只有薄包装；这里让
//! 浏览器调用同一批函数，因此 Web 与原生的书架 / 历史 / 追更 / 备份等行为
//! 由同一份代码决定，不需要另写一套近似实现。
//!
//! - 只开放 [`super::db_rpc_table`] 里生成的仓库函数，不开放裸 SQL、连接
//!   开关与任何服务器本地路径；
//! - `handle = 0` 代表主连接，事务句柄只能来自 `db_begin`；
//! - 浏览器随时可能断线，事务空闲超过 [`TX_IDLE_TIMEOUT`] 会被自动回滚，
//!   避免写锁一直占着。

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use breeze_core::db::sql;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::db_rpc_table;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// 事务允许的最长空闲时间。
const TX_IDLE_TIMEOUT: Duration = Duration::from_secs(15);

/// 客户端里代表主连接的句柄。
const MAIN_HANDLE: i64 = 0;

/// `POST /api/v1/db/{name}` 的请求体。
#[derive(Debug, Deserialize)]
pub struct RpcRequest {
    #[serde(default)]
    pub handle: i64,
    #[serde(default)]
    pub args: Map<String, Value>,
}

/// 按名取参。
pub(super) struct RpcArgs(Map<String, Value>);

impl RpcArgs {
    pub(super) fn take<T: DeserializeOwned>(&mut self, name: &str) -> Result<T> {
        let value = self.0.remove(name).unwrap_or(Value::Null);
        serde_json::from_value(value)
            .map_err(|error| InvalidArgument(format!("invalid argument `{name}`: {error}")).into())
    }
}

/// 参数缺失或类型不对：属于调用方的错误，返回 400。
#[derive(Debug)]
struct InvalidArgument(String);

impl std::fmt::Display for InvalidArgument {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for InvalidArgument {}

/// 返回值：仓库函数大多直接返回模型 JSON 文本，原样透传避免二次转义。
#[derive(Debug, PartialEq)]
pub enum RpcOutput {
    /// `String` / `Option<String>` 的非空值。
    Text(String),
    /// 数字、列表等，编码为 JSON。
    Json(Value),
    /// `()` 或 `None`。
    Empty,
}

impl RpcOutput {
    pub(super) fn text(value: String) -> Self {
        Self::Text(value)
    }

    pub(super) fn optional_text(value: Option<String>) -> Self {
        value.map_or(Self::Empty, Self::Text)
    }

    pub(super) fn json(value: impl Serialize) -> Result<Self> {
        Ok(Self::Json(serde_json::to_value(value)?))
    }
}

impl IntoResponse for RpcOutput {
    fn into_response(self) -> Response {
        match self {
            Self::Text(text) => (
                [(header::CONTENT_TYPE, "application/json; charset=utf-8")],
                text,
            )
                .into_response(),
            Self::Json(value) => Json(value).into_response(),
            Self::Empty => StatusCode::NO_CONTENT.into_response(),
        }
    }
}

/// 由客户端开启、尚未结束的事务。
#[derive(Clone, Debug, Default)]
pub struct RpcTransactions {
    active: Arc<Mutex<HashMap<i64, Instant>>>,
}

impl RpcTransactions {
    fn lock(&self) -> Result<MutexGuard<'_, HashMap<i64, Instant>>> {
        self.active
            .lock()
            .map_err(|_| anyhow!("transaction registry lock poisoned"))
    }

    /// 登记新事务，并启动空闲回收。
    fn register(&self, tx: i64, idle_timeout: Duration) -> Result<()> {
        self.lock()?.insert(tx, Instant::now());
        let transactions = self.clone();
        tokio::spawn(async move {
            loop {
                let deadline = {
                    let Ok(active) = transactions.lock() else {
                        return;
                    };
                    let Some(last_used) = active.get(&tx) else {
                        return;
                    };
                    *last_used + idle_timeout
                };
                if deadline > Instant::now() {
                    tokio::time::sleep_until(deadline.into()).await;
                    continue;
                }
                if transactions.finish(tx).is_ok() {
                    tracing::warn!("database transaction {tx} timed out, rolling back");
                    let _ = tokio::task::spawn_blocking(move || sql::rollback(tx)).await;
                }
                return;
            }
        });
        Ok(())
    }

    /// 确认句柄确实是客户端开启的事务，并刷新空闲计时。
    fn touch(&self, tx: i64) -> Result<()> {
        match self.lock()?.get_mut(&tx) {
            Some(last_used) => {
                *last_used = Instant::now();
                Ok(())
            }
            None => bail!("unknown or expired transaction {tx}"),
        }
    }

    /// 取走一个事务；之后空闲回收不会再处理它。
    fn finish(&self, tx: i64) -> Result<()> {
        match self.lock()?.remove(&tx) {
            Some(_) => Ok(()),
            None => bail!("unknown or expired transaction {tx}"),
        }
    }
}

/// `POST /api/v1/db/{name}`
pub async fn call(
    State(state): State<AppState>,
    Path(name): Path<String>,
    Json(request): Json<RpcRequest>,
) -> ApiResult<RpcOutput> {
    let main = state.db.handle();
    let transactions = state.db_transactions.clone();
    let mut args = RpcArgs(request.args);

    match name.as_str() {
        "db_begin" => {
            let write: bool = args.take("write").map_err(invalid)?;
            let tx = blocking(move || sql::begin(main, write)).await?;
            transactions.register(tx, TX_IDLE_TIMEOUT)?;
            return Ok(RpcOutput::json(tx)?);
        }
        "db_commit" => {
            let tx = request.handle;
            transactions.finish(tx).map_err(conflict)?;
            blocking(move || sql::commit(tx)).await?;
            return Ok(RpcOutput::Empty);
        }
        "db_rollback" => {
            let tx = request.handle;
            // 已被空闲回收的事务本来就已经回滚，重复回滚不算错误。
            if transactions.finish(tx).is_ok() {
                blocking(move || sql::rollback(tx)).await?;
            }
            return Ok(RpcOutput::Empty);
        }
        _ => {}
    }

    if !db_rpc_table::FUNCTIONS.contains(&name.as_str()) {
        return Err(ApiError::not_found(format!(
            "unknown database function: {name}"
        )));
    }
    let handle = if request.handle == MAIN_HANDLE {
        main
    } else {
        transactions.touch(request.handle).map_err(conflict)?;
        request.handle
    };
    blocking(move || db_rpc_table::dispatch(&name, handle, &mut args))
        .await
        .map_err(|error| {
            if error.is::<InvalidArgument>() {
                invalid(error)
            } else {
                error.into()
            }
        })
}

/// 阻塞的 SQLite 调用放到 blocking 线程池，不占住 async worker。
async fn blocking<T: Send + 'static>(
    task: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(task)
        .await
        .context("database blocking task failed")?
}

fn invalid(error: anyhow::Error) -> ApiError {
    ApiError::bad_request(format!("{error:#}"))
}

fn conflict(error: anyhow::Error) -> ApiError {
    ApiError::conflict(format!("{error:#}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn idle_transactions_are_rolled_back() {
        let (db, path) = crate::test_support::temp_db("db_rpc_idle");
        let transactions = RpcTransactions::default();
        let tx = sql::begin(db.handle(), true).unwrap();
        transactions
            .register(tx, Duration::from_millis(50))
            .unwrap();
        assert!(transactions.touch(tx).is_ok());

        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(transactions.touch(tx).is_err());
        assert!(sql::get(tx).is_err(), "超时事务的连接应当已经归还");
        // 写锁已释放：可以立刻再开写事务。
        let next = sql::begin(db.handle(), true).unwrap();
        sql::rollback(next).unwrap();

        db.close().unwrap();
        let _ = std::fs::remove_file(path);
    }
}
