//! `POST /events`: Pub/Sub đẩy sự kiện tới để ghi.

use axum::body::Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};

use super::auth::bearer;
use crate::clock;
use crate::events::decode_push;

/// Mã 2xx là đã nhận; mã khác thì Pub/Sub gửi lại sau.
pub async fn receive(State(service): super::State, headers: HeaderMap, body: Bytes) -> StatusCode {
    let Some(verifier) = &service.push_verifier else { return StatusCode::NOT_FOUND };
    let Some(token) = bearer(&headers) else { return StatusCode::UNAUTHORIZED };
    if !verifier.verify(token, clock::now().timestamp()).await {
        return StatusCode::FORBIDDEN;
    }
    let Some(event) = decode_push(&body) else {
        // Gửi lại cũng vẫn sai dạng: nhận rồi bỏ.
        tracing::error!("bỏ một tin Pub/Sub sai dạng");
        return StatusCode::NO_CONTENT;
    };
    match service.events.sink.handle(&event).await {
        Ok(()) => StatusCode::NO_CONTENT,
        Err(error) => {
            tracing::warn!(%error, "chưa ghi được sự kiện, chờ gửi lại");
            StatusCode::SERVICE_UNAVAILABLE
        }
    }
}
