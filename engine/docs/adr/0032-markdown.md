# ADR 0032: Hiển thị Markdown trong `pavo-ui`

- **Trạng thái:** Chấp nhận (2027-01-02).
- **Phạm vi:** `ui/crates/pavo-ui/src/widgets/markdown*`, liên kết trong `RichText`, hai vai trợ năng mới của engine. Lớp dàn chữ của engine không đổi.

## 1. Bối cảnh

Ứng dụng cần hiện câu trả lời dạng chat viết bằng Markdown: tới 2000 tin trong một danh sách ảo, vài tin vài chục KB, chữ đến dần và `view` chạy lại theo từng mẩu. Đã có `RichText` (chữ nhiều kiểu, bôi đen, chép) và
danh sách ảo chỉ dàn các hàng quanh vùng nhìn.

## 2. Quyết định

### QĐ-1. Bộ đọc tự viết, không thêm gói

Một tập con của CommonMark cộng bảng GFM. Thuật toán dấu nhấn của CommonMark với "đáy tìm kiếm", nên thời gian tuyến tính theo độ dài. Khối lồng quá 16 tầng thành chữ thường. Bảng quá 2000 ô, hay quá 64 cột, hiện nguyên
văn trong khối mã: số phần tử không bao giờ vượt quá mức tỉ lệ với đầu vào.

### QĐ-2. App giữ giá trị `Markdown`, thư viện không có bộ nhớ đệm toàn cục

`Markdown` là chữ cùng các khối đã đọc; chép nó chỉ chép một con trỏ. App giữ nó trong state cạnh mỗi tin, nên `view` không đọc lại gì. Đã cân nhắc bộ nhớ đệm theo băm của chữ bên trong thư viện: nó phải băm lại mọi chữ
ở mỗi `view`, và phải tự đoán khi nào bỏ mục cũ.

`push_str` giữ các khối cấp cao nhất đã chốt và chỉ đọc lại khối cuối. Kết quả luôn bằng đọc lại từ đầu (test theo từng tiền tố). `set_text` nhận cả chữ mới: bằng chữ cũ thì không làm gì, nối dài chữ cũ thì như `push_str`.

### QĐ-3. Đầu vào còn dở

Khối chạm cuối chữ được coi là còn dở: rào chưa đóng là khối mã; `**` và `` ` `` chưa đóng thì phần sau nó đậm, hay là mã, và dấu không hiện; `[chữ](đường` hiện chữ. Một khối đã có dòng rào mở hoàn chỉnh không bao giờ đổi loại khi chữ đến thêm.

Phép đoán đó chỉ dùng khi chữ còn tới: `push_str` và `set_text` bật nó, `finish` tắt nó, và `Markdown::new` nhận chữ đã đủ nên không đoán. Không có `finish` thì một câu trả lời đã xong nhưng kết thúc bằng `2**10 = 1024` mất hai dấu sao, và dòng cuối `42` sau một
đoạn văn không bao giờ hiện. Thư viện không tự biết chữ đã đủ; app biết.

### QĐ-4. Liên kết là phần tử con của `RichText`

`ElementKind::TextLink` không có cỡ tự nhiên. Layout đặt nó lên các dòng của khoảng chữ mà nó phủ, hit-test xét từng dòng đó. Nhờ vậy focus, Enter, con trỏ tay, vòng focus và trình đọc màn hình đi cùng đường với mọi nút.
Phương án bị loại: liên kết chỉ là dữ liệu trong `RichText`, vì khi đó mỗi thứ trên phải có bản riêng cho "phần của một phần tử".

App nhận **đúng chuỗi viết trong văn bản**: không lọc, không ghép, không bỏ dấu thoát. Thư viện không mở, không tải gì. Ảnh hiện chữ thay thế, HTML hiện nguyên văn.

Đoạn chữ của Markdown nhận focus khi nhấp (để Ctrl+C chạy) nhưng Tab không dừng ở nó, chỉ dừng ở liên kết và nút chép.

### QĐ-5. Trợ năng

Engine thêm `AccessRole::Link`, `AccessRole::Heading` và `AccessNode::with_level`. Cả ba chỉ thêm, không đổi gì có sẵn.

## 3. Số đo

Một máy để bàn Linux, bản release, không GPU, phông thật (`tests/bench_markdown.rs`):

| Việc | Thời gian |
|---|--:|
| Đọc 1 MB câu trả lời thường | 34 ms |
| Đọc 1 MB đầu vào xấu (dấu ngoặc và dấu nhấn mở liên tiếp, trích dẫn lồng, danh sách, bảng khổng lồ) | 3–226 ms; dài gấp 4 thì lâu gấp 3,5–7,5 |
| Đọc 2000 tin lần đầu (1,3 MB) | 28 ms |
| `push_str` vào tin 30 KB | 5 µs |
| Cả khung cho một mẩu chữ mới, 100 tin, tin cuối 0,6 KB | 1,5 ms |
| Như trên, 2000 tin | 1,6 ms (máy thứ hai: 1,3 ms) |
| Cả khung, tin cuối đang hiện dài 30 KB, 100 và 2000 tin | 15 và 20 ms (máy thứ hai: 12 ms cả hai) |

Dòng cuối là chi phí dựng và đặt chỗ mọi phần tử (khoảng 2900) của một hàng đang thấy, không phải của bộ đọc. Đo từng bước trên máy thứ hai: mỗi khung một lượt dàn, chữ của khối không đổi không bị đo hay ngắt dòng lại; phần lớn nhất là dựng chỉ mục input (3,3 ms), rồi bốn lượt dàn (3,3 ms, gồm bảng tra id), dựng phần tử và so cây (mỗi việc 1 ms), vẽ 0,15 ms. Giảm nhiều hơn nữa cần tách một tin thành nhiều hàng; chưa làm.

**Đo lại sau 1.14.0**, trên một máy Linux dùng chung (khác hai máy ở bảng), bản release, không GPU. Ba việc đã bớt: id của phần tử không đổi lấy lại từ khung trước thay vì băm lại; bản dàn và chỉ mục input dùng chung một bảng tra từ id ra vị trí; các bước tra theo vị trí trước, theo id sau.

| Việc (p50) | Trước | Sau |
|---|--:|--:|
| Cả khung, tin cuối 30 KB, 100 tin, chạy xen kẽ 16 cặp (trung vị) | 6,46 ms | 4,37 ms |
| Như trên, `bench_markdown_parts`, 6 lượt | 7,2–8,4 ms | 4,5–5,1 ms |
| Như trên, 2000 tin | 8,4–9,2 ms | 4,9–5,9 ms |
| Tin cuối 0,6 KB, 100 tin | 0,68–0,70 ms | 0,49–0,52 ms |
| Tin cuối 0,6 KB, 2000 tin | 0,79–1,0 ms | 0,60–0,62 ms |

## 4. Giới hạn đã biết

- Không có: khối mã bằng thụt lề, định nghĩa liên kết theo tên, gạch ngang, danh sách việc cần làm, thực thể HTML (`&amp;`), tô màu mã.
- Ô của bảng không xuống dòng; bảng rộng thì cuộn ngang. Bảng dựng theo cột, nên trình đọc màn hình và Tab cũng đi theo cột.
- Bôi đen không đi qua hai khối, và không bắt đầu được từ một liên kết.
- Một khối rất dài còn đang nhận chữ được đọc lại từ đầu khối ở mỗi mẩu.
- Vòng focus của liên kết bị ngắt dòng bao cả vùng chứa các dòng của nó.
