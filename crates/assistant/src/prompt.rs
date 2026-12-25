//! Lời nhắc hệ thống. Phần tĩnh nằm trong `prompts/`; danh sách chủ đề đọc từ ontology.

use ontology::vocab::class;
use ontology::{Graph, Iri};

const RULES: &str = include_str!("../prompts/system.md");
const TOPICS_INTRODUCTION: &str = "\nKhi người dùng hỏi bạn giúp được gì, hoặc khi cần gợi ý hướng hỏi tiếp, \
                                   đây là vài chủ đề tra được:\n\n";
/// (tên nhóm, lớp, số tên nêu ra).
const TOPICS: &[(&str, &str, usize)] =
    &[("Thủ tục", class::PROCEDURE, 5), ("Biểu mẫu", class::WEB_FORM, 3), ("Ngành đào tạo", class::MAJOR, 4)];
/// Tiền tố phân loại trong nhãn, không thuộc tên gọi hàng ngày.
const LABEL_PREFIXES: &[&str] = &["Mục tải:", "Thủ tục"];

pub fn system_prompt(graph: &Graph) -> String {
    let topics: String = TOPICS.iter().filter_map(|(title, class, limit)| topic(graph, title, class, *limit)).collect();
    if topics.is_empty() { RULES.to_owned() } else { format!("{RULES}{TOPICS_INTRODUCTION}{topics}") }
}

fn topic(graph: &Graph, title: &str, class: &str, limit: usize) -> Option<String> {
    let members = graph.members(&Iri::local(class));
    let mut labels: Vec<_> = members.iter().map(|entity| graph.label(entity)).collect();
    labels.sort_unstable();
    let names: Vec<_> = labels.into_iter().take(limit).map(everyday_name).collect();
    (!names.is_empty()).then(|| format!("- {title}: {}\n", names.join(", ")))
}

fn everyday_name(label: &str) -> &str {
    let strip = |name: &'_ str, prefix: &&str| name.strip_prefix(prefix).map(str::len);
    let mut name = label;
    for prefix in LABEL_PREFIXES {
        if let Some(rest) = strip(name, prefix) {
            name = &name[name.len() - rest..];
        }
    }
    name.trim_start_matches([' ', '-']).trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    const ONTOLOGY: &[u8] = include_bytes!("../../../resources/ontology/ontology.trig");

    #[test]
    fn topics_come_from_the_ontology_and_stand_after_the_rules() {
        let prompt = system_prompt(&ontology::trig::parse(ONTOLOGY).unwrap());
        let rule = prompt.find("GỌI `lookup_academic_information` TRƯỚC").unwrap();
        assert!(rule < prompt.find("- Thủ tục: chuyển ngành").unwrap());
        // Mô hình nhỏ theo lời nhắc ngắn tốt hơn.
        assert!(RULES.split_whitespace().count() < 640);
    }

    #[test]
    fn an_empty_ontology_gives_only_the_rules() {
        assert_eq!(system_prompt(&Graph::default()), RULES);
    }
}
