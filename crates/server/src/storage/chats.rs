//! Lịch sử chat: mỗi lượt một tệp `<ngày bắt đầu phiên>/<mã phiên>/<mã lượt>.json`.
//!
//! Tóm tắt nằm trong metadata, nên liệt kê không phải tải từng tệp.

use std::collections::BTreeMap;
use std::sync::Arc;

use assistant::Mark;
use chrono::Days;
use futures::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};

use super::{Condition, Listed, Metadata, ObjectStore, StoreError, Upload};
use crate::clock;

/// Chưa xem · cần bổ sung · đã xử lý · không cần xử lý.
pub const REVIEW_STATES: &[&str] = &["", "can-bo-sung", "da-xu-ly", "bo-qua"];
const NEEDS_WORK: &str = "can-bo-sung";
/// Trần của phần chữ chép vào metadata (Cloud Storage giới hạn tổng 8 KiB).
const QUESTION_CHARS: usize = 300;
const NOTE_CHARS: usize = 1000;
const PARALLEL_READS: usize = 8;

// --- bản ghi -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Outcome {
    Ok,
    /// Hàng đầy.
    Busy,
    QueueTimeout,
    Timeout,
    TooManySteps,
    /// Nhà cung cấp mô hình quá tải.
    RateLimited,
    Error,
    /// Trang đóng giữa chừng.
    #[default]
    Abandoned,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatRecord {
    pub id: String,
    pub session: String,
    pub time: String,
    pub question: String,
    pub answer: String,
    pub outcome: Outcome,
    /// Chi tiết kỹ thuật cho người quản trị; người dùng chỉ thấy lời báo.
    pub error: String,
    pub admin: bool,
    pub lookups: Vec<LookupSummary>,
    pub marks: Vec<Mark>,
    pub duration_ms: u64,
    pub flags: Vec<String>,
    pub review: Review,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LookupSummary {
    pub keywords: Vec<String>,
    pub status: Option<String>,
    /// Nhãn các mục trả về.
    pub results: Vec<String>,
    pub unmatched: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Review {
    pub state: String,
    pub note: String,
    pub time: Option<String>,
}

impl LookupSummary {
    /// Phần đáng giữ của JSON mà công cụ tra cứu trả cho mô hình.
    pub fn new(keywords: Vec<String>, result: &str) -> Self {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Payload {
            status: Option<String>,
            results: Vec<Item>,
            unmatched: Vec<String>,
        }
        #[derive(Deserialize)]
        struct Item {
            label: String,
        }
        let payload: Payload = serde_json::from_str(result).unwrap_or_default();
        let results = payload.results.into_iter().map(|item| item.label).collect();
        Self { keywords, status: payload.status, results, unmatched: payload.unmatched }
    }
}

impl ChatRecord {
    /// Dấu hiệu cần người xem lại, tính từ chính bản ghi.
    pub fn with_flags(mut self) -> Self {
        let ok = self.outcome == Outcome::Ok;
        let not_found = self.lookups.iter().any(|lookup| lookup.status.as_deref() == Some("not_found"));
        let flags = [
            ("not_found", not_found),
            ("says_missing", self.marks.contains(&Mark::Missing)),
            ("out_of_scope", self.marks.contains(&Mark::OutOfScope)),
            ("no_lookup", ok && self.lookups.is_empty()),
            ("failed", !ok),
        ];
        self.flags = flags.iter().filter(|(_, raised)| *raised).map(|(flag, _)| (*flag).to_owned()).collect();
        self
    }

    fn metadata(&self) -> Metadata {
        let outcome = serde_json::to_value(self.outcome).ok().and_then(|value| value.as_str().map(Into::into));
        let mut metadata = self.review.metadata();
        metadata.extend([
            ("question".into(), self.question.chars().take(QUESTION_CHARS).collect()),
            ("time".into(), self.time.clone()),
            ("outcome".into(), outcome.unwrap_or_default()),
            ("flags".into(), self.flags.join(",")),
            ("admin".into(), if self.admin { "1".into() } else { String::new() }),
        ]);
        metadata
    }
}

impl Review {
    fn metadata(&self) -> Metadata {
        Metadata::from([
            ("review".into(), self.state.clone()),
            ("note".into(), self.note.chars().take(NOTE_CHARS).collect()),
            ("reviewed".into(), self.time.clone().unwrap_or_default()),
        ])
    }

    fn from_metadata(metadata: &Metadata) -> Self {
        let get = |key: &str| metadata.get(key).cloned().unwrap_or_default();
        Self { state: get("review"), note: get("note"), time: Some(get("reviewed")).filter(|time| !time.is_empty()) }
    }
}

// --- danh sách phiên --------------------------------------------------------------

/// Bộ lọc của trang quản trị.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    SaysMissing,
    OutOfScope,
    /// Mô hình tự đánh dấu thiếu dữ liệu hoặc ngoài phạm vi.
    Marked,
    /// Có dấu hiệu mà chưa ai xem.
    Review,
    Flagged,
    Todo,
    Failed,
    #[default]
    #[serde(other)]
    All,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SessionSummary {
    pub session: String,
    pub time: String,
    pub last: String,
    pub turns: usize,
    pub question: String,
    pub flags: Vec<String>,
    pub admin: bool,
    pub todo: usize,
    pub open: usize,
}

struct TurnSummary {
    session: String,
    time: String,
    question: String,
    flags: Vec<String>,
    review: String,
    admin: bool,
}

impl TurnSummary {
    /// `None` khi tên không theo dạng `<ngày>/<phiên>/<lượt>.json`.
    fn read(listed: Listed) -> Option<Self> {
        let mut parts = listed.name.split('/');
        let (_, session, _, None) = (parts.next()?, parts.next()?, parts.next()?, parts.next()) else { return None };
        let get = |key: &str| listed.metadata.get(key).cloned().unwrap_or_default();
        Some(Self {
            session: session.to_owned(),
            time: get("time"),
            question: get("question"),
            flags: get("flags").split(',').filter(|flag| !flag.is_empty()).map(Into::into).collect(),
            review: get("review"),
            admin: get("admin") == "1",
        })
    }

    fn matches(&self, view: View, query: &str) -> bool {
        let has = |flag: &str| self.flags.iter().any(|f| f == flag);
        let shown = match view {
            View::All => true,
            View::SaysMissing => has("says_missing"),
            View::OutOfScope => has("out_of_scope"),
            View::Marked => has("says_missing") || has("out_of_scope"),
            View::Review => self.is_open(),
            View::Flagged => !self.flags.is_empty(),
            View::Todo => self.review == NEEDS_WORK,
            View::Failed => has("failed"),
        };
        shown && (query.is_empty() || self.question.to_lowercase().contains(query))
    }

    fn is_open(&self) -> bool {
        !self.flags.is_empty() && self.review.is_empty()
    }
}

impl SessionSummary {
    fn new(turns: &[TurnSummary]) -> Option<Self> {
        let (first, last) = (turns.first()?, turns.last()?);
        let mut flags: Vec<String> = Vec::new();
        for flag in turns.iter().flat_map(|turn| &turn.flags) {
            if !flags.contains(flag) {
                flags.push(flag.clone());
            }
        }
        Some(Self {
            session: first.session.clone(),
            time: first.time.clone(),
            last: last.time.clone(),
            turns: turns.len(),
            question: first.question.clone(),
            flags,
            admin: turns.iter().any(|turn| turn.admin),
            todo: turns.iter().filter(|turn| turn.review == NEEDS_WORK).count(),
            open: turns.iter().filter(|turn| turn.is_open()).count(),
        })
    }
}

// --- kho ---------------------------------------------------------------------------

#[derive(Clone)]
pub struct ChatArchive(Arc<dyn ObjectStore>);

impl ChatArchive {
    pub fn new(store: Arc<dyn ObjectStore>) -> Self {
        Self(store)
    }

    /// Ghi lặp lại cùng một lượt không đổi gì, kể cả khi lượt đó đã được xem xét.
    pub async fn write(&self, record: &ChatRecord) -> Result<(), StoreError> {
        let name = turn_name(&record.session, &record.id)?;
        let data = serde_json::to_vec(record).map_err(|error| StoreError::Backend(error.to_string()))?;
        let upload = Upload { data, content_type: "application/json", metadata: record.metadata() };
        match self.0.write(&name, upload, Condition::Absent).await {
            Ok(_) | Err(StoreError::Stale(_)) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Các phiên bắt đầu trong `days` ngày có ít nhất một lượt khớp bộ lọc, mới nhất trước.
    pub async fn list(
        &self,
        days: u64,
        view: View,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SessionSummary>, StoreError> {
        let today = clock::now().date_naive();
        let since = today.checked_sub_days(Days::new(days.saturating_sub(1))).unwrap_or(today);
        let mut sessions: BTreeMap<String, Vec<TurnSummary>> = BTreeMap::new();
        for listed in self.0.list("", &since.to_string()).await? {
            if let Some(turn) = TurnSummary::read(listed) {
                sessions.entry(turn.session.clone()).or_default().push(turn);
            }
        }
        let query = query.to_lowercase();
        let matching = sessions.values().rev().filter(|turns| turns.iter().any(|turn| turn.matches(view, &query)));
        Ok(matching.filter_map(|turns| SessionSummary::new(turns)).take(limit).collect())
    }

    /// Mọi lượt của phiên, theo thứ tự.
    pub async fn session(&self, session: &str) -> Result<Vec<ChatRecord>, StoreError> {
        let turns = self.turns_of(session).await?;
        let reads = stream::iter(turns).map(|turn| async move { self.record(&turn.name, &turn.metadata).await });
        reads.buffered(PARALLEL_READS).try_collect().await
    }

    pub async fn review(&self, session: &str, turn: &str, state: &str, note: &str) -> Result<ChatRecord, StoreError> {
        let name = turn_name(session, turn)?;
        let review = Review { state: state.into(), note: note.into(), time: Some(clock::iso(&clock::now())) };
        let metadata = self.0.update_metadata(&name, review.metadata()).await?;
        self.record(&name, &metadata).await
    }

    pub async fn delete_turn(&self, session: &str, turn: &str) -> Result<(), StoreError> {
        self.0.delete(&turn_name(session, turn)?).await
    }

    pub async fn delete_session(&self, session: &str) -> Result<(), StoreError> {
        for turn in self.turns_of(session).await? {
            self.0.delete(&turn.name).await?;
        }
        Ok(())
    }

    async fn turns_of(&self, session: &str) -> Result<Vec<Listed>, StoreError> {
        let folder = session_folder(session)?;
        let turns = self.0.list(&folder, &folder).await?;
        if turns.is_empty() { Err(StoreError::NotFound(session.into())) } else { Ok(turns) }
    }

    /// Trạng thái xem xét lấy từ metadata, vì xem xét không ghi lại nội dung tệp.
    async fn record(&self, name: &str, metadata: &Metadata) -> Result<ChatRecord, StoreError> {
        let object = self.0.read(name).await?.ok_or_else(|| StoreError::NotFound(name.into()))?;
        let mut record: ChatRecord =
            serde_json::from_slice(&object.data).map_err(|error| StoreError::Backend(error.to_string()))?;
        record.review = Review::from_metadata(metadata);
        Ok(record)
    }
}

fn session_folder(session: &str) -> Result<String, StoreError> {
    let valid = clock::is_id(session).then(|| format!("{}/{session}/", clock::day_of(session)));
    valid.ok_or_else(|| StoreError::NotFound(session.into()))
}

fn turn_name(session: &str, turn: &str) -> Result<String, StoreError> {
    let folder = session_folder(session)?;
    clock::is_id(turn).then(|| format!("{folder}{turn}.json")).ok_or_else(|| StoreError::NotFound(turn.into()))
}

#[cfg(test)]
#[path = "chats_tests.rs"]
mod tests;
