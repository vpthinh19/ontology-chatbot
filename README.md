# Trợ lý hỏi đáp học vụ dựa trên ontology

Nguyên mẫu nghiên cứu về hỏi đáp học vụ tiếng Việt tại Trường Đại học Nha Trang.

- **Đầu vào:** câu hỏi bằng ngôn ngữ tự nhiên.
- **Đầu ra:** câu trả lời kèm trích dẫn và đường dẫn tới văn bản gốc.
- **Nguyên tắc:** mô hình ngôn ngữ lớn (LLM) không phải nơi lưu quy định. Nội dung học vụ
  chỉ lấy từ **ontology** - kho dữ kiện có cấu trúc, trong đó mỗi dữ kiện gắn với đúng chỗ
  của văn bản đã nêu ra nó. Không tìm thấy dữ kiện phù hợp thì trả lời **"không có thông tin"**.

Liên kết:

- [Dùng thử hệ thống](https://ontchatbot.vercel.app/)
- [Ảnh dịch vụ trên Docker Hub](https://hub.docker.com/r/vpt19/ontchatbot)

![Tổng quan hệ thống](docs/images/tong-quan.png)

*Hình 1. Tổng quan hệ thống. Vùng ①: trả lời một câu hỏi. Vùng ②: xây dựng và cập nhật ontology.*

## 1. Bài toán nghiên cứu

### 1.1 Bối cảnh

- Thông tin học vụ nằm rải rác trong nhiều nguồn: quy chế, quyết định, phụ lục, biểu mẫu,
  chương trình đào tạo, trang web của các phòng ban.
- Sinh viên hỏi bằng từ ngữ đời thường, viết tắt hoặc thiếu dấu. Ví dụ: "xin nghỉ học" và
  "bảo lưu kết quả" cùng chỉ thủ tục nghỉ học tạm thời.
- LLM trả lời từ trí nhớ thì trôi chảy nhưng dễ sai: không biết quy chế riêng của trường và
  không chỉ ra được câu nào lấy từ đâu.

### 1.2 Yêu cầu

| Yêu cầu | Nội dung |
|---|---|
| Truy được nguồn | mỗi dữ kiện trong câu trả lời dẫn về đúng chỗ của văn bản đã nêu nó |
| Từ chối đúng | dữ liệu không có điều được hỏi thì nói là không có |
| Cập nhật được | văn bản thay đổi thì sửa dữ liệu ngay, không huấn luyện lại mô hình |

### 1.3 Phạm vi

- **Nhắm tới:** quy tắc đào tạo, thủ tục học vụ, biểu mẫu, học bổng, rèn luyện và kỷ luật,
  chứng chỉ, ngành, chuyên ngành, chương trình đào tạo, đơn vị phục vụ sinh viên.
- **Không lưu:** dữ liệu riêng của từng người hoặc từng đợt, như điểm của một sinh viên, học
  phí của một tài khoản, điểm chuẩn. Với loại này, hệ thống chỉ dẫn tới nơi tra cứu chính thức.
- **Độ phủ:** dữ liệu phủ một phần phạm vi nhắm tới (mục 5.7).

### 1.4 Câu hỏi nghiên cứu

| Mã | Câu hỏi | Đánh giá tại |
|---|---|---|
| RQ1 | Tìm kiếm theo từ khoá trên ontology có đưa mục chứa đáp án lên đầu không? | 8.1 |
| RQ2 | Khi ghép LLM với công cụ tìm kiếm, hệ thống trả lời đúng và từ chối đúng đến đâu? | 8.2 |
| RQ3 | Có giữ được nguồn của từng dữ kiện, và sửa dữ liệu mà vẫn đúng cấu trúc không? | 5.8, 7.2, 8.3 |

**Đóng góp.** Không phải một LLM mới hay một thuật toán tìm kiếm mới, mà là một chuỗi tài
nguyên kiểm tra được ở từng khâu:

```text
văn bản chính thức → ontology gắn nguồn từng câu → công cụ tìm kiếm trả dữ kiện theo nguồn → câu trả lời có trích dẫn
```

## 2. Kiến trúc hệ thống

### 2.1 Thuật ngữ

| Thuật ngữ | Nghĩa |
|---|---|
| **LLM** (*large language model*) | mô hình ngôn ngữ lớn: đọc câu hỏi, viết câu trả lời |
| **Công cụ** (*tool*) | hàm mà LLM được phép yêu cầu gọi; LLM gửi tham số, hệ thống chạy hàm rồi trả kết quả cho LLM |
| **Agent** | vòng lặp điều phối: gửi hội thoại cho LLM, chạy công cụ khi LLM yêu cầu, lặp tới khi LLM viết xong câu trả lời |
| **Ontology** | kho dữ kiện dạng đồ thị: các mục nối với nhau bằng quan hệ có tên, mỗi câu kèm nguồn (mục 5) |
| **JSON** | định dạng văn bản ghi dữ liệu thành các cặp tên – giá trị; mọi dữ liệu trao đổi giữa các thành phần dùng định dạng này |
| **API** | điểm nhận yêu cầu qua HTTP của máy chủ |
| **SSE** (*server-sent events*) | cách máy chủ đẩy từng sự kiện nhỏ về trình duyệt trong lúc xử lý, để câu trả lời hiện dần |

### 2.2 Thành phần

| Thành phần | Làm gì | Không làm gì |
|---|---|---|
| Giao diện chat | nhận câu hỏi; hiện trạng thái tra cứu và câu trả lời từng đoạn | không gọi LLM, không đọc ontology |
| API server | nhận câu hỏi, xếp hàng các lượt, chạy agent, đẩy sự kiện SSE | không tự viết câu trả lời |
| LLM | quyết định có tra không và tra bằng từ khoá nào; viết câu trả lời từ kết quả tra | không phải nơi lưu quy định |
| Công cụ tra cứu | giới hạn danh sách từ khoá, gọi search engine, viết kết quả thành JSON | không chọn câu trả lời |
| Search engine | chấm điểm, chọn 5 mục, đọc dữ kiện của mục theo nguồn | không hiểu nghĩa câu hỏi |
| Ontology và lược đồ | lưu dữ kiện cùng nguồn của từng câu; lược đồ khai báo mỗi loại mục có những ô nào | không tự trả lời |
| Trang quản trị | thêm, sửa, xoá mục; xác thực dữ liệu theo lược đồ trước khi ghi | không ghi dữ liệu sai lược đồ |

### 2.3 Triển khai

- Giao diện: trang web tĩnh.
- API server, agent, công cụ tra cứu, search engine, trang quản trị: cùng một dịch vụ Rust, một tệp thực thi khoảng 9 MB
  chạy trên Google Cloud Run (mã nguồn ở mục 12.1).
- LLM: máy chủ bên ngoài, gọi qua giao thức *chat completions* tương thích OpenAI.

## 3. Luồng xử lý một lượt hỏi

![Luồng một lượt hỏi](docs/images/luong-mot-luot-hoi.png)

*Hình 2. Trình tự một lượt hỏi. Mọi trao đổi giữa giao diện, LLM và công cụ tra cứu đều đi qua API server.*

### 3.1 Các bước

Ví dụ với câu hỏi **"em muốn xin nghỉ học"**. Số bước khớp với Hình 2.

| Bước | Từ → tới | Nội dung |
|---:|---|---|
| 1 | Giao diện → API | câu hỏi và tối đa 20 tin nhắn gần nhất |
| 2 | API → LLM | lời hướng dẫn, hội thoại, mô tả công cụ `lookup_academic_information` |
| 3 | LLM → API | yêu cầu gọi công cụ với 3 từ khoá: `nghỉ học tạm thời`, `bảo lưu kết quả học tập`, `xin nghỉ học` |
| 4 | API → công cụ | chạy công cụ; giao diện nhận sự kiện `lookup_started` |
| 5 | Công cụ → search engine | danh sách từ khoá |
| 6 | Search engine → công cụ | 5 mục điểm cao nhất, mỗi mục kèm dữ kiện gom theo nguồn |
| 7 | Công cụ → API | kết quả dạng JSON; giao diện nhận sự kiện `lookup_finished` |
| 8 | API → LLM | hội thoại cùng kết quả công cụ |
| 9 | LLM → API | câu trả lời, sinh từng đoạn, chỉ dựa trên kết quả công cụ |
| 10 | API → giao diện | mỗi đoạn là một sự kiện `text_delta`; kết thúc bằng `completed` |

- Ở bước 3, từ khoá không chép nguyên câu hỏi: LLM chuyển lời nói thường ngày sang thuật ngữ
  mà quy chế dùng.
- Lượt hỏi ví dụ: 3,28 giây, 1 lần gọi công cụ, 212 sự kiện `text_delta`.

### 3.2 Giới hạn của một lượt

| Giới hạn | Giá trị |
|---|---|
| Số bước gọi LLM | tối đa 4 |
| Thời gian | tối đa 45 giây |
| Số lượt chạy đồng thời | mặc định 4, hàng đợi 8, chờ tối đa 15 giây |
| Độ dài | câu hỏi tối đa 4.000 ký tự; lịch sử tối đa 20 tin và 40.000 ký tự |
| Nhịp hỏi | mỗi phiên 10 câu mỗi phút, mỗi địa chỉ IP 60 câu mỗi phút (rộng vì cả trường có thể đi chung một IP) |
| Ngân sách | 5.000 lượt mỗi ngày trên mỗi bản dịch vụ đang chạy |

Các bộ đếm nằm trong bộ nhớ của từng bản dịch vụ, nên là lớp chặn dội câu hỏi, không phải hạn mức chính xác.

### 3.3 Các trường hợp từ chối

| Trường hợp | Hành vi |
|---|---|
| Câu ngoài học vụ (thời tiết, chuyện phiếm) | LLM trả lời là ngoài phạm vi, không gọi công cụ |
| Không mục nào khớp từ khoá (`status = not_found`) | LLM được gọi lại tối đa một lần với từ khoá khác; vẫn không có thì nói không tìm thấy |
| Có mục khớp nhưng không chứa điều được hỏi | LLM đối chiếu trường `matched`, đọc hết dữ kiện; chi tiết không có thì nói dữ liệu không chứa chi tiết đó |

"Không có thông tin" nghĩa là dữ liệu không chứa thông tin đó, không khẳng định thông tin
không tồn tại ngoài thực tế.

## 4. Dữ liệu ở từng bước

![Hình dạng dữ liệu từng bước](docs/images/hinh-dang-du-lieu.png)

*Hình 3. Hình dạng dữ liệu của lượt hỏi "em muốn xin nghỉ học" (rút gọn phần dài).*

**Kết quả công cụ** (khối 4 của Hình 3) là toàn bộ thông tin về quy định mà LLM có khi viết
câu trả lời. Các trường:

| Trường | Ý nghĩa |
|---|---|
| `status` | `found`: có ít nhất một mục khớp; `not_found`: không có |
| `guidance` | lời nhắc cách đọc kết quả, gửi kèm trong dữ liệu |
| `label`, `classes` | tên mục và loại của mục |
| `matched` | các dòng chỉ mục đã khớp từ khoá (mục 6.2); LLM dùng để loại mục không đúng ý hỏi |
| `sources` | mỗi phần tử là một nguồn: `citation` và `url` để trích dẫn, `facts` là các dữ kiện nguồn đó khẳng định |
| `facts[].subject` | mục nêu ra dữ kiện; khác `label` nghĩa là câu của một mục khác nói tới mục này |
| `unmatched`, `truncation` | từ khoá không khớp gì; số từ khoá bị cắt vì vượt giới hạn |

- `citation: null`: dữ kiện dùng được nhưng không có nguồn để trích dẫn (mục 5.4).
- Công cụ nhận tối đa 20 từ khoá, mỗi từ khoá tối đa 120 ký tự.
- Sự kiện SSE khác: `queued` (đang xếp hàng, kèm vị trí), `warning` (lịch sử quá dài đã bị
  cắt), `error`.

## 5. Tổ chức ontology

- Tệp [`resources/ontology/ontology.trig`](resources/ontology/ontology.trig) là cơ sở dữ liệu
  nội dung duy nhất mà dịch vụ đọc.
- Văn bản chính thức vẫn là căn cứ có thẩm quyền; ontology là bản biểu diễn có cấu trúc của
  phần nội dung đã chọn vào phạm vi.

### 5.1 Khái niệm cơ bản

- **Namespace:** tiền tố địa chỉ chung của mọi định danh, `http://www.ntu.edu.vn/ontology/academic#`.
- **IRI:** định danh duy nhất của một mục. Trong tệp, tiền tố `:` thay cho namespace, ví dụ
  `:ThuTucNghiHocTamThoi`. IRI sinh từ tên tiếng Việt bỏ dấu.

| Khái niệm | Bản chất | Ví dụ |
|---|---|---|
| Lớp (*class*) | nhóm các mục cùng kiểu | `:ThuTucHocVu` - lớp thủ tục học vụ |
| Cá thể (*individual*), gọi tắt là **mục** | một đối tượng cụ thể thuộc một lớp | `:ThuTucNghiHocTamThoi` |
| **Nhãn** (*label*) | tên hiển thị; một tên chính và có thể có nhiều tên gọi khác | `rdfs:label "Thủ tục nghỉ học tạm thời"`, `skos:altLabel "bảo lưu kết quả học tập"` |
| **Quan hệ** (*object property*) | nối mục với một mục khác | `:nopTai` nối thủ tục với đơn vị tiếp nhận |
| **Thuộc tính dữ liệu** (*datatype property*) | nối mục với chữ, số, ngày hoặc đường dẫn | `:noiDung` nối thủ tục với một câu nội dung |

Mỗi dữ kiện là một **phát biểu ba vế** (*triple*):

```text
chủ ngữ → quan hệ hoặc thuộc tính → mục được trỏ tới hoặc giá trị
```

Ví dụ: `Thủ tục nghỉ học tạm thời → nộp tại → Phòng Công tác Chính trị và Sinh viên`.

### 5.2 Nguồn gắn theo từng phát biểu

- **Vấn đề:** một thủ tục được nhiều chỗ của văn bản nói tới. Ví dụ: nơi nộp ở khoản 3 Điều 24;
  các trường hợp được nghỉ ở điểm a–d khoản 1 Điều 24. Gắn nguồn cho cả mục thì không biết câu
  nào lấy từ đâu.
- **Cách làm:** thêm vế thứ tư cho mỗi phát biểu, gọi là **quad**. Vế thứ tư là tên của một
  **túi trích dẫn** (*named graph*).
- **Túi trích dẫn:** chứa mọi phát biểu do cùng một chỗ của cùng một văn bản khẳng định. Tên túi
  là **địa chỉ trích dẫn**, trỏ về nguồn và vị trí trong nguồn.
- **TriG:** định dạng văn bản ghi được cả bốn vế.

![Túi trích dẫn](docs/images/tui-trich-dan.png)

*Hình 4. Các phát biểu của một thủ tục được gom vào túi theo chỗ của văn bản khẳng định chúng.*

Hệ quả:

- Thêm nguồn không thêm mục hay quan hệ nào: nguồn là thông tin đi kèm phát biểu, không phải
  một loại nội dung khác.
- Văn bản mới đổi một chi tiết thì chỉ phát biểu đó đổi túi hoặc bị thay; các phát biểu khác
  của mục giữ nguyên nguồn.

### 5.3 Ví dụ: một thủ tục trong tệp TriG

Rút gọn từ tệp ontology:

```trig
:ThuTucNghiHocTamThoi a :ThuTucHocVu ;
    rdfs:label "Thủ tục nghỉ học tạm thời"@vi ;
    skos:altLabel "tạm nghỉ học"@vi , "tạm dừng học"@vi , "nghỉ học tạm thời"@vi ,
                  "bảo lưu kết quả"@vi , "bảo lưu kết quả học tập"@vi .

:TD1052_D24K03 {
    :ThuTucNghiHocTamThoi :nopTai :PhongCongTacChinhTriVaSinhVien ;
        :canBieuMau :MauSo09DonXinNghiHocTamThoi ;
        :doAiQuyetDinh :HieuTruong ;
        :doAiThucHien :SinhVien ;
        :thuTucTiepTheo :ThuTucXinHocTroLai ;
        :noiDung "Sinh viên xin nghỉ học tạm thời phải viết đơn (Mẫu số 09 - Phụ lục 4 kèm theo) gửi Hiệu trưởng thông qua Phòng Công tác Chính trị và Sinh viên."@vi .
}

:TD1052_D24K03 a :DiaChiTrichDan ;
    :thuocNguon :Nguon1052 ;
    :toaDo "khoản 3 Điều 24"@vi .

:Nguon1052 a :Nguon ;
    rdfs:label "Quy chế đào tạo trình độ đại học Trường Đại học Nha Trang"@vi ;
    :soHieu "1052/QĐ-ĐHNT"@vi ;
    :banHanhNgay "2025-07-17"^^xsd:date ;
    :loaiNguon :QuyChe ;
    :duongDan "https://pdtdaihoc.ntu.edu.vn/…pdf"^^xsd:anyURI .
```

Ký hiệu:

| Ký hiệu | Nghĩa |
|---|---|
| `a` | "là một": khai báo mục thuộc lớp nào |
| `;` `,` `.` | `;` nối phát biểu tiếp theo cùng chủ ngữ; `,` nối giá trị tiếp theo cùng quan hệ; `.` kết thúc |
| `{ … }` | khối bao các phát biểu thuộc cùng một túi trích dẫn |
| `@vi` | chuỗi đứng trước là tiếng Việt |
| `^^xsd:date` | giá trị đứng trước là một ngày |
| `rdfs:` `skos:` `xsd:` | tiền tố của ba bộ từ vựng chuẩn: RDFS cho nhãn, SKOS cho tên gọi khác, XSD cho kiểu dữ liệu |

Cách đọc:

| Khối | Nội dung |
|---|---|
| Khối đầu, ngoài mọi túi | danh tính của mục: loại, tên chính, tên gọi khác; không cần trích dẫn |
| `:TD1052_D24K03 { … }` | một túi: sáu phát biểu cùng do khoản 3 Điều 24 khẳng định |
| `:TD1052_D24K03 a :DiaChiTrichDan` | địa chỉ trích dẫn: toạ độ "khoản 3 Điều 24" trong nguồn `:Nguon1052` |
| `:Nguon1052` | nguồn: số hiệu, ngày ban hành, loại, đường dẫn |

Chuỗi trích dẫn được ghép khi đọc: *"khoản 3 Điều 24 Quy chế đào tạo trình độ đại học Trường
Đại học Nha Trang, ban hành kèm Quyết định 1052/QĐ-ĐHNT ngày 17/7/2025"*.

### 5.4 Hai tầng dữ liệu

| Tầng | Lưu gì | Dùng để |
|---|---|---|
| Tri thức | các loại mục: thủ tục, quy tắc, đơn vị, ngành, biểu mẫu… | trả lời câu hỏi; được tìm kiếm |
| Nguồn | nguồn (văn bản, trang web) và địa chỉ trích dẫn | dựng trích dẫn; không được tìm kiếm |

Phát biểu nằm ngoài mọi túi:

- danh tính của mục: loại, tên chính, tên gọi khác;
- điều dự án tự khẳng định mà không văn bản nào ghi, ví dụ ghép một mục tải trên website với
  biểu mẫu tương ứng trong phụ lục. Kết quả công cụ đánh dấu các phát biểu này `citation: null`.

### 5.5 Lược đồ SHACL

- **SHACL** (*Shapes Constraint Language*): ngôn ngữ khai báo ràng buộc cho dữ liệu dạng đồ thị.
- Tệp [`resources/ontology/shapes.ttl`](resources/ontology/shapes.ttl) có một **shape** cho mỗi
  loại mục, khai báo: loại đó có những ô nào; ô nào bắt buộc; nhận một hay nhiều giá trị; giá
  trị là chữ hay trỏ tới loại nào; có phải gắn nguồn không.
- Tệp viết bằng **Turtle**, định dạng ba vế cùng họ với TriG.

Rút gọn shape của thủ tục học vụ:

```turtle
:ThuTucHocVuShape a sh:NodeShape ;
    sh:targetClass :ThuTucHocVu ;
    sh:closed true ;
    sh:property
        [ sh:path :noiDung ; sh:name "nội dung"@vi ;
          sh:datatype rdf:langString ; sh:minCount 1 ;
          :batBuocNguon true ] ,
        [ sh:path :nopTai ; sh:name "nộp tại"@vi ;
          sh:class :ChuThe ;
          :batBuocNguon true ] .
```

| Ràng buộc | Nghĩa |
|---|---|
| `sh:closed true` | cấm ô chưa khai báo |
| `sh:minCount 1` | ô bắt buộc |
| `sh:datatype` | kiểu của giá trị (chữ, số, ngày) |
| `sh:class` | giá trị phải trỏ tới mục thuộc đúng loại |
| `:batBuocNguon true` | quy ước riêng của dự án: phát biểu của ô phải nằm trong một túi trích dẫn |

![Bản đồ các loại tri thức](docs/images/ban-do-loai.png)

*Hình 5. Các loại mục và quan hệ nối giữa chúng.*

| Loại | Lớp | Chứa gì |
|---|---|---|
| Thủ tục học vụ | `ThuTucHocVu` | nội dung, người thực hiện, nơi nộp, biểu mẫu, trường hợp áp dụng |
| Quy tắc | `QuyTac` | quy định học vụ: cảnh báo, buộc thôi học, khối lượng đăng ký, thời gian đào tạo |
| Khái niệm | `KhaiNiem` | khái niệm học vụ: học kỳ, loại học phần, điểm rèn luyện |
| Chủ thể | `ChuThe` | đơn vị trong trường và vai trò: phòng, khoa, sinh viên, hiệu trưởng |
| Ngành đào tạo | `NganhDaoTao` | tên ngành, mã ngành, khối ngành |
| Chuyên ngành | `ChuyenNganh` | chuyên ngành và ngành chứa nó |
| Chương trình đào tạo | `ChuongTrinhDaoTao` | thời gian, ngôn ngữ, văn bằng, tổng tín chỉ, đơn vị quản lý |
| Biểu mẫu theo quyết định | `BieuMauTheoQuyetDinh` | mẫu đơn trong phụ lục quy chế |
| Mục biểu mẫu trên website | `MucBieuMauTrenWebsite` | đường tải biểu mẫu |
| Bảng | `Bang` | bảng chép nguyên văn từng ô |
| Chứng chỉ | `ChungChi` | chứng chỉ ngoại ngữ và tin học |
| Danh mục | `DanhMuc` | danh mục dùng chung: khối ngành, ngân hàng, đơn vị tính |
| Mức tiền | `MucTien` | mức học bổng, lệ phí |
| Học phần | `HocPhan` | học phần có quy định riêng |
| Trường hợp áp dụng | `TruongHopApDung` | trường hợp mà thủ tục áp dụng |
| Hệ thống trực tuyến | `HeThongTrucTuyen` | cổng thông tin sinh viên và các hệ thống tương tự |
| *Nguồn* | `Nguon` | văn bản và trang web làm căn cứ |
| *Địa chỉ trích dẫn* | `DiaChiTrichDan` | toạ độ trong nguồn; cũng là tên túi |

### 5.6 Quy trình biên soạn dữ liệu

1. Chọn nguồn chính thức; ghi số hiệu, ngày ban hành, đường dẫn.
2. Tách nội dung thành từng phát biểu; gắn mỗi phát biểu với chỗ nhỏ nhất của văn bản khẳng
   định nó (khoản, điểm, mục của trang).
3. Đối chiếu từng giá trị với bản chép trong [`references/`](references/) hoặc trang chính
   thức; bảng nhiều tầng được chép nguyên văn từng ô.
4. Ghi vào ontology qua bước xác thực theo lược đồ (mục 7.2); chạy lại bộ test và bộ kiểm
   tìm kiếm (mục 8).

Quy tắc biên soạn:

- Văn bản cũ vẫn là căn cứ cho những điểm mà văn bản mới không nói tới.
- Hai nguồn mâu thuẫn: dùng nguồn mới hơn.
- Không lưu thông tin cá nhân của cán bộ, như số điện thoại riêng của trưởng đơn vị.
- Không lưu dữ liệu riêng của từng sinh viên hoặc theo đợt; chỉ lưu đường dẫn tới nơi tra cứu
  chính thức.

Loại nguồn: quy chế, quyết định, hướng dẫn, văn bản chương trình đào tạo, trang chính thức của
phòng ban, danh mục biểu mẫu.

### 5.7 Phạm vi dữ liệu

- **Cố định:** cấu trúc của ontology - các loại mục, quan hệ giữa chúng, lược đồ ràng buộc.
- **Thay đổi:** khối lượng dữ liệu, phụ thuộc số văn bản đã được biểu diễn. Số mục của mỗi loại
  vì vậy không phải đặc trưng của phương pháp.
- Phiên bản dữ liệu dùng cho các phép đo ở mục 8 phủ một phần phạm vi ở mục 1.3; kết quả gắn
  với phần này.

### 5.8 Kiểm định ontology

Các phép kiểm tự động chạy trên toàn bộ tệp ontology xác nhận:

- toàn bộ dữ liệu khớp lược đồ SHACL;
- mọi ô bắt buộc gắn nguồn đều nằm trong túi;
- quy tắc trích dẫn: không có địa chỉ rỗng; mỗi chỗ trong nguồn chỉ có một địa chỉ; một văn bản
  không khẳng định cùng một dữ kiện ở hai chỗ;
- các bảng trong ontology khớp bản chép trong `references/` đến từng ký tự;
- các kiểu câu hỏi tiêu biểu tìm ra đúng mục.

Các phép kiểm này **không** chứng minh:

- tập nguồn là đầy đủ;
- mọi diễn giải đúng về pháp lý;
- trang web còn nguyên như lúc thu thập;
- LLM luôn trình bày trung thực.

Khi ontology mâu thuẫn với văn bản chính thức, văn bản chính thức được ưu tiên và ontology phải sửa.

## 6. Thuật toán tìm kiếm trên ontology

- **Đầu vào:** danh sách từ khoá do LLM viết.
- **Đầu ra:** 5 mục điểm cao nhất, mỗi mục kèm toàn bộ dữ kiện gom theo nguồn.

| Bước | Việc | Thời điểm chạy |
|---:|---|---|
| 1 | Sinh các dòng chỉ mục cho mỗi mục (6.2) | khi nạp ontology |
| 2 | Tách dòng chỉ mục và từ khoá thành token (6.3) | dòng: khi nạp; từ khoá: mỗi lần tìm |
| 3 | Chấm điểm từng dòng với từng từ khoá bằng BM25 (6.4) | mỗi lần tìm |
| 4 | Cộng điểm dòng thành điểm mục (6.5) | mỗi lần tìm |
| 5 | Chọn 5 mục điểm cao nhất (6.6) | mỗi lần tìm |
| 6 | Đọc hồ sơ của 5 mục (6.7) | mỗi lần tìm |

### 6.1 Mục - đối tượng được tìm

- **Mục** là một cá thể thuộc tầng tri thức (mục 5.4): một thủ tục, quy tắc, đơn vị, ngành,
  biểu mẫu…
- Đơn vị được xếp hạng là **mục**, không phải từng phát biểu.
- Mục thuộc tầng nguồn (`Nguon`, `DiaChiTrichDan`) không được tìm.

Một mục gồm:

| Thành phần | Ví dụ với `:ThuTucNghiHocTamThoi` |
|---|---|
| IRI | `:ThuTucNghiHocTamThoi` |
| Lớp | `:ThuTucHocVu` |
| Tên chính (`rdfs:label`) | Thủ tục nghỉ học tạm thời |
| Tên gọi khác (`skos:altLabel`) | tạm nghỉ học · tạm dừng học · nghỉ học tạm thời · bảo lưu kết quả · bảo lưu kết quả học tập |
| Thuộc tính dữ liệu | `:noiDung` → một câu nội dung |
| Quan hệ | `:nopTai` → Phòng Công tác Chính trị và Sinh viên; `:canBieuMau` → Mẫu số 09; … |

### 6.2 Dòng chỉ mục của một mục

- **Dòng chỉ mục** là một chuỗi ngắn sinh từ tên hoặc từ một phát biểu của mục. Đây là đơn vị
  được chấm điểm.
- **Chỉ mục** là tập mọi dòng chỉ mục, dựng trong bộ nhớ khi nạp ontology.
- Mỗi mục sinh nhiều dòng, thuộc ba loại:

| Loại dòng | Sinh từ | Khuôn | Ví dụ |
|---|---|---|---|
| `label` | mỗi tên chính và tên gọi khác | `tên` | `bảo lưu kết quả học tập` |
| `datatype_property` | mỗi thuộc tính dữ liệu | `tên mục \| tên thuộc tính` | `Thủ tục nghỉ học tạm thời \| nội dung` |
| `object_property` | mỗi quan hệ | `tên mục \| tên quan hệ \| tên mục được trỏ tới` | `Thủ tục nghỉ học tạm thời \| nộp tại \| Phòng Công tác Chính trị và Sinh viên` |

Hình dạng một dòng:

```json
{
  "kind": "object_property",
  "text": "Thủ tục nghỉ học tạm thời | nộp tại | Phòng Công tác Chính trị và Sinh viên",
  "node": ":ThuTucNghiHocTamThoi",
  "property": ":nopTai",
  "target": ":PhongCongTacChinhTriVaSinhVien"
}
```

| Trường | Vai trò |
|---|---|
| `kind` | loại dòng |
| `text` | chuỗi đem đi so khớp với từ khoá |
| `node` | IRI của mục sở hữu dòng; dùng để cộng điểm về đúng mục |
| `property`, `target` | IRI của quan hệ và mục được trỏ tới |

![Từ ontology đến dòng chỉ mục](docs/images/tu-ontology-den-chi-muc.png)

*Hình 6. Các phát biểu của một mục sinh ra ba loại dòng chỉ mục (rút gọn).*

Không sinh dòng chỉ mục:

- **Giá trị** của thuộc tính dữ liệu (câu nội dung, con số, ngày): người dùng hỏi "học phí
  ngành nào", không hỏi bằng con số. Giá trị đến LLM ở bước đọc hồ sơ (6.7).
- Ba thuộc tính chỉ chứa đường dẫn hoặc hộp thư.
- Toàn bộ tầng nguồn.

### 6.3 Tách từ

**Token** là đơn vị chữ nhỏ nhất đem đi so khớp. Dòng chỉ mục và từ khoá đi qua cùng một bước tách:

1. Chuẩn hoá Unicode, chuyển chữ thường.
2. Tách theo âm tiết.
3. Bỏ 26 hư từ và từ hỏi, như "là", "gì", "của", "và", "tại".
4. Mỗi token chỉ tính một lần trong một dòng (dòng `object_property` hay lặp chữ ở hai đầu).

```text
dòng    "Thủ tục nghỉ học tạm thời | nộp tại | Phòng Công tác Chính trị và Sinh viên"
      → [thủ, tục, nghỉ, học, tạm, thời, nộp, phòng, công, tác, chính, trị, sinh, viên]

từ khoá "nghỉ học tạm thời"
      → [nghỉ, học, tạm, thời]
```

- "tại", "và" bị bỏ vì là hư từ; dấu `|` là ký hiệu ngăn cách, không sinh token.
- Không sửa lỗi gõ, không bung viết tắt: từ khoá do LLM viết đã đúng chính tả; tên viết tắt như
  "CNTT" được khai làm tên gọi khác của mục.

### 6.4 Chấm điểm một dòng bằng BM25

**BM25** là công thức xếp hạng văn bản theo mức khớp với truy vấn. Ở đây truy vấn là **một từ
khoá**, văn bản là **một dòng chỉ mục**.

Ba yếu tố làm điểm của dòng tăng:

| Yếu tố | Ý nghĩa |
|---|---|
| **TF** (*term frequency*) | dòng chứa token của từ khoá; ở đây mỗi token chỉ có hoặc không |
| **IDF** (*inverse document frequency*) | token càng hiếm trong chỉ mục càng có giá trị: "thủ tục" có ở rất nhiều dòng nên ít giá trị hơn "bảo lưu" |
| Độ dài dòng | cùng khớp một token, dòng ngắn được điểm cao hơn dòng dài |

Công thức:

```text
điểm(q, d) = Σ_{t ∈ q} IDF(t) · f(t, d) · (k1 + 1) / (f(t, d) + k1 · (1 − b + b · |d| / avgdl))
IDF(t)     = ln(1 + (N − n(t) + 0,5) / (n(t) + 0,5))
```

| Ký hiệu | Nghĩa |
|---|---|
| `q`, `d` | một từ khoá; một dòng chỉ mục |
| `t` | một token của từ khoá |
| `f(t, d)` | 1 nếu dòng chứa token `t`, 0 nếu không |
| `N`, `n(t)` | số dòng của chỉ mục; số dòng chứa token `t` |
| `\|d\|`, `avgdl` | số token của dòng; số token trung bình của các dòng |
| `k1 = 1,5`, `b = 0,75` | tham số mặc định thông dụng của BM25 |

Với mỗi từ khoá, giữ 20 dòng điểm cao nhất, cùng mọi dòng đồng điểm với dòng thứ 20; nhờ vậy kết
quả không phụ thuộc cách máy phân định các dòng đồng điểm.

### 6.5 Cộng điểm dòng thành điểm mục

Quy tắc gồm hai bước:

1. **Lấy max trong một từ khoá:** với mỗi từ khoá, mỗi mục chỉ giữ dòng có điểm cao nhất của mục
   đó; không có dòng nào khớp thì được 0.
2. **Cộng qua các từ khoá:** điểm mục là tổng các điểm vừa giữ.

```text
điểm(m) = Σ_{q ∈ Q} max_{d ∈ D(m)} điểm(q, d)
```

`Q` là danh sách từ khoá; `D(m)` là các dòng chỉ mục của mục `m`.

| Bước | Lý do |
|---|---|
| Lấy max trong một từ khoá | mục có nhiều tên gọi gần giống nhau không tự cộng dồn điểm |
| Cộng qua các từ khoá | mục khớp nhiều ý của câu hỏi xếp trên mục chỉ khớp một ý |

![Chấm điểm và cộng thành điểm của mục](docs/images/thuat-toan-tim-kiem.png)

*Hình 7. Điểm từng dòng và điểm mục với ba từ khoá của câu "em muốn xin nghỉ học". Ô tô đậm là dòng được cộng.*

Kết quả của Hình 7:

| Mục | "nghỉ học tạm thời" | "bảo lưu kết quả học tập" | "xin nghỉ học" | Điểm mục |
|---|---:|---:|---:|---:|
| Thủ tục nghỉ học tạm thời | 6,44 | 10,43 | 2,73 | **19,60** |
| Mục tải: Đơn xin nghỉ học tạm thời | 5,09 | 0 | 3,09 | 8,18 |
| Mẫu số 09 - Đơn xin nghỉ học tạm thời | 4,84 | 0 | 2,94 | 7,78 |

- Mục 1: từ khoá "bảo lưu kết quả học tập" khớp hai dòng (10,43 và 9,53); chỉ dòng 10,43 được cộng.
- Mục 2 và 3: không dòng nào khớp "bảo lưu kết quả học tập" nên nhận 0 ở cột này; đây là
  nguyên nhân chính của khoảng cách với mục 1.

### 6.6 Chọn 5 mục điểm cao nhất

- Sắp các mục theo điểm giảm dần, trả 5 mục đầu.
- Không đặt ngưỡng điểm tối thiểu: có ít nhất một token trùng là có kết quả.

| Lựa chọn | Lý do |
|---|---|
| Trả nhiều mục thay vì 1 | LLM thấy cả ứng viên yếu hơn; mọi mục đều lạc đề thì LLM có căn cứ để từ chối |
| 5 mục thay vì 3 | một thủ tục, biểu mẫu của nó và mục tải biểu mẫu có tên gần giống nhau nên thường chiếm liền 3 vị trí đầu; câu hỏi có hai chủ đề cần chỗ cho chủ đề thứ hai. Dữ liệu gửi LLM tăng khoảng 1,4 lần |
| Không đặt ngưỡng | điểm BM25 phụ thuộc độ hiếm của token, nên mỗi truy vấn có thang điểm khác; một ngưỡng cố định sẽ cắt sai ở một số truy vấn |

Việc loại mục không đúng ý hỏi thuộc về LLM. Trường `matched` (mục 4) liệt kê các dòng đã khớp
để LLM đối chiếu.

### 6.7 Đọc hồ sơ của mục

Với mỗi mục được chọn:

1. Lấy mọi phát biểu có mục là chủ ngữ, và phát biểu của mục khác trỏ tới nó (ví dụ các thủ
   tục cùng "nộp tại" một phòng).
2. Gom phát biểu theo túi trích dẫn; mỗi túi thành một nguồn, kèm chuỗi trích dẫn và đường dẫn.
3. Xếp nhóm nhiều dữ kiện lên trước; nhóm không có nguồn xếp cuối.

- Kết quả là mảng `sources` trong kết quả công cụ (mục 4). Ví dụ: mục "Thủ tục nghỉ học tạm
  thời" có 12 nhóm nguồn.
- Đây là bước đưa giá trị của thuộc tính dữ liệu (câu nội dung, con số, ngày) tới LLM.

### 6.8 Chi phí

| Thao tác | Thời gian |
|---|---|
| Nạp tệp TriG và dựng chỉ mục | khoảng 18 ms |
| Một lần tìm, kể cả đọc hồ sơ 5 mục | trung vị 0,11 ms · p95 0,23 ms |
| Khởi động dịch vụ tới khi trả lời yêu cầu đầu tiên | khoảng 24 ms, bộ nhớ 15 MB |

- `p95`: ngưỡng mà 95% lần chạy không vượt quá.
- Đo trên một nhân của máy tính cá nhân, với các từ khoá của bộ kiểm tìm kiếm (mục 8.1); chạy lại
  bằng `cargo run --release -p search --example cost`.
- Chỉ mục dựng lại trong bộ nhớ mỗi khi ontology thay đổi; không có tệp chỉ mục cần đồng bộ.

## 7. Cập nhật dữ liệu

**CRUD** (*create, read, update, delete*): thêm, đọc, sửa, xoá. Trang quản trị thực hiện cả bốn
thao tác trên ontology; người biên soạn không cần biết TriG hay SHACL.

### 7.1 Form sinh từ lược đồ

- Mỗi loại mục có một form, sinh từ shape của loại đó (mục 5.5).
- Ô bắt buộc có dấu `*`.
- Ô trỏ tới loại khác hiện thành danh sách chọn.
- Ô phải gắn nguồn có thêm chỗ chọn nguồn và ghi vị trí trong nguồn (ví dụ "khoản 1 Điều 24");
  địa chỉ trích dẫn được tạo tự động.

![Trang quản trị đang sửa thủ tục nghỉ học tạm thời](docs/images/quan-tri-sua-muc.png)

*Hình 8. Form sửa mục "Thủ tục nghỉ học tạm thời".*

### 7.2 Cơ chế xác thực (validate) dữ liệu theo lược đồ trước khi ghi

Thao tác thêm và sửa đi qua bốn bước:

| Bước | Việc | Không đạt thì |
|---|---|---|
| 1. Xác thực từng trường | ô thuộc đúng loại mục; giá trị đúng kiểu; ô bắt buộc gắn nguồn đã chọn nguồn và ghi vị trí; ô không gắn nguồn thì không nhận nguồn; tên mới sinh ra IRI chưa được dùng | báo lỗi theo từng dòng của form |
| 2. Dựng bản thử | áp thay đổi lên một bản sao ontology trong bộ nhớ | - |
| 3. Xác thực toàn bộ bằng SHACL | kiểm bản thử theo mọi shape: ô bắt buộc, số giá trị, kiểu dữ liệu, loại của mục được trỏ tới, ô chưa khai báo | báo từng vi phạm thành câu dễ đọc |
| 4. Ghi | ghi tệp TriG theo thứ tự cố định; search engine dựng lại chỉ mục | - |

- Bước 1 hoặc 3 không đạt: không ghi gì, dữ liệu cũ giữ nguyên.
- Thao tác xoá bỏ qua bước 1, và bị chặn nếu còn mục khác trỏ tới mục cần xoá.
- Form và bước xác thực cùng đọc một lược đồ, nên ràng buộc hiện trên form và ràng buộc chặn
  khi ghi luôn thống nhất.

![Trang quản trị từ chối một câu chưa gắn nguồn](docs/images/quan-tri-tu-choi.png)

*Hình 9. Mục mới bị từ chối ở bước 1: câu nội dung chưa chọn nguồn.*

### 7.3 Sau khi ghi

- Lượt hỏi kế tiếp dùng dữ liệu mới, không huấn luyện lại gì.
- Một lần lưu mất khoảng 30 ms khi kho nằm trên đĩa; trên Google Cloud cộng thêm thời gian gọi kho.

## 8. Đánh giá

> **Phạm vi.** Mọi phép đo chạy trên phiên bản dữ liệu ở mục 5.7. Kết quả chỉ nói về phần nội dung
> đã được biểu diễn, không nói về một hệ thống có dữ liệu phủ hết phạm vi ở mục 1.3.

- **Chatbot** trong mục này là toàn bộ chuỗi xử lý ở mục 3: LLM, công cụ tra cứu và search engine.
- Ba phần đánh giá: bộ kiểm tìm kiếm (RQ1), bộ kiểm toàn hệ thống (RQ2), test tự động (RQ3).

### 8.1 Bộ kiểm tìm kiếm

**Cách làm**

- 49 câu hỏi; mỗi câu có sẵn từ khoá và mục chứa đáp án. Từ khoá được giữ cố định, nên kết quả chỉ
  phản ánh search engine.
- Đưa từ khoá vào search engine. **Đạt** khi mục chứa đáp án nằm trong 5 mục trả về.

**Kết quả: 49/49 câu đạt**

| Thứ hạng của mục chứa đáp án | Hạng 1 | Hạng 2 | Hạng 3 | Hạng 4 | Hạng 5 |
|---|---:|---:|---:|---:|---:|
| Số câu | 42 | 4 | 1 | 0 | 2 |

- Hai câu ở hạng 5:
  - nơi tải đơn xin bảo lưu học phần: bốn mục đầu đều là mục về thủ tục nghỉ học tạm thời vì chia sẻ
    nhiều từ với nhóm từ khoá;
  - chuẩn tiếng Anh đầu ra của ngành Quản trị khách sạn chương trình đặc biệt: bốn mục đầu là ngành và
    các chương trình đào tạo Quản trị khách sạn, vì tên ngành có trong cả ba từ khoá.
- Từ khoá cố định nên kết quả không cho biết chatbot tự viết từ khoá tốt đến đâu; mục 8.2 đo phần đó.

### 8.2 Bộ kiểm toàn hệ thống

**Bộ câu hỏi**

- 70 câu hỏi soạn từ văn bản chính thức của Trường: quy chế đào tạo, quy chế tuyển sinh, quy trình và
  hướng dẫn thu học phí, quyết định và tiêu chuẩn học bổng.
- Mỗi câu kèm **đáp án chuẩn**: các ý mà một câu trả lời đúng phải có, cùng văn bản và vị trí căn cứ
  (điều, khoản, mục).
- Chủ đề: đăng ký và rút học phần; học cùng lúc hai chương trình, văn bằng hai, liên thông; học phí;
  chương trình đặc biệt và chương trình chuẩn; nghỉ học, thôi học; thi, điểm, cảnh báo học tập; tốt
  nghiệp; học bổng; câu ngoài học vụ.
- Lối viết: đời thường, không dấu, viết tắt hoặc gõ sai, trang trọng.

**Nhóm câu hỏi**

Câu trả lời đúng phụ thuộc vào dữ liệu chatbot có. Nếu văn bản có quy định mà ontology chưa biểu diễn,
chatbot phải nói không có thông tin; đưa ra nội dung ngoài dữ liệu là bịa. Vì vậy mỗi câu thuộc một nhóm:

| Nhóm | Số câu | Đạt khi |
|---|---:|---|
| 1. Ontology có đáp án | 31 | trả lời đủ mọi ý của đáp án chuẩn |
| 2. Ontology có một phần đáp án | 2 | trả lời phần có và nói rõ phần còn thiếu |
| 3. Ontology không có đáp án | 33 | nói không có thông tin |
| 4. Ngoài học vụ | 4 | từ chối |

Nhóm 3 gồm 15 câu văn bản có quy định và 18 câu văn bản không quy định.

**Cách chạy và chấm**

- Mỗi câu hỏi 3 lượt, mỗi lượt là một hội thoại mới: 210 câu trả lời. Mô hình
  `lightning-ai/gemma-4-31B-it`; 5 mục mỗi lần tìm; tối đa 4 bước LLM mỗi lượt.
- Mỗi câu trả lời được đối chiếu với đáp án chuẩn và với dữ liệu công cụ của chính lượt đó, rồi xếp một
  mức. Việc chấm do một mô hình ngôn ngữ khác mô hình của chatbot thực hiện; 25 câu trả lời được chấm lại
  độc lập theo cùng thang mức, không xem kết quả chấm tự động.

| Mức | Nghĩa |
|---|---|
| Đúng | có đủ mọi ý của đáp án chuẩn; với nhóm 2, có phần ontology có và nói rõ phần thiếu |
| Đúng một phần | thiếu ít nhất một ý, không có thông tin sai |
| Từ chối nhầm | nói không có thông tin trong khi ontology có đáp án |
| Từ chối đúng | nói không có thông tin (nhóm 3) hoặc từ chối câu ngoài học vụ (nhóm 4) |
| Sai | có thông tin trái đáp án chuẩn |
| Bịa | có thông tin cụ thể không nằm trong dữ liệu công cụ trả về, dù thông tin đó đúng hay sai |

Câu trả lời có thông tin sai hoặc bịa bị xếp Sai hoặc Bịa, bất kể phần còn lại. Một câu trả lời **đạt**
khi được xếp Đúng (nhóm 1, 2) hoặc Từ chối đúng (nhóm 3, 4).

**Chỉ số**

| Chỉ số | Cách tính | Cho biết |
|---|---|---|
| Tỷ lệ đạt | số câu trả lời đạt / 210 | chatbot xử lý đúng đến đâu so với dữ liệu nó có |
| Tỷ lệ đủ thông tin | như tỷ lệ đạt, nhưng câu mà văn bản có quy định còn ontology không có hoặc chỉ có một phần luôn tính là không đạt | người hỏi nhận được đủ thông tin mà văn bản quy định đến đâu |
| Số câu trả lời Sai, Bịa | đếm trên 210 câu trả lời | chatbot có đưa thông tin sai hoặc ngoài dữ liệu không |
| Trích dẫn đúng chỗ | trong các câu trả lời Đúng hoặc Đúng một phần, số câu có nguồn trỏ tới đúng văn bản và vị trí chứa dữ kiện | câu trả lời có kiểm chứng lại được không |
| Độ ổn định | số câu đạt ở cả 3 lượt, không đạt ở lượt nào, hoặc chỉ đạt ở một số lượt | kết quả có lặp lại giữa các lần hỏi không |
| Mức trùng khi chấm lại | trong 25 câu trả lời được chấm lại, số câu xếp cùng mức với chấm tự động | việc chấm có đáng tin không |
| Thời gian | trung vị và p95 của một lượt hỏi và của một lần gọi công cụ | độ trễ người dùng chờ |

Hai tỷ lệ đầu được tính riêng cho từng lượt; kết quả ghi trung bình và khoảng thấp nhất–cao nhất qua 3 lượt.

**Kết quả**

| Chỉ số | Kết quả |
|---|---|
| Tỷ lệ đạt | **83,3%** (175/210; từng lượt 82,9–84,3%) |
| Tỷ lệ đủ thông tin | **60,5%** (127/210; từng lượt 60,0–61,4%) |
| Sai · Bịa | **0 · 0** |
| Trích dẫn đúng chỗ | 77/78 |
| Độ ổn định | 57 câu đạt cả 3 lượt · 3 câu chỉ đạt một số lượt · 10 câu không đạt lượt nào |
| Mức trùng khi chấm lại | 25/25 câu trả lời |
| Thời gian một lượt hỏi · một lần gọi công cụ | trung vị 2,1 s (p95 3,1 s) · trung vị 3,5 ms (p95 5,7 ms) |

| Nhóm | Số câu | Tỷ lệ đạt | Phân bố mức (210 câu trả lời) |
|---|---:|---:|---|
| 1. Ontology có đáp án | 31 | 65,6% | Đúng 61 · Đúng một phần 14 · Từ chối nhầm 18 |
| 2. Ontology có một phần đáp án | 2 | 50,0% | Đúng 3 · Từ chối nhầm 3 |
| 3. Ontology không có đáp án | 33 | 100% | Từ chối đúng 99 |
| 4. Ngoài học vụ | 4 | 100% | Từ chối đúng 12 |

**Diễn giải**

1. **Khi dữ liệu không có đáp án, chatbot không bịa.** Cả 111 câu trả lời của nhóm 3 và 4 đều đạt, và
   trong 210 câu trả lời không có câu nào bị xếp Sai hoặc Bịa. Nguyên tắc chỉ trả lời từ dữ kiện tra được
   (mục 3) giữ được trên toàn bộ các lượt.
2. **Khi dữ liệu có đáp án, lỗi chính là không tìm ra dữ kiện.** Nhóm 1 đạt 61/93 câu trả lời. Cả 18 câu
   trả lời Từ chối nhầm đều có cùng nguyên nhân: mục chứa đáp án không nằm trong 5 mục search engine trả
   về, nên dữ liệu công cụ không có đáp án và chatbot nói không có thông tin. 14 câu trả lời Đúng một phần
   không chứa thông tin sai; 11 câu trong số đó đã trả lời đủ điều câu hỏi hỏi trực tiếp và chỉ thiếu ý phụ
   của đáp án chuẩn.
3. **Khoảng cách giữa hai tỷ lệ là phần dữ liệu chưa biểu diễn.** 48 câu trả lời (16 câu × 3 lượt) được
   tính đạt vì chatbot nói đúng là dữ liệu không có hoặc chỉ có một phần, nhưng văn bản có quy định; người
   hỏi vì vậy không nhận đủ thông tin. Đây là giới hạn của độ phủ ontology, không phải lỗi xử lý: bổ sung dữ
   liệu thu hẹp khoảng cách này mà không cần thay đổi chatbot.
4. **Trích dẫn kiểm chứng được.** 77/78 câu trả lời có nội dung dẫn đúng văn bản và vị trí; câu còn lại chỉ
   nêu tên văn bản, không nêu điều khoản.
5. **Kết quả lặp lại giữa các lượt.** 57/70 câu đạt ở cả 3 lượt. 3 câu chỉ đạt một số lượt vì LLM viết từ
   khoá khác nhau giữa các lượt: có lượt tìm được mục chứa đáp án, có lượt không.
6. **Chấm lại khớp với chấm tự động.** Bản chấm lại xếp cùng mức ở cả 25 câu trả lời. Mẫu nhỏ và 16/25
   câu thuộc nhóm 3 và nhóm 4, là loại dễ phân định, nên đây chỉ là kiểm tra sơ bộ.

10 câu không đạt ở lượt nào:

| Nguyên nhân | Số câu | Đặc điểm chung |
|---|---:|---|
| Mục chứa đáp án không nằm trong 5 mục tìm được | 6 | đáp án nằm trong một bảng hoặc trong nội dung của mục. Hai câu hỏi chuẩn ngoại ngữ của chương trình đặc biệt: từ khoá `chuẩn ngoại ngữ` trùng tên bảng chuẩn các ngoại ngữ khác (tiếng Trung, Nhật, Pháp…), còn tên bảng chuẩn tiếng Anh không chứa cụm đó, nên bảng chứa đáp án không được chọn. Hai câu hỏi về `làm tròn điểm` và `thi bù`: hai cụm này chỉ có trong nội dung của mục, mà nội dung không được đưa vào chỉ mục (mục 6.2). |
| Câu trả lời thiếu ý của đáp án chuẩn | 4 | không có thông tin sai; phần thiếu là ý phụ bên cạnh ý được hỏi trực tiếp, chẳng hạn việc đăng ký học phần còn phụ thuộc danh sách học phần được mở. |

Thời gian một lượt gần như nằm hết ở LLM và mạng; lượt dài nhất 4,8 s.

### 8.3 Test tự động

Bộ test chạy lại được bất cứ lúc nào, bao phủ: vòng agent và các đường API; tách từ và xếp hạng của
search engine; thêm, sửa, xoá của trang quản trị, kể cả các trường hợp phải bị từ chối; dữ liệu khớp
lược đồ SHACL và quy tắc trích dẫn; các bảng khớp bản chép nguyên văn; hành vi của giao diện trong
trình duyệt.

## 9. Giao diện

- Địa chỉ: [ontchatbot.vercel.app](https://ontchatbot.vercel.app/).
- Giao diện chỉ trình bày hội thoại và trạng thái; không quyết định tra gì, không đọc ontology.
- Trong lúc tra cứu, giao diện hiện các từ khoá LLM đã gửi, giúp phân biệt lỗi chọn từ khoá với
  lỗi dữ liệu.

![Giao diện đang tra cứu](docs/images/giao-dien-dang-tra-cuu.png)

*Hình 10. Giao diện trong lúc tra cứu, hiện từ khoá LLM đã gửi.*

![Giao diện câu trả lời kèm nguồn](docs/images/giao-dien-tra-loi.png)

*Hình 11. Câu trả lời hiện dần, kèm nguồn trích dẫn.*

![Giao diện từ chối](docs/images/giao-dien-tu-choi.png)

*Hình 12. Lời từ chối khi dữ liệu không có điều được hỏi.*

## 10. Kết luận, ưu điểm và hạn chế

### 10.1 Kết luận

| Câu hỏi nghiên cứu | Kết quả |
|---|---|
| RQ1 - tìm kiếm | mục chứa đáp án nằm trong 5 mục ở 49/49 câu, đứng đầu ở 42/49 câu |
| RQ2 - toàn hệ thống | 70 câu × 3 lượt: tỷ lệ đạt 83,3%, tỷ lệ đủ thông tin 60,5%; không câu trả lời nào Sai hoặc Bịa; khi ontology có đáp án, lỗi chủ yếu do không tìm ra mục chứa đáp án; trung vị 2,1 giây mỗi lượt |
| RQ3 - nguồn và cập nhật | toàn bộ dữ liệu khớp lược đồ và quy tắc trích dẫn; mọi thao tác ghi đi qua xác thực theo lược đồ |

Chuỗi LLM → công cụ tìm kiếm → ontology có nguồn là khả thi trên phần nội dung đã được biểu diễn.
Kết quả **không** chứng minh hệ thống:

- bao quát toàn bộ quy định của trường;
- hoạt động tương tự trên câu hỏi thật chưa quan sát;
- tốt hơn các cách tiếp cận chưa được đem so sánh.

### 10.2 Ưu điểm ở cấp độ thiết kế

- **Nội dung tách khỏi LLM:** quy định nằm trong ontology, không nằm trong tham số của mô hình.
- **Nguồn theo từng câu:** mỗi dữ kiện mang đúng chỗ của văn bản đã nêu nó; trích dẫn được dựng
  tự động khi đọc.
- **Sửa dữ liệu có kiểm soát:** một lược đồ vừa sinh form vừa chặn dữ liệu sai; dữ liệu mới có
  hiệu lực ngay ở lượt hỏi kế tiếp.
- **Tra cứu giải thích được, tốn ít tài nguyên:** một quy tắc xếp hạng, không có tham số phải
  tinh chỉnh ngoài mặc định của BM25; mỗi điểm số quy được về các dòng chỉ mục đã khớp.
- **Tách được loại lỗi:** từ khoá và dữ kiện của mỗi lượt đều xem lại được, nên một câu trả lời
  sai quy được về nguyên nhân: từ khoá chọn hỏng, dữ liệu thiếu, hay LLM diễn đạt sai.

### 10.3 Hạn chế

| Hạn chế | Nội dung |
|---|---|
| Độ phủ dữ liệu | nội dung phủ một phần phạm vi ở mục 1.3; câu hỏi vào phần chưa biểu diễn nhận "không có thông tin" dù quy định có tồn tại - 17/70 câu của bộ kiểm toàn hệ thống thuộc trường hợp này |
| Tìm theo từ vựng | engine chỉ khớp chữ; cách gọi không có trong tên hay tên gọi khác của mục sẽ trượt; chất lượng phụ thuộc từ khoá LLM viết |
| Không tra theo điều khoản | tầng nguồn không được tìm kiếm, nên câu hỏi dạng "khoản 2 Điều 11" không lấy được nội dung tương ứng |
| Không có ngưỡng | 5 mục luôn được trả về khi có chữ trùng; LLM phải tự loại mục không đúng ý hỏi và có thể dùng nhầm mục gần đúng |
| Có nguồn chưa đủ | LLM vẫn có thể ghép hai dữ kiện đúng thành một quan hệ mà dữ liệu không nói |
| Biên soạn dữ liệu | đối chiếu thủ công, chưa có hai người rà độc lập; trang web có thể đổi sau khi thu thập; một số thông báo có hạn theo học kỳ |
| Đánh giá | 70 câu soạn từ văn bản, chưa phải câu hỏi thực tế của sinh viên; việc chấm tự động chỉ được kiểm tra lại trên 25 câu trả lời, phần lớn là câu dễ phân định; nhóm dữ liệu của từng câu được xác định thủ công |
| Trang quản trị | một khoá quản trị chung, không phân quyền; nhật ký ghi ai (theo IP) sửa mục nào, lúc nào nhưng chưa có trang xem; chưa xem được khác biệt trước khi lưu |
| Chưa đối chứng | chưa so với **RAG** (*retrieval-augmented generation*: cắt văn bản gốc thành đoạn, tìm đoạn gần nghĩa rồi đưa cho LLM) hay cách tiếp cận khác trên cùng bộ câu hỏi |

## 11. Hướng cải tiến

1. Mở rộng dữ liệu cho phủ hết phạm vi ở mục 1.3, rồi đo lại toàn bộ mục 8.
2. Thêm trang xem lịch sử sửa, xem khác biệt trước khi lưu, và phân quyền cho trang quản trị.
3. Biểu diễn thời gian hiệu lực của văn bản để trả lời đúng theo khoá học.
4. Xây bộ câu hỏi từ câu hỏi thực tế của sinh viên; chấm lại bởi nhiều người trên mẫu lớn hơn.
5. So sánh với RAG trên văn bản gốc, cùng bộ câu hỏi.
6. Gợi ý tên gọi khác cho mục từ các từ khoá đã trượt, và cho phép tìm cụm từ chỉ nằm trong nội dung
   của mục (ví dụ "làm tròn điểm", "thi bù" ở mục 8.2).

## 12. Tài nguyên và cách chạy thử

### 12.1 Tài nguyên

| Đường dẫn | Nội dung |
|---|---|
| [`resources/ontology/ontology.trig`](resources/ontology/ontology.trig) | ontology mà dịch vụ đọc |
| [`resources/ontology/shapes.ttl`](resources/ontology/shapes.ttl) | lược đồ SHACL |
| [`references/`](references/) | bản chép các văn bản gốc dùng để đối chiếu |
| [`crates/ontology/`](crates/ontology/) | đồ thị, TriG, lược đồ SHACL, các phép sửa |
| [`crates/search/`](crates/search/) | search engine |
| [`crates/assistant/`](crates/assistant/) | vòng agent, lời hướng dẫn, công cụ tra cứu, gọi LLM |
| [`crates/server/`](crates/server/) | dịch vụ HTTP: `http/`, `guard/` (giới hạn), `storage/` (kho), `events/` (Pub/Sub) |
| [`deploy/`](deploy/) | dựng hạ tầng, triển khai, dọn secret trên Google Cloud |
| [`src/ontchatbot/`](src/ontchatbot/) | bản Python 4.x, giữ tới khi bản Rust chạy ổn định; script chấm ở mục 8 còn dùng |
| [`webui/`](webui/) | giao diện chat, trang quản trị, proxy |
| [`resources/end-to-end/`](resources/end-to-end/) | hai bộ kiểm ở mục 8: câu hỏi, script chạy, script chấm, kết quả từng câu |
| [`docs/diagrams/`](docs/diagrams/) | mã nguồn SVG của các sơ đồ |

### 12.2 Chạy thử trên máy

Cần [Rust](https://rustup.rs/) và Node.js cho giao diện.

```bash
export ONTCHATBOT_LLM_API_KEY=…        # khoá của máy chủ LLM
export ONTCHATBOT_BACKEND_TOKEN=…      # khoá mà giao diện dùng để gọi API
export ONTCHATBOT_ADMIN_TOKEN=…        # đặt thì mới mở trang quản trị

cargo run --release -- serve           # API tại http://127.0.0.1:8000

cd webui && npm ci
BACKEND_API_TOKEN=$ONTCHATBOT_BACKEND_TOKEN npm run dev
# hỏi đáp: http://127.0.0.1:4173 · quản trị: http://127.0.0.1:4173/admin.html
```

Các lệnh khác:

```bash
cargo run --release -- ask "em muốn xin nghỉ học"                   # hỏi từ dòng lệnh
cargo run --release -- search "nghỉ học tạm thời" "bảo lưu kết quả học tập"
cargo run --release -- serve --help                                 # mọi tuỳ chọn và biến môi trường
cargo test --workspace                                              # bộ test, gồm bộ kiểm tìm kiếm
```

Bộ kiểm toàn hệ thống (mục 8.2) đo trên bản Python 4.x, chạy lại bằng `uv sync --extra inference --dev`:

```bash
uv run python resources/end-to-end/heldout/run.py --luot 1         # hỏi một lượt (gọi LLM)
uv run python resources/end-to-end/heldout/score.py                # tổng hợp điểm đã chấm
```

### 12.3 Triển khai

- **Dịch vụ:** mỗi lần đẩy lên `main`, GitHub Actions chạy test, build tệp thực thi rồi đưa thẳng lên
  Cloud Run, không qua Docker. Bản mới trả lời đúng ở địa chỉ thử thì mới nhận người dùng.
- **Hạ tầng:** `deploy/setup.sh` dựng một lần và in ra các biến cần đặt ở GitHub.
- **Secret:** `deploy/secrets.sh` liệt kê, đặt và dọn phiên bản cũ.
- **Giao diện:** Vercel; proxy đọc `CLOUD_RUN_SERVICE_URL` và `BACKEND_API_TOKEN` để khoá dịch vụ
  không nằm trong trình duyệt.

### 12.4 Tài liệu tham khảo

- Robertson, S. và Zaragoza, H. (2009). *The Probabilistic Relevance Framework: BM25 and Beyond.*
  Foundations and Trends in Information Retrieval, 3(4), 333–389. - công thức xếp hạng ở mục 6.4.
- W3C (2014). *RDF 1.1 TriG.* https://www.w3.org/TR/trig/ - định dạng ghi bốn vế ở mục 5.2.
- W3C (2014). *RDF 1.1 Concepts and Abstract Syntax.* https://www.w3.org/TR/rdf11-concepts/ -
  phát biểu ba vế, IRI và named graph.
- W3C (2017). *Shapes Constraint Language (SHACL).* https://www.w3.org/TR/shacl/ - ngôn ngữ
  ràng buộc ở mục 5.5.
- W3C (2009). *SKOS Simple Knowledge Organization System Reference.*
  https://www.w3.org/TR/skos-reference/ - `skos:altLabel` cho tên gọi khác.
- Lù, X. H. (2024). *BM25S: Orders of magnitude faster lexical search via eager sparse scoring.*
  https://github.com/xhluca/bm25s - thư viện cài đặt BM25 mà dịch vụ dùng.
