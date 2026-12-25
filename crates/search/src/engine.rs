//! Engine: chấm điểm thực thể theo từ khoá và đọc hồ sơ của các thực thể đứng đầu.

use std::collections::BTreeMap;

use ontology::{Graph, Iri};

use crate::analyzer;
use crate::bm25::Bm25Index;
use crate::profile::Profile;
use crate::rows::{self, Row};

/// Số dòng tốt nhất xét cho mỗi từ khoá.
const ROWS_PER_KEYWORD: usize = 20;

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub entity: Iri,
    pub score: f64,
    /// Các dòng đã khớp, điểm cao trước.
    pub matched: Vec<String>,
    pub profile: Profile,
}

#[derive(Clone, Debug, Default)]
pub struct SearchResponse {
    pub results: Vec<SearchResult>,
    /// Từ khoá không khớp dòng nào.
    pub unmatched: Vec<String>,
}

pub struct SearchEngine {
    graph: Graph,
    rows: Vec<Row>,
    index: Bm25Index,
    top_k: usize,
}

/// Điểm tích luỹ của một thực thể.
#[derive(Default)]
struct Candidate {
    score: f64,
    rows: BTreeMap<usize, f64>,
}

impl SearchEngine {
    pub fn new(graph: Graph, top_k: usize) -> Self {
        let rows = rows::build(&graph);
        let terms: Vec<_> = rows.iter().map(|row| analyzer::terms(&row.text)).collect();
        Self { index: Bm25Index::build(&terms), graph, rows, top_k }
    }

    /// Điểm thực thể là tổng, qua các từ khoá, của dòng khớp tốt nhất; thực thể nhiều dòng
    /// không được cộng dồn. Không có ngưỡng điểm.
    pub fn search<S: AsRef<str>>(&self, keywords: &[S]) -> SearchResponse {
        let mut candidates: BTreeMap<&Iri, Candidate> = BTreeMap::new();
        let mut unmatched = Vec::new();
        for keyword in keywords.iter().map(AsRef::as_ref) {
            let hits = self.index.search(&analyzer::terms(keyword), ROWS_PER_KEYWORD);
            if hits.is_empty() {
                unmatched.push(keyword.to_owned());
            }
            let mut best: BTreeMap<&Iri, f64> = BTreeMap::new();
            for (row, score) in hits {
                let entity = &self.rows[row].entity;
                let matched = candidates.entry(entity).or_default().rows.entry(row).or_default();
                *matched = matched.max(score);
                let best = best.entry(entity).or_default();
                *best = best.max(score);
            }
            for (entity, score) in best {
                candidates.entry(entity).or_default().score += score;
            }
        }
        let mut ranked: Vec<_> = candidates.into_iter().collect();
        ranked.sort_by(|a, b| b.1.score.total_cmp(&a.1.score).then(a.0.cmp(b.0)));
        ranked.truncate(self.top_k);
        let results = ranked.into_iter().map(|(entity, candidate)| self.result(entity, candidate)).collect();
        SearchResponse { results, unmatched }
    }

    fn result(&self, entity: &Iri, candidate: Candidate) -> SearchResult {
        let mut rows: Vec<_> = candidate.rows.into_iter().collect();
        rows.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        SearchResult {
            entity: entity.clone(),
            score: candidate.score,
            matched: rows.into_iter().map(|(row, _)| self.rows[row].text.clone()).collect(),
            profile: Profile::read(&self.graph, entity),
        }
    }
}
