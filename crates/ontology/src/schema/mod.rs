//! Lược đồ: mỗi lớp có những ô nào. Form quản trị và bước kiểm dữ liệu cùng đọc từ đây.

mod turtle;

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde::Serialize;

use crate::vocab::{RDF, XSD, class};

/// Kiểu giá trị của một ô.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Kind {
    /// Chữ tiếng Việt.
    Text,
    String,
    Integer,
    Decimal,
    Date,
    Uri,
    /// Trỏ tới thực thể thuộc lớp `target`.
    Link {
        target: String,
    },
    /// Một trong danh sách giá trị cố định.
    Choice {
        choices: Vec<String>,
    },
}

impl Kind {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::String => "string",
            Self::Integer => "integer",
            Self::Decimal => "decimal",
            Self::Date => "date",
            Self::Uri => "uri",
            Self::Link { .. } => "link",
            Self::Choice { .. } => "choice",
        }
    }

    /// Tên kiểu XSD; `None` với chữ có ngôn ngữ, liên kết và lựa chọn.
    fn xsd(&self) -> Option<&'static str> {
        match self {
            Self::String => Some("string"),
            Self::Integer => Some("integer"),
            Self::Decimal => Some("decimal"),
            Self::Date => Some("date"),
            Self::Uri => Some("anyURI"),
            Self::Text | Self::Link { .. } | Self::Choice { .. } => None,
        }
    }

    pub fn datatype(&self) -> Option<String> {
        match self {
            Self::Text => Some(format!("{RDF}langString")),
            kind => kind.xsd().map(|name| format!("{XSD}{name}")),
        }
    }

    /// Chữ có đúng dạng của kiểu này không (không xét kiểu RDF).
    pub fn accepts(&self, text: &str) -> bool {
        match self {
            Self::Integer => text.parse::<i128>().is_ok(),
            Self::Decimal => is_decimal(text),
            Self::Date => text.len() == 10 && NaiveDate::parse_from_str(text, "%Y-%m-%d").is_ok(),
            _ => true,
        }
    }

    pub fn target(&self) -> Option<&str> {
        match self {
            Self::Link { target } => Some(target),
            _ => None,
        }
    }

    pub fn choices(&self) -> &[String] {
        match self {
            Self::Choice { choices } => choices,
            _ => &[],
        }
    }
}

fn is_decimal(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    !(whole.is_empty() && fraction.is_empty()) && (whole.chars().chain(fraction.chars())).all(|c| c.is_ascii_digit())
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Field {
    pub property: String,
    pub name: String,
    #[serde(flatten)]
    pub kind: Kind,
    pub required: bool,
    pub single: bool,
    /// `Some(true)`: phải có nguồn; `Some(false)`: có hay không đều được; `None`: không gắn nguồn.
    pub sourced: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ClassSpec {
    pub name: String,
    pub label: String,
    pub alt_labels: bool,
    pub fields: Vec<Field>,
    /// Lớp do hệ thống tự quản, không hiện trên trang quản trị.
    #[serde(skip)]
    pub internal: bool,
}

impl ClassSpec {
    pub fn new(name: String, label: String, alt_labels: bool, mut fields: Vec<Field>) -> Self {
        fields.sort_by(|a, b| (!a.required, &a.name).cmp(&(!b.required, &b.name)));
        let internal = name == class::ADDRESS;
        Self { name, label, alt_labels, fields, internal }
    }

    pub fn field(&self, property: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.property == property)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Schema {
    classes: BTreeMap<String, ClassSpec>,
}

impl Schema {
    /// Mọi lớp theo định danh, kể cả lớp nội bộ.
    pub fn all_classes(&self) -> &BTreeMap<String, ClassSpec> {
        &self.classes
    }

    /// Các lớp sửa được, xếp theo nhãn.
    pub fn editable(&self) -> Vec<&ClassSpec> {
        let mut classes: Vec<_> = self.classes.values().filter(|spec| !spec.internal).collect();
        classes.sort_by_key(|spec| spec.label.to_lowercase());
        classes
    }

    pub fn class(&self, name: &str) -> Option<&ClassSpec> {
        self.classes.get(name).filter(|spec| !spec.internal)
    }

    pub fn fields(&self) -> impl Iterator<Item = &Field> {
        self.classes.values().flat_map(|spec| &spec.fields)
    }

    /// Định danh có trong lược đồ: lớp, thuộc tính hay giá trị chọn.
    pub fn defines(&self, name: &str) -> bool {
        self.classes.contains_key(name)
            || self.fields().any(|f| f.property == name || f.kind.choices().iter().any(|c| c == name))
    }

    /// Các ô ở lớp khác đang trỏ tới `class`.
    pub fn fields_targeting(&self, class: &str) -> Vec<(&ClassSpec, &Field)> {
        self.classes
            .values()
            .filter(|spec| spec.name != class)
            .flat_map(|spec| spec.fields.iter().map(move |field| (spec, field)))
            .filter(|(_, field)| field.kind.target() == Some(class))
            .collect()
    }

    /// Thêm hoặc thay một lớp; các ô trỏ tới tên cũ được trỏ sang tên mới.
    pub fn put(&mut self, spec: ClassSpec, replacing: Option<&str>) {
        if let Some(old) = replacing {
            self.classes.remove(old);
        }
        let name = spec.name.clone();
        self.classes.insert(name.clone(), spec);
        for field in self.classes.values_mut().flat_map(|spec| &mut spec.fields) {
            if let Kind::Link { target } = &mut field.kind
                && Some(target.as_str()) == replacing
            {
                target.clone_from(&name);
            }
        }
    }

    pub fn remove(&mut self, class: &str) {
        self.classes.remove(class);
    }

    /// Đổi định danh và tên hiển thị của một thuộc tính ở mọi lớp dùng nó.
    pub fn rename_property(&mut self, old: &str, new: &str, display: &str) {
        for field in self.classes.values_mut().flat_map(|spec| &mut spec.fields) {
            if field.property == old {
                new.clone_into(&mut field.property);
                display.clone_into(&mut field.name);
            }
        }
    }
}
