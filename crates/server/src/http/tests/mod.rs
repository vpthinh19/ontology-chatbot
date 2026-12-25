//! Kiểm cả dịch vụ qua HTTP, với mô hình giả trên localhost và kho trên đĩa.

mod admin;
mod chat;

use std::sync::Arc;
use std::time::Duration;

use axum::Json;
use axum::body::{Body, to_bytes};
use axum::http::{Request, StatusCode};
use axum::response::Response;
use axum::routing::post;
use clap::Parser;
use serde_json::{Value, json};
use tempfile::TempDir;
use tower::ServiceExt;

use super::router;
use crate::config::Config;
use crate::service::Service;

const BACKEND_TOKEN: &str = "backend-key";
const ADMIN_TOKEN: &str = "admin-key";
/// Câu hỏi khiến mô hình giả im lặng.
const SILENT: &str = "im lặng";
/// Câu hỏi khiến mô hình giả báo lỗi.
const BROKEN: &str = "hỏng";

/// Tuỳ chọn của từng test đứng sau và đè lên mặc định.
#[derive(Parser)]
#[command(args_override_self = true)]
struct Arguments {
    #[command(flatten)]
    config: Config,
}

struct TestServer {
    service: Arc<Service>,
    _folder: TempDir,
}

/// Mô hình giả: tra đúng câu hỏi, rồi trả lời bằng nhãn của mục đầu tiên.
async fn model(Json(request): Json<Value>) -> (StatusCode, String) {
    let last = request["messages"].as_array().unwrap().last().unwrap();
    let content = last["content"].as_str().unwrap();
    let delta = match (last["role"].as_str().unwrap(), content) {
        ("user", SILENT) => {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Value::Null
        }
        ("user", BROKEN) => return (StatusCode::UNAUTHORIZED, "khoá sai".into()),
        ("user", question) => {
            let arguments = json!({ "keywords": [question] }).to_string();
            json!({"tool_calls": [{"index": 0, "id": "c", "function": {
                "name": "lookup_academic_information", "arguments": arguments}}]})
        }
        _ => {
            let result: Value = serde_json::from_str(content).unwrap();
            let label = result["results"][0]["label"].as_str().unwrap_or("không có\n[[THIEU_DU_LIEU]]");
            json!({ "content": format!("Mục: {label}") })
        }
    };
    (StatusCode::OK, format!("data: {}\n\ndata: [DONE]\n\n", json!({"choices": [{"delta": delta}]})))
}

impl TestServer {
    async fn start(options: &[&str]) -> Self {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let model_url = format!("http://{}/v1", listener.local_addr().unwrap());
        let app = axum::Router::new().route("/v1/chat/completions", post(model));
        tokio::spawn(async move { axum::serve(listener, app).await });

        let folder = tempfile::tempdir().unwrap();
        let path = |name: &str| folder.path().join(name).to_str().unwrap().to_owned();
        let (ontology, chats) = (path("ontology/ontology.trig"), path("chats"));
        let mut arguments = vec!["test", "--base-url", &model_url, "--api-key", "key", "--ontology", &ontology];
        arguments.extend(["--chat-log-dir", &chats, "--backend-token", BACKEND_TOKEN, "--admin-token", ADMIN_TOKEN]);
        arguments.extend(options);
        let service = Service::start(Arguments::parse_from(arguments).config).await.unwrap();
        Self { service, _folder: folder }
    }

    async fn send(&self, request: Request<Body>) -> Response {
        router(self.service.clone()).oneshot(request).await.unwrap()
    }

    /// Gửi với khoá dịch vụ; `headers` là các header thêm vào.
    async fn call(&self, method: &str, path: &str, headers: &[(&str, &str)], body: Option<Value>) -> Response {
        let mut request = Request::builder().method(method).uri(path);
        request = request.header("authorization", format!("Bearer {BACKEND_TOKEN}"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let body = match body {
            Some(json) => {
                request = request.header("content-type", "application/json");
                Body::from(json.to_string())
            }
            None => Body::empty(),
        };
        self.send(request.body(body).unwrap()).await
    }

    async fn admin(&self, method: &str, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let response = self.call(method, path, &[("x-admin-token", ADMIN_TOKEN)], body).await;
        (response.status(), json_of(response).await)
    }
}

async fn json_of(response: Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap_or_default()
}

/// Các sự kiện SSE của một phản hồi.
async fn events_of(response: Response) -> Vec<Value> {
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let text = String::from_utf8(body.to_vec()).unwrap();
    text.lines().filter_map(|line| serde_json::from_str(line.strip_prefix("data: ")?).ok()).collect()
}
