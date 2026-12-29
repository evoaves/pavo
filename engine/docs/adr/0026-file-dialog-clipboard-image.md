# ADR 0026: Hộp thoại chọn tệp và dán ảnh từ clipboard

- **Trạng thái:** Chấp nhận, API Experimental (2026-12-28).
- **Phạm vi:** `Context::open_file_dialog`, `Context::request_clipboard_image` và các kiểu, sự kiện đi kèm.

## 1. Bối cảnh

Ứng dụng cần mở và lưu tệp bằng hộp thoại của hệ điều hành, và dán ảnh chụp màn hình. Cả hai có thể mất nhiều thời gian: người dùng để
hộp thoại mở bao lâu cũng được, còn giải mã một ảnh lớn mất hàng trăm mili giây. Vòng lặp sự kiện không được đứng chờ.

Engine cấm `unsafe` (ngoại lệ duy nhất được chấp nhận là khay, ADR 0024), và mỗi crate thêm vào phải có lý do.

## 2. Quyết định

### QĐ-1. Hộp thoại dùng `rfd`, sau cờ `file-dialog` tắt mặc định

- Thêm đúng một crate trên Windows và Linux (`rfd` 0.18, MIT), hai trên macOS (thêm `objc2-uniform-type-identifiers`).
- Tự viết thì phải giữ ba phần nối hệ điều hành, có `unsafe` trên Windows và macOS, và trên Linux còn tốn nhiều crate hơn.
- Kiểu của `rfd` không ra khỏi `platform/file_dialog.rs`; `tools/check_boundaries.py` canh điều đó. Đổi sang cách khác sau này không phá API.

### QĐ-2. API của hộp thoại

```rust
let accepted: bool = ctx.open_file_dialog(FileDialog::open_file().with_filter("Images", &["png"]));
// sau đó, đúng một lần nếu `accepted`:
PlatformEvent::FileDialogClosed(Result<Vec<PathBuf>, FileDialogError>)
```

- Bốn loại: `open_file`, `open_files`, `open_folder`, `save_file`.
- Mỗi lúc một hộp thoại. `false` nghĩa là không có gì mở và không có sự kiện nào tới; nhờ vậy câu trả lời không cần mã yêu cầu.
- Hộp thoại gắn với cửa sổ của ứng dụng và chờ ở luồng khác. Hẹn giờ, khung vẽ và `Proxy` vẫn chạy.
- **Huỷ và lỗi là hai câu trả lời khác nhau** (sửa trước khi phát hành 1.1, vì sau đó kiểu bị khoá): `FileDialogError::Cancelled` và
  `FileDialogError::Failed(lý do)`. Enum là `#[non_exhaustive]`.
- **Phân biệt bằng thời gian.** `rfd` bỏ mất lỗi của hệ điều hành và trả `None` cho cả hai. Engine coi "không chọn gì" tới trong vòng 100 ms là
  lỗi, vì không ai kịp thấy rồi đóng một hộp thoại trong thời gian đó. Không tạo được luồng chờ, hay luồng đó panic, cũng là lỗi. Hệ điều hành
  từ chối chậm hơn 100 ms thì vẫn ra `Cancelled`: tài liệu của hàm nói rõ. Khi `rfd` trả được lỗi thì bỏ phép đoán này mà không đổi API.
- Headless, web, Android, iOS: luôn `false`. Kịch bản headless được chứa `FileDialogClosed`, để ứng dụng thử cách mình xử lý câu trả lời.

### QĐ-3. Ảnh trên clipboard: tự đọc, Windows trước

- Không bật `image-data` của `arboard`: nó thêm bốn crate, và giải mã trọn ảnh **trước** khi engine kiểm được cỡ.
- Khai trực tiếp `clipboard-win`, crate mà `arboard` đã kéo sẵn: không thêm crate nào. Chỉ dùng hàm an toàn của nó, nên không có `unsafe`.
- Thứ tự: định dạng đăng ký tên `PNG` (giữ đúng alpha), rồi `CF_DIBV5` (Windows tự dựng nó từ mọi bitmap khác).
- **Hỏi cỡ trước khi chép.** Dữ liệu lớn hơn giới hạn bị từ chối mà không chép. PNG đi qua `decode_png`; DIB đi qua một bộ đọc nhỏ
  (`platform/dib.rs`), kiểm mọi số trong header trước khi cấp phát.
- Bộ đọc DIB nhận 16, 24, 32 bit không nén. Bảng màu, RLE, JPEG và PNG nằm trong DIB bị từ chối bằng lỗi rõ ràng.
- Alpha bằng 0 ở mọi điểm được hiểu là ảnh đục: GDI để như vậy.

### QĐ-4. API của ảnh

```rust
ctx.request_clipboard_image(DecodeLimits::default());
PlatformEvent::ClipboardImage(Result<DecodedImage, ClipboardError>)
```

- Cùng cổng cử chỉ và focus với văn bản (ADR 0016 QĐ-8).
- Chép ở luồng vòng lặp, giải mã ở luồng khác. Vì vậy **ảnh tới sau**, còn lời từ chối tới ngay sau sự kiện đã xin.
- Lời xin gửi khi ảnh trước chưa tới thì bị bỏ qua: giữ Ctrl+V không được chồng nhiều bản chép hàng trăm MB.
- `ClipboardError` thêm `NoImage` và `Image(Error)`. Linux, macOS, web, di động: `Unavailable`; headless: `NoImage`.

## 3. Hệ quả

- Hai việc dùng chung một chỗ (`platform/background.rs`): việc chạy ở luồng riêng và luôn gửi đúng một câu trả lời, kể cả khi nó panic hay hệ
  điều hành không cho thêm luồng.
- Đóng ứng dụng khi hộp thoại còn mở thì câu trả lời mất. Trên Linux cửa sổ được giữ sống tới khi hộp thoại đóng, vì `rfd` dùng kết nối
  Wayland của nó.
- Lúc giải mã, dữ liệu đã chép và điểm ảnh cùng nằm trong bộ nhớ.
- `Debug` của `DecodedImage` chỉ còn in cỡ ảnh, để in sự kiện không in hàng triệu số.
- Chép ảnh chặn vòng lặp. Ứng dụng nguồn chỉ dựng ảnh khi được hỏi và đang treo thì Windows quyết định chờ bao lâu.

## 4. Chưa làm

- Ảnh trên Linux (chọn lựa của X11, Wayland) và macOS: khi có ứng dụng cần.
- Ghi ảnh lên clipboard. Chọn nhiều thư mục. Thêm phần mở rộng còn thiếu khi lưu tệp.
- Hộp thoại chưa thử trên Linux và macOS. Các bước kiểm tay: [`CHECK-DESKTOP.md`](../CHECK-DESKTOP.md).
