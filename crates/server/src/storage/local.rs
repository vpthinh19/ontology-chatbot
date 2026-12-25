//! Kho đối tượng trên đĩa, dùng khi chạy ở máy và trong test.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use aws_lc_rs::digest::{SHA256, digest};
use tokio::fs;
use tokio::sync::Mutex;

use super::{Condition, Listed, Metadata, Object, ObjectStore, StoreError, Upload};

/// Metadata của `x.json` nằm ở `x.json.meta`.
const METADATA_SUFFIX: &str = ".meta";

pub struct LocalStore {
    root: PathBuf,
    /// Kiểm điều kiện và ghi phải liền nhau.
    writing: Mutex<()>,
}

impl LocalStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into(), writing: Mutex::default() }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.join(name)
    }

    fn metadata_path(&self, name: &str) -> PathBuf {
        self.root.join(format!("{name}{METADATA_SUFFIX}"))
    }

    async fn metadata(&self, name: &str) -> Metadata {
        let data = fs::read(self.metadata_path(name)).await.unwrap_or_default();
        serde_json::from_slice(&data).unwrap_or_default()
    }

    async fn write_metadata(&self, name: &str, metadata: &Metadata) -> Result<(), StoreError> {
        let data = serde_json::to_vec(metadata).map_err(|error| StoreError::Backend(error.to_string()))?;
        replace(&self.metadata_path(name), &data).await
    }
}

/// Ghi tệp tạm rồi đổi tên, để người đọc không thấy tệp dở dang.
async fn replace(path: &Path, data: &[u8]) -> Result<(), StoreError> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).await?;
    }
    let mut temporary = path.as_os_str().to_owned();
    temporary.push(".tmp");
    fs::write(&temporary, data).await?;
    Ok(fs::rename(&temporary, path).await?)
}

fn fingerprint(data: &[u8]) -> String {
    digest(&SHA256, data).as_ref().iter().take(8).map(|byte| format!("{byte:02x}")).collect()
}

impl From<std::io::Error> for StoreError {
    fn from(error: std::io::Error) -> Self {
        Self::Backend(error.to_string())
    }
}

#[async_trait]
impl ObjectStore for LocalStore {
    async fn read(&self, name: &str) -> Result<Option<Object>, StoreError> {
        match fs::read(self.path(name)).await {
            Ok(data) => Ok(Some(Object { generation: fingerprint(&data), data })),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    async fn generation(&self, name: &str) -> Result<Option<String>, StoreError> {
        Ok(self.read(name).await?.map(|object| object.generation))
    }

    async fn write(&self, name: &str, upload: Upload, condition: Condition) -> Result<String, StoreError> {
        let _writing = self.writing.lock().await;
        let current = self.generation(name).await?;
        let allowed = match condition {
            Condition::Absent => current.is_none(),
            Condition::Generation(expected) => current == Some(expected),
        };
        if !allowed {
            return Err(StoreError::Stale(name.into()));
        }
        if !upload.metadata.is_empty() {
            self.write_metadata(name, &upload.metadata).await?;
        }
        replace(&self.path(name), &upload.data).await?;
        Ok(fingerprint(&upload.data))
    }

    async fn update_metadata(&self, name: &str, changes: Metadata) -> Result<Metadata, StoreError> {
        let _writing = self.writing.lock().await;
        if !fs::try_exists(self.path(name)).await? {
            return Err(StoreError::NotFound(name.into()));
        }
        let mut metadata = self.metadata(name).await;
        metadata.extend(changes);
        self.write_metadata(name, &metadata).await?;
        Ok(metadata)
    }

    async fn list(&self, prefix: &str, start: &str) -> Result<Vec<Listed>, StoreError> {
        let mut names = Vec::new();
        let mut folders = vec![self.root.clone()];
        while let Some(folder) = folders.pop() {
            let mut entries = match fs::read_dir(&folder).await {
                Ok(entries) => entries,
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(error.into()),
            };
            while let Some(entry) = entries.next_entry().await? {
                if entry.file_type().await?.is_dir() {
                    folders.push(entry.path());
                } else if let Some(name) = entry.path().strip_prefix(&self.root).ok().and_then(Path::to_str) {
                    let is_data = !name.ends_with(METADATA_SUFFIX) && !name.ends_with(".tmp");
                    if is_data && name.starts_with(prefix) && name >= start {
                        names.push(name.to_owned());
                    }
                }
            }
        }
        names.sort_unstable();
        let mut found = Vec::with_capacity(names.len());
        for name in names {
            found.push(Listed { metadata: self.metadata(&name).await, name });
        }
        Ok(found)
    }

    async fn delete(&self, name: &str) -> Result<(), StoreError> {
        match fs::remove_file(self.path(name)).await {
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(StoreError::NotFound(name.into())),
            result => result?,
        }
        match fs::remove_file(self.metadata_path(name)).await {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(error.into()),
            _ => Ok(()),
        }
    }
}
