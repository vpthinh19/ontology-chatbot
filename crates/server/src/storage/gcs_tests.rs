//! Chạy với một Cloud Storage giả trên localhost.

use std::collections::BTreeMap;
use std::sync::Mutex;

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use axum::routing::{get, post};
use serde_json::Value;

use super::*;

#[derive(Clone)]
struct Stored {
    data: Vec<u8>,
    generation: u64,
    metadata: Metadata,
}

type Bucket = Arc<Mutex<BTreeMap<String, Stored>>>;
type Params = Query<BTreeMap<String, String>>;

fn authorized(headers: &HeaderMap) -> bool {
    headers.get("authorization").is_some_and(|value| value == "Bearer token")
}

async fn read(
    State(bucket): State<Bucket>,
    Path(name): Path<String>,
    Query(query): Params,
    headers: HeaderMap,
) -> axum::response::Response {
    if !authorized(&headers) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(stored) = bucket.lock().unwrap().get(&name).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    if query.get("alt").is_some_and(|alt| alt == "media") {
        return ([("x-goog-generation", stored.generation.to_string())], stored.data).into_response();
    }
    Json(json!({"generation": stored.generation.to_string()})).into_response()
}

async fn patch(State(bucket): State<Bucket>, Path(name): Path<String>, Json(body): Json<Value>) -> impl IntoResponse {
    let mut bucket = bucket.lock().unwrap();
    let Some(stored) = bucket.get_mut(&name) else { return StatusCode::NOT_FOUND.into_response() };
    stored.metadata.extend(serde_json::from_value::<Metadata>(body["metadata"].clone()).unwrap());
    Json(json!({"metadata": stored.metadata})).into_response()
}

async fn remove(State(bucket): State<Bucket>, Path(name): Path<String>) -> StatusCode {
    let removed = bucket.lock().unwrap().remove(&name);
    if removed.is_some() { StatusCode::NO_CONTENT } else { StatusCode::NOT_FOUND }
}

/// Mỗi trang một đối tượng, để kiểm việc đọc nhiều trang.
async fn list(State(bucket): State<Bucket>, Query(query): Params) -> Json<Value> {
    let bucket = bucket.lock().unwrap();
    let start = query.get("pageToken").unwrap_or(&query["startOffset"]);
    let mut names = bucket.keys().filter(|name| name.starts_with(&query["prefix"]) && *name >= start);
    let items: Vec<_> =
        names.next().map(|name| json!({"name": name, "metadata": bucket[name].metadata})).into_iter().collect();
    Json(json!({"items": items, "nextPageToken": names.next()}))
}

async fn upload(State(bucket): State<Bucket>, Query(query): Params, body: String) -> impl IntoResponse {
    assert_eq!(query["uploadType"], "multipart");
    let parts: Vec<_> = body.split("\r\n\r\n").collect();
    let resource: Value = serde_json::from_str(parts[1].split("\r\n--").next().unwrap()).unwrap();
    let data = parts[2].split("\r\n--").next().unwrap().as_bytes().to_vec();
    let name = resource["name"].as_str().unwrap().to_owned();
    let mut bucket = bucket.lock().unwrap();
    let current = bucket.get(&name).map_or(0, |stored| stored.generation);
    if query["ifGenerationMatch"] != current.to_string() {
        return StatusCode::PRECONDITION_FAILED.into_response();
    }
    let metadata = serde_json::from_value(resource["metadata"].clone()).unwrap();
    bucket.insert(name, Stored { data, generation: current + 1, metadata });
    Json(json!({"generation": (current + 1).to_string()})).into_response()
}

async fn store() -> GcsStore {
    let app = axum::Router::new()
        .route("/storage/v1/b/kho/o", get(list))
        .route("/storage/v1/b/kho/o/{name}", get(read).patch(patch).delete(remove))
        .route("/upload/storage/v1/b/kho/o", post(upload))
        .with_state(Bucket::default());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await });
    let token = Arc::new(TokenSource::Fixed("token".into()));
    GcsStore::new(Client::new(), token, "kho", "du-lieu/").with_api(api)
}

fn file(data: &str, note: &str) -> Upload {
    Upload { metadata: Metadata::from([("note".into(), note.into())]), ..Upload::new(data.into(), "text/plain") }
}

#[tokio::test]
async fn an_object_is_written_only_over_the_version_that_was_read() {
    let store = store().await;
    assert_eq!(store.read("a/b.json").await.unwrap(), None);
    let first = store.write("a/b.json", file("một", ""), Condition::Absent).await.unwrap();
    let object = store.read("a/b.json").await.unwrap().unwrap();
    assert_eq!(object, Object { data: "một".into(), generation: first.clone() });

    let second = store.write("a/b.json", file("hai", ""), Condition::Generation(first.clone())).await.unwrap();
    assert_eq!(store.generation("a/b.json").await.unwrap(), Some(second));
    for stale in [Condition::Absent, Condition::Generation(first)] {
        assert!(matches!(store.write("a/b.json", file("ba", ""), stale).await, Err(StoreError::Stale(_))));
    }
}

#[tokio::test]
async fn listing_follows_every_page_and_carries_metadata() {
    let store = store().await;
    for name in ["2026-01-01/x", "2026-01-02/x", "2026-01-03/x"] {
        store.write(name, file("", name), Condition::Absent).await.unwrap();
    }
    let changed = store.update_metadata("2026-01-03/x", Metadata::from([("review".into(), "xong".into())])).await;
    assert_eq!(changed.unwrap().len(), 2);
    let listed = store.list("", "2026-01-02").await.unwrap();
    let names: Vec<_> = listed.iter().map(|object| object.name.as_str()).collect();
    assert_eq!(names, ["2026-01-02/x", "2026-01-03/x"]);
    assert_eq!(listed[1].metadata["review"], "xong");

    store.delete("2026-01-03/x").await.unwrap();
    assert!(matches!(store.delete("2026-01-03/x").await, Err(StoreError::NotFound(_))));
}

#[test]
fn a_location_may_name_a_bucket_a_folder_or_a_file() {
    let parse = |uri| GcsLocation::parse(uri).map(|l| (l.bucket, l.folder, l.file));
    let expected = |folder: &str, file: &str| Some(("kho".to_owned(), folder.to_owned(), file.to_owned()));
    assert_eq!(parse("gs://kho"), expected("", "ontology.trig"));
    assert_eq!(parse("gs://kho/a/b/"), expected("a/b/", "ontology.trig"));
    assert_eq!(parse("gs://kho/a/khac.trig"), expected("a/", "khac.trig"));
    assert_eq!(parse("https://kho"), None);
    assert_eq!(parse("gs://"), None);
}
