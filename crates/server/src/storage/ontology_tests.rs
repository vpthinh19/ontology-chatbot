//! Hai bản dịch vụ dùng chung một kho.

use ontology::Iri;
use ontology::edit::{EntityForm, StatementForm, create, view};

use super::*;
use crate::storage::LocalStore;

async fn open(folder: &std::path::Path) -> OntologyRepository {
    let store = Arc::new(LocalStore::new(folder));
    OntologyRepository::open(store, "ontology.trig", 5, Duration::ZERO).await.unwrap()
}

fn concept(label: &str) -> EntityForm {
    let statement = |property: &str, value: &str, source: Option<&str>| StatementForm {
        property: property.into(),
        value: Some(value.into()),
        source: source.map(Into::into),
        coordinate: source.map(|_| "Điều 99".into()),
        ..StatementForm::default()
    };
    EntityForm {
        class: Some("KhaiNiem".into()),
        label: Some(label.into()),
        statements: Some(vec![
            statement("loaiKhaiNiem", "KhaiNiemHocVu", None),
            statement("noiDung", "Nội dung thử.", Some("Nguon1052")),
        ]),
        ..EntityForm::default()
    }
}

async fn add(repository: &OntologyRepository, label: &str) -> Result<String, EditFailure> {
    let form = concept(label);
    repository.edit(move |ontology| create(ontology, &form)).await
}

#[tokio::test]
async fn an_empty_store_is_seeded_and_an_edit_reaches_the_search_engine() {
    let folder = tempfile::tempdir().unwrap();
    let repository = open(folder.path()).await;
    assert!(std::fs::read(folder.path().join("ontology.trig")).unwrap() == SEED_ONTOLOGY);

    let id = add(&repository, "Khái niệm zyzzyva").await.unwrap();
    let results = repository.snapshot().engine.search(&["zyzzyva"]).results;
    assert_eq!(results[0].entity, Iri::local(&id));
    assert!(view(&open(folder.path()).await.snapshot().ontology, &id).is_ok());
}

#[tokio::test]
async fn an_edit_based_on_an_old_copy_is_refused_and_the_new_copy_is_loaded() {
    let folder = tempfile::tempdir().unwrap();
    let (first, second) = (open(folder.path()).await, open(folder.path()).await);
    let id = add(&first, "Mục của phiên thứ nhất").await.unwrap();

    assert!(matches!(add(&second, "Mục của phiên thứ hai").await, Err(EditFailure::Outdated)));
    assert!(view(&second.snapshot().ontology, &id).is_ok());
    add(&second, "Mục của phiên thứ hai").await.unwrap();

    first.refresh_if_due().await;
    assert!(view(&first.snapshot().ontology, "MucCuaPhienThuHai").is_ok());
}

#[tokio::test]
async fn a_rejected_edit_changes_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let repository = open(folder.path()).await;
    assert!(matches!(add(&repository, " ").await, Err(EditFailure::Rejected(_))));
    assert!(std::fs::read(folder.path().join("ontology.trig")).unwrap() == SEED_ONTOLOGY);
}
