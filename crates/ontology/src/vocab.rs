//! Tên mà mã nguồn dùng trực tiếp. `tests/data.rs` kiểm mọi tên này còn trong lược đồ.

use std::sync::LazyLock;

use crate::Iri;

pub const NAMESPACE: &str = "http://www.ntu.edu.vn/ontology/academic#";
pub const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
pub const SKOS: &str = "http://www.w3.org/2004/02/skos/core#";
pub const XSD: &str = "http://www.w3.org/2001/XMLSchema#";
pub const SHACL: &str = "http://www.w3.org/ns/shacl#";

pub static TYPE: LazyLock<Iri> = LazyLock::new(|| Iri::new(&format!("{RDF}type")));
pub static LABEL: LazyLock<Iri> = LazyLock::new(|| Iri::new(&format!("{RDFS}label")));
pub static ALT_LABEL: LazyLock<Iri> = LazyLock::new(|| Iri::new(&format!("{SKOS}altLabel")));

pub mod class {
    pub const SOURCE: &str = "Nguon";
    pub const ADDRESS: &str = "DiaChiTrichDan";
    pub const PROCEDURE: &str = "ThuTucHocVu";
    pub const WEB_FORM: &str = "MucBieuMauTrenWebsite";
    pub const MAJOR: &str = "NganhDaoTao";
}

pub mod property {
    pub const OF_SOURCE: &str = "thuocNguon";
    pub const COORDINATE: &str = "toaDo";
    pub const URL: &str = "duongDan";
    pub const DOCUMENT_NUMBER: &str = "soHieu";
    pub const ISSUED_ON: &str = "banHanhNgay";
    pub const COLLECTED_ON: &str = "ngayThuThap";
    pub const DOWNLOAD_URL: &str = "diaChiTaiVe";
    pub const MAILBOX: &str = "hopThu";
    pub const WEBSITE: &str = "websiteDonVi";
}

/// Đổi hay xoá các tên này làm hỏng tra cứu, nên trang quản trị chỉ cho đổi tên hiển thị.
pub const RESERVED: &[&str] = &[
    class::SOURCE,
    class::ADDRESS,
    class::PROCEDURE,
    class::WEB_FORM,
    class::MAJOR,
    property::OF_SOURCE,
    property::COORDINATE,
    property::URL,
    property::DOCUMENT_NUMBER,
    property::ISSUED_ON,
    property::COLLECTED_ON,
    property::DOWNLOAD_URL,
    property::MAILBOX,
    property::WEBSITE,
];

pub fn is_reserved(name: &str) -> bool {
    RESERVED.contains(&name)
}
