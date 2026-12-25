//! Dữ liệu trong kho mã phải khớp lược đồ, có nguồn đúng chỗ và ghi ra đúng dạng chuẩn.

#![allow(clippy::unwrap_used)]

use std::collections::{BTreeMap, BTreeSet};

use ontology::citation::{Address, address};
use ontology::validate::validate;
use ontology::vocab::{LABEL, RESERVED, class};
use ontology::{Iri, Ontology, trig};

const TRIG: &[u8] = include_bytes!("../../../resources/ontology/ontology.trig");
const SHAPES: &[u8] = include_bytes!("../../../resources/ontology/shapes.ttl");

fn ontology() -> Ontology {
    Ontology::parse(TRIG, SHAPES).unwrap()
}

fn addresses(ontology: &Ontology) -> Vec<(Iri, Address)> {
    let bags = ontology.graph.members(&Iri::local(class::ADDRESS));
    bags.into_iter().map(|bag| (bag.clone(), address(&ontology.graph, &bag))).collect()
}

#[test]
fn both_files_are_written_back_byte_for_byte() {
    let ontology = ontology();
    assert!(trig::serialize(&ontology.graph) == TRIG, "ontology.trig không ở dạng chuẩn");
    assert!(ontology.schema.to_turtle() == SHAPES, "shapes.ttl không ở dạng chuẩn");
}

#[test]
fn data_conforms_to_the_schema() {
    let Ontology { graph, schema } = ontology();
    assert_eq!(validate(&graph, &schema), []);
}

#[test]
fn every_name_the_code_uses_is_in_the_schema() {
    let Ontology { schema, .. } = ontology();
    let missing: Vec<_> = RESERVED.iter().filter(|name| !schema.defines(name)).collect();
    assert!(missing.is_empty(), "{missing:?}");
}

/// Hai nhãn làm tên hiển thị phụ thuộc thứ tự lưu trữ.
#[test]
fn everything_has_at_most_one_label() {
    let Ontology { graph, .. } = ontology();
    let mut labels: BTreeMap<&str, usize> = BTreeMap::new();
    for statement in graph.with_property(&LABEL) {
        *labels.entry(statement.subject.name()).or_default() += 1;
    }
    labels.retain(|_, count| *count > 1);
    assert!(labels.is_empty(), "{labels:?}");
}

#[test]
fn fields_that_need_a_source_have_one() {
    let Ontology { graph, schema } = ontology();
    let mut unsourced = Vec::new();
    for spec in schema.all_classes().values() {
        for member in graph.members(&Iri::local(&spec.name)) {
            for statement in graph.about(&member).filter(|s| s.bag.is_none()) {
                if spec.field(statement.property.name()).is_some_and(|field| field.sourced == Some(true)) {
                    unsourced.push(format!("{} · {}", member.name(), statement.property.name()));
                }
            }
        }
    }
    assert!(unsourced.is_empty(), "{unsourced:?}");
}

#[test]
fn every_address_is_used_unique_and_reads_as_a_finished_phrase() {
    let ontology = ontology();
    let mut places = BTreeSet::new();
    for (bag, address) in addresses(&ontology) {
        let coordinate = address.coordinate.unwrap();
        assert!(ontology.graph.in_bag(&bag).next().is_some(), "địa chỉ rỗng: {bag:?}");
        assert!(!coordinate.ends_with([',', ';']) && coordinate.trim() == coordinate, "đọc lửng: {coordinate}");
        assert!(places.insert((address.source.unwrap(), coordinate.clone())), "trùng địa chỉ: {coordinate}");
    }
}

/// Một câu ở hai chỗ của cùng văn bản gần như luôn là câu chép nhầm sang chỗ không nói ra nó.
#[test]
fn a_document_states_each_fact_in_one_place() {
    let ontology = ontology();
    let sources: BTreeMap<_, _> = addresses(&ontology).into_iter().map(|(bag, a)| (bag, a.source)).collect();
    let mut seen = BTreeSet::new();
    for statement in ontology.graph.iter() {
        if let Some(source) = statement.bag.as_ref().and_then(|bag| sources.get(bag)) {
            let fact = (&statement.subject, &statement.property, &statement.value, source);
            assert!(seen.insert(fact), "lặp trong cùng văn bản: {statement:?}");
        }
    }
}

/// Dẫn "Điều 24" khi đã có "khoản 3 Điều 24" là câu gán theo thực thể, không theo khoản.
#[test]
fn a_whole_article_is_cited_only_when_nothing_finer_exists() {
    let places: Vec<_> = addresses(&ontology()).into_iter().map(|(_, a)| (a.source, a.coordinate.unwrap())).collect();
    let is_article =
        |text: &str| text.strip_prefix("Điều ").is_some_and(|number| number.chars().all(|c| c.is_ascii_digit()));
    for (source, article) in places.iter().filter(|(_, coordinate)| is_article(coordinate)) {
        let finer = places.iter().find(|(s, c)| s == source && c.ends_with(&format!(" {article}")));
        assert!(finer.is_none(), "{article} có địa chỉ mịn hơn: {finer:?}");
    }
}
