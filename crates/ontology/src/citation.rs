//! Địa chỉ trích dẫn: mỗi túi là một cặp (nguồn, vị trí trong nguồn).

use crate::iri::identifier_from_label;
use crate::vocab::{TYPE, class, property};
use crate::{Graph, Iri, Statement, Value};

#[derive(Clone, Debug, Default)]
pub struct Address {
    pub source: Option<Iri>,
    pub coordinate: Option<String>,
}

pub fn address(graph: &Graph, bag: &Iri) -> Address {
    let mut found = Address::default();
    for statement in graph.about(bag) {
        match statement.property.name() {
            property::OF_SOURCE => found.source = statement.value.as_iri().cloned(),
            property::COORDINATE => found.coordinate = Some(statement.value.text().to_owned()),
            _ => {}
        }
    }
    found
}

/// Túi của (nguồn, vị trí): dùng lại nếu đã có, chưa có thì tạo.
pub fn find_or_create(graph: &mut Graph, source: &Iri, coordinate: &str) -> Iri {
    let of_source = Iri::local(property::OF_SOURCE);
    let existing = graph
        .pointing_to(source)
        .filter(|s| s.property == of_source)
        .map(|s| &s.subject)
        .find(|bag| address(graph, bag).coordinate.as_deref() == Some(coordinate));
    if let Some(bag) = existing {
        return bag.clone();
    }

    let base = format!("TD{}{}", source.name(), identifier_from_label(coordinate));
    let candidates = std::iter::once(base.clone()).chain((2..).map(|n| format!("{base}{n}")));
    let bag = candidates
        .map(|name| Iri::local(&name))
        .find(|iri| graph.about(iri).next().is_none())
        .expect("dãy tên là vô hạn");
    let facts = [
        (TYPE.clone(), Value::iri(Iri::local(class::ADDRESS))),
        (of_source, Value::iri(source.clone())),
        (Iri::local(property::COORDINATE), Value::vietnamese(coordinate)),
    ];
    for (property, value) in facts {
        graph.insert(Statement::new(bag.clone(), property, value, None));
    }
    bag
}

/// Bỏ các địa chỉ không còn phát biểu nào nằm trong túi.
pub fn drop_unused(graph: &mut Graph) {
    for bag in graph.members(&Iri::local(class::ADDRESS)) {
        if graph.in_bag(&bag).next().is_none() {
            graph.remove_subject(&bag);
        }
    }
}
