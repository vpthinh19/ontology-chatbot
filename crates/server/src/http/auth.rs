//! Khoá dịch vụ, địa chỉ người dùng và phiên quản trị.

use std::sync::Arc;

use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::hmac;
use axum::extract::{FromRequestParts, Request, State};
use axum::http::header::{AUTHORIZATION, COOKIE, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::error::ApiError;
use super::{ADMIN_TOKEN, CLIENT_IP};
use crate::clock;
use crate::service::Service;
use crate::storage::{Revocations, StoreError};

const COOKIE_NAME: &str = "ontchatbot_admin";
/// Cookie đi kèm cả đường hỏi đáp, để gắn nhãn câu mà quản trị tự hỏi thử.
const COOKIE_PATH: &str = "/api";
const SESSION_SECONDS: i64 = 8 * 3600;
const MAX_IP_CHARS: usize = 45;

// --- khoá dịch vụ ------------------------------------------------------------------

/// Chỉ webui biết khoá này. Không đặt khoá thì không kiểm.
pub async fn require_backend_token(State(service): State<Arc<Service>>, request: Request, next: Next) -> Response {
    let expected = service.config.access.backend_token.get();
    if expected.is_none_or(|expected| bearer(request.headers()).is_some_and(|token| same(token, expected))) {
        return next.run(request).await;
    }
    let mut response = ApiError::new(StatusCode::UNAUTHORIZED, "Unauthorized").into_response();
    response.headers_mut().insert(WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    response
}

pub fn bearer(headers: &HeaderMap) -> Option<&str> {
    let (scheme, token) = text(headers, &AUTHORIZATION)?.split_once(' ')?;
    scheme.eq_ignore_ascii_case("bearer").then_some(token)
}

/// Địa chỉ mà webui ghi lại; chỉ tin được vì yêu cầu đã qua khoá dịch vụ.
pub fn client_ip(headers: &HeaderMap) -> Option<String> {
    text(headers, &CLIENT_IP).filter(|ip| !ip.is_empty() && ip.len() <= MAX_IP_CHARS).map(Into::into)
}

fn text<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    headers.get(name)?.to_str().ok()
}

/// So sánh không lộ vị trí khác nhau qua thời gian chạy.
pub fn same(candidate: &str, expected: &str) -> bool {
    verify_slices_are_equal(candidate.as_bytes(), expected.as_bytes()).is_ok()
}

// --- phiên quản trị ----------------------------------------------------------------

/// Cookie `v2.<hạn>.<mã phiên>.<chữ ký>`; khoá ký suy ra từ mật khẩu, nên đổi mật khẩu là mọi
/// phiên cũ hết hiệu lực.
pub struct AdminSessions {
    key: hmac::Key,
    revocations: Revocations,
}

#[derive(Debug, PartialEq, Eq)]
struct Session {
    expires: i64,
    id: String,
}

impl AdminSessions {
    pub fn new(admin_token: &str, revocations: Revocations) -> Self {
        let master = hmac::Key::new(hmac::HMAC_SHA256, admin_token.as_bytes());
        let derived = hmac::sign(&master, b"ontchatbot admin session v2");
        Self { key: hmac::Key::new(hmac::HMAC_SHA256, derived.as_ref()), revocations }
    }

    pub fn open(&self) -> String {
        let session = Session { expires: now() + SESSION_SECONDS, id: format!("{:032x}", rand::random::<u128>()) };
        set_cookie(&self.encode(&session), SESSION_SECONDS)
    }

    /// Huỷ phiên trong cookie; trả lệnh xoá cookie.
    pub async fn close(&self, headers: &HeaderMap) -> Result<String, StoreError> {
        if let Some(session) = self.decode(headers, now()) {
            self.revocations.add(&session.id, session.expires, now()).await?;
        }
        Ok(set_cookie("", 0))
    }

    pub async fn is_open(&self, headers: &HeaderMap) -> bool {
        let Some(session) = self.decode(headers, now()) else { return false };
        // Không đọc được danh sách huỷ thì từ chối.
        !self.revocations.contains(&session.id).await.unwrap_or(true)
    }

    fn encode(&self, session: &Session) -> String {
        let signed = format!("v2.{}.{}", session.expires, session.id);
        let signature = URL_SAFE_NO_PAD.encode(hmac::sign(&self.key, signed.as_bytes()));
        format!("{signed}.{signature}")
    }

    fn decode(&self, headers: &HeaderMap, now: i64) -> Option<Session> {
        let mut cookies = text(headers, &COOKIE)?.split(';').filter_map(|cookie| cookie.trim().split_once('='));
        let (_, value) = cookies.find(|(name, _)| *name == COOKIE_NAME)?;
        let (signed, signature) = value.rsplit_once('.')?;
        hmac::verify(&self.key, signed.as_bytes(), &URL_SAFE_NO_PAD.decode(signature).ok()?).ok()?;
        let (expires, id) = signed.strip_prefix("v2.")?.split_once('.')?;
        let session = Session { expires: expires.parse().ok()?, id: id.to_owned() };
        (session.expires > now).then_some(session)
    }
}

fn set_cookie(value: &str, max_age: i64) -> String {
    format!("{COOKIE_NAME}={value}; Path={COOKIE_PATH}; Max-Age={max_age}; HttpOnly; Secure; SameSite=Strict")
}

fn now() -> i64 {
    clock::now().timestamp()
}

/// Người quản trị: có phiên, hoặc gửi khoá quản trị trong header (cho script).
pub struct Admin {
    pub ip: Option<String>,
}

impl FromRequestParts<Arc<Service>> for Admin {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, service: &Arc<Service>) -> Result<Self, Self::Rejection> {
        let expected = service.config.access.admin_token.get();
        let by_key =
            text(&parts.headers, &ADMIN_TOKEN).zip(expected).is_some_and(|(key, expected)| same(key, expected));
        if by_key || service.has_admin_session(&parts.headers).await {
            return Ok(Self { ip: client_ip(&parts.headers) });
        }
        Err(ApiError::new(StatusCode::UNAUTHORIZED, "Cần đăng nhập quản trị."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::LocalStore;

    fn sessions(admin_token: &str) -> AdminSessions {
        AdminSessions::new(admin_token, Revocations::new(Arc::new(LocalStore::new("/không-dùng-tới"))))
    }

    fn cookie(value: &str) -> HeaderMap {
        HeaderMap::from_iter([(COOKIE, format!("a=b; {COOKIE_NAME}={value}").parse().unwrap())])
    }

    #[test]
    fn a_session_cookie_is_bound_to_the_admin_token_and_expires() {
        let session = Session { expires: 1000, id: "abc".into() };
        let value = sessions("mật khẩu").encode(&session);
        assert_eq!(sessions("mật khẩu").decode(&cookie(&value), 999), Some(session));
        assert_eq!(sessions("mật khẩu").decode(&cookie(&value), 1000), None);
        assert_eq!(sessions("mật khẩu khác").decode(&cookie(&value), 999), None);
        assert_eq!(sessions("mật khẩu").decode(&cookie(&value.replace("1000", "9000")), 999), None);
        assert_eq!(sessions("mật khẩu").decode(&cookie("rac"), 999), None);
    }
}
