//! Dòng chỉ mục: đơn vị nhỏ nhất đem đi tìm. Nội dung dài không vào chỉ mục.

use std::collections::HashSet;

use ontology::vocab::property;
use ontology::{Graph, Iri};

use crate::facts;

/// Thuộc tính chỉ chứa địa chỉ: có trong hồ sơ nhưng không ai tra theo tên.
const UNINDEXED: &[&str] = &[property::DOWNLOAD_URL, property::WEBSITE, property::MAILBOX];

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Row {
    pub text: String,
    pub entity: Iri,
}

/// Mỗi thực thể sinh ba loại dòng: `nhãn`, `nhãn | thuộc tính`, `nhãn | quan hệ | nhãn đích`.
pub fn build(graph: &Graph) -> Vec<Row> {
    facts::searchable(graph).iter().flat_map(|entity| rows_of(graph, entity)).collect()
}

fn rows_of(graph: &Graph, entity: &Iri) -> Vec<Row> {
    let label = graph.label(entity);
    let mut texts: Vec<String> = std::iter::once(label).chain(graph.alt_labels(entity)).map(Into::into).collect();
    for fact in facts::about(graph, entity).filter(|s| !UNINDEXED.contains(&s.property.name())) {
        let property = graph.label(&fact.property);
        texts.push(match fact.value.as_iri() {
            Some(target) => format!("{label} | {property} | {}", graph.label(target)),
            None => format!("{label} | {property}"),
        });
    }
    let mut seen = HashSet::new();
    texts.retain(|text| seen.insert(text.clone()));
    texts.into_iter().map(|text| Row { text, entity: entity.clone() }).collect()
}
