//! Bảng trong ontology phải chép đúng từng ô của văn bản gốc: bảng được trả nguyên khối cho
//! mô hình, một ô lệch là một câu trả lời sai. `references/` giữ bản chép của các văn bản.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;
use std::path::Path;

use ontology::{Iri, trig};

/// (thực thể, tệp nguồn, dòng đầu của bảng trong tệp).
#[rustfmt::skip]
const TABLES: &[(&str, &str, &str)] = &[
    ("BangMucHocBongChuongTrinhChuan", "Qd317.md", "| STT | Xếp loại học bổng | Học bổng 05 tháng / học kỳ (VNĐ) |"),
    ("BangMucHocBongChuongTrinhDacBiet", "Qd317.md", "| STT | Xếp loại học bổng | Học bổng 05 tháng - chương trình đào tạo đặc biệt / học kỳ (VNĐ) |"),
    ("BangXepLoaiHocLuc", "Qd1052.md", "| **Điểm trung bình chung** | **Mức xếp loại** |"),
    ("BangXepTrinhDoNamHoc", "Qd1052.md", "| **TT** | **Số tín chỉ đã tích lũy** | **Xếp trình độ năm học** |"),
    ("BangXepHangTotNghiep", "Qd1052.md", "| **TT.** | **Điểm trung bình chung tích lũy của toàn khoá** | **Xếp loại** |"),
    ("BangSiSoLopHocPhan", "Qd1052.md", "| **TT** | **Học phần** | **Số lượng sinh viên** | |"),
    ("BangQuyDoiChungChiTiengAnhChuongTrinhChuan", "Qd1052.md", "| Khung NLNN 6 bậc | CEFR | TOEIC | TOEFL (iBT) | IELTS | Linguaskill | Aptis (General) | Cambridge English Scale | Quy đổi thành điểm 10 (Thang điểm 10) |"),
    ("BangQuyDoiNgoaiNguKhacChuongTrinhChuan", "Qd1052.md", "| Khung NLNN 6 bậc | Tiếng Trung (HSK) | Tiếng Trung (TOCFL) | Tiếng Nhật (JLPT) | Tiếng Nhật (JPT) | Tiếng Nga (TPKN) | Tiếng Pháp (DELF) | Tiếng Pháp (TCF) | Tiếng Hàn (TOPIK) | Tiếng Hàn (KLPT) | Quy đổi thành điểm 10 (Thang điểm 10) |"),
    ("BangChuanTiengAnhChuongTrinhDacBiet", "Qd1052.md", "| TT | Chương trình | KNLNN / CEFR | TOEIC | IELTS | TOEFL iBT | Linguaskill | Aptis (General) | Cambridge English Scale |"),
    ("BangChuanNgoaiNguKhacChuongTrinhDacBiet", "Qd1052.md", "| TT | Chương trình | Tiếng Trung (HSK) | Tiếng Trung (TOCFL) | Tiếng Nhật (JLPT) | Tiếng Nhật (JPT) | Tiếng Nga (TPKN) | Tiếng Pháp (DELF) | Tiếng Pháp (TCF) | Tiếng Hàn (TOPIK) |"),
    ("BangQuyDoiNgoaiNguHaiNganhNgonNguAnh", "Qd1052.md", "| Khung NLNN 6 bậc | Tiếng Trung (HSK) | Tiếng Trung (TOCFL) | Tiếng Nhật (JLPT) | Tiếng Nhật (JPT) | Tiếng Nga (TPKN) | Tiếng Pháp (DELF) | Tiếng Pháp (TCF) | Tiếng Hàn (TOPIK) | Tiếng Hàn (KLPT) | Quy đổi thành điểm 10 cho các cấp độ HP |"),
    ("DanhMucVietTatChungChiNgoaiNgu", "Qd1052.md", "| TT | Ngoại ngữ | Từ viết tắt | Viết đầy đủ |"),
    ("BangQuyDoiChungChiTinHoc", "Qd1052.md", "| TT | Điểm IC3 | Điểm ICDL | Điểm MOS | Điểm quy đổi / Điểm thưởng |"),
    ("DanhMucHocPhanNgoaiNgu", "Qd1965.md", "| STT | Học phần | Tín chỉ | Khung NLNN tương ứng | Khóa 67 trở về trước | Khóa 68 trở đi |"),
    ("BangDanhGiaHocPhanNgoaiNgu", "Qd1965.md", "| STT | Học phần | Thành phần đánh giá | Tỷ trọng |"),
    ("DanhMucNganhDaoTaoTheoKhoiNganh", "Qd729.md", "| **TT** | **Tên ngành đào tạo** |"),
    ("BangKhungXuLyKyLuatNguoiHoc", "Qd1351.md", "| STT | Nội dung vi phạm | Nhắc nhở | Khiển trách | Cảnh cáo | Đình chỉ học tập có thời hạn | Buộc thôi học | Ghi chú |"),
    ("BangChuanDauRaNgoaiNguChuongTrinhDaoTaoDaiHocKhongChuyenNgu", "Qd1128.md", "| TT | Trình độ, ngành, chuyên ngành đào tạo | Khóa tuyển sinh 60 | Khóa tuyển sinh 61 trở đi | Ghi chú |"),
    ("BangChuanDauRaNgoaiNguDaiHocLienThongBang2", "Tb106.md", "| STT | Tên ngành, chuyên ngành đào tạo | Khóa tuyển sinh K60 | Khóa tuyển sinh K61 trở đi |"),
    ("ChuanDauRaNgoaiNguThuHaiChoSinhVienNganhNgonNguAnh", "Qd507.md", "| TT | Trình độ | Chuẩn đầu ra |"),
    ("DanhMucNganhDaoTaoDuocApDungChinhSachHocBongTheoNghiDinh1792026NdCp", "Qd1826.md", "| STT | Nhóm ngành/ Mã ngành* | Tên ngành đào tạo |"),
];

/// Nguyên khối bảng Markdown bắt đầu từ dòng `header`.
fn table_at(source: &str, header: &str) -> String {
    let lines: Vec<_> =
        source.lines().skip_while(|line| *line != header).take_while(|line| line.starts_with('|')).collect();
    lines.join("\n")
}

#[test]
fn every_table_is_copied_cell_for_cell_from_its_source() {
    let graph = trig::parse(include_bytes!("../../../resources/ontology/ontology.trig")).unwrap();
    let content = Iri::local("noiDung");
    let tables = |entity: &Iri| -> BTreeSet<String> {
        graph.values(entity, &content).map(|v| v.text().to_owned()).filter(|text| text.starts_with('|')).collect()
    };
    let references = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../references");
    let mut mismatched = Vec::new();
    for (entity, file, header) in TABLES {
        let source = std::fs::read_to_string(references.join(file)).unwrap();
        if tables(&Iri::local(entity)) != BTreeSet::from([table_at(&source, header)]) {
            mismatched.push(*entity);
        }
    }
    assert!(mismatched.is_empty(), "{mismatched:?}");

    // Bảng mới thêm vào ontology phải được khai báo nơi chép.
    let present: BTreeSet<_> =
        graph.with_property(&content).filter(|s| s.value.text().starts_with('|')).map(|s| s.subject.name()).collect();
    assert_eq!(present, TABLES.iter().map(|(entity, ..)| *entity).collect());
}
