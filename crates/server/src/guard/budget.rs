//! Trần số lượt hỏi mỗi ngày.

use std::sync::{Mutex, PoisonError};

use chrono::NaiveDate;

pub struct DailyBudget {
    limit: u32,
    /// Ngày đang đếm và số lượt đã dùng.
    spent: Mutex<(NaiveDate, u32)>,
}

impl DailyBudget {
    pub fn new(limit: u32) -> Self {
        Self { limit, spent: Mutex::new((NaiveDate::MIN, 0)) }
    }

    pub fn take(&self, today: NaiveDate) -> bool {
        let mut spent = self.spent.lock().unwrap_or_else(PoisonError::into_inner);
        if spent.0 != today {
            *spent = (today, 0);
        }
        let allowed = spent.1 < self.limit;
        spent.1 += u32::from(allowed);
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_budget_is_refilled_each_day() {
        let budget = DailyBudget::new(2);
        let day = NaiveDate::from_ymd_opt(2026, 12, 25).unwrap();
        assert_eq!([(); 3].map(|()| budget.take(day)), [true, true, false]);
        assert!(budget.take(day.succ_opt().unwrap()));
    }
}
