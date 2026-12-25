//! Nhật ký quản trị: ai sửa gì, lúc nào. Mỗi việc một tệp `<ngày>/<mã>.json`, chỉ thêm không sửa.

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use super::{Condition, ObjectStore, StoreError, Upload};
use crate::clock;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuditEntry {
    pub id: String,
    pub time: String,
    /// `entity.create`, `class.delete`, `login`…
    pub action: String,
    pub target: String,
    pub ip: Option<String>,
    /// Số thế hệ của ontology.trig sau việc này, để tìm lại đúng phiên bản trong kho.
    pub generation: String,
}

impl AuditEntry {
    pub fn new(action: &str, target: &str, ip: Option<String>, generation: &str) -> Self {
        let now = clock::now();
        Self {
            id: clock::new_id(&now),
            time: clock::iso(&now),
            action: action.into(),
            target: target.into(),
            ip,
            generation: generation.into(),
        }
    }
}

#[derive(Clone)]
pub struct AuditLog(Arc<dyn ObjectStore>);

impl AuditLog {
    pub fn new(store: Arc<dyn ObjectStore>) -> Self {
        Self(store)
    }

    /// Ghi lặp lại cùng một mục không đổi gì: Pub/Sub có thể gửi một tin nhiều lần.
    pub async fn write(&self, entry: &AuditEntry) -> Result<(), StoreError> {
        if !clock::is_id(&entry.id) {
            return Err(StoreError::NotFound(entry.id.clone()));
        }
        let name = format!("{}/{}.json", clock::day_of(&entry.id), entry.id);
        let data = serde_json::to_vec(entry).map_err(|error| StoreError::Backend(error.to_string()))?;
        match self.0.write(&name, Upload::new(data, "application/json"), Condition::Absent).await {
            Ok(_) | Err(StoreError::Stale(_)) => Ok(()),
            Err(error) => Err(error),
        }
    }
}
