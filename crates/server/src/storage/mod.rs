//! Lưu trữ: một giao diện kho đối tượng, và các kho dữ liệu dựng trên nó.

mod audit;
mod chats;
mod gcs;
mod local;
mod ontology;
mod revocations;
pub mod token;

use std::collections::BTreeMap;

use async_trait::async_trait;

pub use audit::{AuditEntry, AuditLog};
pub use chats::{ChatArchive, ChatRecord, LookupSummary, Outcome, REVIEW_STATES, View};
pub use gcs::{GcsLocation, GcsStore};
pub use local::LocalStore;
pub use ontology::{EditFailure, OntologyRepository};
pub use revocations::Revocations;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// Đối tượng đã bị ghi bởi nơi khác từ lần đọc gần nhất.
    #[error("{0} đã được ghi bởi một phiên khác")]
    Stale(String),
    #[error("không có {0}")]
    NotFound(String),
    #[error("kho lưu trữ lỗi: {0}")]
    Backend(String),
}

pub type Metadata = BTreeMap<String, String>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Object {
    pub data: Vec<u8>,
    /// Đổi mỗi khi nội dung được ghi.
    pub generation: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub metadata: Metadata,
}

#[derive(Clone, Debug)]
pub struct Upload {
    pub data: Vec<u8>,
    pub content_type: &'static str,
    pub metadata: Metadata,
}

impl Upload {
    pub fn new(data: Vec<u8>, content_type: &'static str) -> Self {
        Self { data, content_type, metadata: Metadata::new() }
    }
}

/// Điều kiện để một lần ghi được chấp nhận; không thoả thì `StoreError::Stale`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Condition {
    /// Chỉ khi đối tượng chưa có.
    Absent,
    Generation(String),
}

/// Kho đối tượng. Tên là đường dẫn tương đối, ngăn bằng `/`.
#[async_trait]
pub trait ObjectStore: Send + Sync {
    async fn read(&self, name: &str) -> Result<Option<Object>, StoreError>;
    async fn generation(&self, name: &str) -> Result<Option<String>, StoreError>;
    /// Trả số thế hệ mới.
    async fn write(&self, name: &str, upload: Upload, condition: Condition) -> Result<String, StoreError>;
    /// Đổi các khoá nêu trong `changes`, giữ khoá khác; trả toàn bộ metadata mới.
    async fn update_metadata(&self, name: &str, changes: Metadata) -> Result<Metadata, StoreError>;
    /// Đối tượng có tên bắt đầu bằng `prefix` và không đứng trước `start`, xếp theo tên.
    async fn list(&self, prefix: &str, start: &str) -> Result<Vec<Listed>, StoreError>;
    async fn delete(&self, name: &str) -> Result<(), StoreError>;
}
