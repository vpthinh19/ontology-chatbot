//! Đọc và ghi TriG. Thứ tự ghi cố định, nên sửa một phát biểu chỉ đổi đúng chỗ đó trong diff.

use oxrdf::{GraphName, NamedNode, Quad, Term};
use oxttl::{TriGParser, TriGSerializer};

use crate::vocab::{NAMESPACE, RDFS, SKOS, XSD};
use crate::{Graph, Iri, ParseError, Statement, Value};

pub fn parse(data: &[u8]) -> Result<Graph, ParseError> {
    TriGParser::new()
        .for_slice(data)
        .map(|quad| quad.map_err(|e| ParseError::Trig(e.to_string())).and_then(statement))
        .collect()
}

fn statement(quad: Quad) -> Result<Statement, ParseError> {
    let unsupported = |what: &str| ParseError::Trig(format!("{what} không được hỗ trợ: {quad}"));
    let subject = match &quad.subject {
        oxrdf::NamedOrBlankNode::NamedNode(node) => Iri::new(node.as_str()),
        _ => return Err(unsupported("nút trống")),
    };
    let value = match &quad.object {
        Term::NamedNode(node) => Value::iri(Iri::new(node.as_str())),
        Term::Literal(literal) => literal.clone().into(),
        _ => return Err(unsupported("đích")),
    };
    let bag = match &quad.graph_name {
        GraphName::DefaultGraph => None,
        GraphName::NamedNode(node) => Some(Iri::new(node.as_str())),
        GraphName::BlankNode(_) => return Err(unsupported("túi không tên")),
    };
    Ok(Statement::new(subject, Iri::new(quad.predicate.as_str()), value, bag))
}

pub fn serialize(graph: &Graph) -> Vec<u8> {
    let bracketed = |iri: &Iri| format!("<{}>", iri.as_str());
    let mut statements: Vec<_> = graph.iter().collect();
    statements.sort_by_cached_key(|s| {
        let bag = s.bag.as_ref().map(bracketed).unwrap_or_default();
        (bag, bracketed(&s.subject), bracketed(&s.property), s.value.canonical().to_owned())
    });
    write(&statements).expect("ghi vào Vec không lỗi và các tiền tố là hằng hợp lệ")
}

fn write(statements: &[&Statement]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut writer = TriGSerializer::new()
        .with_prefix("", NAMESPACE)?
        .with_prefix("rdfs", RDFS)?
        .with_prefix("skos", SKOS)?
        .with_prefix("xsd", XSD)?
        .for_writer(Vec::new());
    for statement in statements {
        writer.serialize_quad(&quad(statement))?;
    }
    Ok(writer.finish()?)
}

fn quad(statement: &Statement) -> Quad {
    let node = |iri: &Iri| NamedNode::new_unchecked(iri.as_str());
    let object: Term = match (statement.value.as_iri(), statement.value.language()) {
        (Some(iri), _) => node(iri).into(),
        (None, Some(language)) => {
            oxrdf::Literal::new_language_tagged_literal_unchecked(statement.value.text(), language).into()
        }
        (None, None) => {
            let datatype = NamedNode::new_unchecked(statement.value.datatype().unwrap_or_default());
            oxrdf::Literal::new_typed_literal(statement.value.text(), datatype).into()
        }
    };
    let bag = statement.bag.as_ref().map_or(GraphName::DefaultGraph, |bag| node(bag).into());
    Quad::new(node(&statement.subject), node(&statement.property), object, bag)
}
