//! Thêm, sửa, xoá lớp và thuộc tính của lược đồ, cùng dữ liệu đang dùng chúng.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use serde::{Deserialize, Serialize};

use super::{EditError, IDENTIFIER_RULE, Problem, Refusal, is_taken, one_line, seal, version};
use crate::iri::is_identifier;
use crate::schema::{ClassSpec, Field, Kind};
use crate::vocab::{ALT_LABEL, LABEL, is_reserved};
use crate::{Iri, Ontology, Schema, Statement};

// --- form gửi lên --------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ClassForm {
    pub name: String,
    pub label: String,
    pub alt_labels: bool,
    pub fields: Vec<FieldForm>,
    pub version: Option<String>,
    /// Người sửa đã đồng ý xoá dữ liệu của các ô bị bỏ.
    pub confirm: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct FieldForm {
    pub property: String,
    /// Định danh trước khi sửa; trống khi là ô mới.
    pub was: Option<String>,
    pub name: String,
    pub kind: Option<String>,
    pub target: Option<String>,
    pub choices: Option<Vec<ChoiceForm>>,
    pub required: bool,
    pub single: bool,
    pub sourced: Option<bool>,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct ChoiceForm {
    pub id: String,
    pub label: String,
}

// --- phép sửa --------------------------------------------------------------------

pub fn class_version(ontology: &Ontology, spec: &ClassSpec) -> String {
    #[derive(Serialize)]
    struct Content<'a> {
        spec: &'a ClassSpec,
        choices: BTreeMap<&'a str, String>,
    }
    let choices = spec.fields.iter().flat_map(|field| field.kind.choices());
    let choices = choices.map(|choice| (choice.as_str(), ontology.graph.label(&Iri::local(choice)).to_owned()));
    version(&Content { spec, choices: choices.collect() })
}

/// Tạo lớp mới (`old` là `None`) hoặc sửa lớp `old`: tên, định danh và các ô.
pub fn save_class(ontology: &Ontology, old: Option<&str>, form: &ClassForm) -> Result<(String, Ontology), EditError> {
    let before = old.map(|name| ontology.schema.class(name).ok_or_else(|| no_such_class(name))).transpose()?;
    if let Some(spec) = before {
        let message = "Lớp này vừa được sửa ở nơi khác nên chưa lưu. Hãy mở lại lớp rồi sửa tiếp.";
        check_version(ontology, spec, form.version.as_deref(), message)?;
    }
    let plan = Plan::read(ontology, before, form)?;
    let mut draft = ontology.clone();

    // Định danh thuộc tính là chung cho mọi lớp dùng nó.
    for rename in &plan.renames {
        draft.schema.rename_property(&rename.old, &rename.new, &rename.display);
        let (from, to) = (Iri::local(&rename.old), Iri::local(&rename.new));
        draft.graph.rename_property(&from, &to);
        draft.graph.rename_subject(&from, &to);
    }

    let removed = plan.removed_fields(before);
    if let Some(spec) = before {
        let doomed = doomed_statements(&draft, spec, &removed, plan.spec.alt_labels);
        if !doomed.is_empty() && !form.confirm {
            return Err(ask_before_deleting(spec, &doomed));
        }
        for (_, statement) in &doomed {
            draft.graph.remove(statement);
        }
        if spec.name != plan.spec.name {
            let (from, to) = (Iri::local(&spec.name), Iri::local(&plan.spec.name));
            draft.graph.rename_target(&from, &to);
            draft.graph.rename_subject(&from, &to);
        }
    }

    let name = plan.spec.name.clone();
    draft.graph.set_label(&Iri::local(&name), &plan.spec.label);
    for (choice, label) in &plan.choice_labels {
        draft.graph.set_label(&Iri::local(choice), label);
    }
    let fields = plan.spec.fields.clone();
    draft.schema.put(plan.spec, old);
    for field in &fields {
        draft.schema.rename_property(&field.property, &field.property, &field.name);
        draft.graph.set_label(&Iri::local(&field.property), &field.name);
    }

    let mut retired: BTreeSet<String> = removed.iter().map(|field| field.property.clone()).collect();
    retired.extend(before.into_iter().map(|spec| spec.name.clone()));
    retired.extend(before.into_iter().flat_map(choices_of));
    drop_unused_labels(&mut draft, &retired);
    Ok((name, seal(draft, true)?))
}

pub fn delete_class(ontology: &Ontology, name: &str, version: Option<&str>) -> Result<Ontology, EditError> {
    let spec = ontology.schema.class(name).ok_or_else(|| no_such_class(name))?;
    let message = "Lớp này vừa được sửa ở nơi khác nên chưa xoá. Hãy mở lại lớp.";
    check_version(ontology, spec, version, message)?;
    if is_reserved(name) {
        let message = format!("Lớp «{}» được mã nguồn của chatbot dùng trực tiếp nên không xoá được.", spec.label);
        return Err(EditError::conflict(message));
    }
    let members = ontology.graph.members(&Iri::local(name)).len();
    if members > 0 {
        return Err(EditError::conflict(format!(
            "Còn {members} thực thể thuộc lớp «{}»; xoá chúng hoặc chuyển sang lớp khác trước.",
            spec.label
        )));
    }
    let targeting = ontology.schema.fields_targeting(name);
    if !targeting.is_empty() {
        let problems = targeting.iter().map(|(owner, f)| Problem::new(format!("{} · {}", owner.label, f.name)));
        let message = "Còn thuộc tính ở lớp khác trỏ tới lớp này; sửa các thuộc tính đó trước.";
        return Err(EditError::new(Refusal::Conflict, message, problems.collect()));
    }
    let mut retired: BTreeSet<String> = spec.fields.iter().map(|field| field.property.clone()).collect();
    retired.insert(name.to_owned());
    retired.extend(choices_of(spec));
    let mut draft = ontology.clone();
    draft.schema.remove(name);
    drop_unused_labels(&mut draft, &retired);
    seal(draft, true)
}

fn no_such_class(name: &str) -> EditError {
    EditError::not_found(format!("Không có lớp «{name}»."))
}

fn check_version(ontology: &Ontology, spec: &ClassSpec, sent: Option<&str>, message: &str) -> Result<(), EditError> {
    match sent {
        Some(sent) if !sent.is_empty() && sent != class_version(ontology, spec) => Err(EditError::conflict(message)),
        _ => Ok(()),
    }
}

fn choices_of(spec: &ClassSpec) -> impl Iterator<Item = String> {
    spec.fields.iter().flat_map(|field| field.kind.choices()).cloned()
}

/// Phát biểu sẽ mất khi bỏ các ô `removed` hoặc bỏ tên gọi khác, kèm tên ô.
fn doomed_statements(
    ontology: &Ontology,
    spec: &ClassSpec,
    removed: &[&Field],
    keeps_alt_labels: bool,
) -> Vec<(String, Statement)> {
    let mut properties: Vec<_> = removed.iter().map(|f| (f.name.clone(), Iri::local(&f.property))).collect();
    if spec.alt_labels && !keeps_alt_labels {
        properties.push(("tên gọi khác".to_owned(), ALT_LABEL.clone()));
    }
    let members = ontology.graph.members(&Iri::local(&spec.name));
    let mut doomed = Vec::new();
    for (name, property) in properties {
        for statement in members.iter().flat_map(|member| ontology.graph.about(member)) {
            if statement.property == property {
                doomed.push((name.clone(), statement.clone()));
            }
        }
    }
    doomed
}

fn ask_before_deleting(spec: &ClassSpec, doomed: &[(String, Statement)]) -> EditError {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (name, _) in doomed {
        *counts.entry(name).or_default() += 1;
    }
    let problems = counts.iter().map(|(name, count)| Problem::new(format!("{name}: {count} quan hệ"))).collect();
    let message = format!(
        "Lưu thay đổi này sẽ xoá {} quan hệ đang có của các thực thể thuộc lớp «{}».",
        doomed.len(),
        spec.label
    );
    EditError { needs_confirmation: true, ..EditError::new(Refusal::Conflict, message, problems) }
}

/// Bỏ nhãn của những tên không còn ai dùng.
fn drop_unused_labels(draft: &mut Ontology, retired: &BTreeSet<String>) {
    for name in retired.iter().filter(|name| !draft.schema.defines(name)) {
        let node = Iri::local(name);
        let used = draft.graph.with_property(&node).next().is_some()
            || draft.graph.pointing_to(&node).next().is_some()
            || draft.graph.about(&node).any(|s| s.property != *LABEL);
        if !used {
            draft.graph.remove_subject(&node);
        }
    }
}

// --- đọc form ----------------------------------------------------------------------

struct Rename {
    old: String,
    new: String,
    display: String,
}

/// Form đã kiểm, sẵn sàng áp dụng.
struct Plan {
    spec: ClassSpec,
    renames: Vec<Rename>,
    choice_labels: BTreeMap<String, String>,
}

impl Plan {
    fn read(ontology: &Ontology, before: Option<&ClassSpec>, form: &ClassForm) -> Result<Self, EditError> {
        let mut reader = FormReader::new(ontology, before, form.name.trim());
        let label = one_line(&form.label);
        reader.check_class(&label);
        let fields = form.fields.iter().enumerate().filter_map(|(index, field)| reader.field(index, field)).collect();
        let FormReader { name, renames, choice_labels, mut problems, .. } = reader;
        let plan =
            Self { spec: ClassSpec::new(name.to_owned(), label, form.alt_labels, fields), renames, choice_labels };
        for field in plan.removed_fields(before).iter().filter(|field| is_reserved(&field.property)) {
            let message = format!("Thuộc tính «{}» được mã nguồn dùng trực tiếp nên không bỏ được.", field.name);
            problems.push(Problem::in_part("fields", message));
        }
        if problems.is_empty() { Ok(plan) } else { Err(EditError::invalid("Lớp chưa hợp lệ.", problems)) }
    }

    fn removed_fields<'a>(&self, before: Option<&'a ClassSpec>) -> Vec<&'a Field> {
        let kept = |property: &str| {
            self.spec.field(property).is_some() || self.renames.iter().any(|rename| rename.old == property)
        };
        before.into_iter().flat_map(|spec| &spec.fields).filter(|field| !kept(&field.property)).collect()
    }
}

struct FormReader<'a> {
    ontology: &'a Ontology,
    before: Option<&'a ClassSpec>,
    name: &'a str,
    seen: HashSet<String>,
    renames: Vec<Rename>,
    choice_labels: BTreeMap<String, String>,
    problems: Vec<Problem>,
}

impl<'a> FormReader<'a> {
    fn new(ontology: &'a Ontology, before: Option<&'a ClassSpec>, name: &'a str) -> Self {
        Self {
            ontology,
            before,
            name,
            seen: HashSet::new(),
            renames: Vec::new(),
            choice_labels: BTreeMap::new(),
            problems: Vec::new(),
        }
    }

    fn schema(&self) -> &'a Schema {
        &self.ontology.schema
    }

    fn check_class(&mut self, label: &str) {
        if label.is_empty() {
            self.problems.push(Problem::in_part("label", "Lớp phải có tên."));
        }
        let old = self.before.map(|spec| spec.name.as_str());
        let problem = if !is_identifier(self.name) || !self.name.starts_with(|c: char| c.is_ascii_uppercase()) {
            Some(format!("Định danh lớp {IDENTIFIER_RULE}, và chữ đầu viết hoa, ví dụ «QuyDinhMoi»."))
        } else if old == Some(self.name) {
            None
        } else if old.is_some_and(is_reserved) {
            Some("Lớp này được mã nguồn dùng trực tiếp nên không đổi định danh được.".to_owned())
        } else if is_taken(self.ontology, self.name) {
            Some(format!("Định danh «{}» đã được dùng.", self.name))
        } else {
            None
        };
        self.problems.extend(problem.map(|message| Problem::in_part("name", message)));
    }

    /// Đọc ô thứ `index`; `None` khi ô có lỗi (lỗi đã ghi vào `problems`).
    fn field(&mut self, index: usize, form: &FieldForm) -> Option<Field> {
        let property = form.property.trim();
        let was = form.was.as_deref().map(str::trim).filter(|was| !was.is_empty());
        let name = one_line(&form.name);
        let already = self.problems.len();

        if let Some(message) = self.property_problem(property, was) {
            self.report(index, "property", message);
        }
        self.seen.insert(property.to_owned());
        if name.is_empty() {
            self.report(index, "name", "chưa có tên hiển thị.".into());
        }
        let kind = self.kind(index, form);
        if self.problems.len() > already {
            return None;
        }
        if let Some(was) = was.filter(|was| *was != property) {
            self.renames.push(Rename { old: was.into(), new: property.into(), display: name.clone() });
        }
        Some(Field {
            property: property.to_owned(),
            name,
            kind: kind?,
            required: form.required,
            single: form.single,
            sourced: form.sourced,
        })
    }

    fn report(&mut self, index: usize, key: &'static str, message: String) {
        let message = format!("Thuộc tính {}: {message}", index + 1);
        self.problems.push(Problem { field: Some(index), key: Some(key), ..Problem::new(message) });
    }

    fn property_problem(&self, property: &str, was: Option<&str>) -> Option<String> {
        if !is_identifier(property) || !property.starts_with(|c: char| c.is_ascii_lowercase()) {
            return Some(format!(
                "định danh thuộc tính {IDENTIFIER_RULE}, và chữ đầu viết thường, ví dụ «thoiHanNop»."
            ));
        }
        if self.seen.contains(property) {
            return Some(format!("«{property}» trùng với một thuộc tính khác của lớp này."));
        }
        let taken = || is_taken(self.ontology, property);
        match was {
            Some(was) if self.before.is_some_and(|spec| spec.field(was).is_none()) => {
                Some(format!("lớp này không có thuộc tính «{was}»."))
            }
            Some(was) if was != property && is_reserved(was) => {
                Some(format!("thuộc tính «{was}» được mã nguồn dùng trực tiếp nên không đổi định danh được."))
            }
            Some(was) if was != property && taken() => {
                Some(format!("định danh «{property}» đã được dùng; không gộp hai thuộc tính."))
            }
            None if !self.schema().fields().any(|field| field.property == property) && taken() => {
                Some(format!("định danh «{property}» đã được dùng cho thứ khác."))
            }
            _ => None,
        }
    }

    fn kind(&mut self, index: usize, form: &FieldForm) -> Option<Kind> {
        match form.kind.as_deref() {
            Some("text") => Some(Kind::Text),
            Some("string") => Some(Kind::String),
            Some("integer") => Some(Kind::Integer),
            Some("decimal") => Some(Kind::Decimal),
            Some("date") => Some(Kind::Date),
            Some("uri") => Some(Kind::Uri),
            Some("link") => {
                let target = form.target.as_deref().map(str::trim).unwrap_or_default();
                if self.schema().class(target).is_none() && target != self.name {
                    self.report(index, "target", "chọn lớp mà thuộc tính này trỏ tới.".into());
                    return None;
                }
                Some(Kind::Link { target: target.to_owned() })
            }
            Some("choice") => {
                let choices = self.choices(index, form.choices.as_deref().unwrap_or_default());
                if choices.is_empty() {
                    self.report(index, "choices", "cần ít nhất một giá trị để chọn.".into());
                }
                Some(Kind::Choice { choices })
            }
            _ => {
                self.report(index, "kind", "chọn kiểu giá trị.".into());
                None
            }
        }
    }

    fn choices(&mut self, index: usize, forms: &[ChoiceForm]) -> Vec<String> {
        let mut choices: Vec<String> = Vec::new();
        for form in forms {
            let (id, label) = (form.id.trim(), one_line(&form.label));
            if id.is_empty() && label.is_empty() {
                continue;
            }
            let known = |id: &str| self.schema().fields().any(|f| f.kind.choices().iter().any(|c| c == id));
            let problem = if !is_identifier(id) {
                let shown = if label.is_empty() { id } else { &label };
                Some(format!("giá trị «{shown}»: định danh {IDENTIFIER_RULE}."))
            } else if label.is_empty() {
                Some(format!("giá trị «{id}» chưa có tên."))
            } else if choices.iter().any(|choice| choice == id) {
                Some(format!("giá trị «{id}» bị lặp."))
            } else if !known(id) && is_taken(self.ontology, id) {
                Some(format!("định danh «{id}» đã được dùng cho thứ khác."))
            } else {
                None
            };
            match problem {
                Some(message) => self.report(index, "choices", message),
                None => {
                    choices.push(id.to_owned());
                    self.choice_labels.insert(id.to_owned(), label);
                }
            }
        }
        choices
    }
}
