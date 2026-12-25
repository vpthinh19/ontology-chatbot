//! Đọc luồng SSE của giao thức chat-completions thành từng `Delta`.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::Value;

use super::{Delta, ToolCallDelta};

#[derive(Debug, PartialEq)]
pub enum Frame {
    Delta(Delta),
    Done,
}

/// Gom byte thành dòng, dòng `data:` thành `Frame`.
#[derive(Default)]
pub struct Decoder {
    buffer: Vec<u8>,
    call_indexes: HashMap<String, usize>,
}

impl Decoder {
    pub fn push(&mut self, bytes: &[u8]) -> Result<Vec<Frame>, serde_json::Error> {
        self.buffer.extend_from_slice(bytes);
        let mut frames = Vec::new();
        while let Some(end) = self.buffer.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buffer.drain(..=end).collect();
            if let Some(data) = line.trim_ascii_end().strip_prefix(b"data:") {
                frames.extend(self.frame(data.trim_ascii_start())?);
            }
        }
        Ok(frames)
    }

    /// `None` với mảnh không mang chữ lẫn lời gọi công cụ.
    fn frame(&mut self, data: &[u8]) -> Result<Option<Frame>, serde_json::Error> {
        if data == b"[DONE]" {
            return Ok(Some(Frame::Done));
        }
        let chunk: Chunk = serde_json::from_slice(data)?;
        let Some(delta) = chunk.choices.into_iter().next().and_then(|choice| choice.delta) else {
            return Ok(None);
        };
        let calls = delta.tool_calls.unwrap_or_default().into_iter().enumerate();
        let tool_calls: Vec<_> = calls.map(|(position, call)| self.tool_call(position, call)).collect();
        let content = delta.content.unwrap_or_default();
        let empty = content.is_empty() && tool_calls.is_empty();
        Ok((!empty).then_some(Frame::Delta(Delta { content, tool_calls })))
    }

    fn tool_call(&mut self, position: usize, call: RawToolCall) -> ToolCallDelta {
        let id = call.id.unwrap_or_default();
        let index = call.index.unwrap_or_else(|| self.index_of(&id, position));
        let function = call.function.unwrap_or_default();
        ToolCallDelta {
            index,
            id,
            name: function.name.unwrap_or_default(),
            arguments: function.arguments.unwrap_or_default(),
            extra_content: call.extra_content,
        }
    }

    /// Google AI Studio không gửi `index`: đánh số theo thứ tự mã lời gọi xuất hiện; mảnh
    /// không mang mã thuộc về lời gọi vừa mở.
    fn index_of(&mut self, id: &str, position: usize) -> usize {
        if id.is_empty() {
            return self.call_indexes.values().max().copied().unwrap_or(position);
        }
        let next = self.call_indexes.len();
        *self.call_indexes.entry(id.to_owned()).or_insert(next)
    }
}

#[derive(Deserialize)]
struct Chunk {
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    delta: Option<RawDelta>,
}

#[derive(Deserialize)]
struct RawDelta {
    content: Option<String>,
    tool_calls: Option<Vec<RawToolCall>>,
}

#[derive(Deserialize)]
struct RawToolCall {
    index: Option<usize>,
    id: Option<String>,
    function: Option<RawFunction>,
    extra_content: Option<Value>,
}

#[derive(Default, Deserialize)]
struct RawFunction {
    name: Option<String>,
    arguments: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deltas(stream: &str, chunk_size: usize) -> Vec<Delta> {
        let mut decoder = Decoder::default();
        let frames = stream.as_bytes().chunks(chunk_size).flat_map(|bytes| decoder.push(bytes).unwrap());
        frames.filter_map(|frame| if let Frame::Delta(delta) = frame { Some(delta) } else { None }).collect()
    }

    #[test]
    fn chunks_cut_anywhere_decode_the_same() {
        let stream = "data: {\"choices\":[{\"delta\":{\"content\":\"học phí\"}}]}\n\n: ghi chú\n\ndata: [DONE]\n\n";
        for size in [1, 7, 1000] {
            assert_eq!(deltas(stream, size), [Delta { content: "học phí".into(), tool_calls: vec![] }]);
        }
    }

    #[test]
    fn calls_without_an_index_are_told_apart_by_id() {
        let call = |id: &str| format!(r#"{{"id":"{id}","function":{{"name":"lookup","arguments":"{{}}"}}}}"#);
        let stream = format!(
            "data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{},{}]}}}}]}}\n\
             data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{\"function\":{{\"arguments\":\"x\"}}}}]}}}}]}}\n",
            call("a"),
            call("b")
        );
        let indexes: Vec<_> = deltas(&stream, 1000).iter().flat_map(|d| &d.tool_calls).map(|c| c.index).collect();
        assert_eq!(indexes, [0, 1, 1]);
    }
}
