# ADR 0026: Hộp thoại chọn tệp và dán ảnh từ clipboard

- **Trạng thái:** Chấp nhận, API Experimental (2026-12-28). Từ 2027-01-01, hộp thoại trên Linux và Windows không còn qua `rfd` và không còn phân biệt bằng thời gian: xem [ADR 0031](0031-own-file-dialog.md); QĐ-1 và QĐ-2 còn đúng cho macOS. Từ 2027-01-01, phần Windows của QĐ-3 không còn qua `clipboard-win`: xem [ADR 0030](0030-windows-clipboard.md). Bổ sung QĐ-5 và QĐ-6, ảnh trên Linux và macOS (2026-12-31). QĐ-5 thêm
  giao thức `wlr-data-control` (2027-01-01).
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
- `ClipboardError` thêm `NoImage` và `Image(Error)`. Web, di động: `Unavailable`; headless: `NoImage`. Linux: QĐ-5; macOS: QĐ-6.

### QĐ-5. Ảnh trên Linux: X11 và `ext-data-control-v1`, đọc ở luồng nền

- **Không crate mới.** `x11rb`, `wayland-client`, `wayland-protocols`, `wayland-protocols-wlr` và `rustix` đã có trong khoá qua `arboard` và `winit`;
  nay khai trực tiếp. Không có `unsafe`. API không đổi.
- **Không dùng `arboard`** để lấy ảnh: xem QĐ-3. Nó cũng gom hết dữ liệu trước khi ai kiểm được cỡ.
- **Wayland dùng `ext-data-control-v1`** trên một kết nối riêng. `wl_data_device` thường chỉ báo clipboard cho kết nối đang có focus, tức kết nối
  của `winit`; lấy lại nó từ con trỏ thô cần `unsafe` (ADR 0024 QĐ-3 đòi ADR riêng).
- **Compositor wlroots cũ chỉ có bản trước của giao thức**, `zwlr_data_control_manager_v1`: engine dùng nó khi không có `ext-data-control-v1`.
  Hai giao thức chỉ khác tên ở phần engine dùng, nên trần byte và hạn chờ là một. Engine xin bản 1; bản 2 chỉ thêm primary selection.
- **Compositor không có cả hai giao thức thì đi qua X11** (XWayland), như văn bản và tệp. Compositor có giao thức mà nói không có ảnh thì tin, không hỏi X11.
- **Chỉ nhận `image/png`.** Ứng dụng Linux đưa ảnh ra gần như luôn có kiểu này, và engine không phải thêm bộ đọc cho dữ liệu lạ.
- **Mọi thứ chạy trong `ImageJob`**, ở luồng nền: vòng lặp không chờ ứng dụng khác. Đổi lại, `NoImage` và `Unavailable` cũng tới sau.
- **Dữ liệu không tin cậy:** trần byte như trên Windows, kiểm trước mỗi lần chép và trước khi cấp phát. X11 cho biết cỡ của property; INCR chỉ cho
  cận dưới và Wayland không cho gì, nên hai đường đó bị cắt khi chạm trần. Con số bên gửi báo không dùng để cấp phát.
- **Hạn chờ:** 10 giây im lặng (ứng dụng nguồn thường nén PNG lúc được hỏi), 30 giây cho cả lần đọc, để bên gửi nhỏ giọt không giữ mãi chỗ của
  lời xin sau. Trên X11 engine nghe `DestroyNotify` của cửa sổ giữ clipboard nên thấy ngay khi nó chết. Trên Wayland ống đóng lại: không có byte
  nào thì là `Os`, thiếu một phần thì bộ giải mã báo ảnh hỏng.

### QĐ-6. Ảnh trên macOS: PNG qua `NSPasteboard`

- `objc2-app-kit` và `objc2-foundation` 0.3 đã có trong khoá qua `arboard`, và mọi hàm cần dùng đều an toàn. Không thêm crate, không `unsafe`.
- Cùng quy tắc với Windows (`platform/clipboard_image.rs`): kiểm cỡ trước khi chép, chép ở vòng lặp, giải mã ở luồng khác. Không đọc ở luồng nền
  như Linux, vì AppKit không hứa `NSPasteboard` dùng được ngoài luồng chính. `arboard` đọc văn bản và tệp ở đó cũng chặn như vậy.
- Chỉ PNG. Ứng dụng chỉ đưa TIFF thì ra `NoImage`.
- Mới kiểm biên dịch; chưa chạy trên máy Mac nào.

## 3. Hệ quả

- Hai việc dùng chung một chỗ (`platform/background.rs`): việc chạy ở luồng riêng và luôn gửi đúng một câu trả lời, kể cả khi nó panic hay hệ
  điều hành không cho thêm luồng.
- Đóng ứng dụng khi hộp thoại còn mở thì câu trả lời mất. Trên Linux cửa sổ được giữ sống tới khi hộp thoại đóng, vì `rfd` dùng kết nối
  Wayland của nó.
- Lúc giải mã, dữ liệu đã chép và điểm ảnh cùng nằm trong bộ nhớ.
- `Debug` của `DecodedImage` chỉ còn in cỡ ảnh, để in sự kiện không in hàng triệu số.
- Trên Windows và macOS, chép ảnh chặn vòng lặp. Ứng dụng nguồn chỉ dựng ảnh khi được hỏi và đang treo thì hệ điều hành quyết định chờ bao lâu.

## 4. Chưa làm

- Trên Linux và macOS: ảnh kiểu khác PNG. Chưa dán thử trên desktop Linux thật hay máy Mac.
- Ghi ảnh lên clipboard. Chọn nhiều thư mục. Thêm phần mở rộng còn thiếu khi lưu tệp.
- Hộp thoại chưa thử trên Linux và macOS. Các bước kiểm tay: [`CHECK-DESKTOP.md`](../CHECK-DESKTOP.md).
