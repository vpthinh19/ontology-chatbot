//! Tra cứu trên ontology nhỏ và ontology thật.

#![allow(clippy::unwrap_used)]

use ontology::{Iri, trig};
use search::{Profile, SearchEngine, SearchResponse};

const MINI: &[u8] = include_bytes!("../../../tests/fixtures/mini-ontology.trig");
const REAL: &[u8] = include_bytes!("../../../resources/ontology/ontology.trig");

const CLAUSE: &str =
    "khoản 3 Điều 24 Quy chế đào tạo trình độ đại học, ban hành kèm Quyết định 1052/QĐ-ĐHNT ngày 17/7/2025";

fn engine(data: &[u8]) -> SearchEngine {
    SearchEngine::new(trig::parse(data).unwrap(), 5)
}

fn names(response: &SearchResponse) -> Vec<&str> {
    response.results.iter().map(|result| result.entity.name()).collect()
}

/// (trích dẫn, thuộc tính, giá trị) của mọi dữ kiện trong hồ sơ, theo thứ tự nhóm.
fn facts(profile: &Profile) -> Vec<(Option<&str>, &str, &str)> {
    let groups = profile.sources.iter();
    groups
        .flat_map(|group| {
            let citation = group.citation.as_ref().map(|citation| citation.text.as_str());
            group.facts.iter().map(move |fact| (citation, fact.property.as_str(), fact.value.as_str()))
        })
        .collect()
}

#[test]
fn an_entity_is_found_by_name_alias_attribute_or_relation() {
    let engine = engine(MINI);
    for (keyword, entity, row) in [
        ("nghỉ học tạm thời", "ThuTucNghiHocTamThoi", "Thủ tục nghỉ học tạm thời"),
        ("bảo lưu kết quả học tập", "ThuTucNghiHocTamThoi", "bảo lưu kết quả học tập"),
        ("điện thoại phòng công tác sinh viên", "PhongCongTacSinhVien", "Phòng Công tác sinh viên | điện thoại"),
        (
            "nghỉ học nộp tại phòng công tác",
            "ThuTucNghiHocTamThoi",
            "Thủ tục nghỉ học tạm thời | nộp tại | Phòng Công tác sinh viên",
        ),
    ] {
        let response = engine.search(&[keyword]);
        assert_eq!((names(&response)[0], response.results[0].matched[0].as_str()), (entity, row), "{keyword}");
    }
}

#[test]
fn a_keyword_that_matches_nothing_is_named() {
    let response = engine(MINI).search(&["nghỉ học tạm thời", "bóng đá"]);
    assert_eq!(response.unmatched, ["bóng đá"]);
    assert!(!response.results.is_empty());
    assert!(engine(MINI).search(&["bóng đá"]).results.is_empty());
}

#[test]
fn values_and_the_source_layer_are_not_searchable() {
    for keyword in ["Mẫu số 09", "0258 2471 372", "Quy chế đào tạo", "toạ độ"] {
        let matched: Vec<_> = engine(MINI).search(&[keyword]).results.into_iter().flat_map(|r| r.matched).collect();
        assert!(!matched.iter().any(|row| row.contains("09") || row.contains("Quy chế") || row.contains("toạ")));
    }
}

#[test]
fn results_stop_at_top_k() {
    let engine = SearchEngine::new(trig::parse(MINI).unwrap(), 1);
    assert_eq!(engine.search(&["thủ tục"]).results.len(), 1);
}

#[test]
fn facts_are_grouped_by_the_clause_that_states_them_and_uncited_facts_come_last() {
    let profile = Profile::read(&trig::parse(MINI).unwrap(), &Iri::local("ThuTucNghiHocTamThoi"));
    let facts = facts(&profile);
    assert!(facts.contains(&(Some(CLAUSE), "nội dung", "Sinh viên viết đơn theo Mẫu số 09 gửi Hiệu trưởng.")));
    assert_eq!(facts.last(), Some(&(None, "thủ tục tiếp theo", "Thủ tục xin học trở lại")));
    assert!(!facts.iter().any(|(_, property, _)| ["toạ độ", "thuộc nguồn"].contains(property)));
    let urls: Vec<_> = profile.sources.iter().filter_map(|group| group.citation.as_ref()?.url.as_deref()).collect();
    assert_eq!(urls, ["https://example.test/qd-1052.pdf"; 2]);
}

#[test]
fn an_office_shows_what_others_say_about_it_with_their_source() {
    let profile = Profile::read(&trig::parse(MINI).unwrap(), &Iri::local("PhongCongTacSinhVien"));
    let submitted = |fact: &&(Option<&str>, &str, &str)| fact.1 == "nộp tại";
    assert!(facts(&profile).iter().find(submitted).unwrap().0.unwrap().starts_with("Điều 24 "));
}

#[test]
fn everyday_questions_reach_the_right_entity() {
    let engine = engine(REAL);
    for (keyword, entity) in [
        ("nghỉ học tạm thời", "ThuTucNghiHocTamThoi"),
        ("vị trí phòng đào tạo", "PhongDaoTaoDaiHoc"),
        ("xếp loại học lực", "BangXepLoaiHocLuc"),
        ("tra cứu học phí", "CongThongTinSinhVien"),
        ("chứng chỉ tiếng Nga", "TRKICertificate"),
    ] {
        assert_eq!(names(&engine.search(&[keyword]))[0], entity, "{keyword}");
    }
}

#[test]
fn an_office_profile_cites_the_clause_of_each_procedure() {
    let response = engine(REAL).search(&["phòng công tác sinh viên"]);
    let office = response.results.iter().find(|r| r.entity.name() == "PhongCongTacChinhTriVaSinhVien").unwrap();
    assert!(office.profile.sources.iter().filter(|group| group.citation.is_some()).count() >= 3);
}

#[test]
fn citation_addresses_are_never_an_answer() {
    let engine = engine(REAL);
    for keyword in ["quy chế đào tạo", "khoản 3 điều 24", "quyết định 1052"] {
        assert!(!names(&engine.search(&[keyword])).iter().any(|name| name.starts_with("TD")), "{keyword}");
    }
}
