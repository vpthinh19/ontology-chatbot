//! Trang quản trị: đăng nhập, sửa ontology, xem lịch sử chat.

mod chats;
mod entities;
mod login;
mod schema;

use std::sync::Arc;

use axum::Router;
use axum::routing::{get, post, put};

use super::auth::Admin;
use crate::events::Event;
use crate::service::Service;
use crate::storage::AuditEntry;

pub fn routes(service: &Service) -> Router<Arc<Service>> {
    let router = Router::new()
        .route("/admin/login", post(login::login))
        .route("/admin/logout", post(login::logout))
        .route("/admin/session", get(login::session))
        .route("/admin/schema", get(schema::describe))
        .route("/admin/classes", post(schema::create))
        .route("/admin/classes/{name}", put(schema::update).delete(schema::delete))
        .route("/admin/entities", get(entities::list).post(entities::create))
        .route("/admin/entities/{id}", get(entities::view).put(entities::update).delete(entities::delete));
    if service.events.sink.chats.is_none() {
        return router;
    }
    router
        .route("/admin/chats", get(chats::list))
        .route("/admin/chats/{session}", get(chats::session).delete(chats::delete_session))
        .route("/admin/chats/{session}/{turn}", put(chats::review).delete(chats::delete_turn))
}

/// Ghi một việc quản trị vào nhật ký.
async fn audit(service: &Service, admin: Admin, action: &str, target: &str) {
    let snapshot = service.ontology.snapshot();
    let entry = AuditEntry::new(action, target, admin.ip, snapshot.generation());
    service.events.publish(Event::AdminAction(entry)).await;
}
