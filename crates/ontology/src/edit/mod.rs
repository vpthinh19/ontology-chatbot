//! Các phép sửa ontology. Mỗi phép trả một bản mới đã qua kiểm tra, bản cũ giữ nguyên.

mod class;
mod entity;
mod error;

use std::collections::BTreeMap;

use aws_lc_rs::digest::{SHA256, digest};
use serde::Serialize;

pub use class::{ChoiceForm, ClassForm, FieldForm, class_version, delete_class, save_class};
pub use entity::{EntityForm, EntitySummary, EntityView, Reference, StatementForm, create, delete, list, update, view};
pub use error::{EditError, Problem, Refusal};

use crate::schema::Kind;
use crate::validate::{Rule, Violation, validate};
use crate::vocab::{LABEL, class as class_name};
use crate::{Graph, Iri, Ontology, Schema, citation};

/// Sửa lược đồ có thể làm hàng trăm mục vi phạm; chỉ liệt kê chừng này.
const MAX_LISTED: usize = 20;
const IDENTIFIER_RULE: &str = "chỉ gồm chữ không dấu, chữ số và dấu gạch dưới, bắt đầu bằng một chữ cái";

/// Dấu vân tay nội dung, để phát hiện hai người cùng sửa.
fn version(content: &impl Serialize) -> String {
    let json = serde_json::to_vec(content).expect("kiểu nội bộ luôn ghi được thành JSON");
    digest(&SHA256, &json).as_ref().iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Định danh đã được dùng trong dữ liệu hoặc lược đồ.
fn is_taken(ontology: &Ontology, name: &str) -> bool {
    ontology.schema.defines(name) || ontology.graph.mentions(&Iri::local(name))
}

/// Lớp sửa được (hoặc lớp địa chỉ trích dẫn) của thực thể.
fn class_of<'a>(graph: &'a Graph, schema: &Schema, entity: &Iri) -> Option<&'a str> {
    let known = |name: &&str| schema.class(name).is_some() || *name == class_name::ADDRESS;
    graph.types(entity).map(Iri::name).find(known)
}

/// Dọn địa chỉ thừa và kiểm lược đồ; mọi phép sửa kết thúc ở đây.
fn seal(mut draft: Ontology, schema_changed: bool) -> Result<Ontology, EditError> {
    citation::drop_unused(&mut draft.graph);
    // Khoá theo câu báo: hai vi phạm đọc giống nhau thì chỉ báo một lần.
    let problems: BTreeMap<_, _> = validate(&draft.graph, &draft.schema)
        .iter()
        .map(|violation| explain(&draft, violation))
        .map(|problem| (problem.message.clone(), problem))
        .collect();
    if problems.is_empty() {
        return Ok(draft);
    }
    let hidden = problems.len().saturating_sub(MAX_LISTED);
    let mut listed: Vec<_> = problems.into_values().take(MAX_LISTED).collect();
    if hidden > 0 {
        listed.push(Problem::new(format!("… và {hidden} lỗi khác.")));
    }
    let message = if schema_changed {
        "Dữ liệu đang có không khớp lược đồ mới nên chưa lưu."
    } else {
        "Dữ liệu không khớp lược đồ."
    };
    Err(EditError::invalid(message, listed))
}

fn explain(ontology: &Ontology, violation: &Violation) -> Problem {
    let Ontology { graph, schema } = ontology;
    let property = violation.property.name();
    let field = class_of(graph, schema, &violation.entity)
        .and_then(|class| schema.class(class))
        .and_then(|spec| spec.field(property));
    let is_label = violation.property == *LABEL;
    let place = match field {
        Some(field) => &field.name,
        None if is_label => "tên",
        None => property,
    };
    let target = field.and_then(|field| match &field.kind {
        Kind::Link { target } if violation.rule == Rule::Class => schema.class(target),
        _ => None,
    });
    let reason = match target {
        Some(spec) => format!("phải trỏ tới một thực thể thuộc lớp «{}»", spec.label),
        None => violation.rule.message().to_owned(),
    };
    Problem {
        entity: Some(violation.entity.name().to_owned()),
        property: Some(if is_label { "label" } else { property }.to_owned()),
        value: violation.value.as_ref().map(|v| v.as_iri().map_or(v.text(), Iri::name).to_owned()),
        ..Problem::new(format!("{} · {place}: {reason}", graph.label(&violation.entity)))
    }
}
