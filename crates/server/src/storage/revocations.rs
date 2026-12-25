//! Phiên quản trị đã đăng xuất, để cookie bị lấy cắp không dùng tiếp được.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

use super::{Condition, ObjectStore, StoreError, Upload};

const NAME: &str = "revoked-sessions.json";
/// Đăng xuất ở một bản dịch vụ có hiệu lực ở các bản khác sau tối đa chừng này.
const CACHE: Duration = Duration::from_secs(30);
/// Số lần thử lại khi hai nơi cùng ghi.
const WRITE_ATTEMPTS: usize = 3;

/// Mã phiên → hạn của phiên (giây Unix); hết hạn thì không cần nhớ nữa.
type Revoked = BTreeMap<String, i64>;

pub struct Revocations {
    store: Arc<dyn ObjectStore>,
    cached: Mutex<Option<(Revoked, Instant)>>,
}

impl Revocations {
    pub fn new(store: Arc<dyn ObjectStore>) -> Self {
        Self { store, cached: Mutex::default() }
    }

    pub async fn contains(&self, session: &str) -> Result<bool, StoreError> {
        let mut cached = self.cached.lock().await;
        if let Some((revoked, read_at)) = &*cached
            && read_at.elapsed() < CACHE
        {
            return Ok(revoked.contains_key(session));
        }
        let (revoked, _) = self.read().await?;
        let found = revoked.contains_key(session);
        *cached = Some((revoked, Instant::now()));
        Ok(found)
    }

    pub async fn add(&self, session: &str, expires: i64, now: i64) -> Result<(), StoreError> {
        let mut cached = self.cached.lock().await;
        let mut result = Ok(());
        for _ in 0..WRITE_ATTEMPTS {
            let (mut revoked, condition) = self.read().await?;
            revoked.retain(|_, expires| *expires > now);
            revoked.insert(session.to_owned(), expires);
            let data = serde_json::to_vec(&revoked).map_err(|error| StoreError::Backend(error.to_string()))?;
            result = self.store.write(NAME, Upload::new(data, "application/json"), condition).await.map(drop);
            *cached = Some((revoked, Instant::now()));
            if !matches!(result, Err(StoreError::Stale(_))) {
                break;
            }
        }
        result
    }

    async fn read(&self) -> Result<(Revoked, Condition), StoreError> {
        let Some(object) = self.store.read(NAME).await? else { return Ok((Revoked::new(), Condition::Absent)) };
        let revoked = serde_json::from_slice(&object.data).map_err(|error| StoreError::Backend(error.to_string()))?;
        Ok((revoked, Condition::Generation(object.generation)))
    }
}
