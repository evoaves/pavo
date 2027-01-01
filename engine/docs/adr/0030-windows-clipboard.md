# ADR 0030: Clipboard của Windows gọi thẳng Win32

- **Trạng thái:** Chấp nhận (2027-01-01). Thay ADR 0016 QĐ-9 (A) và phần `clipboard-win` của ADR 0026 QĐ-3 trên Windows.
- **Phạm vi:** `platform/clipboard_windows.rs` và `platform/clipboard_windows/win32.rs`. API công khai không đổi.

## 1. Bối cảnh

Trên Windows, engine chép và dán qua `arboard` và `clipboard-win`. Hai điều không sửa được từ bên ngoài:

- `arboard` đọc trọn văn bản rồi engine mới so với trần 16 MiB (ADR 0016 QĐ-8);
- hai thư viện kéo theo hai crate giấy phép BSL-1.0, mỗi workspace phải có ngoại lệ trong `deny.toml`.

ADR 0016 QĐ-9 từng loại cách tự viết vì phải nới `forbid(unsafe_code)`. ADR 0024 đã nới nó, có ba lớp canh, và đòi một ADR cho mỗi chỗ mới.

## 2. Quyết định

### QĐ-1. `unsafe` trong một module thứ tư, có trong mọi bản Windows

- `win32.rs` chỉ gọi hàm và giữ quyền sở hữu. Đổi định dạng, kiểm cỡ, thử lại và đổi lỗi nằm ở `clipboard_windows.rs`, không `unsafe`, sau trait `Open`: test chạy trên
  mọi hệ với một clipboard giả.
- Chỉ dùng `windows-sys` 0.61, đã có trong khoá; nay không còn `optional`, và bật thêm năm feature. Không crate mới.
- Clipboard không nằm sau Cargo feature nào. Vì vậy `lib.rs` chỉ còn `forbid(unsafe_code)` khi không phải Windows: **mọi bản Windows nay có một module `unsafe`**.
  Mức `deny` của workspace và `tools/check_boundaries.py` vẫn canh mọi tệp khác, trên mọi hệ.

### QĐ-2. Quyền sở hữu

| Thứ | Chủ | Trả lại |
|---|---|---|
| Clipboard đang mở | `Clipboard`, không `Send` | `CloseClipboard` khi bị thả, ở mọi đường lỗi |
| Khối đọc được (`GetClipboardData`) | Windows | Không bao giờ giải phóng; `Locked` mượn `Clipboard`, nên không sống lâu hơn nó |
| Khoá của một khối | `Locked` | `GlobalUnlock` khi bị thả, kể cả khi bên đọc hay ghi panic |
| Khối sắp ghi (`GlobalAlloc`) | `Memory` | `GlobalFree` khi bị thả. `SetClipboardData` nhận thì khối là của Windows, và `Memory` bị quên đi |

- Thay nội dung cần `&mut Clipboard`, nên không ai còn đọc khối mà `EmptyClipboard` sắp huỷ.
- Mỗi luồng chỉ giữ được một `Clipboard`, kiểm bằng biến của luồng. Windows có thể cho cùng luồng mở lần hai; khi đó đóng cái này sẽ làm hỏng khối mà cái kia đang đọc.
- Bên gọi chọn dữ liệu bằng enum `Data`, không bằng số: có loại như `CF_BITMAP` là handle của GDI, không khoá được như bộ nhớ.
- Khối mới được cấp và ghi xong **trước** khi bỏ nội dung cũ: hết bộ nhớ thì clipboard còn nguyên.

### QĐ-3. Dữ liệu của ứng dụng khác là không tin cậy

- **Văn bản:** đếm độ dài UTF-8 ngay trên khối nhớ, tới số 0 đầu tiên hay hết khối. Quá trần thì `TooLarge` với độ dài thật, chưa cấp phát gì. Nửa cặp surrogate thành U+FFFD.
- **Ảnh:** hỏi cỡ khối trước khi chép (ADR 0026 QĐ-3).
- **Danh sách tệp:** vẫn hỏi bằng `DragQueryFileW`, vì nó đổi cả danh sách kiểu ANSI cũ. Tài liệu không hứa hàm đó dừng ở cuối khối, nên engine kiểm trước rằng danh sách kết thúc bên trong
  khối; không thì là `NoFiles`. Ô cho mỗi tên được cấp theo độ dài đã hỏi.
- Cấp phát cho dữ liệu dán vào đều trả lỗi được khi hết bộ nhớ, không dừng chương trình.

Windows tự đưa dữ liệu vào tiến trình khi được hỏi, trước khi cho biết cỡ. Trần chỉ chặn bản chép của engine.

### QĐ-4. Giữ như hai thư viện cũ

- Mở rồi đóng cho từng lời gọi. Bị bên khác giữ thì thử lại sau 5 ms: 5 lần cho văn bản và tệp, 10 lần cho ảnh; rồi `Os`.
- Không có văn bản hay không đọc được: `NotText`. Không có danh sách hay một tên không đọc được: `NoFiles`. Đường dẫn tương đối bị bỏ.
- Ảnh: định dạng tên `PNG`, rồi `CF_DIBV5`, mà Windows tự dựng từ `CF_DIB` và `CF_BITMAP`.
- Chép chỉ đặt `CF_UNICODETEXT`, và **không** đánh dấu loại khỏi lịch sử hay clipboard đám mây: engine chưa bao giờ xin điều đó.
- Mang danh tính vô danh trong lúc gọi `CloseClipboard`, để Windows không giữ token của tiến trình có quyền cao (crbug.com/441834).
- Mở với cửa sổ null. Tài liệu nói `SetClipboardData` có thể thất bại khi đó; hai thư viện cũ vẫn làm vậy, nên engine giữ nguyên.

## 3. Đối chiếu S1–S9 của ADR 0024

S1, S2, S3 và S9 áp cho tệp này; S7 chỉ cho tên `PNG`, một hằng có số 0 ở cuối. S4, S5, S6, S8 không áp dụng: không có cửa sổ, hàm gọi lại hay icon.
Những thất bại được bỏ qua có chủ đích, ghi ở từng chỗ: `EmptyClipboard`, `CloseClipboard`, `GlobalUnlock`, `RevertToSelf`.

## 4. Hệ quả

- Ứng dụng Windows không còn biên dịch `arboard`, `clipboard-win` và `error-code`.
- **macOS vẫn dùng `arboard`**: đọc danh sách tệp ở đó cũng cần `unsafe` (ADR 0016 mục 11). Vì vậy tệp khoá, dùng chung cho mọi hệ, còn tên ba crate đó, và ngoại lệ BSL-1.0 còn trong
  `deny.toml`: `cargo deny` xét mọi hệ cùng lúc.

## 5. Mức đã kiểm

- Test tự động của phần an toàn với clipboard giả, trên mọi hệ. Ba test của khối nhớ chỉ chạy trên Windows và không chạm clipboard.
- Mã Win32 mới được **biên dịch**. Bốn test với clipboard thật có `#[ignore]` vì chúng ghi đè clipboard của người dùng máy; CI của Windows gọi chúng theo tên. Lúc viết ADR này chúng **chưa chạy lần nào**.
- **Chưa dán thử với ứng dụng thật nào**: [`CHECK-CLIPBOARD.md`](../CHECK-CLIPBOARD.md).
- `win32.rs` đã có một lượt soát của bên không viết nó, như ADR 0024 đòi (2027-01-01): đọc mã, đối chiếu với `arboard` 3.7.0 và `clipboard-win` 5.5; không thấy lỗi. Lượt đó không chạy Win32.
