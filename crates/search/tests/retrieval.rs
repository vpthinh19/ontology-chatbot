//! Bộ câu cố định `resources/end-to-end/retrieval.json`: câu đang tra đúng thì không được tụt.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use ontology::trig;
use search::SearchEngine;
use serde::Deserialize;

const ONTOLOGY: &[u8] = include_bytes!("../../../resources/ontology/ontology.trig");
const QUESTIONS: &[u8] = include_bytes!("../../../resources/end-to-end/retrieval.json");
const BASELINE: &[u8] = include_bytes!("../../../resources/end-to-end/retrieval-baseline.json");
/// Số câu có mục đúng ở hạng 1, đo ngày 25/12/2026.
const FIRST_RANKED: usize = 42;

#[derive(Deserialize)]
struct QuestionSet {
    #[serde(rename = "cau_hoi")]
    questions: Vec<Question>,
}

#[derive(Deserialize)]
struct Question {
    id: String,
    #[serde(rename = "tu_khoa")]
    keywords: Vec<String>,
    #[serde(rename = "node_dung")]
    expected: Vec<String>,
    #[serde(rename = "nhan_dung")]
    expected_labels: Vec<String>,
    #[serde(rename = "ngoai_pham_vi")]
    out_of_scope: Option<String>,
}

#[derive(Deserialize)]
struct Baseline {
    #[serde(rename = "dat")]
    found: BTreeSet<String>,
    #[serde(rename = "tong")]
    total: usize,
}

impl Question {
    /// Hạng của mục đúng, đếm từ 1.
    fn rank(&self, engine: &SearchEngine) -> Option<usize> {
        let labels: Vec<_> = self.expected_labels.iter().map(|label| label.trim().to_lowercase()).collect();
        let results = engine.search(&self.keywords).results;
        let position = results.iter().position(|result| {
            let is_expected = |name: &String| name.trim_start_matches(':') == result.entity.name();
            self.expected.iter().any(is_expected) || labels.contains(&result.profile.label.trim().to_lowercase())
        });
        position.map(|position| position + 1)
    }
}

#[test]
fn no_question_that_used_to_be_retrieved_is_lost() {
    let engine = SearchEngine::new(trig::parse(ONTOLOGY).unwrap(), 5);
    let QuestionSet { mut questions } = serde_json::from_slice(QUESTIONS).unwrap();
    questions.retain(|question| question.out_of_scope.is_none());
    let baseline: Baseline = serde_json::from_slice(BASELINE).unwrap();
    assert_eq!(questions.len(), baseline.total);

    let ranks: Vec<_> = questions.iter().map(|question| (&question.id, question.rank(&engine))).collect();
    let lost: Vec<_> = ranks.iter().filter(|(id, rank)| rank.is_none() && baseline.found.contains(*id)).collect();
    assert!(lost.is_empty(), "{lost:?}");
    let first = ranks.iter().filter(|(_, rank)| *rank == Some(1)).count();
    assert!(first >= FIRST_RANKED, "chỉ còn {first} câu ở hạng 1");
}
