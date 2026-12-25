//! Mô tả lược đồ cho form, và thêm, sửa, xoá lớp.

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use ontology::edit::{self, ClassForm};
use ontology::schema::{ClassSpec, Field};
use ontology::vocab::is_reserved;
use ontology::{Iri, Ontology};
use serde_json::{Value, json};

use super::audit;
use super::entities::Seen;
use crate::http::auth::Admin;
use crate::http::error::ApiError;

type Form = Result<Json<ClassForm>, JsonRejection>;

pub async fn describe(State(service): crate::http::State, _: Admin) -> Json<Value> {
    service.ontology.refresh_if_due().await;
    let snapshot = service.ontology.snapshot();
    let classes = snapshot.ontology.schema.editable();
    Json(json!({
        "classes": classes.iter().map(|spec| class(&snapshot.ontology, spec)).collect::<Vec<_>>(),
        "properties": properties(&classes),
    }))
}

fn class(ontology: &Ontology, spec: &ClassSpec) -> Value {
    json!({
        "name": spec.name,
        "label": spec.label,
        "count": ontology.graph.members(&Iri::local(&spec.name)).len(),
        "altLabels": spec.alt_labels,
        "version": edit::class_version(ontology, spec),
        "locked": is_reserved(&spec.name),
        "fields": spec.fields.iter().map(|f| field(ontology, f)).collect::<Vec<_>>(),
    })
}

fn field(ontology: &Ontology, field: &Field) -> Value {
    let choices = field.kind.choices().iter();
    json!({
        "property": field.property,
        "name": field.name,
        "kind": field.kind.name(),
        "required": field.required,
        "single": field.single,
        "target": field.kind.target(),
        "sourced": field.sourced,
        "locked": is_reserved(&field.property),
        "choices": choices
            .map(|id| json!({"id": id, "label": ontology.graph.label(&Iri::local(id))}))
            .collect::<Vec<_>>(),
    })
}

/// Mỗi thuộc tính một lần, kèm các lớp dùng nó.
fn properties(classes: &[&ClassSpec]) -> Vec<Value> {
    let mut users: BTreeMap<&str, (&Field, Vec<&str>)> = BTreeMap::new();
    for spec in classes {
        for field in &spec.fields {
            users.entry(&field.property).or_insert((field, Vec::new())).1.push(&spec.name);
        }
    }
    let describe = |(property, (field, classes)): (&str, (&Field, Vec<&str>))| {
        json!({
            "property": property,
            "name": field.name,
            "kind": field.kind.name(),
            "target": field.kind.target(),
            "classes": classes,
        })
    };
    users.into_iter().map(describe).collect()
}

pub async fn create(
    State(service): crate::http::State,
    admin: Admin,
    form: Form,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    let Json(form) = form?;
    let name = service.ontology.edit(move |ontology| edit::save_class(ontology, None, &form)).await?;
    audit(&service, admin, "class.create", &name).await;
    Ok((StatusCode::CREATED, Json(json!({ "name": name }))))
}

pub async fn update(
    State(service): crate::http::State,
    admin: Admin,
    Path(old): Path<String>,
    form: Form,
) -> Result<Json<Value>, ApiError> {
    let Json(form) = form?;
    let name = service.ontology.edit(move |ontology| edit::save_class(ontology, Some(&old), &form)).await?;
    audit(&service, admin, "class.update", &name).await;
    Ok(Json(json!({ "name": name })))
}

pub async fn delete(
    State(service): crate::http::State,
    admin: Admin,
    Path(name): Path<String>,
    Query(seen): Query<Seen>,
) -> Result<Json<Value>, ApiError> {
    let target = name.clone();
    let change = move |ontology: &_| Ok(((), edit::delete_class(ontology, &target, seen.version.as_deref())?));
    service.ontology.edit(change).await?;
    audit(&service, admin, "class.delete", &name).await;
    Ok(Json(json!({ "deleted": name })))
}
