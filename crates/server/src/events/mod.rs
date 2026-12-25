//! Sự kiện cần ghi lại sau khi đã trả lời người dùng, và đường đưa chúng tới kho.
//!
//! Có Pub/Sub: phát tin → Pub/Sub gọi lại `POST /events` → ghi; ghi hỏng thì Pub/Sub gửi lại.
//! Không có: ghi thẳng.

pub mod oidc;
mod pubsub;

use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::storage::{AuditEntry, AuditLog, ChatArchive, ChatRecord, StoreError};

pub use pubsub::{PubSubTopic, decode_push};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum Event {
    ChatTurn(Box<ChatRecord>),
    AdminAction(AuditEntry),
}

/// Nơi sự kiện dừng lại. Ghi lặp cùng một sự kiện không đổi gì.
#[derive(Clone)]
pub struct EventSink {
    pub chats: Option<ChatArchive>,
    pub audit: AuditLog,
}

impl EventSink {
    pub async fn handle(&self, event: &Event) -> Result<(), StoreError> {
        match (event, &self.chats) {
            (Event::ChatTurn(record), Some(chats)) => chats.write(record).await,
            (Event::ChatTurn(_), None) => Ok(()),
            (Event::AdminAction(entry), _) => self.audit.write(entry).await,
        }
    }
}

#[derive(Clone)]
pub struct EventBus {
    pub sink: EventSink,
    topic: Option<Arc<PubSubTopic>>,
}

impl EventBus {
    pub fn new(sink: EventSink, topic: Option<PubSubTopic>) -> Self {
        Self { sink, topic: topic.map(Arc::new) }
    }

    /// Không trả lỗi: mất một bản ghi không được làm hỏng câu trả lời.
    pub async fn publish(&self, event: Event) {
        if let Some(topic) = &self.topic {
            match topic.publish(&event).await {
                Ok(()) => return,
                Err(error) => tracing::warn!(%error, "không phát được tin, ghi thẳng"),
            }
        }
        if let Err(error) = self.sink.handle(&event).await {
            tracing::error!(%error, "mất một bản ghi");
        }
    }
}
