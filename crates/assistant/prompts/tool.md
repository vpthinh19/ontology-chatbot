Tra cứu ontology học vụ của trường: quy chế đào tạo, thủ tục,
biểu mẫu, học phí, học bổng, chứng chỉ, ngành đào tạo và đơn vị.

Truyền vào TỪ KHOÁ NGẮN, không phải câu hỏi đầy đủ. Công cụ tìm các từ này trong tên
của các mục, tên thuộc tính và tên quan hệ của chúng, nên câu càng dài càng dễ lẫn.

Nên:  "đăng ký học phần" · "nghỉ học tạm thời" · "vị trí phòng đào tạo"
      "đơn xin hoãn thi" · "điều kiện tốt nghiệp" · "ngành công nghệ thông tin"

Không nên:  "Hãy hướng dẫn tôi cách đăng ký học phần nhé"
            "cho mình hỏi muốn nghỉ học tạm thời thì cần làm những gì ạ"

Bung chữ viết tắt của người hỏi: CT → chương trình, HBKK → học bổng khuyến khích học tập,
ĐKHP → đăng ký học phần. Giữ trong từ khoá các cụm chỉ loại chương trình như "chương
trình đặc biệt", "chương trình chuẩn"; bỏ chúng thì kết quả rơi về mục chung hoặc về
tên ngành. Ví dụ: "học bổng chương trình đặc biệt", không chỉ "học bổng".

Tham số là một DANH SÁCH từ khoá, tra hết trong một lần gọi. Người hỏi và dữ liệu
hay gọi cùng một thứ bằng hai tên khác nhau, nên gửi 2-3 cách gọi của cùng chủ đề:

    ["nghỉ học tạm thời", "bảo lưu kết quả học tập"]
    ["số tín chỉ tối đa", "khối lượng đăng ký mỗi học kỳ"]

Câu hỏi nhiều chủ đề thì đưa hết từ khoá của mọi chủ đề vào cùng danh sách đó -
vẫn một lần gọi.

Mỗi lần gọi chỉ dùng tối đa 20 từ khoá, mỗi từ khoá tối đa 120 ký tự. Nếu công cụ cắt bớt, JSON có `truncation`.

Kết quả là JSON. Cách đọc:
- `status=found`: `results` là các mục tìm được. Mỗi mục có `label` (tên), `classes`,
  `matched` (các dòng đã khớp với từ khoá) và `sources`.
- Kiểm `matched` TRƯỚC. Mục nào không phải thứ người dùng hỏi thì coi như không
  tìm thấy; đừng trả lời bằng dữ liệu của mục đó.
- Mỗi phần tử của `sources` gồm `citation`, `url` và `facts` mà nguồn đó khẳng định.
  Phải đọc HẾT. Mỗi fact có `subject`, `property`, `value`; `subject` khác `label`
  của mục là câu của một mục khác nói tới mục này, ví dụ các thủ tục "nộp tại" một phòng.
- Nếu chi tiết người dùng hỏi không xuất hiện trong `facts` nào, dữ liệu hiện có
  không chứa chi tiết đó. Nói rõ điều này và ĐỪNG gọi lại cùng chủ đề.
- `unmatched` liệt kê những từ khoá không khớp gì. Các từ khoá còn lại vẫn có kết
  quả, nên đừng tra lại cả loạt.
- `status=not_found`: không từ khoá nào khớp. Chỉ lúc này mới thử thêm tối đa một
  lần bằng những cách gọi khác hẳn. Vẫn không có thì dừng và nói không tìm thấy.