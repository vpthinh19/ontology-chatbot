//! Bản ontology đang dùng và bản gốc của nó trong kho đối tượng.
//!
//! Nhiều bản dịch vụ chạy song song: mỗi lần ghi kèm số thế hệ đã đọc, nơi khác vừa ghi thì bị từ chối.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use arc_swap::ArcSwap;
use assistant::{Lookup, system_prompt};
use ontology::edit::EditError;
use ontology::{Ontology, ParseError, trig};
use search::SearchEngine;

use super::{Condition, Object, ObjectStore, StoreError, Upload};

const SHAPES: &str = "shapes.ttl";
const SEED_ONTOLOGY: &[u8] = include_bytes!("../../../../resources/ontology/ontology.trig");
const SEED_SHAPES: &[u8] = include_bytes!("../../../../resources/ontology/shapes.ttl");

/// Một bản ontology cùng mọi thứ dựng từ nó; không đổi sau khi dựng.
pub struct Snapshot {
    pub ontology: Ontology,
    pub engine: SearchEngine,
    pub system_prompt: String,
    trig: File,
    shapes: File,
}

struct File {
    data: Vec<u8>,
    generation: String,
}

#[derive(Debug, thiserror::Error)]
pub enum EditFailure {
    #[error(transparent)]
    Rejected(#[from] EditError),
    /// Phiên khác vừa ghi; bản mới đã được nạp.
    #[error("ontology vừa được sửa ở một phiên khác")]
    Outdated,
    #[error(transparent)]
    Storage(#[from] LoadError),
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error(transparent)]
    Parse(#[from] ParseError),
}

pub struct OntologyRepository {
    store: Arc<dyn ObjectStore>,
    trig_name: String,
    top_k: usize,
    refresh_every: Duration,
    current: ArcSwap<Snapshot>,
    checked_at: Mutex<Instant>,
    /// Sửa và nạp lại đi lần lượt.
    changing: tokio::sync::Mutex<()>,
}

impl OntologyRepository {
    /// Nạp bản gốc; kho còn trống thì đưa bản đi kèm binary lên.
    pub async fn open(
        store: Arc<dyn ObjectStore>,
        trig_name: &str,
        top_k: usize,
        refresh_every: Duration,
    ) -> Result<Self, LoadError> {
        let (trig, shapes) = futures::try_join!(
            read_or_seed(&*store, trig_name, SEED_ONTOLOGY, "application/trig"),
            read_or_seed(&*store, SHAPES, SEED_SHAPES, "text/turtle"),
        )?;
        let snapshot = Snapshot::build(trig.into(), shapes.into(), top_k)?;
        Ok(Self {
            store,
            trig_name: trig_name.to_owned(),
            top_k,
            refresh_every,
            current: ArcSwap::from_pointee(snapshot),
            checked_at: Mutex::new(Instant::now()),
            changing: tokio::sync::Mutex::default(),
        })
    }

    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.current.load_full()
    }

    /// Nạp lại nếu đã lâu chưa hỏi kho. Kho lỗi thì dùng tiếp bản đang có.
    ///
    /// Gọi trong lúc có request: Cloud Run không cấp CPU cho việc chạy nền ngoài request.
    pub async fn refresh_if_due(&self) {
        {
            let mut checked_at = self.checked_at.lock().unwrap_or_else(PoisonError::into_inner);
            if checked_at.elapsed() < self.refresh_every {
                return;
            }
            *checked_at = Instant::now();
        }
        if let Err(error) = self.refresh().await {
            tracing::warn!(%error, "chưa kiểm được bản ontology mới");
        }
    }

    pub async fn refresh(&self) -> Result<(), LoadError> {
        let _changing = self.changing.lock().await;
        self.reload_if_changed().await
    }

    async fn reload_if_changed(&self) -> Result<(), LoadError> {
        let current = self.snapshot();
        let (trig, shapes) = futures::try_join!(self.store.generation(&self.trig_name), self.store.generation(SHAPES))?;
        let unchanged = |stored: &Option<String>, file: &File| stored.as_ref().is_none_or(|g| *g == file.generation);
        if unchanged(&trig, &current.trig) && unchanged(&shapes, &current.shapes) {
            return Ok(());
        }
        let missing = |name: &str| StoreError::NotFound(name.to_owned());
        let (trig, shapes) = futures::try_join!(self.store.read(&self.trig_name), self.store.read(SHAPES))?;
        let trig = trig.ok_or_else(|| missing(&self.trig_name))?;
        let shapes = shapes.ok_or_else(|| missing(SHAPES))?;
        self.current.store(Arc::new(Snapshot::build(trig.into(), shapes.into(), self.top_k)?));
        tracing::info!("đã nạp bản ontology mới từ kho");
        Ok(())
    }

    /// Áp dụng một phép sửa: lưu lên kho trước, rồi mới đổi bản đang dùng.
    pub async fn edit<T, F>(&self, change: F) -> Result<T, EditFailure>
    where
        T: Send + 'static,
        F: FnOnce(&Ontology) -> Result<(T, Ontology), EditError> + Send + 'static,
    {
        let _changing = self.changing.lock().await;
        let current = self.snapshot();
        let base = current.clone();
        let edited = tokio::task::spawn_blocking(move || {
            let (value, ontology) = change(&base.ontology)?;
            Ok::<_, EditError>((value, trig::serialize(&ontology.graph), ontology.schema.to_turtle()))
        });
        let (value, trig, shapes) = edited.await.map_err(|error| backend(&error))??;
        match self.save(&current, trig, shapes).await {
            Ok(snapshot) => {
                self.current.store(Arc::new(snapshot));
                Ok(value)
            }
            Err(LoadError::Store(StoreError::Stale(_))) => {
                self.reload_if_changed().await?;
                Err(EditFailure::Outdated)
            }
            Err(error) => {
                // Có thể một trong hai tệp đã lên kho: nạp lại đúng những gì kho đang giữ.
                if let Err(error) = self.reload_if_changed().await {
                    tracing::warn!(%error, "chưa nạp lại được sau lần ghi hỏng");
                }
                Err(error.into())
            }
        }
    }

    async fn save(&self, current: &Snapshot, trig: Vec<u8>, shapes: Vec<u8>) -> Result<Snapshot, LoadError> {
        // Tệp không đổi cũng phải còn đúng bản đang giữ: phép sửa đã dựa trên cả hai.
        for (name, file, data) in [(&*self.trig_name, &current.trig, &trig), (SHAPES, &current.shapes, &shapes)] {
            if file.data == *data && self.store.generation(name).await?.as_ref() != Some(&file.generation) {
                return Err(StoreError::Stale(name.to_owned()).into());
            }
        }
        // Lược đồ trước: nếu ghi dữ liệu hỏng giữa chừng, lược đồ mới vẫn đọc được dữ liệu cũ.
        let shapes = self.write(SHAPES, &current.shapes, shapes, "text/turtle").await?;
        let trig = self.write(&self.trig_name, &current.trig, trig, "application/trig").await?;
        Ok(Snapshot::build(trig, shapes, self.top_k)?)
    }

    async fn write(
        &self,
        name: &str,
        old: &File,
        data: Vec<u8>,
        content_type: &'static str,
    ) -> Result<File, StoreError> {
        if data == old.data {
            return Ok(File { data, generation: old.generation.clone() });
        }
        let condition = Condition::Generation(old.generation.clone());
        let generation = self.store.write(name, Upload::new(data.clone(), content_type), condition).await?;
        Ok(File { data, generation })
    }
}

impl Lookup for OntologyRepository {
    fn lookup(&self, keywords: &[String]) -> String {
        assistant::lookup(&self.snapshot().engine, keywords)
    }
}

impl Snapshot {
    fn build(trig: File, shapes: File, top_k: usize) -> Result<Self, ParseError> {
        let ontology = Ontology::parse(&trig.data, &shapes.data)?;
        Ok(Self {
            engine: SearchEngine::new(ontology.graph.clone(), top_k),
            system_prompt: system_prompt(&ontology.graph),
            ontology,
            trig,
            shapes,
        })
    }

    /// Số thế hệ của ontology.trig trong kho.
    pub fn generation(&self) -> &str {
        &self.trig.generation
    }
}

impl From<Object> for File {
    fn from(object: Object) -> Self {
        Self { data: object.data, generation: object.generation }
    }
}

fn backend(error: &impl ToString) -> LoadError {
    StoreError::Backend(error.to_string()).into()
}

async fn read_or_seed(
    store: &dyn ObjectStore,
    name: &str,
    seed: &[u8],
    content_type: &'static str,
) -> Result<Object, StoreError> {
    if let Some(object) = store.read(name).await? {
        return Ok(object);
    }
    match store.write(name, Upload::new(seed.to_vec(), content_type), Condition::Absent).await {
        Ok(generation) => Ok(Object { data: seed.to_vec(), generation }),
        // Bản dịch vụ khác khởi động cùng lúc vừa đưa lên trước.
        Err(StoreError::Stale(_)) => store.read(name).await?.ok_or_else(|| StoreError::NotFound(name.into())),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
#[path = "ontology_tests.rs"]
mod tests;
