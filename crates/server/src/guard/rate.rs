//! Giới hạn nhịp theo GCRA (ITU-T I.371): mỗi khoá chỉ cần nhớ một mốc thời gian.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Quá số khoá này thì dọn các khoá đã hết hiệu lực.
const SWEEP_AT: usize = 10_000;

pub struct RateLimiter {
    /// Khoảng cách đều giữa hai lượt.
    interval: Duration,
    /// Độ lệch cho phép so với nhịp đều.
    tolerance: Duration,
    /// Khoá → thời điểm lý thuyết của lượt kế tiếp.
    next_arrival: Mutex<HashMap<String, Instant>>,
}

impl RateLimiter {
    pub fn per_minute(rate: u32, burst: u32) -> Self {
        let interval = Duration::from_secs(60) / rate.max(1);
        Self { interval, tolerance: interval * burst.saturating_sub(1), next_arrival: Mutex::default() }
    }

    /// Tính một lượt; `Err` là thời gian phải chờ, và lượt đó không bị tính.
    pub fn check(&self, key: &str, now: Instant) -> Result<(), Duration> {
        let mut next_arrival = self.next_arrival.lock().unwrap_or_else(PoisonError::into_inner);
        if next_arrival.len() > SWEEP_AT {
            next_arrival.retain(|_, arrival| *arrival > now);
        }
        let expected = next_arrival.get(key).copied().unwrap_or(now).max(now);
        let early = expected.duration_since(now);
        if early > self.tolerance {
            return Err(early - self.tolerance);
        }
        next_arrival.insert(key.to_owned(), expected + self.interval);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_burst_passes_then_requests_are_paced() {
        let limiter = RateLimiter::per_minute(6, 3);
        let start = Instant::now();
        assert!((0..3).all(|_| limiter.check("a", start).is_ok()));
        assert_eq!(limiter.check("a", start), Err(Duration::from_secs(10)));
        assert!(limiter.check("b", start).is_ok());
        assert!(limiter.check("a", start + Duration::from_secs(10)).is_ok());
        assert!(limiter.check("a", start + Duration::from_secs(10)).is_err());
    }
}
