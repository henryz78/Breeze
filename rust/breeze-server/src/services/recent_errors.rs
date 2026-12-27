//! 最近的错误：从日志里收集警告和错误，给管理页面看；只在内存里，重启后清空。

use std::collections::VecDeque;
use std::fmt::{Debug, Write};
use std::sync::{Mutex, PoisonError};

use serde::Serialize;
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;

use crate::db::plugins::now_millis;

const MAX_ERRORS: usize = 50;
const MAX_LENGTH: usize = 300;
/// 每个 5xx 响应、插件自己打印的日志：真正的原因另有一条，这些只会占位置。
const IGNORED_TARGETS: [&str; 2] = ["tower_http", "rquickjs_playground::web_runtime"];

static ERRORS: Mutex<VecDeque<RecentError>> = Mutex::new(VecDeque::new());

#[derive(Clone, Debug, Serialize)]
pub struct RecentError {
    /// 最后一次发生的毫秒时间戳。
    pub at: i64,
    pub message: String,
    /// 发生了几次。
    pub count: u64,
}

/// 接在日志上的收集器。
pub struct RecentErrors;

impl<S: Subscriber> Layer<S> for RecentErrors {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        let target = metadata.target();
        let ignored = IGNORED_TARGETS.iter().any(|it| target.starts_with(it));
        if *metadata.level() > Level::WARN || ignored {
            return;
        }
        let mut message = Message(String::new());
        event.record(&mut message);
        push(
            &mut ERRORS.lock().unwrap_or_else(PoisonError::into_inner),
            now_millis(),
            message.0.chars().take(MAX_LENGTH).collect(),
        );
    }
}

struct Message(String);

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            let _ = write!(self.0, "{value:?}");
        }
    }
}

/// 最近的错误，新的在前。
pub fn list() -> Vec<RecentError> {
    let errors = ERRORS.lock().unwrap_or_else(PoisonError::into_inner);
    errors.iter().cloned().collect()
}

/// 同一种错误合并成一条，否则一话漫画加载失败就会占满整个列表。
fn push(errors: &mut VecDeque<RecentError>, at: i64, message: String) {
    let same = errors
        .iter()
        .position(|error| kind_of(&error.message) == kind_of(&message));
    let previous = same.and_then(|index| errors.remove(index));
    errors.push_front(RecentError {
        at,
        message,
        count: previous.map_or(1, |error| error.count + 1),
    });
    errors.truncate(MAX_ERRORS);
}

/// 只有网址不同的算同一种。
fn kind_of(message: &str) -> &str {
    message.split("://").next().unwrap_or(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_errors_are_merged() {
        let mut errors = VecDeque::new();
        push(&mut errors, 1, "源 image: HTTP 403: https://a/1".into());
        push(&mut errors, 2, "别的错误".into());
        push(&mut errors, 3, "源 image: HTTP 403: https://a/2".into());
        assert_eq!(errors.len(), 2);
        assert_eq!((errors[0].at, errors[0].count), (3, 2));
        assert_eq!(errors[0].message, "源 image: HTTP 403: https://a/2");
        for index in 0..MAX_ERRORS {
            push(&mut errors, 4, format!("错误 {index}"));
        }
        assert_eq!(errors.len(), MAX_ERRORS);
    }

    #[test]
    fn collects_warnings_from_the_log() {
        use tracing_subscriber::layer::SubscriberExt;

        let subscriber = tracing_subscriber::registry().with(RecentErrors);
        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!("收集测试 {}", 1);
            tracing::info!("收集测试 普通日志");
            tracing::error!(target: "rquickjs_playground::web_runtime", "收集测试 插件日志");
        });
        let messages: Vec<String> = list().into_iter().map(|error| error.message).collect();
        assert!(messages.contains(&"收集测试 1".to_string()));
        assert!(!messages.contains(&"收集测试 普通日志".to_string()));
        assert!(!messages.contains(&"收集测试 插件日志".to_string()));
    }
}
