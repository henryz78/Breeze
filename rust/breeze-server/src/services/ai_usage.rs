//! AI 用量：按小时记录模型调用次数与 token 数，管理页面按用户的时区合并成每天。

use std::sync::{Mutex, PoisonError};

use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::plugins::now_millis;
use crate::db::{Db, settings};

const KEY: &str = "server.ai_usage";
const HOUR: i64 = 60 * 60 * 1000;
const KEEP: i64 = 30 * 24 * HOUR;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HourUsage {
    /// 这个小时开始的毫秒时间戳。
    pub hour: i64,
    pub calls: u64,
    pub failures: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// 最近 30 天的用量，从旧到新；没有调用的小时不出现。
pub fn recent(db: &Db) -> Result<Vec<HourUsage>> {
    let since = now_millis() - KEEP;
    let mut hours: Vec<HourUsage> = match settings::load(db, KEY)? {
        Some(value) => serde_json::from_value(value)?,
        None => Vec::new(),
    };
    hours.retain(|usage| usage.hour > since);
    Ok(hours)
}

/// 记一次模型调用；`response` 是模型的响应，失败时为 `None`。记不下来不影响使用。
pub fn record(db: &Db, response: Option<&Value>) {
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(error) = add(db, response) {
        tracing::warn!("failed to record AI usage: {error:#}");
    }
}

fn add(db: &Db, response: Option<&Value>) -> Result<()> {
    let mut hours = recent(db)?;
    let hour = now_millis() / HOUR * HOUR;
    if hours.last().is_none_or(|usage| usage.hour != hour) {
        hours.push(HourUsage {
            hour,
            ..HourUsage::default()
        });
    }
    if let Some(usage) = hours.last_mut() {
        usage.calls += 1;
        match response {
            Some(response) => {
                let tokens = |name: &str| response["usage"][name].as_u64().unwrap_or(0);
                usage.input_tokens += tokens("prompt_tokens");
                usage.output_tokens += tokens("completion_tokens");
            }
            None => usage.failures += 1,
        }
    }
    settings::save(db, KEY, &json!(hours))
}
