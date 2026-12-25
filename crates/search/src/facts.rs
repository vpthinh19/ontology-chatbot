//! Phát biểu nào là dữ kiện về một thực thể.

use ontology::vocab::{ALT_LABEL, LABEL, TYPE, class, property};
use ontology::{Graph, Iri, Statement};

/// Thuộc tính dựng nên trích dẫn, không phải dữ kiện.
const CITATION: &[&str] = &[property::OF_SOURCE, property::COORDINATE];
/// Tầng nguồn chỉ để trích dẫn, không tra cứu được.
const SOURCE_CLASSES: &[&str] = &[class::SOURCE, class::ADDRESS];

/// Thực thể tra cứu được, xếp theo định danh.
pub fn searchable(graph: &Graph) -> Vec<Iri> {
    let mut entities: Vec<_> = graph.with_property(&TYPE).map(|s| s.subject.clone()).collect();
    entities.dedup();
    entities.retain(|entity| !graph.types(entity).any(|t| SOURCE_CLASSES.contains(&t.name())));
    entities
}

/// Dữ kiện có `entity` làm chủ ngữ.
pub fn about<'a>(graph: &'a Graph, entity: &Iri) -> impl Iterator<Item = &'a Statement> {
    let identity = [&*TYPE, &*LABEL, &*ALT_LABEL];
    graph.about(entity).filter(move |s| !identity.contains(&&s.property) && !is_citation(s))
}

/// Dữ kiện của thực thể khác nói tới `entity`, xếp theo thuộc tính.
pub fn mentioning<'a>(graph: &'a Graph, entity: &Iri) -> Vec<&'a Statement> {
    let mut facts: Vec<_> = graph.pointing_to(entity).filter(|s| s.property != *TYPE && !is_citation(s)).collect();
    facts.sort_by_key(|s| (&s.property, &s.subject, &s.bag));
    facts
}

/// Giá trị để đọc: nhãn của đích, hoặc chữ của literal.
pub fn display<'a>(graph: &'a Graph, statement: &'a Statement) -> &'a str {
    statement.value.as_iri().map_or(statement.value.text(), |target| graph.label(target))
}

fn is_citation(statement: &Statement) -> bool {
    CITATION.contains(&statement.property.name())
}
