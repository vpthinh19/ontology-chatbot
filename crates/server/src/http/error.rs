//! Phản hồi lỗi. Trang web hiện thẳng trường `detail`.

use std::time::Duration;

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::http::header::RETRY_AFTER;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use ontology::edit::{EditError, Problem, Refusal};
use serde::Serialize;

use crate::storage::{EditFailure, StoreError};

#[derive(Debug)]
pub struct ApiError {
    status: StatusCode,
    retry_after: Option<Duration>,
    body: Body,
}

#[derive(Debug, Default, Serialize)]
struct Body {
    detail: String,
    /// Phần sau chỉ có khi một phép sửa ontology bị từ chối.
    #[serde(skip_serializing_if = "Option::is_none")]
    errors: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    details: Option<Vec<Problem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirm: Option<bool>,
}

impl ApiError {
    pub fn new(status: StatusCode, detail: impl Into<String>) -> Self {
        Self { status, retry_after: None, body: Body { detail: detail.into(), ..Body::default() } }
    }

    pub fn retry_after(mut self, wait: Duration) -> Self {
        self.retry_after = Some(wait);
        self
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = (self.status, Json(self.body)).into_response();
        if let Some(wait) = self.retry_after {
            response.headers_mut().insert(RETRY_AFTER, HeaderValue::from(wait.as_secs().max(1)));
        }
        response
    }
}

impl From<JsonRejection> for ApiError {
    fn from(rejection: JsonRejection) -> Self {
        match rejection.status() {
            StatusCode::PAYLOAD_TOO_LARGE => Self::new(StatusCode::PAYLOAD_TOO_LARGE, "Nội dung gửi lên quá lớn."),
            _ => Self::new(StatusCode::BAD_REQUEST, "Nội dung gửi lên phải là JSON đúng dạng."),
        }
    }
}

impl From<EditError> for ApiError {
    fn from(error: EditError) -> Self {
        let status = match error.refusal {
            Refusal::Invalid => StatusCode::BAD_REQUEST,
            Refusal::NotFound => StatusCode::NOT_FOUND,
            Refusal::Conflict => StatusCode::CONFLICT,
        };
        let body = Body {
            detail: error.message,
            errors: Some(error.problems.iter().map(|problem| problem.message.clone()).collect()),
            details: Some(error.problems),
            confirm: Some(error.needs_confirmation),
        };
        Self { status, retry_after: None, body }
    }
}

impl From<EditFailure> for ApiError {
    fn from(failure: EditFailure) -> Self {
        match failure {
            EditFailure::Rejected(error) => error.into(),
            EditFailure::Outdated => Self::new(
                StatusCode::CONFLICT,
                "Ontology vừa được sửa ở một phiên khác. Dữ liệu mới đã được tải; hãy mở lại thực thể và sửa lại.",
            ),
            EditFailure::Storage(error) => {
                tracing::error!(%error, "không lưu được ontology");
                let detail = "Chưa lưu được lên kho lưu trữ; hãy tải lại trang để xem bản hiện tại rồi thử lại.";
                Self::new(StatusCode::SERVICE_UNAVAILABLE, detail)
            }
        }
    }
}

impl From<StoreError> for ApiError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::NotFound(_) => Self::new(StatusCode::NOT_FOUND, "Không có mục này."),
            error => {
                tracing::error!(%error, "kho lưu trữ lỗi");
                Self::new(StatusCode::SERVICE_UNAVAILABLE, "Kho lưu trữ đang lỗi; hãy thử lại sau ít phút.")
            }
        }
    }
}
