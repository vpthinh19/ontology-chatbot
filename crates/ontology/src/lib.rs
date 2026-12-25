//! Ontology học vụ: đồ thị có nguồn, lược đồ SHACL và các phép sửa.
//!
//! Mọi phép sửa là hàm thuần `&Ontology -> Ontology`; việc lưu trữ do tầng trên lo.

pub mod citation;
pub mod edit;
pub mod graph;
pub mod iri;
pub mod schema;
pub mod trig;
pub mod validate;
pub mod vocab;

pub use graph::{Graph, Statement, Value};
pub use iri::Iri;
pub use schema::Schema;

#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("TriG không hợp lệ: {0}")]
    Trig(String),
    #[error("shapes.ttl không hợp lệ: {0}")]
    Shapes(String),
}

/// Dữ liệu cùng lược đồ ràng buộc nó.
#[derive(Clone, Debug)]
pub struct Ontology {
    pub graph: Graph,
    pub schema: Schema,
}

impl Ontology {
    pub fn parse(trig: &[u8], shapes: &[u8]) -> Result<Self, ParseError> {
        Ok(Self { graph: trig::parse(trig)?, schema: Schema::parse(shapes)? })
    }
}
