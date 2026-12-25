//! Dòng đánh dấu mô hình viết cuối câu trả lời; người đọc không thấy, lịch sử chat thì có.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    /// Ontology thiếu dữ liệu cho một phần câu hỏi.
    Missing,
    OutOfScope,
}

const TOKENS: &[(&str, Mark)] = &[("[[THIEU_DU_LIEU]]", Mark::Missing), ("[[NGOAI_PHAM_VI]]", Mark::OutOfScope)];

/// Cắt dấu khỏi luồng chữ. Phần đuôi có thể là đầu của một dấu thì giữ lại chờ mảnh sau.
#[derive(Default)]
pub struct MarkFilter {
    pending: String,
    marks: Vec<Mark>,
}

impl MarkFilter {
    pub fn feed(&mut self, text: &str) -> String {
        self.pending.push_str(text);
        for (token, mark) in TOKENS {
            if self.pending.contains(token) {
                self.pending = self.pending.replace(token, "");
                if !self.marks.contains(mark) {
                    self.marks.push(*mark);
                }
            }
        }
        let held = TOKENS.iter().map(|(token, _)| overlap(&self.pending, token)).max().unwrap_or_default();
        let tail = self.pending.split_off(self.pending.len() - held);
        std::mem::replace(&mut self.pending, tail)
    }

    /// Phần còn giữ khi luồng kết thúc.
    pub fn flush(&mut self) -> String {
        std::mem::take(&mut self.pending)
    }

    pub fn into_marks(self) -> Vec<Mark> {
        self.marks
    }
}

/// Độ dài đoạn cuối của `text` trùng với đoạn đầu của `token` (ASCII).
fn overlap(text: &str, token: &str) -> usize {
    (1..token.len()).rev().find(|size| text.ends_with(&token[..*size])).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&str]) -> (String, Vec<Mark>) {
        let mut filter = MarkFilter::default();
        let mut shown: String = chunks.iter().map(|chunk| filter.feed(chunk)).collect();
        shown.push_str(&filter.flush());
        (shown, filter.into_marks())
    }

    #[test]
    fn a_mark_split_across_chunks_never_reaches_the_reader() {
        let (shown, marks) = run(&["Không có hạn nộp.\n[", "[THIEU_DU", "_LIEU]", "]"]);
        assert_eq!((shown.as_str(), marks), ("Không có hạn nộp.\n", vec![Mark::Missing]));
    }

    #[test]
    fn ordinary_brackets_pass_through() {
        let (shown, marks) = run(&["Xem [Quy chế", "](https://ntu.edu.vn) [", "2]\n[[NGOAI_PHAM_VI]]"]);
        assert_eq!(shown, "Xem [Quy chế](https://ntu.edu.vn) [2]\n");
        assert_eq!(marks, vec![Mark::OutOfScope]);
    }
}
