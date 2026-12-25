//! Thêm, sửa, xoá lớp và thuộc tính trên ontology thật.

#![allow(clippy::unwrap_used)]

use ontology::edit::{
    ChoiceForm, ClassForm, EditError, EntityForm, FieldForm, Refusal, StatementForm, class_version, create, delete,
    delete_class, save_class, view,
};
use ontology::{Iri, Ontology, trig};

fn ontology() -> Ontology {
    let trig = include_bytes!("../../../resources/ontology/ontology.trig");
    Ontology::parse(trig, include_bytes!("../../../resources/ontology/shapes.ttl")).unwrap()
}

fn field(property: &str, name: &str, kind: &str) -> FieldForm {
    FieldForm {
        property: property.into(),
        name: name.into(),
        kind: Some(kind.into()),
        sourced: Some(true),
        ..FieldForm::default()
    }
}

fn choice(id: &str, label: &str) -> ChoiceForm {
    ChoiceForm { id: id.into(), label: label.into() }
}

fn rule_class() -> ClassForm {
    ClassForm {
        name: "QuyDinhThu".into(),
        label: "Quy định thử".into(),
        alt_labels: true,
        fields: vec![
            FieldForm { required: true, ..field("noiDung", "nội dung", "text") },
            FieldForm { target: Some("ChuThe".into()), ..field("coQuanBanHanh", "cơ quan ban hành", "link") },
            FieldForm {
                choices: Some(vec![choice("MucDoCao", "mức cao"), choice("MucDoThap", "mức thấp")]),
                sourced: Some(false),
                single: true,
                ..field("mucDoThu", "mức độ thử", "choice")
            },
        ],
        ..ClassForm::default()
    }
}

fn statement(property: &str, value: &str, sourced: bool) -> StatementForm {
    StatementForm {
        row: None,
        property: property.into(),
        value: Some(value.into()),
        source: sourced.then(|| "Nguon1052".into()),
        coordinate: sourced.then(|| "khoản 9 Điều 99".into()),
    }
}

fn rule(label: &str) -> EntityForm {
    EntityForm {
        class: Some("QuyDinhThu".into()),
        label: Some(label.into()),
        statements: Some(vec![
            statement("noiDung", "Một quy định.", true),
            statement("coQuanBanHanh", "PhongDaoTaoDaiHoc", true),
            statement("mucDoThu", "MucDoCao", false),
        ]),
        ..EntityForm::default()
    }
}

/// Ontology thật thêm lớp thử và một thực thể của nó.
fn with_rule() -> (Ontology, String) {
    let (_, ontology) = save_class(&ontology(), None, &rule_class()).unwrap();
    let (id, ontology) = create(&ontology, &rule("Quy định mẫu")).unwrap();
    (ontology, id)
}

/// Form mà trang quản trị gửi lại khi mở một lớp.
fn form_of(ontology: &Ontology, name: &str) -> ClassForm {
    let spec = ontology.schema.class(name).unwrap();
    let label = |id: &str| ontology.graph.label(&Iri::local(id)).to_owned();
    let fields = spec.fields.iter().map(|f| FieldForm {
        property: f.property.clone(),
        was: Some(f.property.clone()),
        name: f.name.clone(),
        kind: Some(f.kind.name().into()),
        target: f.kind.target().map(Into::into),
        choices: Some(f.kind.choices().iter().map(|id| choice(id, &label(id))).collect()),
        required: f.required,
        single: f.single,
        sourced: f.sourced,
    });
    ClassForm {
        name: name.into(),
        label: spec.label.clone(),
        alt_labels: spec.alt_labels,
        fields: fields.collect(),
        version: Some(class_version(ontology, spec)),
        confirm: false,
    }
}

fn properties(ontology: &Ontology, id: &str) -> Vec<String> {
    view(ontology, id).unwrap().content.statements.into_iter().map(|fact| fact.property).collect()
}

fn messages(error: &EditError) -> Vec<&str> {
    error.problems.iter().map(|problem| problem.message.as_str()).collect()
}

fn bytes(ontology: &Ontology) -> (Vec<u8>, Vec<u8>) {
    (trig::serialize(&ontology.graph), ontology.schema.to_turtle())
}

#[test]
fn a_new_class_holds_entities_and_survives_a_round_trip() {
    let (ontology, id) = with_rule();
    let (trig, shapes) = bytes(&ontology);
    let reread = Ontology::parse(&trig, &shapes).unwrap();
    assert_eq!(view(&reread, &id).unwrap().content.class, "QuyDinhThu");
    let fields: Vec<_> = reread.schema.class("QuyDinhThu").unwrap().fields.iter().map(|f| &f.property).collect();
    assert_eq!(fields, ["noiDung", "coQuanBanHanh", "mucDoThu"]);
    let names =
        ["QuyDinhThu", "coQuanBanHanh", "MucDoCao"].map(|name| reread.graph.label(&Iri::local(name)).to_owned());
    assert_eq!(names, ["Quy định thử", "cơ quan ban hành", "mức cao"]);
}

#[test]
fn adding_then_removing_a_class_leaves_both_files_byte_identical() {
    let (ontology_with_rule, id) = with_rule();
    let emptied = delete(&ontology_with_rule, &id, None).unwrap();
    let removed = delete_class(&emptied, "QuyDinhThu", None).unwrap();
    assert!(bytes(&removed) == bytes(&ontology()));
}

#[test]
fn renaming_a_class_retypes_its_entities_and_the_fields_that_point_to_it() {
    let (ontology, id) = with_rule();
    let mut form = form_of(&ontology, "QuyDinhThu");
    form.name = "QuyDinhDaDoi".into();
    let own_link = field("quyDinhLienQuan", "quy định liên quan", "link");
    form.fields.push(FieldForm { target: Some("QuyDinhThu".into()), ..own_link });

    let (name, after) = save_class(&ontology, Some("QuyDinhThu"), &form).unwrap();

    assert_eq!((name.as_str(), view(&after, &id).unwrap().content.class.as_str()), ("QuyDinhDaDoi", "QuyDinhDaDoi"));
    let spec = after.schema.class("QuyDinhDaDoi").unwrap();
    assert_eq!(spec.field("quyDinhLienQuan").unwrap().kind.target(), Some("QuyDinhDaDoi"));
    assert!(after.schema.class("QuyDinhThu").is_none() && !after.graph.mentions(&Iri::local("QuyDinhThu")));
}

#[test]
fn renaming_a_property_renames_it_in_every_statement() {
    let (ontology, id) = with_rule();
    let mut form = form_of(&ontology, "QuyDinhThu");
    form.fields[1].property = "donViBanHanh".into();
    form.fields[1].name = "đơn vị ban hành".into();
    let (_, after) = save_class(&ontology, Some("QuyDinhThu"), &form).unwrap();
    assert_eq!(properties(&after, &id), ["donViBanHanh", "mucDoThu", "noiDung"]);
    assert_eq!(after.graph.label(&Iri::local("donViBanHanh")), "đơn vị ban hành");
}

#[test]
fn dropping_a_field_that_holds_data_asks_first() {
    let (ontology, id) = with_rule();
    let mut form = form_of(&ontology, "QuyDinhThu");
    form.fields.pop();
    let asked = save_class(&ontology, Some("QuyDinhThu"), &form).unwrap_err();
    assert_eq!((asked.refusal, asked.needs_confirmation), (Refusal::Conflict, true));
    assert_eq!(messages(&asked), ["mức độ thử: 1 quan hệ"]);

    form.confirm = true;
    let (_, after) = save_class(&ontology, Some("QuyDinhThu"), &form).unwrap();
    assert_eq!(properties(&after, &id), ["coQuanBanHanh", "noiDung"]);
}

#[test]
fn a_stricter_schema_that_data_breaks_names_the_entities() {
    let (ontology, _) = with_rule();
    let mut lacking = rule("Quy định không có cơ quan");
    lacking.statements.as_mut().unwrap().remove(1);
    let (_, ontology) = create(&ontology, &lacking).unwrap();
    let mut form = form_of(&ontology, "QuyDinhThu");
    form.fields[1].required = true;
    let error = save_class(&ontology, Some("QuyDinhThu"), &form).unwrap_err();
    assert_eq!(messages(&error), ["Quy định không có cơ quan · cơ quan ban hành: thiếu giá trị bắt buộc"]);
}

#[test]
fn a_class_in_use_cannot_be_deleted_and_reserved_names_cannot_change() {
    for name in ["KhaiNiem", "ThuTucHocVu"] {
        assert_eq!(delete_class(&ontology(), name, None).unwrap_err().refusal, Refusal::Conflict);
    }
    let form = ClassForm { name: "NguonTaiLieu".into(), ..form_of(&ontology(), "Nguon") };
    let error = save_class(&ontology(), Some("Nguon"), &form).unwrap_err();
    assert_eq!(error.problems[0].part, Some("name"));
}

#[test]
fn a_bad_form_names_each_wrong_field() {
    let mut form = rule_class();
    form.name = "quyDinh".into();
    let target = Some("Khong".into());
    form.fields = vec![field("NoiDung", "", "text"), FieldForm { target, ..field("x", "x", "link") }];
    let error = save_class(&ontology(), None, &form).unwrap_err();
    let wrong: Vec<_> = error.problems.iter().map(|p| (p.part, p.field, p.key)).collect();
    let expected = [
        (Some("name"), None, None),
        (None, Some(0), Some("property")),
        (None, Some(0), Some("name")),
        (None, Some(1), Some("target")),
    ];
    assert_eq!(wrong, expected);
}
