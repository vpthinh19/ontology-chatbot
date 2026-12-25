//! Đọc, thêm, sửa, xoá thực thể.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{EditError, IDENTIFIER_RULE, Problem, Refusal, class_of, is_taken, one_line, seal, version};
use crate::citation::{self, Address};
use crate::iri::{identifier_from_label, is_identifier};
use crate::schema::{ClassSpec, Field, Kind};
use crate::vocab::{ALT_LABEL, LABEL, TYPE, class};
use crate::{Graph, Iri, Ontology, Statement, Value};

// --- form gửi lên --------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct EntityForm {
    pub id: Option<String>,
    pub class: Option<String>,
    pub label: Option<String>,
    pub alt_labels: Option<Vec<String>>,
    pub statements: Option<Vec<StatementForm>>,
    /// Phiên bản mà form được mở từ đó.
    pub version: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct StatementForm {
    /// Vị trí dòng trên form; dòng trống bị bỏ nên có thể khác thứ tự gửi lên.
    pub row: Option<usize>,
    pub property: String,
    pub value: Option<String>,
    pub source: Option<String>,
    pub coordinate: Option<String>,
}

// --- dữ liệu trả về --------------------------------------------------------------

#[derive(Clone, Debug, Serialize)]
pub struct EntitySummary {
    pub id: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Content {
    pub id: String,
    pub class: String,
    pub label: String,
    pub alt_labels: Vec<String>,
    pub statements: Vec<Fact>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Fact {
    pub property: String,
    pub source: Option<String>,
    pub coordinate: Option<String>,
    pub value: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct EntityView {
    #[serde(flatten)]
    pub content: Content,
    pub version: String,
    pub references: Vec<Reference>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Reference {
    pub id: String,
    pub label: String,
    pub property: String,
}

// --- đọc -----------------------------------------------------------------------

pub fn list(ontology: &Ontology, class: &str) -> Result<Vec<EntitySummary>, EditError> {
    if ontology.schema.class(class).is_none() {
        return Err(EditError::not_found(format!("Không có lớp «{class}».")));
    }
    let graph = &ontology.graph;
    let summary = |entity: &Iri| EntitySummary { id: entity.name().into(), label: graph.label(entity).into() };
    let mut items: Vec<_> = graph.members(&Iri::local(class)).iter().map(summary).collect();
    items.sort_by_cached_key(|item| item.label.to_lowercase());
    Ok(items)
}

pub fn view(ontology: &Ontology, id: &str) -> Result<EntityView, EditError> {
    let content = content(ontology, id)?;
    Ok(EntityView { version: version(&content), references: references(ontology, &Iri::local(id)), content })
}

fn content(ontology: &Ontology, id: &str) -> Result<Content, EditError> {
    let Ontology { graph, schema } = ontology;
    let entity = Iri::local(id);
    let class = class_of(graph, schema, &entity)
        .filter(|name| *name != class::ADDRESS)
        .ok_or_else(|| EditError::not_found(format!("Không có thực thể «{id}».")))?;
    let mut statements: Vec<_> =
        graph.about(&entity).filter(|s| !is_identity(&s.property)).map(|s| fact(graph, s)).collect();
    statements.sort();
    Ok(Content {
        id: id.to_owned(),
        class: class.to_owned(),
        label: graph.label(&entity).to_owned(),
        alt_labels: graph.alt_labels(&entity).into_iter().map(Into::into).collect(),
        statements,
    })
}

fn is_identity(property: &Iri) -> bool {
    [&*TYPE, &*LABEL, &*ALT_LABEL].contains(&property)
}

fn fact(graph: &Graph, statement: &Statement) -> Fact {
    let Address { source, coordinate } =
        statement.bag.as_ref().map(|bag| citation::address(graph, bag)).unwrap_or_default();
    Fact {
        property: statement.property.name().to_owned(),
        source: source.map(|s| s.name().to_owned()),
        coordinate,
        value: statement.value.as_iri().map_or(statement.value.text(), Iri::name).to_owned(),
    }
}

/// Những mục đang trỏ tới thực thể, hoặc trích dẫn nó khi nó là một nguồn.
fn references(ontology: &Ontology, entity: &Iri) -> Vec<Reference> {
    let Ontology { graph, schema } = ontology;
    let mut found = BTreeMap::new();
    let mut add = |subject: &Iri, property: String| {
        let label = graph.label(subject).to_owned();
        let key = (property.clone(), label.to_lowercase(), subject.clone());
        found.insert(key, Reference { id: subject.name().to_owned(), label, property });
    };
    for statement in graph.pointing_to(entity).filter(|s| s.property != *TYPE) {
        let class = class_of(graph, schema, &statement.subject);
        if class == Some(class::ADDRESS) {
            for cited in graph.in_bag(&statement.subject) {
                add(&cited.subject, "trích dẫn nguồn này".to_owned());
            }
        } else {
            let property = statement.property.name();
            let field = class.and_then(|name| schema.class(name)).and_then(|spec| spec.field(property));
            add(&statement.subject, field.map_or(property, |f| &f.name).to_owned());
        }
    }
    found.into_values().collect()
}

// --- ghi -----------------------------------------------------------------------

/// Thêm thực thể; trả định danh của nó cùng ontology mới.
pub fn create(ontology: &Ontology, form: &EntityForm) -> Result<(String, Ontology), EditError> {
    let spec = form
        .class
        .as_deref()
        .and_then(|name| ontology.schema.class(name))
        .ok_or_else(|| EditError::invalid("Chọn lớp cho thực thể mới.", Vec::new()))?;
    let label = required_label(form)?;
    let chosen = trimmed(form.id.as_deref());
    let id = match chosen {
        Some(id) => {
            check_identifier(id)?;
            id.to_owned()
        }
        None => Some(identifier_from_label(label)).filter(|id| !id.is_empty()).ok_or_else(|| {
            let message = "Tên phải có ít nhất một chữ cái hoặc chữ số.";
            EditError::at(Refusal::Invalid, Problem::in_part("label", message))
        })?,
    };
    if is_taken(ontology, &id) {
        let problem = match chosen {
            Some(_) => already_used(&id),
            None => {
                Problem::in_part("label", format!("Định danh «{id}» sinh từ tên này đã được dùng; hãy đặt tên khác."))
            }
        };
        return Err(EditError::at(Refusal::Conflict, problem));
    }
    let mut draft = ontology.clone();
    put(&mut draft, &Iri::local(&id), spec, label, form)?;
    Ok((id, seal(draft, false)?))
}

/// Thay thực thể bằng đúng nội dung gửi lên; có thể đổi cả lớp và định danh.
pub fn update(ontology: &Ontology, id: &str, form: &EntityForm) -> Result<(String, Ontology), EditError> {
    let current = content(ontology, id)?;
    check_version(form.version.as_deref(), &current)?;
    let class = form.class.as_deref().unwrap_or(&current.class);
    let spec = ontology
        .schema
        .class(class)
        .ok_or_else(|| EditError::invalid(format!("Không có lớp «{class}»."), Vec::new()))?;
    let label = required_label(form)?;
    let new_id = trimmed(form.id.as_deref()).unwrap_or(id);
    if new_id != id {
        check_identifier(new_id)?;
        if is_taken(ontology, new_id) {
            return Err(EditError::at(Refusal::Conflict, already_used(new_id)));
        }
    }
    let (old, new) = (Iri::local(id), Iri::local(new_id));
    let mut draft = ontology.clone();
    draft.graph.remove_subject(&old);
    put(&mut draft, &new, spec, label, form)?;
    if new != old {
        draft.graph.rename_target(&old, &new);
    }
    Ok((new_id.to_owned(), seal(draft, false)?))
}

pub fn delete(ontology: &Ontology, id: &str, version: Option<&str>) -> Result<Ontology, EditError> {
    check_version(version, &content(ontology, id)?)?;
    let entity = Iri::local(id);
    let mut draft = ontology.clone();
    draft.graph.remove_subject(&entity);
    citation::drop_unused(&mut draft.graph);
    let references = references(&draft, &entity);
    if !references.is_empty() {
        let problems = references.iter().map(|r| Problem::new(format!("{} · {}", r.label, r.property))).collect();
        let message = "Còn thực thể khác trỏ tới thực thể này; sửa hoặc xoá chúng trước.";
        return Err(EditError::new(Refusal::Conflict, message, problems));
    }
    seal(draft, false)
}

fn trimmed(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

fn required_label(form: &EntityForm) -> Result<&str, EditError> {
    trimmed(form.label.as_deref())
        .ok_or_else(|| EditError::at(Refusal::Invalid, Problem::in_part("label", "Thực thể phải có tên.")))
}

fn check_identifier(id: &str) -> Result<(), EditError> {
    if is_identifier(id) {
        return Ok(());
    }
    Err(EditError::at(Refusal::Invalid, Problem::in_part("id", format!("Định danh {IDENTIFIER_RULE}."))))
}

fn already_used(id: &str) -> Problem {
    Problem::in_part("id", format!("Định danh «{id}» đã được dùng; hãy chọn định danh khác."))
}

fn check_version(sent: Option<&str>, current: &Content) -> Result<(), EditError> {
    match sent {
        Some(sent) if !sent.is_empty() && sent != version(current) => Err(EditError::conflict(
            "Thực thể này vừa được sửa ở nơi khác (tab khác hoặc người khác) nên chưa lưu, để khỏi đè \
             lên thay đổi đó. Hãy mở lại thực thể để thấy bản mới rồi sửa tiếp.",
        )),
        _ => Ok(()),
    }
}

/// Ghi danh tính và mọi phát biểu của form; báo mọi lỗi cùng lúc.
fn put(draft: &mut Ontology, entity: &Iri, spec: &ClassSpec, label: &str, form: &EntityForm) -> Result<(), EditError> {
    let graph = &mut draft.graph;
    let mut outside = |property: &Iri, value| {
        graph.insert(Statement::new(entity.clone(), property.clone(), value, None));
    };
    outside(&TYPE, Value::iri(Iri::local(&spec.name)));
    outside(&LABEL, Value::vietnamese(label));
    let mut problems = Vec::new();
    for alt_label in form.alt_labels.iter().flatten().filter_map(|text| trimmed(Some(text))) {
        if !spec.alt_labels {
            problems.push(Problem::in_part("altLabels", format!("Lớp «{}» không có tên gọi khác.", spec.label)));
            break;
        }
        outside(&ALT_LABEL, Value::vietnamese(alt_label));
    }
    for (index, statement) in form.statements.iter().flatten().enumerate() {
        let row = statement.row.unwrap_or(index);
        match read_statement(draft, spec, statement) {
            Ok((property, value, None)) => {
                draft.graph.insert(Statement::new(entity.clone(), property, value, None));
            }
            Ok((property, value, Some((source, coordinate)))) => {
                let bag = citation::find_or_create(&mut draft.graph, &source, &coordinate);
                draft.graph.insert(Statement::new(entity.clone(), property, value, Some(bag)));
            }
            Err(reasons) => problems.extend(reasons.into_iter().map(|reason| locate(row, reason))),
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(EditError::invalid("Dữ liệu chưa hợp lệ.", problems)) }
}

/// Lỗi của một dòng, trước khi biết nó nằm ở dòng nào.
struct RowError<'a> {
    field: Option<&'a Field>,
    reason: String,
}

fn locate(row: usize, error: RowError<'_>) -> Problem {
    let place = error.field.map(|field| format!(" ({})", field.name)).unwrap_or_default();
    Problem {
        row: Some(row),
        property: error.field.map(|field| field.property.clone()),
        ..Problem::new(format!("Quan hệ {}{place}: {}", row + 1, error.reason))
    }
}

type Citation = Option<(Iri, String)>;

fn read_statement<'a>(
    ontology: &Ontology,
    spec: &'a ClassSpec,
    form: &StatementForm,
) -> Result<(Iri, Value, Citation), Vec<RowError<'a>>> {
    let Some(field) = spec.field(&form.property) else {
        let reason = format!("thuộc tính này không thuộc lớp «{}».", spec.label);
        return Err(vec![RowError { field: None, reason }]);
    };
    let value = read_value(&field.kind, form.value.as_deref().unwrap_or_default());
    let citation = read_citation(ontology, field, form);
    match (value, citation) {
        (Ok(value), Ok(citation)) => Ok((Iri::local(&field.property), value, citation)),
        (value, citation) => {
            let reasons = [value.err(), citation.err()];
            Err(reasons.into_iter().flatten().map(|reason| RowError { field: Some(field), reason }).collect())
        }
    }
}

fn read_value(kind: &Kind, raw: &str) -> Result<Value, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("chưa có giá trị.".into());
    }
    let checked = |valid: bool, expected: &str| {
        if valid { Ok(()) } else { Err(format!("«{text}» không phải {expected}.")) }
    };
    match kind {
        Kind::Text => return Ok(Value::vietnamese(raw)),
        Kind::String => return Ok(Value::typed(raw, "string")),
        Kind::Link { .. } | Kind::Choice { .. } => {
            checked(is_identifier(text), "một định danh hợp lệ")?;
            return Ok(Value::iri(Iri::local(text)));
        }
        Kind::Integer => checked(kind.accepts(text), "số nguyên")?,
        Kind::Decimal => checked(kind.accepts(text), "số")?,
        Kind::Date => checked(kind.accepts(text), "ngày (YYYY-MM-DD)")?,
        Kind::Uri => checked(is_web_address(text), "địa chỉ web (bắt đầu bằng http:// hoặc https://)")?,
    }
    let datatype = if *kind == Kind::Uri { "anyURI" } else { kind.name() };
    Ok(Value::typed(text, datatype))
}

fn is_web_address(text: &str) -> bool {
    let rest = text.strip_prefix("https://").or_else(|| text.strip_prefix("http://"));
    !text.contains(char::is_whitespace) && rest.is_some_and(|rest| !rest.is_empty() && !rest.starts_with('/'))
}

fn read_citation(ontology: &Ontology, field: &Field, form: &StatementForm) -> Result<Citation, String> {
    let source = trimmed(form.source.as_deref());
    let coordinate = Some(one_line(form.coordinate.as_deref().unwrap_or_default())).filter(|c| !c.is_empty());
    let refuse = |reason: &str| Err(reason.to_owned());
    match (source, coordinate) {
        (None, None) if field.sourced == Some(true) => refuse("phải chọn nguồn khẳng định quan hệ này."),
        (None, None) => Ok(None),
        _ if field.sourced.is_none() => refuse("thuộc tính này không gắn nguồn."),
        (None, Some(_)) if field.sourced == Some(true) => refuse("phải chọn nguồn khẳng định quan hệ này."),
        (None, Some(_)) => refuse("đã ghi vị trí thì phải chọn nguồn, hoặc xoá vị trí."),
        (Some(_), None) => refuse("ghi rõ vị trí trong nguồn, ví dụ «khoản 1 Điều 24»."),
        (Some(name), Some(coordinate)) => {
            let source = Iri::local(name);
            if class_of(&ontology.graph, &ontology.schema, &source) != Some(class::SOURCE) {
                return Err(format!("«{name}» không phải một nguồn."));
            }
            Ok(Some((source, coordinate)))
        }
    }
}
