//! Các đường HTTP: hỏi đáp, quản trị và nhận sự kiện.

mod admin;
mod auth;
mod chat;
mod error;
mod push;
mod turn;

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, HeaderName};
use axum::http::{HeaderValue, Method};
use axum::middleware::from_fn_with_state;
use axum::routing::{get, post};
use tower_http::cors::CorsLayer;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::service::Service;

/// Webui gửi khoá quản trị (cho script) và địa chỉ của người dùng qua hai header này.
const ADMIN_TOKEN: HeaderName = HeaderName::from_static("x-admin-token");
const CLIENT_IP: HeaderName = HeaderName::from_static("x-client-ip");
const CHAT_BODY_BYTES: usize = 256 * 1024;
/// Đủ cho một thực thể có bảng dài.
const ADMIN_BODY_BYTES: usize = 1024 * 1024;
const CORS_MAX_AGE: Duration = Duration::from_secs(600);

pub use auth::AdminSessions;

pub type State = axum::extract::State<Arc<Service>>;

pub fn router(service: Arc<Service>) -> Router {
    let chat = Router::new()
        .route("/health", get(chat::health))
        .route("/chat", post(chat::chat))
        .layer(DefaultBodyLimit::max(CHAT_BODY_BYTES));
    let admin = if service.sessions.is_some() { admin::routes(&service) } else { Router::new() };
    // `/events` nằm ngoài khoá dịch vụ: Pub/Sub tự chứng thực bằng chữ ký OIDC.
    let events = Router::new().route("/events", post(push::receive)).layer(DefaultBodyLimit::max(ADMIN_BODY_BYTES));

    chat.merge(admin.layer(DefaultBodyLimit::max(ADMIN_BODY_BYTES)))
        .layer(from_fn_with_state(service.clone(), auth::require_backend_token))
        .merge(events)
        .layer(cors(&service.config.access.cors_origins))
        .layer(header("x-content-type-options", "nosniff"))
        .layer(header("cache-control", "no-store"))
        .with_state(service)
}

fn header(name: &'static str, value: &'static str) -> SetResponseHeaderLayer<HeaderValue> {
    SetResponseHeaderLayer::if_not_present(HeaderName::from_static(name), HeaderValue::from_static(value))
}

fn cors(origins: &[String]) -> CorsLayer {
    let origins = origins.iter().map(|origin| origin.trim().trim_end_matches('/')).filter(|origin| !origin.is_empty());
    CorsLayer::new()
        .allow_origin(origins.filter_map(|origin| origin.parse().ok()).collect::<Vec<HeaderValue>>())
        .allow_methods([Method::GET, Method::POST, Method::PUT, Method::DELETE])
        .allow_headers([AUTHORIZATION, CONTENT_TYPE, ADMIN_TOKEN])
        .max_age(CORS_MAX_AGE)
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
