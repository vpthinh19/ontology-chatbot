//! Hồ sơ của một thực thể: mọi dữ kiện, gom theo nguồn đã khẳng định chúng.

use std::collections::BTreeSet;

use ontology::vocab::{TYPE, property};
use ontology::{Graph, Iri, Statement, citation};

use crate::facts;

/// Tiền tố của ô nói thực thể thuộc loại con nào, ví dụ `loaiQuyTac`.
const SUBTYPE_PREFIX: &str = "loai";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Citation {
    pub text: String,
    pub url: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub subject: String,
    pub property: String,
    pub value: String,
}

#[derive(Clone, Debug)]
pub struct SourceGroup {
    /// `None`: dữ kiện dùng được nhưng không trích dẫn được.
    pub citation: Option<Citation>,
    pub facts: Vec<Fact>,
}

#[derive(Clone, Debug)]
pub struct Profile {
    pub label: String,
    pub classes: Vec<String>,
    pub sources: Vec<SourceGroup>,
}

impl Profile {
    pub fn read(graph: &Graph, entity: &Iri) -> Self {
        let mut groups: Vec<(Option<&Iri>, Vec<Fact>)> = Vec::new();
        for statement in facts::about(graph, entity).chain(facts::mentioning(graph, entity)) {
            let bag = statement.bag.as_ref();
            let fact = Fact::read(graph, statement);
            match groups.iter_mut().find(|(known, _)| *known == bag) {
                Some((_, facts)) => facts.push(fact),
                None => groups.push((bag, vec![fact])),
            }
        }
        let mut sources: Vec<_> = groups
            .into_iter()
            .map(|(bag, facts)| SourceGroup { citation: bag.and_then(|bag| Citation::read(graph, bag)), facts })
            .collect();
        // Nhóm nhiều dữ kiện trước; nhóm không nguồn cuối cùng để mô hình không trích dẫn nhầm.
        sources.sort_by_key(|group| (group.citation.is_none(), std::cmp::Reverse(group.facts.len())));
        Self { label: graph.label(entity).to_owned(), classes: classes(graph, entity), sources }
    }
}

impl Fact {
    fn read(graph: &Graph, statement: &Statement) -> Self {
        Self {
            subject: graph.label(&statement.subject).to_owned(),
            property: graph.label(&statement.property).to_owned(),
            value: facts::display(graph, statement).to_owned(),
        }
    }
}

impl Citation {
    /// "khoản 1 Điều 11 Quy chế…, ban hành kèm Quyết định 1052/QĐ-ĐHNT ngày 17/7/2025".
    fn read(graph: &Graph, bag: &Iri) -> Option<Self> {
        let address = citation::address(graph, bag);
        let source = address.source?;
        let info = |name: &str| graph.values(&source, &Iri::local(name)).next().map(|value| value.text().to_owned());
        let place = format!("{} {}", address.coordinate.unwrap_or_default(), graph.label(&source));
        let origin = if let Some(number) = info(property::DOCUMENT_NUMBER) {
            let issued = info(property::ISSUED_ON).map(|day| format!(" ngày {}", vietnamese_date(&day)));
            format!(", ban hành kèm Quyết định {number}{}", issued.unwrap_or_default())
        } else {
            let collected = info(property::COLLECTED_ON);
            collected.map(|day| format!(", truy cập ngày {}", vietnamese_date(&day))).unwrap_or_default()
        };
        Some(Self { text: format!("{}{origin}", place.trim()), url: info(property::URL) })
    }
}

/// Nhãn của lớp và của ô loại con.
fn classes(graph: &Graph, entity: &Iri) -> Vec<String> {
    let is_class = |s: &&Statement| s.property == *TYPE || s.property.name().starts_with(SUBTYPE_PREFIX);
    let labels: BTreeSet<_> = graph.about(entity).filter(is_class).map(|s| facts::display(graph, s)).collect();
    labels.into_iter().map(Into::into).collect()
}

/// `2025-07-01` → `1/7/2025`; chữ sai dạng giữ nguyên.
fn vietnamese_date(iso: &str) -> String {
    let parts: Vec<_> = iso.split('-').collect();
    match (parts.as_slice(), parts.get(1).map(|m| m.parse::<u32>()), parts.get(2).map(|d| d.parse::<u32>())) {
        ([year, _, _], Some(Ok(month)), Some(Ok(day))) => format!("{day}/{month}/{year}"),
        _ => iso.to_owned(),
    }
}
