//! Một điểm cuối chat-completions, có gọi lại khi lỗi tạm thời.

use std::time::Duration;

use async_stream::try_stream;
use chrono::{DateTime, Utc};
use futures::stream::BoxStream;
use futures::{Stream, StreamExt};
use reqwest::header::RETRY_AFTER;
use serde_json::{Value, json};

use super::sse::{Decoder, Frame};
use super::{ChatModel, Delta, LlmError, Message};

const MAX_RETRIES: u32 = 3;
/// Phải chờ lâu hơn chừng này thì báo người dùng thử lại sau.
const MAX_RETRY_WAIT: f64 = 10.0;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// Im lặng giữa hai mảnh lâu hơn chừng này thì coi như đứt.
const READ_TIMEOUT: Duration = Duration::from_secs(12);
/// Độ dài phần thân lỗi giữ lại cho nhật ký.
const ERROR_BODY_CHARS: usize = 200;

const GEMINI_INSTRUCTIONS: &str = include_str!("../../prompts/gemini.md");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Provider {
    Lightning,
    Gemini,
}

impl Provider {
    /// Lời dặn riêng, nối vào cuối lời nhắc hệ thống.
    fn instructions(self) -> Option<&'static str> {
        match self {
            Self::Lightning => None,
            Self::Gemini => Some(GEMINI_INSTRUCTIONS),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Endpoint {
    pub provider: Provider,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
}

pub struct ChatClient {
    http: reqwest::Client,
    endpoint: Endpoint,
    retries: u32,
}

impl ChatClient {
    /// `http` mang cấu hình TLS; hạn chờ do lớp này đặt.
    pub fn new(endpoint: Endpoint, http: reqwest::ClientBuilder) -> Result<Self, reqwest::Error> {
        let http = http.connect_timeout(CONNECT_TIMEOUT).read_timeout(READ_TIMEOUT).build()?;
        Ok(Self { http, endpoint, retries: MAX_RETRIES })
    }

    /// Không gọi lại: dùng khi còn điểm cuối khác để chuyển sang.
    pub fn without_retries(mut self) -> Self {
        self.retries = 0;
        self
    }

    pub fn model(&self) -> &str {
        &self.endpoint.model
    }

    /// Mở sẵn kết nối TLS để lượt hỏi đầu sau khi khởi động nguội không phải chờ.
    pub async fn preconnect(&self) {
        if let Err(error) = self.http.head(&self.endpoint.base_url).send().await {
            tracing::debug!(%error, "chưa mở sẵn được kết nối tới mô hình");
        }
    }

    fn body(&self, messages: &[Message], tools: &Value) -> Value {
        let mut messages = messages.to_vec();
        if let (Some(extra), Some(Message::System { content })) =
            (self.endpoint.provider.instructions(), messages.first_mut())
        {
            content.push_str("\n\n");
            content.push_str(extra);
        }
        json!({
            "model": self.endpoint.model,
            "messages": messages,
            "tools": tools,
            "tool_choice": "auto",
            "stream": true,
        })
    }

    fn stream_once<'a>(&'a self, body: &'a Value) -> impl Stream<Item = Result<Delta, LlmError>> + Send + 'a {
        try_stream! {
            let url = format!("{}/chat/completions", self.endpoint.base_url.trim_end_matches('/'));
            let request = self.http.post(url).bearer_auth(&self.endpoint.api_key).json(body);
            let response = request.send().await?;
            if !response.status().is_success() {
                Err(status_error(response).await)?;
                return;
            }
            let mut decoder = Decoder::default();
            let mut bytes = response.bytes_stream();
            while let Some(chunk) = bytes.next().await {
                for frame in decoder.push(&chunk?)? {
                    match frame {
                        Frame::Delta(delta) => yield delta,
                        Frame::Done => return,
                    }
                }
            }
            Err(LlmError::Truncated)?;
        }
    }
}

impl ChatModel for ChatClient {
    /// Gọi lại khi lỗi tạm thời, nhưng chỉ khi chưa có mảnh nào phát ra.
    fn stream<'a>(&'a self, messages: &'a [Message], tools: &'a Value) -> BoxStream<'a, Result<Delta, LlmError>> {
        let body = self.body(messages, tools);
        try_stream! {
            for attempt in 0.. {
                let mut emitted = false;
                let mut failure = None;
                {
                    let mut deltas = std::pin::pin!(self.stream_once(&body));
                    while let Some(delta) = deltas.next().await {
                        match delta {
                            Ok(delta) => {
                                emitted = true;
                                yield delta;
                            }
                            Err(error) => failure = Some(error),
                        }
                    }
                }
                let Some(error) = failure else { return };
                if emitted || !is_transient(&error) {
                    Err(error)?;
                    return;
                }
                let wait = wait_before_retry(&error, attempt);
                if attempt == self.retries || wait > MAX_RETRY_WAIT {
                    Err(if is_overload(&error) { LlmError::Busy { retry_after: wait } } else { error })?;
                    return;
                }
                tokio::time::sleep(Duration::from_secs_f64(wait)).await;
            }
        }
        .boxed()
    }
}

async fn status_error(response: reqwest::Response) -> LlmError {
    let status = response.status().as_u16();
    let retry_after = response.headers().get(RETRY_AFTER).and_then(|value| parse_retry_after(value.to_str().ok()?));
    let body = response.text().await.unwrap_or_default();
    let body = body.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(ERROR_BODY_CHARS).collect();
    LlmError::Status { status, retry_after, body }
}

/// `Retry-After`: số giây hoặc ngày giờ HTTP (RFC 9110 §10.2.3).
fn parse_retry_after(value: &str) -> Option<f64> {
    let seconds = value.trim().parse::<f64>().ok().or_else(|| {
        let when = DateTime::parse_from_rfc2822(value.trim()).ok()?;
        Some((when.to_utc() - Utc::now()).as_seconds_f64())
    });
    seconds.map(|seconds| seconds.max(0.0))
}

fn is_transient(error: &LlmError) -> bool {
    match error {
        LlmError::Timeout | LlmError::Transport(_) => true,
        LlmError::Status { status, .. } => matches!(status, 408 | 409 | 429 | 500..),
        _ => false,
    }
}

fn is_overload(error: &LlmError) -> bool {
    matches!(error, LlmError::Status { status: 429 | 503, .. })
}

/// Theo `Retry-After` nếu có; không thì 1, 2, 4… giây cộng nhiễu để các lượt không gọi lại cùng lúc.
fn wait_before_retry(error: &LlmError, attempt: u32) -> f64 {
    match error {
        LlmError::Status { retry_after: Some(seconds), .. } => *seconds,
        _ => f64::from(2_u32.pow(attempt)) + 0.5 * rand::random::<f64>(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_after_may_be_seconds_or_a_date() {
        assert_eq!(parse_retry_after("3"), Some(3.0));
        assert!(parse_retry_after("Wed, 21 Oct 2099 07:28:00 GMT").unwrap() > 60.0);
        assert_eq!(parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT"), Some(0.0));
        assert_eq!(parse_retry_after("mai"), None);
    }

    #[test]
    fn a_rejected_key_is_final_but_an_overload_is_transient() {
        let status = |status| LlmError::Status { status, retry_after: None, body: String::new() };
        assert!(!is_transient(&status(401)));
        assert!(is_transient(&status(503)) && is_overload(&status(503)));
        assert!(is_transient(&status(500)) && !is_overload(&status(500)));
    }
}
