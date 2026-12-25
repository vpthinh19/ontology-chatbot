//! Chuỗi dự phòng: thử lần lượt các điểm cuối tới khi có mảnh trả lời đầu tiên.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use async_stream::try_stream;
use futures::StreamExt;
use futures::stream::BoxStream;
use serde_json::Value;
use tokio::time::timeout;

use super::{ChatClient, ChatModel, Delta, LlmError, Message};

/// Hạn chờ mảnh đầu khi còn điểm cuối khác; gấp đôi mức chậm nhất đo được (1,5 s, 20/09/2026).
const FIRST_CHUNK_TIMEOUT: Duration = Duration::from_secs(3);
/// Điểm cuối vừa hỏng bị bỏ qua trong chừng này.
const COOLDOWN: Duration = Duration::from_secs(120);

struct Link {
    client: ChatClient,
    down_until: Mutex<Option<Instant>>,
}

impl Link {
    fn is_up(&self) -> bool {
        self.down_until.lock().is_ok_and(|until| until.is_none_or(|until| until <= Instant::now()))
    }

    fn set_down_until(&self, until: Option<Instant>) {
        if let Ok(mut down_until) = self.down_until.lock() {
            *down_until = until;
        }
    }
}

pub struct Fallback {
    links: Vec<Link>,
    first_chunk: Duration,
}

impl Fallback {
    /// `clients` theo thứ tự ưu tiên. Chỉ điểm cuối cuối cùng được gọi lại khi lỗi.
    pub fn new(clients: Vec<ChatClient>) -> Self {
        let last = clients.len().saturating_sub(1);
        let links = clients.into_iter().enumerate().map(|(position, client)| Link {
            client: if position == last { client } else { client.without_retries() },
            down_until: Mutex::new(None),
        });
        Self { links: links.collect(), first_chunk: FIRST_CHUNK_TIMEOUT }
    }

    /// Mở sẵn kết nối tới điểm cuối ưu tiên.
    pub async fn preconnect(&self) {
        if let Some(link) = self.links.first() {
            link.client.preconnect().await;
        }
    }

    #[cfg(test)]
    fn with_first_chunk(mut self, limit: Duration) -> Self {
        self.first_chunk = limit;
        self
    }

    /// Điểm cuối đang chạy được; tất cả đều nghỉ thì thử lại từ đầu.
    fn candidates(&self) -> Vec<&Link> {
        let up: Vec<_> = self.links.iter().filter(|link| link.is_up()).collect();
        if up.is_empty() { self.links.iter().collect() } else { up }
    }
}

impl ChatModel for Fallback {
    /// Đã có mảnh tới người đọc thì không đổi điểm cuối nữa, vì câu trả lời sẽ lặp.
    fn stream<'a>(&'a self, messages: &'a [Message], tools: &'a Value) -> BoxStream<'a, Result<Delta, LlmError>> {
        try_stream! {
            let candidates = self.candidates();
            let retold = retell_lookups(messages);
            for (position, link) in candidates.iter().enumerate() {
                let is_last = position + 1 == candidates.len();
                let mut deltas = link.client.stream(if position == 0 { messages } else { &retold }, tools);
                let first = if is_last {
                    deltas.next().await
                } else {
                    timeout(self.first_chunk, deltas.next()).await.unwrap_or(Some(Err(LlmError::Timeout)))
                };
                match first {
                    Some(Err(error)) if !is_last => {
                        tracing::warn!(model = link.client.model(), %error, "điểm cuối hỏng, chuyển sang dự phòng");
                        link.set_down_until(Some(Instant::now() + COOLDOWN));
                    }
                    first => {
                        if let Some(first) = first {
                            yield first?;
                            link.set_down_until(None);
                        }
                        while let Some(delta) = deltas.next().await {
                            yield delta?;
                        }
                        return;
                    }
                }
            }
        }
        .boxed()
    }
}

/// Kể lại kết quả tra cứu thành tin nhắn thường: lời gọi công cụ mang chữ ký của mô hình sinh
/// ra nó, mô hình khác có thể từ chối.
fn retell_lookups(messages: &[Message]) -> Vec<Message> {
    let retell = |message: &Message| match message {
        Message::Assistant { content, tool_calls } if !tool_calls.is_empty() => {
            content.clone().map(|content| Message::Assistant { content: Some(content), tool_calls: Vec::new() })
        }
        Message::Tool { content, .. } => Some(Message::User { content: format!("Kết quả tra cứu:\n{content}") }),
        message => Some(message.clone()),
    };
    messages.iter().filter_map(retell).collect()
}

#[cfg(test)]
#[path = "fallback_tests.rs"]
mod tests;
