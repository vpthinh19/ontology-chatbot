//! Kiểm dữ liệu theo lược đồ: tập con SHACL Core mà `shapes.ttl` dùng.

use std::collections::BTreeSet;

use crate::schema::{ClassSpec, Field, Kind, Schema};
use crate::vocab::{ALT_LABEL, LABEL, TYPE};
use crate::{Graph, Iri, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    MinCount,
    MaxCount,
    Datatype,
    Language,
    Class,
    Choice,
    Closed,
}

impl Rule {
    pub fn message(self) -> &'static str {
        match self {
            Self::MinCount => "thiếu giá trị bắt buộc",
            Self::MaxCount => "chỉ được có một giá trị",
            Self::Datatype => "sai kiểu dữ liệu",
            Self::Language => "chữ phải gắn nhãn tiếng Việt",
            Self::Class => "phải trỏ tới một thực thể đúng lớp",
            Self::Choice => "giá trị không nằm trong danh sách cho phép",
            Self::Closed => "thuộc tính này không thuộc lớp của thực thể",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Violation {
    pub entity: Iri,
    pub property: Iri,
    pub rule: Rule,
    pub value: Option<Value>,
}

/// Mọi vi phạm, theo thứ tự cố định.
pub fn validate(graph: &Graph, schema: &Schema) -> Vec<Violation> {
    let mut found = Vec::new();
    for spec in schema.all_classes().values() {
        let constraints = constraints(spec);
        for entity in graph.members(&Iri::local(&spec.name)) {
            Checker { graph, entity: &entity, found: &mut found }.check(&constraints);
        }
    }
    found.sort();
    found
}

struct Constraint<'a> {
    property: Iri,
    kind: &'a Kind,
    required: bool,
    single: bool,
}

/// Ô khai báo của lớp, cộng ô danh tính mà lược đồ ngầm có.
fn constraints(spec: &ClassSpec) -> Vec<Constraint<'_>> {
    let identity = |property: &Iri, only_one| Constraint {
        property: property.clone(),
        kind: &Kind::Text,
        required: only_one,
        single: only_one,
    };
    let label = (!spec.internal).then(|| identity(&LABEL, true));
    let alt_label = spec.alt_labels.then(|| identity(&ALT_LABEL, false));
    let field = |field: &'_ Field| Iri::local(&field.property);
    let fields = spec.fields.iter().map(|f| Constraint {
        property: field(f),
        kind: &f.kind,
        required: f.required,
        single: f.single,
    });
    label.into_iter().chain(alt_label).chain(fields).collect()
}

struct Checker<'a> {
    graph: &'a Graph,
    entity: &'a Iri,
    found: &'a mut Vec<Violation>,
}

impl Checker<'_> {
    fn report(&mut self, property: &Iri, rule: Rule, value: Option<&Value>) {
        self.found.push(Violation {
            entity: self.entity.clone(),
            property: property.clone(),
            rule,
            value: value.cloned(),
        });
    }

    fn check(&mut self, constraints: &[Constraint<'_>]) {
        // SHACL nhìn đồ thị gộp: cùng một phát biểu ở hai túi chỉ tính một lần.
        let facts: BTreeSet<_> = self.graph.about(self.entity).map(|s| (&s.property, &s.value)).collect();
        for (property, value) in &facts {
            if **property != *TYPE && !constraints.iter().any(|c| c.property == **property) {
                self.report(property, Rule::Closed, Some(value));
            }
        }
        for constraint in constraints {
            let values: Vec<_> = facts.iter().filter(|(p, _)| **p == constraint.property).map(|(_, v)| *v).collect();
            if constraint.required && values.is_empty() {
                self.report(&constraint.property, Rule::MinCount, None);
            }
            if constraint.single && values.len() > 1 {
                self.report(&constraint.property, Rule::MaxCount, None);
            }
            for value in values {
                self.check_value(constraint, value);
            }
        }
    }

    fn check_value(&mut self, constraint: &Constraint<'_>, value: &Value) {
        let property = &constraint.property;
        match constraint.kind {
            Kind::Link { target } => {
                let class = Iri::local(target);
                if !value.as_iri().is_some_and(|iri| self.graph.types(iri).any(|t| *t == class)) {
                    self.report(property, Rule::Class, Some(value));
                }
            }
            Kind::Choice { choices } => {
                if !value.as_iri().is_some_and(|iri| choices.iter().any(|c| *iri == Iri::local(c))) {
                    self.report(property, Rule::Choice, Some(value));
                }
            }
            kind => {
                if value.datatype() != kind.datatype().as_deref() || !kind.accepts(value.text()) {
                    self.report(property, Rule::Datatype, Some(value));
                }
                if *kind == Kind::Text && !value.language().is_some_and(is_vietnamese) {
                    self.report(property, Rule::Language, Some(value));
                }
            }
        }
    }
}

fn is_vietnamese(tag: &str) -> bool {
    tag == "vi" || tag.starts_with("vi-")
}
