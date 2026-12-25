//! Mô hình ngôn ngữ qua giao thức chat-completions (tương thích OpenAI).

mod client;
mod fallback;
mod sse;

use futures::stream::BoxStream;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use client::{ChatClient, Endpoint, Provider};
pub use fallback::Fallback;

/// Nguồn sinh chữ: một điểm cuối, hoặc một chuỗi dự phòng.
pub trait ChatModel: Send + Sync {
    fn stream<'a>(&'a self, messages: &'a [Message], tools: &'a Value) -> BoxStream<'a, Result<Delta, LlmError>>;
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "lowercase")]
pub enum Message {
    System {
        content: String,
    },
    User {
        content: String,
    },
    Assistant {
        content: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        tool_calls: Vec<ToolCall>,
    },
    Tool {
        tool_call_id: String,
        content: String,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub function: FunctionCall,
    /// Dữ liệu riêng của nhà cung cấp. Gemini 3 từ chối (400) nếu không nhận lại nguyên vẹn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extra_content: Option<Value>,
}

impl Default for ToolCall {
    fn default() -> Self {
        Self { id: String::new(), kind: "function".into(), function: FunctionCall::default(), extra_content: None }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct FunctionCall {
    pub name: String,
    pub arguments: String,
}

/// Một mảnh câu trả lời.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Delta {
    pub content: String,
    pub tool_calls: Vec<ToolCallDelta>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolCallDelta {
    /// Các mảnh cùng chỉ số thuộc về một lời gọi.
    pub index: usize,
    pub id: String,
    pub name: String,
    pub arguments: String,
    pub extra_content: Option<Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum LlmError {
    /// Quá tải lâu hơn mức một người đang chat chờ được.
    #[error("dịch vụ mô hình quá tải, thử lại sau {retry_after:.0} giây")]
    Busy { retry_after: f64 },
    #[error("dịch vụ mô hình trả HTTP {status}: {body}")]
    Status { status: u16, retry_after: Option<f64>, body: String },
    #[error("không trả lời trong hạn")]
    Timeout,
    #[error("lỗi kết nối: {0}")]
    Transport(String),
    #[error("luồng kết thúc mà không có [DONE]")]
    Truncated,
    #[error("mảnh dữ liệu sai dạng: {0}")]
    Malformed(#[from] serde_json::Error),
}

impl From<reqwest::Error> for LlmError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() { Self::Timeout } else { Self::Transport(error.without_url().to_string()) }
    }
}
