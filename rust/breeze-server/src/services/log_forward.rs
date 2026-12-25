//! 日志转发：跟随设置里的「日志转发地址」，把插件与网页端的日志发到该地址。

use serde_json::Value;
use tokio::sync::broadcast::error::RecvError;

use crate::db::Db;
use crate::services::sync_service::{is_settings_change, load_global_setting};
use crate::state::AppState;

/// 应用当前设置，之后每次设置变化时重新应用。
pub async fn follow_setting(state: AppState) {
    let mut events = state.events.subscribe();
    loop {
        apply(&state.db);
        loop {
            match events.recv().await {
                Err(RecvError::Closed) => return,
                event if is_settings_change(&event) => break,
                _ => {}
            }
        }
    }
}

fn apply(db: &Db) {
    match load_global_setting(db) {
        Ok(setting) => {
            let address = log_address(&setting);
            // 与 App 一致：平时错误里只有原因，转发日志时才带插件调用信息与堆栈。
            rquickjs_playground::configure_js_error_stack(address.is_some());
            rquickjs_playground::configure_log_http_endpoint(address);
        }
        Err(error) => tracing::warn!("failed to read the log address: {error:#}"),
    }
}

fn log_address(setting: &Value) -> Option<String> {
    let address = setting.get("logAddress")?.as_str()?.trim();
    (!address.is_empty()).then(|| address.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn blank_address_disables_forwarding() {
        assert_eq!(log_address(&json!({})), None);
        assert_eq!(log_address(&json!({ "logAddress": "  " })), None);
        assert_eq!(
            log_address(&json!({ "logAddress": " http://127.0.0.1:9/log " })).as_deref(),
            Some("http://127.0.0.1:9/log")
        );
    }
}
