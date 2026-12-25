//! Tách chữ thành âm tiết, dùng chung cho dòng chỉ mục và từ khoá.

use unicode_normalization::UnicodeNormalization;

/// Từ hỏi và hư từ, bỏ ở cả hai phía nên hai bên vẫn khớp.
const STOPWORDS: &[&str] = &[
    "là", "gì", "nào", "ai", "đâu", "ở", "bao", "nhiêu", "thế", "sao", "như", "của", "và", "các", "những", "cho", "có",
    "được", "thì", "mà", "để", "với", "khi", "nếu", "về", "tại",
];

/// Âm tiết của `text` (NFC, chữ thường), mỗi âm tiết một lần theo thứ tự xuất hiện.
pub fn terms(text: &str) -> Vec<String> {
    let text = text.nfc().collect::<String>().to_lowercase();
    let mut terms: Vec<String> = Vec::new();
    for word in text.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
        if !word.is_empty() && !STOPWORDS.contains(&word) && !terms.iter().any(|term| term == word) {
            terms.push(word.to_owned());
        }
    }
    terms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn question_words_and_punctuation_are_dropped() {
        assert_eq!(terms("Nộp đơn ở đâu, khi nào?"), ["nộp", "đơn"]);
    }

    #[test]
    fn composed_and_decomposed_text_give_the_same_terms() {
        let decomposed: String = "Học phí".nfd().collect();
        assert_eq!(terms(&decomposed), terms("học phí"));
    }

    #[test]
    fn a_repeated_word_counts_once() {
        assert_eq!(terms("học phí học lại"), ["học", "phí", "lại"]);
    }
}
