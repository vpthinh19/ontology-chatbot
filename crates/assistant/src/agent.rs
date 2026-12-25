//! Vòng agent: gọi mô hình, chạy công cụ khi mô hình yêu cầu, lặp tới khi có câu trả lời.

use std::collections::BTreeMap;
use std::sync::Arc;

use async_stream::try_stream;
use futures::{Stream, StreamExt};
use serde_json::Value;

use crate::llm::{ChatModel, LlmError, Message, ToolCall, ToolCallDelta};
use crate::marks::{Mark, MarkFilter};
use crate::tool::{self, Lookup};

/// Trần số lần gọi mô hình trong một lượt; câu thường cần hai: tra cứu rồi trả lời.
pub const MAX_STEPS: usize = 4;

#[derive(Clone, Debug, PartialEq)]
pub enum AgentEvent {
    TextDelta(String),
    LookupStarted(Vec<String>),
    /// JSON kết quả mà mô hình nhận được.
    LookupFinished(String),
    Completed {
        answer: String,
        marks: Vec<Mark>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error(transparent)]
    Model(#[from] LlmError),
    #[error("mô hình đòi quá {MAX_STEPS} bước")]
    TooManySteps,
    #[error("mô hình gọi công cụ lạ: {0}")]
    UnknownTool(String),
    #[error("tham số tra cứu sai dạng: {0}")]
    BadArguments(#[from] serde_json::Error),
}

pub struct Agent {
    model: Arc<dyn ChatModel>,
    lookup: Arc<dyn Lookup>,
    tools: Value,
}

impl Agent {
    pub fn new(model: Arc<dyn ChatModel>, lookup: Arc<dyn Lookup>) -> Self {
        Self { model, lookup, tools: tool::declaration() }
    }

    /// Trả lời tin nhắn cuối của `conversation`.
    pub fn stream(
        &self,
        system_prompt: &str,
        conversation: Vec<Message>,
    ) -> impl Stream<Item = Result<AgentEvent, AgentError>> + Send + '_ {
        let mut messages = vec![Message::System { content: system_prompt.to_owned() }];
        messages.extend(conversation);
        try_stream! {
            let mut filter = MarkFilter::default();
            for _ in 0..MAX_STEPS {
                let mut text = String::new();
                let mut calls = PendingCalls::default();
                {
                    let mut deltas = self.model.stream(&messages, &self.tools);
                    while let Some(delta) = deltas.next().await {
                        let delta = delta?;
                        delta.tool_calls.into_iter().for_each(|call| calls.add(call));
                        let shown = filter.feed(&delta.content);
                        if !shown.is_empty() {
                            text.push_str(&shown);
                            yield AgentEvent::TextDelta(shown);
                        }
                    }
                }
                let rest = filter.flush();
                if !rest.is_empty() {
                    text.push_str(&rest);
                    yield AgentEvent::TextDelta(rest);
                }
                let calls = calls.finish();
                if calls.is_empty() {
                    let answer = text.trim_end().to_owned();
                    yield AgentEvent::Completed { answer, marks: filter.into_marks() };
                    return;
                }
                let content = Some(text).filter(|text| !text.is_empty());
                messages.push(Message::Assistant { content, tool_calls: calls.clone() });
                for call in calls {
                    let keywords = keywords(&call)?;
                    yield AgentEvent::LookupStarted(keywords.clone());
                    let result = self.lookup.lookup(&keywords);
                    yield AgentEvent::LookupFinished(result.clone());
                    messages.push(Message::Tool { tool_call_id: call.id, content: result });
                }
            }
            Err(AgentError::TooManySteps)?;
        }
    }
}

fn keywords(call: &ToolCall) -> Result<Vec<String>, AgentError> {
    if call.function.name != tool::NAME {
        return Err(AgentError::UnknownTool(call.function.name.clone()));
    }
    let arguments: tool::Arguments = serde_json::from_str(&call.function.arguments)?;
    Ok(arguments.keywords)
}

/// Lời gọi công cụ đang chảy về từng mảnh, gom theo chỉ số.
#[derive(Default)]
struct PendingCalls(BTreeMap<usize, ToolCall>);

impl PendingCalls {
    fn add(&mut self, delta: ToolCallDelta) {
        let call = self.0.entry(delta.index).or_default();
        call.id.push_str(&delta.id);
        call.function.name.push_str(&delta.name);
        call.function.arguments.push_str(&delta.arguments);
        call.extra_content = delta.extra_content.or(call.extra_content.take());
    }

    fn finish(self) -> Vec<ToolCall> {
        self.0.into_values().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use futures::stream::{self, BoxStream};
    use serde_json::json;

    use super::*;
    use crate::llm::Delta;

    /// Mô hình giả: mỗi lần gọi phát một chuỗi mảnh dựng sẵn và ghi lại hội thoại nhận được.
    #[derive(Default)]
    struct Script {
        replies: Mutex<Vec<Vec<Delta>>>,
        requests: Mutex<Vec<Value>>,
    }

    impl ChatModel for Script {
        fn stream<'a>(&'a self, messages: &'a [Message], _: &'a Value) -> BoxStream<'a, Result<Delta, LlmError>> {
            self.requests.lock().unwrap().push(json!(messages));
            let reply = self.replies.lock().unwrap().remove(0);
            stream::iter(reply.into_iter().map(Ok)).boxed()
        }
    }

    struct Echo;

    impl Lookup for Echo {
        fn lookup(&self, keywords: &[String]) -> String {
            format!("kết quả {}", keywords.join("+"))
        }
    }

    fn text(content: &str) -> Delta {
        Delta { content: content.into(), ..Delta::default() }
    }

    fn call(id: &str, name: &str, arguments: &str) -> Delta {
        let delta =
            ToolCallDelta { id: id.into(), name: name.into(), arguments: arguments.into(), ..Default::default() };
        Delta { tool_calls: vec![delta], ..Delta::default() }
    }

    async fn run(replies: Vec<Vec<Delta>>) -> (Vec<Result<AgentEvent, AgentError>>, Vec<Value>) {
        let script = Arc::new(Script { replies: Mutex::new(replies), ..Script::default() });
        let agent = Agent::new(script.clone(), Arc::new(Echo));
        let question = vec![Message::User { content: "Học phí?".into() }];
        let events = agent.stream("lời nhắc", question).collect().await;
        let requests = script.requests.lock().unwrap().clone();
        (events, requests)
    }

    #[tokio::test]
    async fn a_streamed_tool_call_is_run_and_its_result_goes_back_to_the_model() {
        let (events, requests) = run(vec![
            vec![call("call-1", tool::NAME, "{\"key"), call("", "", "words\":[\"học phí\"]}")],
            vec![text("Một tín chỉ "), text("có mức phí.\n[[THIEU_DU_LIEU]]")],
        ])
        .await;

        let events: Vec<_> = events.into_iter().map(Result::unwrap).collect();
        assert_eq!(events[0], AgentEvent::LookupStarted(vec!["học phí".into()]));
        assert_eq!(events[1], AgentEvent::LookupFinished("kết quả học phí".into()));
        let answer = "Một tín chỉ có mức phí.".to_owned();
        assert_eq!(events.last(), Some(&AgentEvent::Completed { answer, marks: vec![Mark::Missing] }));
        assert_eq!(
            requests[1],
            json!([
                {"role": "system", "content": "lời nhắc"},
                {"role": "user", "content": "Học phí?"},
                {"role": "assistant", "content": null, "tool_calls": [{
                    "id": "call-1", "type": "function",
                    "function": {"name": tool::NAME, "arguments": "{\"keywords\":[\"học phí\"]}"},
                }]},
                {"role": "tool", "tool_call_id": "call-1", "content": "kết quả học phí"},
            ])
        );
    }

    #[tokio::test]
    async fn the_provider_signature_goes_back_untouched() {
        let mut signed = call("c", tool::NAME, r#"{"keywords":["x"]}"#);
        signed.tool_calls[0].extra_content = Some(json!({"google": {"thought_signature": "chữ ký"}}));
        let (_, requests) = run(vec![vec![signed], vec![text("xong")]]).await;
        assert_eq!(requests[1][2]["tool_calls"][0]["extra_content"]["google"]["thought_signature"], "chữ ký");
    }

    #[tokio::test]
    async fn an_unknown_tool_or_an_endless_loop_ends_the_turn() {
        let (events, _) = run(vec![vec![call("x", "shell", "{}")]]).await;
        assert!(matches!(events[..], [Err(AgentError::UnknownTool(_))]));

        let again = || vec![call("x", tool::NAME, r#"{"keywords":["x"]}"#)];
        let (events, _) = run((0..MAX_STEPS).map(|_| again()).collect()).await;
        assert!(matches!(events.last(), Some(Err(AgentError::TooManySteps))));
    }
}
