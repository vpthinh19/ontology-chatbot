//! Lý do từ chối một phép sửa, kèm chỗ sai để form tô đỏ đúng ô.

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    Invalid,
    NotFound,
    Conflict,
}

#[derive(Clone, Debug, thiserror::Error)]
#[error("{message}")]
pub struct EditError {
    pub refusal: Refusal,
    pub message: String,
    pub problems: Vec<Problem>,
    /// Làm được nhưng sẽ xoá dữ liệu: cần người sửa đồng ý rồi gửi lại.
    pub needs_confirmation: bool,
}

impl EditError {
    pub fn new(refusal: Refusal, message: impl Into<String>, problems: Vec<Problem>) -> Self {
        Self { refusal, message: message.into(), problems, needs_confirmation: false }
    }

    pub fn invalid(message: impl Into<String>, problems: Vec<Problem>) -> Self {
        Self::new(Refusal::Invalid, message, problems)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(Refusal::NotFound, message, Vec::new())
    }

    pub fn conflict(message: impl Into<String>) -> Self {
        Self::new(Refusal::Conflict, message, Vec::new())
    }

    /// Lỗi chỉ có một chỗ sai: câu báo chung cũng là câu báo của ô đó.
    pub fn at(refusal: Refusal, problem: Problem) -> Self {
        Self::new(refusal, problem.message.clone(), vec![problem])
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub message: String,
    /// Dòng thứ mấy của form thực thể.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    /// Phần của form: `label`, `altLabels`, `id`, `name`, `fields`.
    #[serde(rename = "where", skip_serializing_if = "Option::is_none")]
    pub part: Option<&'static str>,
    /// Ô thứ mấy của form lớp, và phần sai trong ô đó.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub entity: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub property: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

impl Problem {
    pub fn new(message: impl Into<String>) -> Self {
        Self { message: message.into(), ..Self::default() }
    }

    pub fn in_part(part: &'static str, message: impl Into<String>) -> Self {
        Self { part: Some(part), ..Self::new(message) }
    }
}
