//! Chạy với máy chủ HTTP thật trên localhost thay cho nhà cung cấp mô hình.

use std::sync::Arc;

use axum::body::Bytes;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde_json::json;

use super::*;
use crate::llm::{Endpoint, Provider, ToolCall};

type Requests = Arc<Mutex<Vec<Value>>>;

fn answer(text: &str) -> String {
    format!("data: {}\n\ndata: [DONE]\n\n", json!({"choices": [{"delta": {"content": text}}]}))
}

/// Máy chủ trả lần lượt `replies` (mã, thân, độ trễ ms); hết thì lặp lại phần tử cuối.
async fn server(replies: Vec<(u16, String, u64)>) -> (String, Requests) {
    let requests = Requests::default();
    let seen = requests.clone();
    let handler = move |body: Bytes| {
        let (seen, replies) = (seen.clone(), replies.clone());
        async move {
            let position = {
                let mut seen = seen.lock().unwrap();
                seen.push(serde_json::from_slice(&body).unwrap());
                seen.len().min(replies.len()) - 1
            };
            let (status, body, delay) = replies[position].clone();
            tokio::time::sleep(Duration::from_millis(delay)).await;
            let status = StatusCode::from_u16(status).unwrap();
            (status, [("retry-after", "0")], body).into_response() as Response
        }
    };
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1/", listener.local_addr().unwrap());
    let app = axum::Router::new().route("/v1/chat/completions", post(handler));
    tokio::spawn(async move { axum::serve(listener, app).await });
    (url, requests)
}

fn client(url: &str, provider: Provider) -> ChatClient {
    let endpoint = Endpoint { provider, base_url: url.into(), api_key: "key".into(), model: url.into() };
    ChatClient::new(endpoint, reqwest::Client::builder()).unwrap()
}

async fn ask(model: &dyn ChatModel, messages: &[Message]) -> Result<String, LlmError> {
    let deltas: Vec<_> = model.stream(messages, &json!([])).collect().await;
    deltas.into_iter().map(|delta| delta.map(|delta| delta.content)).collect()
}

fn question() -> Vec<Message> {
    vec![Message::System { content: "lời nhắc".into() }, Message::User { content: "hỏi".into() }]
}

#[tokio::test]
async fn a_transient_failure_is_retried_before_any_word_is_shown() {
    let (url, requests) = server(vec![(503, String::new(), 0), (200, answer("xong"), 0)]).await;
    assert_eq!(ask(&client(&url, Provider::Lightning), &question()).await.unwrap(), "xong");
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0],
        json!({
            "model": url,
            "messages": [{"role": "system", "content": "lời nhắc"}, {"role": "user", "content": "hỏi"}],
            "tools": [], "tool_choice": "auto", "stream": true,
        })
    );
}

#[tokio::test]
async fn an_overload_that_never_lifts_ends_as_busy() {
    let (url, requests) = server(vec![(429, String::new(), 0)]).await;
    let error = ask(&client(&url, Provider::Lightning), &question()).await.unwrap_err();
    assert!(matches!(error, LlmError::Busy { .. }));
    assert_eq!(requests.lock().unwrap().len(), 4);
}

#[tokio::test]
async fn a_rejected_key_is_not_retried() {
    let (url, requests) = server(vec![(401, "khoá sai".into(), 0)]).await;
    let error = ask(&client(&url, Provider::Lightning), &question()).await.unwrap_err();
    assert!(matches!(error, LlmError::Status { status: 401, .. }));
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_slow_or_broken_endpoint_hands_over_and_is_skipped_next_turn() {
    let (slow, slow_requests) = server(vec![(200, answer("muộn"), 400)]).await;
    let (spare, _) = server(vec![(200, answer("xong"), 0)]).await;
    let clients = vec![client(&slow, Provider::Lightning), client(&spare, Provider::Lightning)];
    let chain = Fallback::new(clients).with_first_chunk(Duration::from_millis(60));
    assert_eq!(ask(&chain, &question()).await.unwrap(), "xong");
    assert_eq!(ask(&chain, &question()).await.unwrap(), "xong");
    assert_eq!(slow_requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn the_last_endpoint_is_given_all_the_time_it_needs() {
    let (broken, _) = server(vec![(500, String::new(), 0)]).await;
    let (slow, _) = server(vec![(200, answer("muộn nhưng có"), 200)]).await;
    let clients = vec![client(&broken, Provider::Lightning), client(&slow, Provider::Lightning)];
    let chain = Fallback::new(clients).with_first_chunk(Duration::from_millis(40));
    assert_eq!(ask(&chain, &question()).await.unwrap(), "muộn nhưng có");
}

#[tokio::test]
async fn an_endpoint_that_broke_after_speaking_is_not_replaced() {
    let half = answer("nửa câu").replace("data: [DONE]\n\n", "");
    let (broken, _) = server(vec![(200, half, 0)]).await;
    let (spare, spare_requests) = server(vec![(200, answer("xong"), 0)]).await;
    let chain = Fallback::new(vec![client(&broken, Provider::Lightning), client(&spare, Provider::Lightning)]);
    assert!(matches!(ask(&chain, &question()).await, Err(LlmError::Truncated)));
    assert!(spare_requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn the_spare_provider_reads_lookups_as_words_and_gets_its_own_instructions() {
    let (broken, _) = server(vec![(500, String::new(), 0)]).await;
    let (gemini, requests) = server(vec![(200, answer("xong"), 0)]).await;
    let chain = Fallback::new(vec![client(&broken, Provider::Lightning), client(&gemini, Provider::Gemini)]);
    let mut messages = question();
    messages.push(Message::Assistant { content: None, tool_calls: vec![ToolCall::default()] });
    messages.push(Message::Tool { tool_call_id: "c".into(), content: "nộp qua VNPAY".into() });
    ask(&chain, &messages).await.unwrap();

    let sent = requests.lock().unwrap()[0]["messages"].clone();
    assert!(sent[0]["content"].as_str().unwrap().starts_with("lời nhắc\n\nMỗi nguồn chỉ nhắc MỘT lần"));
    assert_eq!(sent[2], json!({"role": "user", "content": "Kết quả tra cứu:\nnộp qua VNPAY"}));
    assert_eq!(sent.as_array().unwrap().len(), 3);
}
