//! Chặn lạm dụng trước khi tốn tiền mô hình. Bộ đếm nằm trong bộ nhớ từng bản dịch vụ.

mod budget;
mod login;
mod queue;
mod rate;

use std::time::{Duration, Instant};

use crate::clock;
use crate::config::LimitConfig;

use budget::DailyBudget;
use rate::RateLimiter;

pub use login::LoginThrottle;
pub use queue::{Admission, TurnGate};

/// Số câu được hỏi dồn trước khi bị tính nhịp.
const SESSION_BURST: u32 = 5;
const IP_BURST: u32 = 30;

/// Người gửi câu hỏi, dựa vào những gì webui chuyển tới.
#[derive(Clone, Debug)]
pub struct Visitor {
    /// `None` khi webui không gửi địa chỉ; khi đó chỉ tính theo phiên và ngân sách ngày.
    pub ip: Option<String>,
    pub session: String,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    TooFast { retry_after: Duration },
    BudgetSpent,
}

pub struct ChatGuard {
    sessions: RateLimiter,
    addresses: RateLimiter,
    budget: DailyBudget,
}

impl ChatGuard {
    pub fn new(limits: &LimitConfig) -> Self {
        Self {
            sessions: RateLimiter::per_minute(limits.per_session, SESSION_BURST),
            addresses: RateLimiter::per_minute(limits.per_ip, IP_BURST),
            budget: DailyBudget::new(limits.daily_turns),
        }
    }

    /// Tính một câu hỏi của `visitor`.
    pub fn admit(&self, visitor: &Visitor) -> Result<(), Refusal> {
        let now = Instant::now();
        let too_fast = |retry_after| Refusal::TooFast { retry_after };
        if let Some(ip) = &visitor.ip {
            self.addresses.check(ip, now).map_err(too_fast)?;
        }
        self.sessions.check(&visitor.session, now).map_err(too_fast)?;
        if self.budget.take(clock::now().date_naive()) { Ok(()) } else { Err(Refusal::BudgetSpent) }
    }
}
