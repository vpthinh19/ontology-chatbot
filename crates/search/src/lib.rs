//! Tra cứu ontology: từ khoá → dòng khớp (BM25) → thực thể → hồ sơ gom theo nguồn.

mod analyzer;
mod bm25;
mod engine;
mod facts;
mod profile;
mod rows;

pub use engine::{SearchEngine, SearchResponse, SearchResult};
pub use profile::{Citation, Fact, Profile, SourceGroup};
