//! Kho đối tượng trên Google Cloud Storage, gọi thẳng JSON API.

use std::sync::Arc;

use async_trait::async_trait;
use reqwest::{Client, RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde_json::json;

use super::token::TokenSource;
use super::{Condition, Listed, Metadata, Object, ObjectStore, StoreError, Upload};

const API: &str = "https://storage.googleapis.com";
const DEFAULT_NAME: &str = "ontology.trig";
/// Độ dài phần thân lỗi giữ lại.
const ERROR_BODY_CHARS: usize = 300;

/// Vị trí của ontology: bucket, thư mục (kết thúc bằng `/` hoặc rỗng) và tên tệp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GcsLocation {
    pub bucket: String,
    pub folder: String,
    pub file: String,
}

impl GcsLocation {
    /// `gs://bucket`, `gs://bucket/thư-mục` hay `gs://bucket/thư-mục/ontology.trig`.
    pub fn parse(uri: &str) -> Option<Self> {
        let (bucket, path) = uri.strip_prefix("gs://")?.split_once('/').unwrap_or((&uri[5..], ""));
        let path = path.trim_matches('/');
        let (folder, last) = path.rsplit_once('/').unwrap_or(("", path));
        let (folder, file) = if last.contains('.') { (folder, last) } else { (path, DEFAULT_NAME) };
        let folder = if folder.is_empty() { String::new() } else { format!("{folder}/") };
        (!bucket.is_empty()).then(|| Self { bucket: bucket.into(), folder, file: file.into() })
    }
}

pub struct GcsStore {
    http: Client,
    token: Arc<TokenSource>,
    api: String,
    bucket: String,
    /// Gắn trước mọi tên.
    prefix: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Resource {
    name: String,
    generation: String,
    metadata: Metadata,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(default)]
    items: Vec<Resource>,
    next_page_token: Option<String>,
}

impl GcsStore {
    pub fn new(http: Client, token: Arc<TokenSource>, bucket: &str, prefix: &str) -> Self {
        Self { http, token, api: API.into(), bucket: bucket.into(), prefix: prefix.into() }
    }

    #[cfg(test)]
    fn with_api(mut self, api: String) -> Self {
        self.api = api;
        self
    }

    fn object_url(&self, name: &str) -> String {
        format!("{}/storage/v1/b/{}/o/{}", self.api, self.bucket, percent_encode(&format!("{}{name}", self.prefix)))
    }

    /// Gửi có khoá; HTTP 404 và 412 thành lỗi riêng.
    async fn send(&self, request: RequestBuilder, name: &str) -> Result<Response, StoreError> {
        let response = request.bearer_auth(self.token.get().await?).send().await?;
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::NOT_FOUND => Err(StoreError::NotFound(name.into())),
            StatusCode::PRECONDITION_FAILED => Err(StoreError::Stale(name.into())),
            status => {
                let body: String = response.text().await?.chars().take(ERROR_BODY_CHARS).collect();
                Err(StoreError::Backend(format!("HTTP {status} khi truy cập {name}: {body}")))
            }
        }
    }
}

fn or_absent<T>(result: Result<T, StoreError>) -> Result<Option<T>, StoreError> {
    match result {
        Err(StoreError::NotFound(_)) => Ok(None),
        result => result.map(Some),
    }
}

/// Mã hoá phần trăm cho một đoạn đường dẫn (RFC 3986, chỉ giữ ký tự unreserved).
fn percent_encode(text: &str) -> String {
    let encode = |byte: u8| match byte {
        b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
        _ => format!("%{byte:02X}"),
    };
    text.bytes().map(encode).collect()
}

#[async_trait]
impl ObjectStore for GcsStore {
    async fn read(&self, name: &str) -> Result<Option<Object>, StoreError> {
        let request = self.http.get(self.object_url(name)).query(&[("alt", "media")]);
        let Some(response) = or_absent(self.send(request, name).await)? else { return Ok(None) };
        let header = response.headers().get("x-goog-generation").and_then(|value| value.to_str().ok());
        let generation = header.unwrap_or_default().to_owned();
        Ok(Some(Object { data: response.bytes().await?.to_vec(), generation }))
    }

    async fn generation(&self, name: &str) -> Result<Option<String>, StoreError> {
        let request = self.http.get(self.object_url(name)).query(&[("fields", "generation")]);
        let Some(response) = or_absent(self.send(request, name).await)? else { return Ok(None) };
        Ok(Some(response.json::<Resource>().await?.generation))
    }

    /// Tải lên kiểu multipart: nội dung và metadata trong một lần gọi.
    async fn write(&self, name: &str, upload: Upload, condition: Condition) -> Result<String, StoreError> {
        let boundary = format!("{:032x}", rand::random::<u128>());
        let resource = json!({
            "name": format!("{}{name}", self.prefix),
            "contentType": upload.content_type,
            "metadata": upload.metadata,
        });
        let mut body = format!(
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{resource}\r\n\
             --{boundary}\r\nContent-Type: {}\r\n\r\n",
            upload.content_type
        )
        .into_bytes();
        body.extend(upload.data);
        body.extend(format!("\r\n--{boundary}--\r\n").into_bytes());

        let expected = match condition {
            Condition::Absent => "0".to_owned(),
            Condition::Generation(generation) => generation,
        };
        let request = self
            .http
            .post(format!("{}/upload/storage/v1/b/{}/o", self.api, self.bucket))
            .query(&[("uploadType", "multipart"), ("ifGenerationMatch", &expected)])
            .header("Content-Type", format!("multipart/related; boundary={boundary}"))
            .body(body);
        Ok(self.send(request, name).await?.json::<Resource>().await?.generation)
    }

    async fn update_metadata(&self, name: &str, changes: Metadata) -> Result<Metadata, StoreError> {
        let request = self.http.patch(self.object_url(name)).query(&[("fields", "metadata")]);
        let response = self.send(request.json(&json!({ "metadata": changes })), name).await?;
        Ok(response.json::<Resource>().await?.metadata)
    }

    async fn list(&self, prefix: &str, start: &str) -> Result<Vec<Listed>, StoreError> {
        let url = format!("{}/storage/v1/b/{}/o", self.api, self.bucket);
        let mut found = Vec::new();
        let mut page_token = None;
        loop {
            let mut query = vec![
                ("prefix", format!("{}{prefix}", self.prefix)),
                ("startOffset", format!("{}{start}", self.prefix)),
                ("fields", "items(name,metadata),nextPageToken".into()),
                ("maxResults", "1000".into()),
            ];
            query.extend(page_token.map(|token| ("pageToken", token)));
            let page: Page = self.send(self.http.get(&url).query(&query), prefix).await?.json().await?;
            found.extend(page.items.into_iter().map(|item| Listed {
                name: item.name.strip_prefix(&self.prefix).unwrap_or(&item.name).to_owned(),
                metadata: item.metadata,
            }));
            page_token = page.next_page_token;
            if page_token.is_none() {
                return Ok(found);
            }
        }
    }

    async fn delete(&self, name: &str) -> Result<(), StoreError> {
        self.send(self.http.delete(self.object_url(name)), name).await.map(drop)
    }
}

#[cfg(test)]
#[path = "gcs_tests.rs"]
mod tests;
