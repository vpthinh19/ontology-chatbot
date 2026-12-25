//! Khoá truy cập các API của Google Cloud.

use std::time::{Duration, Instant};

use reqwest::Client;
use serde::Deserialize;
use tokio::sync::Mutex;

use super::StoreError;

const METADATA_URL: &str = "http://metadata.google.internal/computeMetadata/v1/instance/service-accounts/default/token";
/// Xin khoá mới sớm hơn hạn chừng này.
const RENEW_BEFORE: Duration = Duration::from_secs(60);

pub enum TokenSource {
    Fixed(String),
    /// Tài khoản dịch vụ của Cloud Run.
    Metadata {
        http: Client,
        cached: Mutex<Option<(String, Instant)>>,
    },
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: String,
    expires_in: u64,
}

impl TokenSource {
    pub fn new(http: Client, fixed: Option<&str>) -> Self {
        match fixed {
            Some(token) => Self::Fixed(token.to_owned()),
            None => Self::Metadata { http, cached: Mutex::default() },
        }
    }

    pub async fn get(&self) -> Result<String, StoreError> {
        let (http, cached) = match self {
            Self::Fixed(token) => return Ok(token.clone()),
            Self::Metadata { http, cached } => (http, cached),
        };
        let mut cached = cached.lock().await;
        if let Some((token, until)) = &*cached
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let request = http.get(METADATA_URL).header("Metadata-Flavor", "Google");
        let response: TokenResponse = request.send().await?.error_for_status()?.json().await?;
        let lifetime = Duration::from_secs(response.expires_in).saturating_sub(RENEW_BEFORE);
        *cached = Some((response.access_token.clone(), Instant::now() + lifetime));
        Ok(response.access_token)
    }
}

impl From<reqwest::Error> for StoreError {
    fn from(error: reqwest::Error) -> Self {
        Self::Backend(error.without_url().to_string())
    }
}
