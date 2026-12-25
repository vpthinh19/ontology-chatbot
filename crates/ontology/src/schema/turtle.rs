//! Đọc và ghi `shapes.ttl`. Ghi theo thứ tự cố định: lớp theo tên, ô theo thuộc tính.

use std::collections::{BTreeMap, HashMap};

use oxrdf::Term;
use oxttl::TurtleParser;

use super::{ClassSpec, Field, Kind, Schema};
use crate::vocab::{ALT_LABEL, LABEL, NAMESPACE, RDF, SHACL, XSD};
use crate::{Iri, ParseError};

const PREAMBLE: &str = include_str!("preamble.ttl");
const LANG_STRING: &str = r#"sh:datatype rdf:langString ; sh:languageIn ( "vi" )"#;

impl Schema {
    pub fn parse(data: &[u8]) -> Result<Self, ParseError> {
        let shapes = Shapes::read(data)?;
        let mut classes = BTreeMap::new();
        for shape in shapes.0.keys() {
            if let Some(class) = shapes.one(shape, &format!("{SHACL}targetClass")) {
                let spec = shapes.class(shape, local(class))?;
                classes.insert(spec.name.clone(), spec);
            }
        }
        Ok(Self { classes })
    }

    pub fn to_turtle(&self) -> Vec<u8> {
        let shapes: Vec<_> = self.classes.values().map(shape).collect();
        format!("{PREAMBLE}{}\n", shapes.join("\n\n")).into_bytes()
    }
}

// --- đọc ---------------------------------------------------------------------

/// Bộ ba của `shapes.ttl`, gom theo chủ ngữ.
struct Shapes(HashMap<String, Vec<(String, Term)>>);

impl Shapes {
    fn read(data: &[u8]) -> Result<Self, ParseError> {
        let mut triples: HashMap<String, Vec<(String, Term)>> = HashMap::new();
        for triple in TurtleParser::new().for_slice(data) {
            let triple = triple.map_err(|e| ParseError::Shapes(e.to_string()))?;
            let subject = triple.subject.to_string();
            triples.entry(subject).or_default().push((triple.predicate.as_str().to_owned(), triple.object));
        }
        Ok(Self(triples))
    }

    fn all<'a>(&'a self, node: &str, predicate: &str) -> impl Iterator<Item = &'a Term> {
        self.0.get(node).into_iter().flatten().filter(move |(p, _)| p == predicate).map(|(_, object)| object)
    }

    fn one(&self, node: &str, predicate: &str) -> Option<&Term> {
        self.all(node, predicate).next()
    }

    fn list(&self, head: &Term) -> Vec<String> {
        let mut items = Vec::new();
        let mut node = head.to_string();
        while let Some(first) = self.one(&node, &format!("{RDF}first")) {
            items.push(local(first));
            node = self.one(&node, &format!("{RDF}rest")).map(ToString::to_string).unwrap_or_default();
        }
        items
    }

    fn class(&self, shape: &str, name: String) -> Result<ClassSpec, ParseError> {
        let mut alt_labels = false;
        let mut fields = Vec::new();
        for node in self.all(shape, &format!("{SHACL}property")) {
            let node = node.to_string();
            let path = self
                .one(&node, &format!("{SHACL}path"))
                .ok_or_else(|| ParseError::Shapes(format!("lớp {name} có ô thiếu sh:path")))?;
            match text(path) {
                path if path == LABEL.as_str() => {}
                path if path == ALT_LABEL.as_str() => alt_labels = true,
                _ => fields.push(self.field(&node, local(path))),
            }
        }
        let label = self.one(shape, LABEL.as_str()).map_or_else(|| name.clone(), |l| text(l).to_owned());
        Ok(ClassSpec::new(name, label, alt_labels, fields))
    }

    fn field(&self, node: &str, property: String) -> Field {
        let shacl = |name: &str| self.one(node, &format!("{SHACL}{name}"));
        let count = |name: &str| shacl(name).and_then(|term| text(term).parse::<u32>().ok());
        let kind = if let Some(target) = shacl("class") {
            Kind::Link { target: local(target) }
        } else if let Some(choices) = shacl("in") {
            Kind::Choice { choices: self.list(choices) }
        } else {
            shacl("datatype").map_or(Kind::String, |datatype| kind_of(text(datatype)))
        };
        Field {
            name: shacl("name").map_or_else(|| property.clone(), |name| text(name).to_owned()),
            property,
            kind,
            required: count("minCount").is_some_and(|n| n > 0),
            single: count("maxCount") == Some(1),
            sourced: self.one(node, &format!("{NAMESPACE}batBuocNguon")).map(|flag| text(flag) == "true"),
        }
    }
}

fn kind_of(datatype: &str) -> Kind {
    match datatype.strip_prefix(XSD) {
        Some("integer") => Kind::Integer,
        Some("decimal") => Kind::Decimal,
        Some("date") => Kind::Date,
        Some("anyURI") => Kind::Uri,
        None if datatype == format!("{RDF}langString") => Kind::Text,
        _ => Kind::String,
    }
}

fn text(term: &Term) -> &str {
    match term {
        Term::NamedNode(node) => node.as_str(),
        Term::BlankNode(node) => node.as_str(),
        Term::Literal(literal) => literal.value(),
        #[allow(unreachable_patterns)]
        _ => "",
    }
}

fn local(term: &Term) -> String {
    Iri::new(text(term)).name().to_owned()
}

// --- ghi ---------------------------------------------------------------------

fn literal(text: &str) -> String {
    let escaped = text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n").replace('\r', "\\r");
    format!("\"{escaped}\"@vi")
}

fn block(lines: &[String]) -> String {
    format!("\t\t{} ]", lines.join(" ;\n\t\t  "))
}

fn field_block(field: &Field) -> String {
    let mut lines = vec![format!("[ sh:path :{}", field.property), format!("sh:name {}", literal(&field.name))];
    lines.push(match &field.kind {
        Kind::Text => LANG_STRING.to_owned(),
        Kind::Link { target } => format!("sh:class :{target}"),
        Kind::Choice { choices } => {
            let choices: Vec<_> = choices.iter().map(|choice| format!(":{choice}")).collect();
            format!("sh:in ( {} )", choices.join(" "))
        }
        kind => format!("sh:datatype xsd:{}", kind.xsd().unwrap_or("string")),
    });
    if field.required {
        lines.push("sh:minCount 1".into());
    }
    if field.single {
        lines.push("sh:maxCount 1".into());
    }
    if let Some(sourced) = field.sourced {
        lines.push(format!(":batBuocNguon {sourced}"));
    }
    block(&lines)
}

fn shape(spec: &ClassSpec) -> String {
    let identity = |path: &str, name: &str| {
        vec![format!("[ sh:path {path}"), format!("sh:name {}", literal(name)), LANG_STRING.to_owned()]
    };
    let mut blocks = Vec::new();
    if !spec.internal {
        let mut lines = identity("rdfs:label", "nhãn");
        lines.extend(["sh:minCount 1".to_owned(), "sh:maxCount 1".to_owned()]);
        blocks.push(block(&lines));
    }
    if spec.alt_labels {
        blocks.push(block(&identity("skos:altLabel", "tên gọi khác")));
    }
    let mut fields: Vec<_> = spec.fields.iter().collect();
    fields.sort_by_key(|field| &field.property);
    blocks.extend(fields.into_iter().map(field_block));
    format!(
        ":{name}Shape a sh:NodeShape ;\n\tsh:targetClass :{name} ;\n\trdfs:label {label} ;\n\tsh:closed true ;\n\
         \tsh:ignoredProperties ( rdf:type ) ;\n\tsh:property\n{blocks} .",
        name = spec.name,
        label = literal(&spec.label),
        blocks = blocks.join(" ,\n"),
    )
}
