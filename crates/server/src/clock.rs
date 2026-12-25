//! Giờ Việt Nam và mã định danh theo thời gian.

use chrono::{DateTime, FixedOffset, SecondsFormat, Utc};

pub type Time = DateTime<FixedOffset>;

const UTC_OFFSET_SECONDS: i32 = 7 * 3600;

pub fn now() -> Time {
    Utc::now().with_timezone(&FixedOffset::east_opt(UTC_OFFSET_SECONDS).expect("+07:00 hợp lệ"))
}

pub fn iso(time: &Time) -> String {
    time.to_rfc3339_opts(SecondsFormat::Secs, false)
}

/// `20261225T093000123456-a1b2c3`: xếp theo chữ cũng là xếp theo thời gian.
pub fn new_id(time: &Time) -> String {
    format!("{}-{:06x}", time.format("%Y%m%dT%H%M%S%6f"), rand::random::<u32>() & 0xff_ffff)
}

/// Phần triệu giây không bắt buộc: bản ghi cũ chỉ ghi tới giây.
pub fn is_id(text: &str) -> bool {
    let digits =
        |text: &str, lengths: &[usize]| lengths.contains(&text.len()) && text.bytes().all(|byte| byte.is_ascii_digit());
    let is_suffix = |text: &str| text.len() == 6 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let parts = text.split_once('T').and_then(|(day, rest)| Some((day, rest.split_once('-')?)));
    parts.is_some_and(|(day, (time, suffix))| digits(day, &[8]) && digits(time, &[6, 12]) && is_suffix(suffix))
}

/// `2026-12-25` từ mã hợp lệ; dùng làm thư mục.
pub fn day_of(id: &str) -> String {
    format!("{}-{}-{}", &id[..4], &id[4..6], &id[6..8])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_valid_sortable_and_carry_their_day() {
        let time = now();
        let id = new_id(&time);
        assert!(is_id(&id), "{id}");
        assert_eq!(day_of(&id), time.format("%Y-%m-%d").to_string());
        assert!(is_id("20260901T080000-0a1b2c"));
        for bad in ["", "../x", "20260901T080000-0a1b2", "20260901T0800-0a1b2c", "20260901T080000-0A1B2C", "ếT-"] {
            assert!(!is_id(bad), "{bad}");
        }
    }
}
