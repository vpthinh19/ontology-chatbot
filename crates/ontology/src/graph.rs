//! Đồ thị trong bộ nhớ. Mỗi phát biểu nằm trong một túi trích dẫn, hoặc ngoài mọi túi.
//!
//! Mọi phép duyệt trả về theo thứ tự cố định, nên kết quả tra cứu không phụ thuộc máy chạy.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use crate::Iri;
use crate::vocab::{ALT_LABEL, LABEL, TYPE, XSD};

#[derive(Clone, Debug, PartialEq, Eq)]
enum Node {
    Iri(Iri),
    Literal { text: Arc<str>, datatype: Arc<str>, language: Option<Arc<str>> },
}

/// Đích của phát biểu: một IRI hoặc một literal.
#[derive(Clone, Debug)]
pub struct Value {
    node: Node,
    /// Dạng N-Triples; quyết định so sánh và thứ tự.
    canonical: Arc<str>,
}

impl Value {
    pub fn iri(iri: Iri) -> Self {
        let canonical = format!("<{}>", iri.as_str()).into();
        Self { node: Node::Iri(iri), canonical }
    }

    /// Chữ tiếng Việt (`rdf:langString`, `@vi`).
    pub fn vietnamese(text: &str) -> Self {
        oxrdf::Literal::new_language_tagged_literal_unchecked(text, "vi").into()
    }

    /// Literal kiểu `xsd:<datatype>`.
    pub fn typed(text: &str, datatype: &str) -> Self {
        let datatype = oxrdf::NamedNode::new_unchecked(format!("{XSD}{datatype}"));
        oxrdf::Literal::new_typed_literal(text, datatype).into()
    }

    pub fn as_iri(&self) -> Option<&Iri> {
        match &self.node {
            Node::Iri(iri) => Some(iri),
            Node::Literal { .. } => None,
        }
    }

    /// Chữ của literal, hoặc IRI đầy đủ.
    pub fn text(&self) -> &str {
        match &self.node {
            Node::Iri(iri) => iri.as_str(),
            Node::Literal { text, .. } => text,
        }
    }

    pub fn datatype(&self) -> Option<&str> {
        match &self.node {
            Node::Iri(_) => None,
            Node::Literal { datatype, .. } => Some(datatype),
        }
    }

    pub fn language(&self) -> Option<&str> {
        match &self.node {
            Node::Literal { language, .. } => language.as_deref(),
            Node::Iri(_) => None,
        }
    }

    pub fn canonical(&self) -> &str {
        &self.canonical
    }
}

impl From<oxrdf::Literal> for Value {
    fn from(literal: oxrdf::Literal) -> Self {
        Self {
            canonical: literal.to_string().into(),
            node: Node::Literal {
                text: literal.value().into(),
                datatype: literal.datatype().as_str().into(),
                language: literal.language().map(Into::into),
            },
        }
    }
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        self.canonical == other.canonical
    }
}

impl Eq for Value {}

impl Ord for Value {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.canonical.cmp(&other.canonical)
    }
}

impl PartialOrd for Value {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Một phát biểu và túi trích dẫn chứa nó.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Statement {
    pub subject: Iri,
    pub property: Iri,
    pub value: Value,
    /// `None`: nằm ngoài mọi túi, không trích dẫn được.
    pub bag: Option<Iri>,
}

impl Statement {
    pub fn new(subject: Iri, property: Iri, value: Value, bag: Option<Iri>) -> Self {
        Self { subject, property, value, bag }
    }
}

type Entry = Arc<Statement>;

/// Phát biểu gom theo một thành phần.
#[derive(Clone, Debug, Default)]
struct Axis(HashMap<Iri, BTreeSet<Entry>>);

impl Axis {
    fn insert(&mut self, key: &Iri, entry: &Entry) {
        self.0.entry(key.clone()).or_default().insert(entry.clone());
    }

    fn remove(&mut self, key: &Iri, entry: &Statement) {
        if let Some(entries) = self.0.get_mut(key) {
            entries.remove(entry);
            if entries.is_empty() {
                self.0.remove(key);
            }
        }
    }

    fn get(&self, key: &Iri) -> impl Iterator<Item = &Statement> {
        self.0.get(key).into_iter().flatten().map(Arc::as_ref)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Graph {
    by_subject: Axis,
    by_property: Axis,
    by_target: Axis,
    by_bag: Axis,
}

impl Graph {
    pub fn insert(&mut self, statement: Statement) {
        let entry = Arc::new(statement);
        self.by_subject.insert(&entry.subject, &entry);
        self.by_property.insert(&entry.property, &entry);
        if let Some(target) = entry.value.as_iri() {
            self.by_target.insert(target, &entry);
        }
        if let Some(bag) = &entry.bag {
            self.by_bag.insert(bag, &entry);
        }
    }

    pub fn remove(&mut self, statement: &Statement) {
        self.by_subject.remove(&statement.subject, statement);
        self.by_property.remove(&statement.property, statement);
        if let Some(target) = statement.value.as_iri() {
            self.by_target.remove(target, statement);
        }
        if let Some(bag) = &statement.bag {
            self.by_bag.remove(bag, statement);
        }
    }

    pub fn remove_subject(&mut self, subject: &Iri) {
        for statement in self.about(subject).cloned().collect::<Vec<_>>() {
            self.remove(&statement);
        }
    }

    // --- duyệt ---------------------------------------------------------------

    pub fn iter(&self) -> impl Iterator<Item = &Statement> {
        self.by_subject.0.values().flatten().map(Arc::as_ref)
    }

    /// Phát biểu có `subject` làm chủ ngữ, xếp theo thuộc tính, giá trị rồi túi.
    pub fn about(&self, subject: &Iri) -> impl Iterator<Item = &Statement> {
        self.by_subject.get(subject)
    }

    pub fn with_property(&self, property: &Iri) -> impl Iterator<Item = &Statement> {
        self.by_property.get(property)
    }

    /// Phát biểu có `target` làm đích, xếp theo chủ ngữ.
    pub fn pointing_to(&self, target: &Iri) -> impl Iterator<Item = &Statement> {
        self.by_target.get(target)
    }

    pub fn in_bag(&self, bag: &Iri) -> impl Iterator<Item = &Statement> {
        self.by_bag.get(bag)
    }

    pub fn values<'a>(&'a self, subject: &Iri, property: &'a Iri) -> impl Iterator<Item = &'a Value> {
        self.about(subject).filter(move |s| s.property == *property).map(|s| &s.value)
    }

    /// Định danh đang được dùng ở bất kỳ vị trí nào.
    pub fn mentions(&self, iri: &Iri) -> bool {
        [&self.by_subject, &self.by_property, &self.by_target, &self.by_bag].iter().any(|axis| axis.0.contains_key(iri))
    }

    // --- danh tính -----------------------------------------------------------

    /// Thực thể thuộc lớp `class`, xếp theo định danh.
    pub fn members(&self, class: &Iri) -> Vec<Iri> {
        let members = self.pointing_to(class).filter(|s| s.property == *TYPE);
        members.map(|s| s.subject.clone()).collect()
    }

    pub fn types(&self, subject: &Iri) -> impl Iterator<Item = &Iri> {
        self.values(subject, &TYPE).filter_map(Value::as_iri)
    }

    /// Nhãn chính; không có thì tên cục bộ hoặc chính IRI.
    pub fn label<'a>(&'a self, iri: &'a Iri) -> &'a str {
        self.values(iri, &LABEL).next().map_or_else(|| iri.name(), Value::text)
    }

    pub fn alt_labels(&self, subject: &Iri) -> Vec<&str> {
        self.values(subject, &ALT_LABEL).map(Value::text).collect()
    }

    pub fn set_label(&mut self, subject: &Iri, label: &str) {
        for old in self.about(subject).filter(|s| s.property == *LABEL).cloned().collect::<Vec<_>>() {
            self.remove(&old);
        }
        self.insert(Statement::new(subject.clone(), LABEL.clone(), Value::vietnamese(label), None));
    }

    // --- đổi định danh ---------------------------------------------------------

    fn rewrite(&mut self, affected: Vec<Statement>, change: impl Fn(&mut Statement)) {
        for mut statement in affected {
            self.remove(&statement);
            change(&mut statement);
            self.insert(statement);
        }
    }

    pub fn rename_subject(&mut self, old: &Iri, new: &Iri) {
        self.rewrite(self.about(old).cloned().collect(), |s| s.subject = new.clone());
    }

    pub fn rename_property(&mut self, old: &Iri, new: &Iri) {
        self.rewrite(self.with_property(old).cloned().collect(), |s| s.property = new.clone());
    }

    pub fn rename_target(&mut self, old: &Iri, new: &Iri) {
        self.rewrite(self.pointing_to(old).cloned().collect(), |s| s.value = Value::iri(new.clone()));
    }
}

impl FromIterator<Statement> for Graph {
    fn from_iter<I: IntoIterator<Item = Statement>>(statements: I) -> Self {
        let mut graph = Self::default();
        statements.into_iter().for_each(|s| graph.insert(s));
        graph
    }
}
