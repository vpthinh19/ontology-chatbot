//! Công cụ tra cứu: khai báo cho mô hình, giới hạn từ khoá, viết kết quả thành JSON.

use std::collections::HashSet;

use search::{SearchEngine, SearchResponse, SearchResult, SourceGroup};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const NAME: &str = "lookup_academic_information";
const DESCRIPTION: &str = include_str!("../prompts/tool.md");
/// Hai trần này được nêu trong `prompts/tool.md`.
const MAX_KEYWORDS: usize = 20;
const MAX_KEYWORD_CHARS: usize = 120;
/// Số dòng khớp nêu cho mỗi mục.
const MATCHED_SHOWN: usize = 3;

const FOUND_GUIDANCE: &str = "Mỗi phần tử của results là một mục của ontology. Kiểm matched trước: nếu không đúng thứ \
người dùng hỏi thì coi như không tìm thấy. Dữ kiện nằm trong nguồn đã khẳng định chúng; đọc hết facts trước khi trả \
lời. Nguồn có citation là null thì dùng được nhưng KHÔNG được trích dẫn.";
const NOT_FOUND_GUIDANCE: &str = "Không có mục nào khớp. Có thể thử lại một lần với cách gọi khác hẳn; vẫn không có \
thì dừng.";

/// Nơi agent gửi từ khoá; trả JSON cho mô hình đọc.
pub trait Lookup: Send + Sync {
    fn lookup(&self, keywords: &[String]) -> String;
}

/// Khai báo công cụ theo giao thức chat-completions.
pub fn declaration() -> Value {
    json!([{
        "type": "function",
        "function": {
            "name": NAME,
            "description": DESCRIPTION,
            "parameters": {
                "type": "object",
                "properties": {
                    "keywords": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Danh sách cụm từ khoá ngắn.",
                    },
                },
                "required": ["keywords"],
                "additionalProperties": false,
            },
        },
    }])
}

/// Tham số mô hình gửi kèm lời gọi công cụ.
#[derive(Debug, Deserialize)]
pub struct Arguments {
    pub keywords: Vec<String>,
}

/// Tra `keywords` và viết kết quả thành JSON cho mô hình.
pub fn answer(engine: &SearchEngine, keywords: &[String]) -> String {
    let (keywords, truncation) = bound(keywords);
    render(&engine.search(&keywords), truncation)
}

// --- giới hạn từ khoá --------------------------------------------------------------

#[derive(Debug, PartialEq, Eq, Serialize)]
struct Truncation {
    limit: usize,
    length: usize,
    omitted: usize,
    shortened: usize,
}

/// Bỏ từ khoá rỗng và trùng, cắt từ khoá dài; báo lại khi có cắt bớt.
fn bound(keywords: &[String]) -> (Vec<String>, Option<Truncation>) {
    let mut seen = HashSet::new();
    let mut kept = Vec::new();
    let mut shortened = 0;
    for keyword in keywords.iter().map(|keyword| keyword.trim()).filter(|keyword| !keyword.is_empty()) {
        let mut short: String = keyword.chars().take(MAX_KEYWORD_CHARS).collect();
        if short.len() < keyword.len() {
            shortened += 1;
            short.truncate(short.trim_end().len());
        }
        if seen.insert(short.clone()) {
            kept.push(short);
        }
    }
    let omitted = kept.len().saturating_sub(MAX_KEYWORDS);
    kept.truncate(MAX_KEYWORDS);
    let truncation = Truncation { limit: MAX_KEYWORDS, length: MAX_KEYWORD_CHARS, omitted, shortened };
    (kept, (omitted + shortened > 0).then_some(truncation))
}

// --- kết quả cho mô hình --------------------------------------------------------------

fn render(response: &SearchResponse, truncation: Option<Truncation>) -> String {
    let found = !response.results.is_empty();
    let mut payload = json!({
        "status": if found { "found" } else { "not_found" },
        "guidance": if found { FOUND_GUIDANCE } else { NOT_FOUND_GUIDANCE },
        "results": response.results.iter().map(result).collect::<Vec<_>>(),
    });
    if !response.unmatched.is_empty() {
        payload["unmatched"] = json!(response.unmatched);
    }
    if let Some(truncation) = truncation {
        payload["truncation"] = json!(truncation);
    }
    payload.to_string()
}

fn result(result: &SearchResult) -> Value {
    json!({
        "label": result.profile.label,
        "classes": result.profile.classes,
        "matched": result.matched.iter().take(MATCHED_SHOWN).collect::<Vec<_>>(),
        "sources": result.profile.sources.iter().map(source).collect::<Vec<_>>(),
    })
}

fn source(group: &SourceGroup) -> Value {
    let facts = group.facts.iter();
    json!({
        "citation": group.citation.as_ref().map(|citation| &citation.text),
        "url": group.citation.as_ref().and_then(|citation| citation.url.as_ref()),
        "facts": facts
            .map(|fact| json!({"subject": fact.subject, "property": fact.property, "value": fact.value}))
            .collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINI: &[u8] = include_bytes!("../../search/tests/fixtures/mini-ontology.trig");

    fn lookup(keywords: &[&str]) -> Value {
        let engine = SearchEngine::new(ontology::trig::parse(MINI).unwrap(), 5);
        let keywords: Vec<_> = keywords.iter().map(ToString::to_string).collect();
        serde_json::from_str(&answer(&engine, &keywords)).unwrap()
    }

    #[test]
    fn keywords_are_trimmed_deduplicated_and_bounded() {
        let mut keywords = vec![" học phí ".to_owned(), "học phí".into(), String::new(), "x".repeat(125)];
        keywords.extend((0..23).map(|n| format!("từ khoá {n}")));
        let (kept, truncation) = bound(&keywords);
        assert_eq!(kept[..2], ["học phí".to_owned(), "x".repeat(120)]);
        assert_eq!(kept.len(), 20);
        assert_eq!(truncation, Some(Truncation { limit: 20, length: 120, omitted: 5, shortened: 1 }));
        assert_eq!(bound(&["bảo lưu".to_owned()]).1, None);
    }

    #[test]
    fn facts_sit_inside_the_source_that_states_them() {
        let payload = lookup(&["nghỉ học tạm thời", "bóng đá"]);
        assert_eq!(payload["status"], "found");
        assert_eq!(payload["results"][0]["label"], "Thủ tục nghỉ học tạm thời");
        assert_eq!(payload["results"][0]["classes"], json!(["Thủ tục học vụ"]));
        assert_eq!(payload["unmatched"], json!(["bóng đá"]));
        assert!(payload["results"][0]["sources"][0]["citation"].is_string());
    }

    #[test]
    fn nothing_found_says_so() {
        let payload = lookup(&["bóng đá"]);
        assert_eq!((payload["status"].as_str(), payload["results"].clone()), (Some("not_found"), json!([])));
    }

    #[test]
    fn the_description_states_the_real_limits() {
        assert!(DESCRIPTION.contains(&format!("tối đa {MAX_KEYWORDS} từ khoá")));
        assert!(DESCRIPTION.contains(&format!("tối đa {MAX_KEYWORD_CHARS} ký tự")));
        for key in ["status=found", "status=not_found", "matched", "sources", "facts", "unmatched", "truncation"] {
            assert!(DESCRIPTION.contains(key), "{key}");
        }
    }
}
