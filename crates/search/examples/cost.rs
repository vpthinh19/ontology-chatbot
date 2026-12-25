//! Đo chi phí ở README mục 6.8: `cargo run --release -p search --example cost`.

use std::hint::black_box;
use std::time::{Duration, Instant};

use ontology::trig;
use search::SearchEngine;

const ONTOLOGY: &[u8] = include_bytes!("../../../resources/ontology/ontology.trig");
const QUESTIONS: &[u8] = include_bytes!("../../../resources/end-to-end/retrieval.json");
const ROUNDS: usize = 50;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (engine, loading) = measure(ROUNDS, || trig::parse(ONTOLOGY).map(|graph| SearchEngine::new(graph, 5)));
    let engine = engine?;
    println!("nạp và dựng chỉ mục: trung vị {:?}", loading[loading.len() / 2]);

    let set: serde_json::Value = serde_json::from_slice(QUESTIONS)?;
    let mut times = Vec::new();
    for question in set["cau_hoi"].as_array().ok_or("thiếu cau_hoi")? {
        let keywords: Vec<String> = serde_json::from_value(question["tu_khoa"].clone())?;
        times.extend(measure(ROUNDS, || engine.search(&keywords)).1);
    }
    times.sort_unstable();
    println!("một lần tìm: trung vị {:?} · p95 {:?}", times[times.len() / 2], times[times.len() * 95 / 100]);
    Ok(())
}

/// Kết quả lần cuối và thời gian mọi lần chạy, tăng dần.
fn measure<T>(rounds: usize, run: impl Fn() -> T) -> (T, Vec<Duration>) {
    let mut times = Vec::with_capacity(rounds);
    let mut result = black_box(run());
    for _ in 0..rounds {
        let started = Instant::now();
        result = black_box(run());
        times.push(started.elapsed());
    }
    times.sort_unstable();
    (result, times)
}
