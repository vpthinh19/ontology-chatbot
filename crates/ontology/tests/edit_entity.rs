//! Thêm, sửa, xoá thực thể trên ontology thật.

#![allow(clippy::unwrap_used)]

use ontology::edit::{EditError, EntityForm, Refusal, StatementForm, create, delete, update, view};
use ontology::{Ontology, trig};

fn ontology() -> Ontology {
    let trig = include_bytes!("../../../resources/ontology/ontology.trig");
    Ontology::parse(trig, include_bytes!("../../../resources/ontology/shapes.ttl")).unwrap()
}

fn bytes(ontology: &Ontology) -> Vec<u8> {
    trig::serialize(&ontology.graph)
}

fn statement(property: &str, value: &str) -> StatementForm {
    StatementForm { property: property.into(), value: Some(value.into()), ..StatementForm::default() }
}

fn sourced(property: &str, value: &str) -> StatementForm {
    StatementForm {
        source: Some("Nguon1052".into()),
        coordinate: Some("khoản 9 Điều 99".into()),
        ..statement(property, value)
    }
}

fn concept(statements: Vec<StatementForm>) -> EntityForm {
    EntityForm {
        class: Some("KhaiNiem".into()),
        label: Some("Mục thử của phép kiểm".into()),
        statements: Some(statements),
        ..EntityForm::default()
    }
}

fn valid_concept() -> EntityForm {
    concept(vec![statement("loaiKhaiNiem", "KhaiNiemHocVu"), sourced("noiDung", "Nội dung thử.")])
}

/// Form mà trang quản trị gửi lại khi mở một thực thể.
fn form_of(ontology: &Ontology, id: &str) -> EntityForm {
    let view = view(ontology, id).unwrap();
    let statements = view.content.statements.iter().map(|fact| StatementForm {
        row: None,
        property: fact.property.clone(),
        value: Some(fact.value.clone()),
        source: fact.source.clone(),
        coordinate: fact.coordinate.clone(),
    });
    EntityForm {
        id: Some(view.content.id),
        class: Some(view.content.class),
        label: Some(view.content.label),
        alt_labels: Some(view.content.alt_labels),
        statements: Some(statements.collect()),
        version: Some(view.version),
    }
}

fn messages(error: &EditError) -> Vec<&str> {
    error.problems.iter().map(|problem| problem.message.as_str()).collect()
}

#[test]
fn saving_without_changes_leaves_the_data_byte_identical() {
    let before = ontology();
    let (_, after) = update(&before, "ThuTucNghiHocTamThoi", &form_of(&before, "ThuTucNghiHocTamThoi")).unwrap();
    assert!(bytes(&before) == bytes(&after));
}

#[test]
fn a_new_entity_carries_its_citation_and_deleting_it_removes_the_unused_address() {
    let before = ontology();
    let (id, after) = create(&before, &valid_concept()).unwrap();
    assert_eq!(id, "MucThuCuaPhepKiem");
    let view = view(&after, &id).unwrap();
    let fact = view.content.statements.iter().find(|fact| fact.property == "noiDung").unwrap();
    assert_eq!((fact.source.as_deref(), fact.coordinate.as_deref()), (Some("Nguon1052"), Some("khoản 9 Điều 99")));

    let removed = delete(&after, &id, Some(&view.version)).unwrap();
    assert!(bytes(&removed) == bytes(&before));
}

#[test]
fn a_required_source_or_field_that_is_missing_is_named() {
    let kind = || statement("loaiKhaiNiem", "KhaiNiemHocVu");
    let error = create(&ontology(), &concept(vec![kind(), statement("noiDung", "x")])).unwrap_err();
    assert_eq!(messages(&error), ["Quan hệ 2 (nội dung): phải chọn nguồn khẳng định quan hệ này."]);

    let error = create(&ontology(), &concept(vec![kind()])).unwrap_err();
    assert_eq!(messages(&error), ["Mục thử của phép kiểm · nội dung: thiếu giá trị bắt buộc"]);
}

#[test]
fn errors_point_at_the_row_the_editor_sees() {
    let mut first = statement("loaiKhaiNiem", "KhaiNiemHocVu");
    (first.row, first.coordinate) = (Some(0), Some("Điều 1".into()));
    let mut third = statement("noiDung", "x");
    (third.row, third.source) = (Some(2), Some("Nguon1052".into()));
    let error = create(&ontology(), &concept(vec![first, third])).unwrap_err();
    let rows: Vec<_> = error.problems.iter().map(|p| (p.row, p.message.split(':').next().unwrap())).collect();
    assert_eq!(rows, [(Some(0), "Quan hệ 1 (loại khái niệm)"), (Some(2), "Quan hệ 3 (nội dung)")]);
}

#[test]
fn a_source_link_must_be_a_web_address() {
    let form = EntityForm {
        class: Some("Nguon".into()),
        ..concept(vec![statement("loaiNguon", "QuyChe"), statement("duongDan", "khong phai url")])
    };
    let error = create(&ontology(), &form).unwrap_err();
    assert!(error.problems[0].message.contains("không phải địa chỉ web"), "{error:?}");
}

#[test]
fn an_entity_others_point_to_cannot_be_deleted() {
    let error = delete(&ontology(), "PhongCongTacChinhTriVaSinhVien", None).unwrap_err();
    assert_eq!(error.refusal, Refusal::Conflict);

    let error = delete(&ontology(), "Nguon1052", None).unwrap_err();
    assert!(messages(&error).contains(&"Thủ tục nghỉ học tạm thời · trích dẫn nguồn này"));
}

#[test]
fn renaming_an_entity_moves_every_reference() {
    let before = ontology();
    let pointing = view(&before, "PhongDaoTaoDaiHoc").unwrap().references;
    let form = EntityForm { id: Some("PhongDaoTaoMoi".into()), ..form_of(&before, "PhongDaoTaoDaiHoc") };
    let (id, after) = update(&before, "PhongDaoTaoDaiHoc", &form).unwrap();
    assert_eq!(view(&after, &id).unwrap().references, pointing);
    assert_eq!(view(&after, "PhongDaoTaoDaiHoc").unwrap_err().refusal, Refusal::NotFound);
}

#[test]
fn an_outdated_form_is_refused() {
    let before = ontology();
    let add = |name: &str| {
        let mut form = form_of(&before, "HocKyHe");
        form.alt_labels.as_mut().unwrap().push(name.into());
        form
    };
    let (_, after) = update(&before, "HocKyHe", &add("tên từ tab thứ nhất")).unwrap();
    let error = update(&after, "HocKyHe", &add("tên từ tab thứ hai")).unwrap_err();
    assert_eq!(error.refusal, Refusal::Conflict);
    assert_eq!(delete(&after, "HocKyHe", Some("cu")).unwrap_err().refusal, Refusal::Conflict);
}
