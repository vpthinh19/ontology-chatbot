//! Một lượt hỏi đáp: vào cửa, chạy trợ lý, đẩy sự kiện cho trang, rồi ghi lịch sử.

use std::convert::Infallible;
use std::sync::Arc;
use std::time::{Duration, Instant};

use assistant::llm::{LlmError, Message};
use assistant::{AgentError, AgentEvent};
use axum::body::Bytes;
use futures::{Stream, StreamExt};
use serde::Serialize;
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_stream::wrappers::ReceiverStream;

use super::chat::wait_text;
use crate::clock;
use crate::events::Event;
use crate::guard::Admission;
use crate::service::Service;
use crate::storage::{ChatRecord, LookupSummary, Outcome};

/// Hạn của cả lượt. Cộng với hạn chờ hàng phải dưới 60 giây: Vercel cắt sau mức đó.
const TURN_TIMEOUT: Duration = Duration::from_secs(45);
const QUEUE_TIMEOUT: Duration = Duration::from_secs(15);
const EVENT_BUFFER: usize = 64;

/// Lời báo cho người dùng.
mod notice {
    pub const BUSY: &str = "Hệ thống đang có nhiều người hỏi cùng lúc. Bạn chờ một chút rồi gửi lại nhé.";
    pub const QUEUE_TIMEOUT: &str = "Hệ thống vẫn đang bận nên chưa tới lượt bạn. Bạn thử gửi lại sau ít phút nhé.";
    pub const TIMEOUT: &str = "Mô hình đã quá thời gian chờ. Bạn vui lòng thử lại, hoặc hỏi ngắn hơn.";
    pub const TOO_MANY_STEPS: &str = "Câu hỏi này làm mình tra đi tra lại mà chưa ra kết quả. Bạn thử hỏi ngắn hơn, \
                                      hoặc tách thành từng ý nhỏ.";
    pub const MODEL_ERROR: &str = "Mình chưa kết nối được với mô hình ngôn ngữ. Bạn thử gửi lại sau ít phút nhé.";
    pub const EMPTY_ANSWER: &str = "Xin lỗi, mình chưa tạo được câu trả lời cho câu hỏi này. Bạn thử hỏi lại, hoặc \
                                    tách thành từng ý nhỏ hơn.";
}

pub struct Question {
    pub text: String,
    /// Lịch sử cộng câu hỏi này.
    pub conversation: Vec<Message>,
    pub by_admin: bool,
    pub session: String,
}

/// Sự kiện gửi tới trang.
#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum PageEvent<'a> {
    Queued { position: usize },
    LookupStarted { keywords: String },
    LookupFinished,
    TextDelta { content: &'a str },
    Completed { content: &'a str },
    Error { content: &'a str },
}

/// Lượt dừng trước khi có câu trả lời.
struct Failure {
    outcome: Outcome,
    /// `None` khi trang đã đóng.
    notice: Option<String>,
    detail: String,
}

impl Failure {
    fn new(outcome: Outcome, notice: &str) -> Self {
        Self { outcome, notice: Some(notice.to_owned()), detail: String::new() }
    }

    fn page_closed() -> Self {
        Self { outcome: Outcome::Abandoned, notice: None, detail: String::new() }
    }
}

impl From<AgentError> for Failure {
    fn from(error: AgentError) -> Self {
        let detail = error.to_string();
        let failure = match error {
            AgentError::TooManySteps => Self::new(Outcome::TooManySteps, notice::TOO_MANY_STEPS),
            AgentError::Model(LlmError::Timeout) => Self::new(Outcome::Timeout, notice::TIMEOUT),
            AgentError::Model(LlmError::Busy { retry_after }) => {
                let wait = wait_text(Duration::from_secs_f64(retry_after));
                let notice = format!("Hệ thống đang nhận quá nhiều câu hỏi. Bạn thử gửi lại sau khoảng {wait} nhé.");
                Self::new(Outcome::RateLimited, &notice)
            }
            _ => Self::new(Outcome::Error, notice::MODEL_ERROR),
        };
        Self { detail, ..failure }
    }
}

/// Chạy lượt trong tác vụ riêng, nên trang đóng giữa chừng thì lượt vẫn được ghi lại.
///
/// Luồng chỉ khép sau khi ghi xong: Cloud Run cấp CPU cho tới lúc phản hồi kết thúc.
pub fn start(service: Arc<Service>, question: Question) -> impl Stream<Item = Result<Bytes, Infallible>> {
    let (page, events) = mpsc::channel(EVENT_BUFFER);
    let tasks = service.tasks.clone();
    tasks.spawn(async move {
        let turn = Turn::new(&service, question, page);
        futures::join!(turn.run(), service.ontology.refresh_if_due());
    });
    ReceiverStream::new(events).map(Ok)
}

struct Turn<'a> {
    service: &'a Service,
    page: mpsc::Sender<Bytes>,
    conversation: Vec<Message>,
    record: ChatRecord,
    started: Instant,
}

impl<'a> Turn<'a> {
    fn new(service: &'a Service, question: Question, page: mpsc::Sender<Bytes>) -> Self {
        let now = clock::now();
        let record = ChatRecord {
            id: clock::new_id(&now),
            session: question.session,
            time: clock::iso(&now),
            question: question.text,
            admin: question.by_admin,
            ..ChatRecord::default()
        };
        Self { service, page, conversation: question.conversation, record, started: Instant::now() }
    }

    async fn run(mut self) {
        let page = self.page.clone();
        let result = tokio::select! {
            result = self.converse() => result,
            () = page.closed() => Err(Failure::page_closed()),
        };
        if let Err(failure) = result {
            self.record.outcome = failure.outcome;
            let notice = failure.notice.unwrap_or_default();
            if !notice.is_empty() {
                let _ = self.send(&PageEvent::Error { content: &notice }).await;
            }
            self.record.error = if failure.detail.is_empty() { notice } else { failure.detail };
        }
        self.finish().await;
    }

    async fn converse(&mut self) -> Result<(), Failure> {
        // Giữ giấy phép tới hết lượt.
        let _permit = match self.service.gate.enter() {
            Admission::Entered(permit) => permit,
            Admission::Full => return Err(Failure::new(Outcome::Busy, notice::BUSY)),
            Admission::Queued(ticket) => {
                self.send(&PageEvent::Queued { position: ticket.position }).await?;
                let permit = ticket.wait(QUEUE_TIMEOUT).await;
                permit.ok_or_else(|| Failure::new(Outcome::QueueTimeout, notice::QUEUE_TIMEOUT))?
            }
        };
        let answer = timeout(TURN_TIMEOUT, self.answer()).await;
        answer.unwrap_or_else(|_| Err(Failure::new(Outcome::Timeout, notice::TIMEOUT)))
    }

    async fn answer(&mut self) -> Result<(), Failure> {
        let service = self.service;
        let snapshot = service.ontology.snapshot();
        let conversation = std::mem::take(&mut self.conversation);
        let mut events = std::pin::pin!(service.agent.stream(&snapshot.system_prompt, conversation));
        let mut keywords = Vec::new();
        while let Some(event) = events.next().await {
            match event? {
                AgentEvent::TextDelta(text) => {
                    self.record.answer.push_str(&text);
                    self.send(&PageEvent::TextDelta { content: &text }).await?;
                }
                AgentEvent::LookupStarted(sent) => {
                    self.send(&PageEvent::LookupStarted { keywords: sent.join(" · ") }).await?;
                    keywords = sent;
                }
                AgentEvent::LookupFinished(result) => {
                    self.record.lookups.push(LookupSummary::new(std::mem::take(&mut keywords), &result));
                    self.send(&PageEvent::LookupFinished).await?;
                }
                AgentEvent::Completed { answer, marks } => {
                    let empty = answer.is_empty();
                    self.record.answer = if empty { notice::EMPTY_ANSWER.to_owned() } else { answer };
                    self.record.marks = marks;
                    self.record.outcome = Outcome::Ok;
                    self.send(&PageEvent::Completed { content: &self.record.answer }).await?;
                }
            }
        }
        Ok(())
    }

    async fn send(&self, event: &PageEvent<'_>) -> Result<(), Failure> {
        let json = serde_json::to_string(event).expect("sự kiện luôn ghi được thành JSON");
        let chunk = Bytes::from(format!("data: {json}\n\n"));
        self.page.send(chunk).await.map_err(|_| Failure::page_closed())
    }

    async fn finish(mut self) {
        self.record.duration_ms = u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX);
        let record = self.record.with_flags();
        tracing::info!(
            turn = record.id,
            outcome = ?record.outcome,
            lookups = record.lookups.len(),
            answer_chars = record.answer.chars().count(),
            total_ms = record.duration_ms,
            error = record.error,
            "xong một lượt"
        );
        self.service.events.publish(Event::ChatTurn(Box::new(record))).await;
    }
}
