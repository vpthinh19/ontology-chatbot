//! IRI và tên cục bộ trong namespace học vụ.

use std::fmt;
use std::sync::Arc;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::vocab::NAMESPACE;

/// IRI đầy đủ; sao chép chỉ tăng bộ đếm tham chiếu.
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Iri(Arc<str>);

impl Iri {
    pub fn new(iri: &str) -> Self {
        Self(iri.into())
    }

    /// `ThuTucHocVu` → IRI trong namespace học vụ.
    pub fn local(name: &str) -> Self {
        Self(format!("{NAMESPACE}{name}").into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Tên cục bộ; IRI ngoài namespace học vụ giữ nguyên.
    pub fn name(&self) -> &str {
        self.0.strip_prefix(NAMESPACE).unwrap_or(&self.0)
    }

    pub fn is_local(&self) -> bool {
        self.0.starts_with(NAMESPACE)
    }
}

impl fmt::Debug for Iri {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "<{}>", self.0)
    }
}

/// Định danh hợp lệ: chữ không dấu, chữ số, gạch dưới, bắt đầu bằng chữ cái.
pub fn is_identifier(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_alphabetic()) && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Định danh sinh từ nhãn: "Thủ tục nghỉ học" → `ThuTucNghiHoc`.
pub fn identifier_from_label(label: &str) -> String {
    let ascii: String = label.replace('đ', "d").replace('Đ', "D").nfd().filter(|c| !is_combining_mark(*c)).collect();
    ascii
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(|word| word[..1].to_uppercase() + &word[1..].to_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_becomes_an_ascii_identifier() {
        assert_eq!(identifier_from_label("Thủ tục nghỉ học tạm thời"), "ThuTucNghiHocTamThoi");
        assert_eq!(identifier_from_label("khoản 9 Điều 99"), "Khoan9Dieu99");
        assert_eq!(identifier_from_label("…"), "");
    }

    #[test]
    fn identifiers_start_with_an_ascii_letter() {
        assert!(is_identifier("HocKy_1"));
        for bad in ["", "1Hoc", "học", "a b", "../x"] {
            assert!(!is_identifier(bad), "{bad}");
        }
    }
}
