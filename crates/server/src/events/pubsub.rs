//! Phát tin lên Cloud Pub/Sub và đọc tin mà Pub/Sub đẩy tới.

use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::Client;
use serde::Deserialize;
use serde_json::json;

use super::Event;
use crate::storage::StoreError;
use crate::storage::token::TokenSource;

const API: &str = "https://pubsub.googleapis.com/v1";

pub struct PubSubTopic {
    http: Client,
    token: Arc<TokenSource>,
    /// `projects/<dự án>/topics/<chủ đề>`.
    name: String,
}

impl PubSubTopic {
    pub fn new(http: Client, token: Arc<TokenSource>, name: &str) -> Self {
        Self { http, token, name: name.to_owned() }
    }

    pub async fn publish(&self, event: &Event) -> Result<(), StoreError> {
        let data = serde_json::to_vec(event).map_err(|error| StoreError::Backend(error.to_string()))?;
        let request = self
            .http
            .post(format!("{API}/{}:publish", self.name))
            .bearer_auth(self.token.get().await?)
            .json(&json!({ "messages": [{ "data": STANDARD.encode(data) }] }));
        request.send().await?.error_for_status()?;
        Ok(())
    }
}

/// Sự kiện trong thân yêu cầu push; `None` khi sai dạng.
pub fn decode_push(body: &[u8]) -> Option<Event> {
    #[derive(Deserialize)]
    struct Push {
        message: Message,
    }
    #[derive(Deserialize)]
    struct Message {
        data: String,
    }
    let push: Push = serde_json::from_slice(body).ok()?;
    serde_json::from_slice(&STANDARD.decode(push.message.data).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::ChatRecord;

    #[test]
    fn a_pushed_event_decodes_to_what_was_published() {
        let event = Event::ChatTurn(Box::new(ChatRecord { question: "học phí?".into(), ..ChatRecord::default() }));
        let data = STANDARD.encode(serde_json::to_vec(&event).unwrap());
        let body = json!({"message": {"data": data, "messageId": "1"}, "subscription": "s"}).to_string();
        assert_eq!(decode_push(body.as_bytes()), Some(event));
        assert_eq!(decode_push(b"{}"), None);
    }
}
