//! Xem, đánh dấu và xoá lịch sử chat.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use serde::Deserialize;
use serde_json::{Value, json};

use super::audit;
use crate::http::auth::Admin;
use crate::http::error::ApiError;
use crate::service::Service;
use crate::storage::{ChatArchive, ChatRecord, REVIEW_STATES, View};

const MAX_DAYS: u64 = 366;
const MAX_SESSIONS: usize = 500;

#[derive(Deserialize)]
pub struct Filter {
    #[serde(default = "default_days")]
    days: u64,
    #[serde(default)]
    view: View,
    #[serde(default)]
    q: String,
}

fn default_days() -> u64 {
    7
}

#[derive(Deserialize)]
pub struct ReviewForm {
    #[serde(default)]
    state: String,
    #[serde(default)]
    note: String,
}

fn archive(service: &Service) -> Result<&ChatArchive, ApiError> {
    let disabled = || ApiError::new(StatusCode::NOT_FOUND, "Dịch vụ chưa bật lưu lịch sử chat.");
    service.events.sink.chats.as_ref().ok_or_else(disabled)
}

pub async fn list(
    State(service): crate::http::State,
    _: Admin,
    Query(filter): Query<Filter>,
) -> Result<Json<Value>, ApiError> {
    let days = filter.days.clamp(1, MAX_DAYS);
    let items = archive(&service)?.list(days, filter.view, filter.q.trim(), MAX_SESSIONS).await?;
    Ok(Json(json!({ "items": items })))
}

pub async fn session(
    State(service): crate::http::State,
    _: Admin,
    Path(session): Path<String>,
) -> Result<Json<Value>, ApiError> {
    let turns = archive(&service)?.session(&session).await?;
    Ok(Json(json!({ "session": session, "turns": turns })))
}

pub async fn review(
    State(service): crate::http::State,
    _: Admin,
    Path((session, turn)): Path<(String, String)>,
    form: Result<Json<ReviewForm>, JsonRejection>,
) -> Result<Json<ChatRecord>, ApiError> {
    let Json(form) = form?;
    if !REVIEW_STATES.contains(&form.state.as_str()) {
        return Err(ApiError::new(StatusCode::BAD_REQUEST, "Trạng thái xem xét không hợp lệ."));
    }
    Ok(Json(archive(&service)?.review(&session, &turn, &form.state, &form.note).await?))
}

pub async fn delete_turn(
    State(service): crate::http::State,
    admin: Admin,
    Path((session, turn)): Path<(String, String)>,
) -> Result<Json<Value>, ApiError> {
    archive(&service)?.delete_turn(&session, &turn).await?;
    audit(&service, admin, "chat.delete", &format!("{session}/{turn}")).await;
    Ok(Json(json!({ "deleted": turn })))
}

pub async fn delete_session(
    State(service): crate::http::State,
    admin: Admin,
    Path(session): Path<String>,
) -> Result<Json<Value>, ApiError> {
    archive(&service)?.delete_session(&session).await?;
    audit(&service, admin, "chat.delete", &session).await;
    Ok(Json(json!({ "deleted": session })))
}
