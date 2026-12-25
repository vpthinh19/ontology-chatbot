//! Đăng nhập và đăng xuất trang quản trị.

use std::time::Instant;

use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use serde::Deserialize;
use serde_json::{Value, json};

use super::audit;
use crate::http::auth::{Admin, client_ip, same};
use crate::http::chat::wait_text;
use crate::http::error::ApiError;

#[derive(Deserialize)]
pub struct Credentials {
    #[serde(default)]
    key: String,
}

pub async fn login(
    State(service): crate::http::State,
    headers: HeaderMap,
    credentials: Result<Json<Credentials>, JsonRejection>,
) -> Result<impl IntoResponse, ApiError> {
    let (Some(expected), Some(sessions)) = (service.config.access.admin_token.get(), &service.sessions) else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Trang quản trị chưa được bật."));
    };
    let ip = client_ip(&headers);
    let key = ip.as_deref().unwrap_or_default();
    if let Some(wait) = service.logins.wait(key, Instant::now()) {
        let detail = format!("Đăng nhập sai quá nhiều lần; hãy đợi {}.", wait_text(wait));
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, detail).retry_after(wait));
    }
    let Json(credentials) = credentials?;
    if !same(&credentials.key, expected) {
        service.logins.failed(key, Instant::now());
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "KEY không đúng."));
    }
    service.logins.succeeded(key);
    let cookie = sessions.open();
    audit(&service, Admin { ip }, "login", "").await;
    Ok(([(SET_COOKIE, cookie)], Json(json!({"ok": true}))))
}

pub async fn logout(State(service): crate::http::State, headers: HeaderMap) -> Result<impl IntoResponse, ApiError> {
    let Some(sessions) = &service.sessions else {
        return Err(ApiError::new(StatusCode::NOT_FOUND, "Trang quản trị chưa được bật."));
    };
    Ok(([(SET_COOKIE, sessions.close(&headers).await?)], Json(json!({"ok": true}))))
}

pub async fn session(State(service): crate::http::State, _: Admin) -> Json<Value> {
    Json(json!({"ok": true, "chatLog": service.events.sink.chats.is_some()}))
}
