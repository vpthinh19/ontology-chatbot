//! BM25 dạng Lucene (Robertson & Zaragoza 2009), điểm tính sẵn khi dựng chỉ mục.

use std::collections::HashMap;

const K1: f64 = 1.5;
const B: f64 = 0.75;

pub struct Bm25Index {
    /// Âm tiết → (dòng, điểm đóng góp).
    postings: HashMap<String, Vec<(usize, f64)>>,
}

impl Bm25Index {
    /// Mỗi dòng là danh sách âm tiết không lặp, nên tần suất trong dòng luôn bằng 1.
    pub fn build(rows: &[Vec<String>]) -> Self {
        let count = rows.len() as f64;
        let average_length = rows.iter().map(Vec::len).sum::<usize>() as f64 / count.max(1.0);
        let mut postings: HashMap<String, Vec<(usize, f64)>> = HashMap::new();
        for (row, terms) in rows.iter().enumerate() {
            let length_norm = K1 * (1.0 - B + B * terms.len() as f64 / average_length);
            for term in terms {
                postings.entry(term.clone()).or_default().push((row, 1.0 / (1.0 + length_norm)));
            }
        }
        for entries in postings.values_mut() {
            let frequency = entries.len() as f64;
            let idf = (1.0 + (count - frequency + 0.5) / (frequency + 0.5)).ln();
            entries.iter_mut().for_each(|(_, score)| *score *= idf);
        }
        Self { postings }
    }

    /// Các dòng điểm cao nhất, xếp theo điểm rồi số dòng. Mọi dòng đồng điểm với dòng thứ
    /// `limit` đều được giữ, để kết quả không phụ thuộc cách phân định đồng điểm.
    pub fn search(&self, terms: &[String], limit: usize) -> Vec<(usize, f64)> {
        let mut scores: HashMap<usize, f64> = HashMap::new();
        for (row, score) in terms.iter().filter_map(|term| self.postings.get(term)).flatten() {
            *scores.entry(*row).or_default() += score;
        }
        let mut hits: Vec<_> = scores.into_iter().collect();
        hits.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        if let Some(&(_, threshold)) = limit.checked_sub(1).and_then(|last| hits.get(last)) {
            hits.truncate(hits.partition_point(|(_, score)| *score >= threshold));
        }
        hits
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(rows: &[&str]) -> Bm25Index {
        Bm25Index::build(&rows.iter().map(|row| crate::analyzer::terms(row)).collect::<Vec<_>>())
    }

    fn rows(index: &Bm25Index, query: &str, limit: usize) -> Vec<usize> {
        index.search(&crate::analyzer::terms(query), limit).into_iter().map(|(row, _)| row).collect()
    }

    #[test]
    fn a_shorter_row_with_the_same_match_ranks_first() {
        let index = index(&["học phí học kỳ hè", "học phí", "ký túc xá"]);
        assert_eq!(rows(&index, "học phí", 10), [1, 0]);
        assert!(rows(&index, "bóng đá", 10).is_empty());
    }

    #[test]
    fn rows_tied_with_the_last_one_are_all_kept() {
        let index = index(&["học phí", "học bổng", "học lại", "thư viện"]);
        assert_eq!(rows(&index, "học", 2), [0, 1, 2]);
        assert_eq!(rows(&index, "học phí", 1), [0]);
    }
}
