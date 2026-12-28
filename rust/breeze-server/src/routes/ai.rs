//! 「AI 找漫画」与「值不值得看」接口。

use std::convert::Infallible;

use axum::Json;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tokio_stream::wrappers::ReceiverStream;

use crate::config::AiConfig;
use crate::error::{ApiError, ApiResult};
use crate::services::ai_find::{self, FindRequest};
use crate::services::ai_review::{self, ReviewRequest};
use crate::state::AppState;

/// `GET /api/v1/ai/models`：可以选用的模型，第一个是默认的。
pub async fn models(State(state): State<AppState>) -> ApiResult<Json<Value>> {
    Ok(Json(json!({ "models": ai_config(&state)?.models })))
}

/// `POST /api/v1/ai/find`
///
/// 查找要几十秒，用 SSE 边查边返回：若干条 `step`，对话太长时有一条 `summary`，最后一条 `result` 或 `error`。
pub async fn find(
    State(state): State<AppState>,
    Json(request): Json<FindRequest>,
) -> ApiResult<Response> {
    let ai = ai_config(&state)?.using(&request.model, request.thinking);
    if !request.is_valid() {
        return Err(ApiError::bad_request("invalid messages"));
    }
    let (events, receiver) = mpsc::channel(32);
    tokio::spawn(async move {
        let outcome = tokio::select! {
            // 用户停止或离开页面后不再继续花钱。
            () = events.closed() => return,
            outcome = ai_find::run(&state, &ai, &request, &events) => outcome,
        };
        let event = match outcome {
            Ok(result) => json!({ "type": "result", "result": result }),
            Err(error) => {
                tracing::warn!("ai find failed: {error:#}");
                json!({ "type": "error", "message": format!("{error:#}") })
            }
        };
        let _ = events.send(event).await;
    });
    let stream = ReceiverStream::new(receiver)
        .map(|event| Ok::<_, Infallible>(Event::default().data(event.to_string())));
    Ok((
        // 有的反向代理会攒完整个响应才转发。
        [("x-accel-buffering", "no")],
        Sse::new(stream).keep_alive(KeepAlive::default()),
    )
        .into_response())
}

/// `POST /api/v1/ai/review`
///
/// 总结一部漫画值不值得看；请求断开时随之停止。
pub async fn review(
    State(state): State<AppState>,
    Json(request): Json<ReviewRequest>,
) -> ApiResult<Json<Value>> {
    let ai = ai_config(&state)?;
    let review = ai_review::run(&state, &ai, &request).await;
    review.map(Json).map_err(|error| {
        tracing::warn!("ai review failed: {error:#}");
        ApiError::Upstream(format!("{error:#}"))
    })
}

fn ai_config(state: &AppState) -> ApiResult<AiConfig> {
    state.settings.current().ai.clone().ok_or_else(|| {
        ApiError::bad_request_with("ai_not_configured", "AI is not configured on this server")
    })
}
