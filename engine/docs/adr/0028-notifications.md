# ADR 0028 — Thông báo của hệ điều hành

> **Nói ngắn gọn**
> 1. Ứng dụng gửi một thông báo gồm tiêu đề và nội dung, biết hệ thống có nhận không, và nơi làm được thì biết khi người dùng bấm vào nó.
> 2. **Không thêm gói nào, không ghi gì vào máy người dùng.** Windows: bong bóng của một icon khay tạm. Linux: `org.freedesktop.Notifications`
>    qua phần D-Bus đã viết cho khay. Hệ khác trả `Unsupported`.
> 3. Cái giá trên Windows: có một icon tạm ở khay, thông báo mang tên tệp chạy chứ không phải tên và icon của ứng dụng, và mất khi ứng dụng thoát.
> 4. Chữ của ứng dụng luôn hiện nguyên văn, có trần độ dài. Máy chủ thông báo treo không giữ luồng nào của ứng dụng.
> 5. Sau cờ `notifications`, **tắt mặc định**, kéo theo cờ `tray`.
> 6. **Chưa thử với thông báo thật nào** ([`CHECK-NOTIFICATIONS.md`](../CHECK-NOTIFICATIONS.md)).

- **Trạng thái:** Chấp nhận, API Experimental
- **Ngày:** 2027-01-01
- **Liên quan:** [ADR 0024](0024-tray-icon.md) (khay: luồng, cửa sổ ẩn, D-Bus, điều kiện S1–S9)

## 1. Bối cảnh

Việc dài vừa xong mà người dùng đang ở ứng dụng khác. `WindowCommand::RequestAttention` chỉ làm nháy nút ở thanh tác vụ. Mỗi hệ có cách riêng để hiện một
thông báo, và vài cách đòi cài đặt hay đăng ký trước, việc mà một thư viện không nên tự làm trên máy người khác.

## 2. Quyết định

### QĐ-1 — Một `Notifier` có luồng riêng, không cần cửa sổ

- `Notifier::send` chỉ xếp hàng rồi trả về. Luồng riêng nói chuyện với hệ thống và gọi hàm của ứng dụng.
- Mỗi thông báo được nhận có đúng một câu trả lời, `Sent` hoặc `Failed`, rồi nhiều nhất một `Clicked`.
- `Sent` nghĩa là **hệ thống đã nhận**, không phải người dùng đã thấy: không hệ nào cho biết thông báo bị tắt hay bị chế độ tập trung giữ lại.
- Tối đa 16 thông báo chờ; quá thì `Busy` ngay lúc gửi. Máy chủ treo thì bộ nhớ không lớn mãi.

### QĐ-2 — Windows: bong bóng của icon khay, không dùng toast

| | Bong bóng (`Shell_NotifyIconW` với `NIF_INFO`) | Toast (`ToastNotificationManager`) |
|---|---|---|
| Đăng ký trước | Không | Cần mã ứng dụng (AppUserModelID) gắn với một lối tắt ở Start menu hay một mục registry, nếu ứng dụng không được đóng gói |
| Ghi vào máy người dùng | Không | Có |
| Mã cần thêm | Vài hàm nhỏ trong `win32.rs`, dùng `windows-sys` đã có | WinRT; cần gói `windows` hay tự viết phần COM |
| Tên và icon hiện ra | Tên tệp chạy, icon chung | Của ứng dụng |
| Nút, ảnh, trả lời ngay | Không | Có |
| Ở lại Trung tâm thông báo, bấm sau khi ứng dụng thoát | Không | Có |

**Chọn bong bóng**, vì thư viện không được tự ghi registry hay tạo lối tắt. Từ Windows 10, Explorer tự hiện bong bóng dưới dạng toast. Toast thật nên là việc của
bộ cài ứng dụng; muốn có thì cần ADR khác.

Mỗi thông báo là một icon tạm với số riêng, trên một cửa sổ ẩn như của khay. Giới hạn:

- icon ở khay suốt thời gian thông báo còn, và là icon chung của Windows, không phải của ứng dụng;
- tiêu đề 63 và nội dung 255 đơn vị UTF-16, là chỗ có trong `NOTIFYICONDATAW`;
- gỡ icon sau khi bấm, khi Explorer báo đã đóng, hoặc sau 60 giây vì Explorer không phải lúc nào cũng báo; sau đó không bấm được nữa;
- tối đa bốn cái một lúc; cái thứ năm thay cái cũ nhất;
- thả `Notifier` hay thoát ứng dụng thì mất;
- gỡ icon đúng lúc Explorer bận có thể không thành: engine thử lại mỗi 5 giây, tối đa 6 lần, nhớ tối đa bốn icon. Hết lượt thì icon ở lại tới
  khi `Notifier` mất và con trỏ chuột đi qua nó. Icon mà Explorer báo không nhận cũng được gỡ như vậy, phòng khi nó nhận muộn;
- Explorer vắng hay bận thì `Failed` với `Unavailable`, không tự gửi lại: thông báo trễ dễ thành sai;
- nội dung rỗng thì Windows không hiện gì, nên tiêu đề được dùng làm nội dung.

Phần thêm vào `win32.rs` theo S1–S9 của ADR 0024. Không có tệp `unsafe` mới. `LoadIconW` trả icon dùng chung của hệ thống, nên không huỷ.

### QĐ-3 — Linux: `org.freedesktop.Notifications` qua D-Bus của khay

- Trước mỗi thông báo gọi `GetCapabilities`, rồi gửi `Notify` tới **tên riêng** của tiến trình vừa trả lời. Máy chủ có thể đã khởi động lại và khả năng đã đổi.
- Chỉ xin hành động `default` (bấm vào thông báo) khi ứng dụng muốn và máy chủ có `actions`. `Sent { click }` cho ứng dụng biết bấm có về được không.
- Mỗi lời gọi chờ tối đa 5 giây, rồi `TimedOut`. Lúc đó thông báo vẫn có thể hiện ra sau.
- Chỉ nhận tín hiệu từ đúng tên riêng đã nhận thông báo: tiến trình nào cùng phiên cũng gửi thẳng tới ta được.
- Máy chủ trả lại số của một thông báo cũ thì cú bấm là của thông báo mới.
- Lời từ chối của máy chủ tới ứng dụng thành một dòng, tối đa 255 đơn vị UTF-16.
- Có trần: 64 thông báo còn chờ bấm, 256 thông điệp chưa đọc, 4096 byte cho token Wayland.
- Mất kết nối thì nối lại ở thông báo kế tiếp.
- Nhãn của hành động là `Open`, không dịch; phần lớn desktop không hiện nó.

### QĐ-4 — Chữ luôn là chữ thuần

- Bỏ ký tự điều khiển. Nội dung giữ xuống dòng, tiêu đề thì đổi thành dấu cách. Cắt ở ranh giới ký tự người dùng thấy, thêm `…`. Cùng một trần ở mọi hệ.
- Đặc tả Linux cho máy chủ hiểu markup trong **nội dung**. Máy chủ có `body-markup` thì `&`, `<`, `>` được thay bằng thực thể; không có thì gửi nguyên văn, vì nó
  sẽ hiện cả thực thể. Cắt trước, thay sau, nên không thực thể nào bị cắt đôi.
- Máy chủ không có `body` thì nội dung được nối vào tiêu đề.
- Windows không hiểu markup nào trong bong bóng.

### QĐ-5 — Cờ `notifications`, kéo theo `tray`

Cả hai hệ dùng lại mã của khay (cửa sổ ẩn, D-Bus), nên cờ bật luôn `tray`. Không có gói mới, `Cargo.lock` không đổi, và các lớp canh `unsafe` giữ nguyên.

### QĐ-6 — Ngoài phạm vi

- macOS (`UNUserNotificationCenter` cần ứng dụng đóng gói và ký), web, Android, iOS: `Unsupported`.
- Nút, ảnh, âm thanh, mức khẩn, thay hay rút lại thông báo đã gửi, icon của ứng dụng.

## 3. Các phương án khác

1. **Gói `notify-rust`:** kéo theo nhiều gói (một phần D-Bus khác trên Linux, WinRT trên Windows) cho phần mà engine đã có gần đủ.
2. **Toast với mã ứng dụng của chương trình khác** (ví dụ PowerShell): không phải đăng ký, nhưng thông báo mang tên chương trình khác. Không dùng.
3. **Bong bóng trên icon khay của ứng dụng:** không có icon tạm, nhưng đòi ứng dụng phải có icon khay và trộn hai vòng đời. Có thể thêm sau.

## 4. Hệ quả

- Test tự động: luật thuần với Explorer giả; Linux với máy chủ giả trên `dbus-daemon` thật, gồm máy chủ treo và tín hiệu giả mạo.
- Phần Win32 mới chỉ được biên dịch; luật của nó được kiểm bằng Explorer giả.
- Lượt soát riêng mà ADR 0024 đòi cho `win32.rs` (2027-01-01): các khối `unsafe` mới đạt S1–S9. Nó tìm ra bốn lỗi vòng đời đã sửa: icon bị bỏ quên khi
  `TaskbarCreated` tới lúc icon vẫn còn (Windows 10 cũng gửi nó khi đổi tỷ lệ màn hình), icon ở lại khi hàm của ứng dụng panic, thông báo không có câu trả lời
  khi không có cửa sổ ẩn, và tài liệu nói sai về sự kiện sau khi thả `Notifier`. Điều thứ năm là gỡ icon lúc Explorer bận.
- Lượt soát thứ hai (2027-01-01) xem lại `win32.rs` và các bản sửa trên: S1–S9 vẫn đạt. Nó sửa điều thứ năm (thử lại, QĐ-2), sửa tiếp tài liệu về
  sự kiện sau khi thả `Notifier`, và hai lỗi ở Linux: cú bấm về nhầm thông báo khi máy chủ dùng lại số, và lời từ chối dài không có trần.

## 5. Còn mở

- Kiểm tay trên Windows 10, 11, KDE và GNOME.
- Có cho ứng dụng đưa icon của mình không.
