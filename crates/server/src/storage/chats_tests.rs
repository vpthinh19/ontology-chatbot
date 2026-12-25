use super::*;
use crate::storage::LocalStore;

fn archive() -> (ChatArchive, tempfile::TempDir) {
    let folder = tempfile::tempdir().unwrap();
    (ChatArchive::new(Arc::new(LocalStore::new(folder.path()))), folder)
}

fn lookup(status: &str) -> LookupSummary {
    LookupSummary { status: Some(status.into()), ..LookupSummary::default() }
}

fn turn(session: &str, question: &str, outcome: Outcome, lookups: Vec<LookupSummary>) -> ChatRecord {
    let now = clock::now();
    let record = ChatRecord {
        id: clock::new_id(&now),
        session: session.into(),
        time: clock::iso(&now),
        question: question.into(),
        outcome,
        lookups,
        ..ChatRecord::default()
    };
    record.with_flags()
}

#[test]
fn flags_say_why_a_turn_needs_a_look() {
    let flags = |record: ChatRecord| record.with_flags().flags;
    assert_eq!(flags(turn("", "", Outcome::Ok, vec![lookup("found")])), [""; 0]);
    assert_eq!(flags(turn("", "", Outcome::Ok, vec![])), ["no_lookup"]);
    assert_eq!(flags(turn("", "", Outcome::Timeout, vec![lookup("not_found")])), ["not_found", "failed"]);
    let marks = vec![Mark::Missing, Mark::OutOfScope];
    let marked = ChatRecord { marks, ..turn("", "", Outcome::Ok, vec![lookup("found")]) };
    assert_eq!(flags(marked), ["says_missing", "out_of_scope"]);
}

#[test]
fn a_lookup_is_summarized_to_what_was_found() {
    let result = r#"{"status":"found","results":[{"label":"Học phí","sources":[]}],"unmatched":["bóng đá"]}"#;
    let expected = LookupSummary {
        keywords: vec!["học phí".into()],
        status: Some("found".into()),
        results: vec!["Học phí".into()],
        unmatched: vec!["bóng đá".into()],
    };
    assert_eq!(LookupSummary::new(vec!["học phí".into()], result), expected);
}

/// Bản ghi của bản Python 4.x vẫn phải đọc được.
#[test]
fn records_written_by_the_previous_version_are_readable() {
    let record: ChatRecord = serde_json::from_str(
        r#"{"id": "20260901T080000000001-0a1b2c", "time": "2026-09-01T08:00:00+07:00", "question": "học phí?",
            "session": "20260901T080000-0a1b2c", "answer": "…", "outcome": "queue-timeout", "error": "", "admin": false,
            "lookups": [{"keywords": ["học phí"], "status": null, "results": [], "unmatched": []}],
            "marks": ["missing", "out_of_scope"], "duration_ms": 12, "flags": ["failed"],
            "review": {"state": "", "note": "", "time": null}}"#,
    )
    .unwrap();
    assert_eq!(record.outcome, Outcome::QueueTimeout);
    assert_eq!(record.marks, [Mark::Missing, Mark::OutOfScope]);
}

#[tokio::test]
async fn turns_are_grouped_by_session_and_filtered() {
    let (archive, _folder) = archive();
    let sessions = [clock::new_id(&clock::now()), clock::new_id(&clock::now())];
    let found = || vec![lookup("found")];
    let turns = [
        turn(&sessions[0], "Học phí ngành CNTT?", Outcome::Ok, found()),
        turn(&sessions[0], "còn ngành khác?", Outcome::Error, vec![]),
        turn(&sessions[1], "Bảo lưu thế nào?", Outcome::Ok, found()),
    ];
    for record in &turns {
        archive.write(record).await.unwrap();
    }

    let list = async |view, query| archive.list(7, view, query, 10).await.unwrap();
    let all = list(View::All, "").await;
    assert_eq!(all.iter().map(|s| s.turns).collect::<Vec<_>>(), [1, 2]);
    assert_eq!((all[1].question.as_str(), all[1].open), ("Học phí ngành CNTT?", 1));
    assert_eq!(list(View::Failed, "").await.len(), 1);
    assert_eq!(list(View::All, "BẢO LƯU").await[0].session, sessions[1]);
    assert!(list(View::SaysMissing, "").await.is_empty());
    assert_eq!(archive.list(7, View::All, "", 1).await.unwrap().len(), 1);
}

#[tokio::test]
async fn a_review_survives_a_repeated_delivery_of_the_same_turn() {
    let (archive, _folder) = archive();
    let session = clock::new_id(&clock::now());
    let record = turn(&session, "?", Outcome::Error, vec![]);
    archive.write(&record).await.unwrap();
    let reviewed = archive.review(&session, &record.id, NEEDS_WORK, "thêm học phí").await.unwrap();
    assert_eq!((reviewed.review.state.as_str(), reviewed.question.as_str()), (NEEDS_WORK, "?"));

    archive.write(&record).await.unwrap();
    assert_eq!(archive.session(&session).await.unwrap()[0].review.note, "thêm học phí");
    assert_eq!(archive.list(7, View::Todo, "", 10).await.unwrap()[0].todo, 1);
}

#[tokio::test]
async fn deleting_the_last_turn_deletes_the_session_and_bad_ids_are_unknown() {
    let (archive, _folder) = archive();
    let session = clock::new_id(&clock::now());
    let record = turn(&session, "?", Outcome::Ok, vec![]);
    archive.write(&record).await.unwrap();
    archive.delete_turn(&session, &record.id).await.unwrap();
    for id in [&*session, "../../etc", "x"] {
        assert!(matches!(archive.session(id).await, Err(StoreError::NotFound(_))), "{id}");
        assert!(matches!(archive.delete_session(id).await, Err(StoreError::NotFound(_))), "{id}");
    }
}
