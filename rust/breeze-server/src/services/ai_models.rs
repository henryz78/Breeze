//! 从 AI 服务商拉取可以用的模型。

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::services::ai_find::{SEARCH_TIMEOUT, array_of, send_json, text_of};

/// 返回 `[{ id, name }]`，顺序与服务商给的一致。
pub async fn list(base_url: &str, api_key: &str) -> Result<Vec<Value>> {
    let url = format!("{}/models", base_url.trim_end_matches('/'));
    // 有的服务商不用密钥也能看。
    let mut headers = Vec::new();
    if !api_key.is_empty() {
        headers.push(("authorization", format!("Bearer {api_key}")));
    }
    let response = send_json(&url, &headers, None, SEARCH_TIMEOUT).await?;
    let models: Vec<Value> = array_of(response.get("data"))
        .iter()
        .filter(|model| can_chat(model) && !text_of(model.get("id")).is_empty())
        .map(|model| json!({ "id": model["id"], "name": text_of(model.get("name")) }))
        .collect();
    if models.is_empty() {
        bail!("没有返回可以用的模型");
    }
    Ok(models)
}

/// 有的服务商会写明模型支持哪些接口；没写的都留下。
fn can_chat(model: &Value) -> bool {
    match &model["supported_endpoints"] {
        Value::Array(endpoints) => endpoints
            .iter()
            .any(|endpoint| text_of(Some(endpoint)).ends_with("/chat/completions")),
        _ => true,
    }
}
