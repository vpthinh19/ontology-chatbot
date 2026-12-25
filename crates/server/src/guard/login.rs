//! Chặn dò mật khẩu: sai liên tiếp thì phải chờ, mỗi lần sai thêm thì chờ gấp đôi.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

const FREE_ATTEMPTS: u32 = 5;
const FIRST_LOCK: Duration = Duration::from_secs(60);
const MAX_LOCK: Duration = Duration::from_secs(3600);
/// Im lặng chừng này thì quên các lần sai cũ.
const FORGET_AFTER: Duration = Duration::from_secs(2 * 3600);

struct Failures {
    count: u32,
    last: Instant,
}

impl Failures {
    fn lock(&self) -> Duration {
        match self.count.checked_sub(FREE_ATTEMPTS) {
            Some(extra) => FIRST_LOCK.saturating_mul(2_u32.saturating_pow(extra)).min(MAX_LOCK),
            None => Duration::ZERO,
        }
    }
}

/// Đếm riêng từng địa chỉ IP, nên một người dò không khoá được người khác.
#[derive(Default)]
pub struct LoginThrottle(Mutex<HashMap<String, Failures>>);

impl LoginThrottle {
    /// Thời gian còn phải chờ; `None` khi được thử.
    pub fn wait(&self, ip: &str, now: Instant) -> Option<Duration> {
        let failures = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = failures.get(ip)?;
        (entry.last + entry.lock()).checked_duration_since(now).filter(|wait| !wait.is_zero())
    }

    pub fn failed(&self, ip: &str, now: Instant) {
        let mut failures = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        failures.retain(|_, entry| now.duration_since(entry.last) < FORGET_AFTER);
        let entry = failures.entry(ip.to_owned()).or_insert(Failures { count: 0, last: now });
        entry.count += 1;
        entry.last = now;
    }

    pub fn succeeded(&self, ip: &str) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).remove(ip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeated_failures_lock_only_the_address_that_made_them() {
        let throttle = LoginThrottle::default();
        let start = Instant::now();
        (0..FREE_ATTEMPTS).for_each(|_| throttle.failed("a", start));
        assert_eq!(throttle.wait("a", start), Some(FIRST_LOCK));
        assert_eq!(throttle.wait("b", start), None);

        let later = start + FIRST_LOCK;
        assert_eq!(throttle.wait("a", later), None);
        throttle.failed("a", later);
        assert_eq!(throttle.wait("a", later), Some(FIRST_LOCK * 2));
        throttle.succeeded("a");
        assert_eq!(throttle.wait("a", later), None);
    }
}
