//! Đọc, thêm, sửa, xoá thực thể.

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use ontology::edit::{self, EntityForm, EntityView};
use serde::Deserialize;
use serde_json::{Value, json};

use super::audit;
use crate::http::auth::Admin;
use crate::http::error::ApiError;

type Form = Result<Json<EntityForm>, JsonRejection>;

#[derive(Deserialize)]
pub struct Filter {
    #[serde(default)]
    class: String,
}

/// Phiên bản mà người sửa đang nhìn thấy.
#[derive(Deserialize)]
pub struct Seen {
    pub version: Option<String>,
}

pub async fn list(
    State(service): crate::http::State,
    _: Admin,
    Query(filter): Query<Filter>,
) -> Result<Json<Value>, ApiError> {
    let items = edit::list(&service.ontology.snapshot().ontology, &filter.class)?;
    Ok(Json(json!({ "items": items })))
}

pub async fn view(
    State(service): crate::http::State,
    _: Admin,
    Path(id): Path<String>,
) -> Result<Json<EntityView>, ApiError> {
    service.ontology.refresh_if_due().await;
    Ok(Json(edit::view(&service.ontology.snapshot().ontology, &id)?))
}

pub async fn create(
    State(service): crate::http::State,
    admin: Admin,
    form: Form,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let Json(form) = form?;
    let id = service.ontology.edit(move |ontology| edit::create(ontology, &form)).await?;
    audit(&service, admin, "entity.create", &id).await;
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

pub async fn update(
    State(service): crate::http::State,
    admin: Admin,
    Path(id): Path<String>,
    form: Form,
) -> Result<Json<Value>, ApiError> {
    let Json(form) = form?;
    let id = service.ontology.edit(move |ontology| edit::update(ontology, &id, &form)).await?;
    audit(&service, admin, "entity.update", &id).await;
    Ok(Json(json!({ "id": id })))
}

pub async fn delete(
    State(service): crate::http::State,
    admin: Admin,
    Path(id): Path<String>,
    Query(seen): Query<Seen>,
) -> Result<Json<Value>, ApiError> {
    let target = id.clone();
    let change = move |ontology: &_| Ok(((), edit::delete(ontology, &target, seen.version.as_deref())?));
    service.ontology.edit(change).await?;
    audit(&service, admin, "entity.delete", &id).await;
    Ok(Json(json!({ "deleted": id })))
}
