# ADR 0029: Mở tệp bằng ứng dụng mặc định của hệ điều hành

- **Trạng thái:** Chấp nhận, API Experimental (2027-01-01).
- **Phạm vi:** `Context::open_with_default_app`, `PlatformEvent::FileOpened`, `open_file::OpenFileError`, cờ `open-file`.

## 1. Bối cảnh

Khung xem tệp không hiện được video, âm thanh hay PDF, và muốn có nút "Mở bằng ứng dụng mặc định". Việc này có ba chỗ nguy hiểm:

- trên Windows, mở một tệp `.exe`, `.bat`, `.lnk` là **chạy** nó;
- hệ thống có thể hiểu một chuỗi lạ thành URL, tuỳ chọn hay tên của tệp khác;
- lời gọi có thể chờ rất lâu: ổ mạng, hộp hỏi của hệ thống, hay chính ứng dụng được mở.

## 2. Quyết định

### QĐ-1. Một lời gọi, một sự kiện

```rust
ctx.open_with_default_app(path)?;            // Err: Unsupported hay Busy, và không có sự kiện nào
PlatformEvent::FileOpened { path, result }   // đúng một lần cho mỗi lời gọi được nhận
```

- **Chỉ nhận đường dẫn của một tệp đang có.** Đường dẫn được đổi thành tuyệt đối ngay ở luồng vòng lặp, nên `-x` không thành tuỳ chọn và `https://…`
  không thành URL: nó là tên một tệp không có. Thư mục bị từ chối. Không có tham số, và engine không dựng dòng lệnh nào cho shell.
- Lỗi: `NotFound`, `NoApplication`, `Unsupported`, `Busy`, `Failed(lý do)`. Enum là `#[non_exhaustive]`.
- Nhận ngay bằng `Result` chứ không phải `bool` như hộp thoại: ứng dụng cần phân biệt "nền này không có" với "đang bận".
- Nhiều tệp một lúc được, tối đa tám tệp **chưa có câu trả lời**, vì mỗi tệp giữ một luồng. Câu trả lời mang đường dẫn như ứng dụng đã đưa.
- `Ok` nghĩa là **hệ thống đã nhận tệp**. Không hệ nào cho biết ứng dụng kia có hiện được nó không.
- Headless không mở gì và trả `Unsupported`; kịch bản được chứa `FileOpened`.

### QĐ-2. Windows: `ShellExecuteExW` với một mục của shell (PIDL)

- Đường dẫn đi qua `SHParseDisplayName` rồi vào `lpIDList`, không phải `lpFile`. Với `lpFile`, shell tự tìm: thiếu `a` thì có thể chạy `a.exe`, và chuỗi có thể được
  hiểu là URL. Thử riêng hàm phân tích trên Windows 11: nó không nhận `a` khi chỉ có `a.exe`, nhận tên có `%TEMP%`, dấu phẩy và chữ Việt, và nhận
  đường dẫn 371 ký tự mà không cần khai gì trong manifest.
- Hàm đó **không** nhận dạng `\\?\`, nên tiền tố này được bỏ. Nhưng có tên chỉ viết được ở dạng đó: kết thúc bằng dấu chấm hay dấu cách, hoặc trùng tên
  thiết bị. Bỏ tiền tố của `\\?\C:\x\a.exe.` thì thành `a.exe`, một tệp khác. Những tên đó bị từ chối, cùng với luồng dữ liệu phụ (`a.txt:b`) và `\\.\`.
- Dấu cách ở cuối tên **thư mục** bị từ chối ở mọi dạng. Thử trên Windows 11: có cả `d \a.txt` và `d\a.txt` thì hệ thống tệp đọc `C:\d \a.txt` ra tệp thứ nhất, còn
  `SHParseDisplayName` trả tệp thứ hai.
- Luồng nền mới có COM kiểu STA cho mỗi lời gọi, vì phần mở rộng của shell cần nó. `SEE_MASK_NOASYNC`, vì luồng đó kết thúc ngay sau đó.
- `SEE_MASK_FLAG_NO_UI`: lỗi trả về chứ không hiện hộp báo. Câu hỏi về độ tin cậy của tệp và về quyền quản trị là của Windows, và engine không tắt chúng.
- Thư mục làm việc là thư mục của tệp, như khi bấm đúp. Dài hơn 247 đơn vị thì bỏ, vì `CreateProcess` không nhận.
- Mã "không thấy tệp" mà tệp vẫn còn nghĩa là chương trình đã đăng ký không còn: `NoApplication`.

### QĐ-3. Linux: `xdg-open`, không gọi thẳng portal

| | `xdg-open` | Portal `OpenURI` qua D-Bus của khay |
|---|---|---|
| Ứng dụng thường | Dùng ứng dụng mặc định của desktop | Cần `xdg-desktop-portal` và một bản cho desktop đó; nhiều máy chỉ có trình quản lý cửa sổ không có |
| Trong Flatpak, Snap | Bản có sẵn trong hộp cát tự gọi portal | Gọi thẳng |
| Mã cần thêm | Chạy một tiến trình | `OpenFile` bắt gửi **tệp mô tả** qua D-Bus, phần mà D-Bus tự viết của khay chưa có; `OpenURI` từ chối `file://` |
| Hỏi người dùng | Không | Có thể hiện hộp chọn ứng dụng |
| Lý do khi lỗi | Mã thoát | Chỉ "bị huỷ" hay "khác" |

- Không có `xdg-open` thì `Unsupported`.
- Mã 3 và 4 không nói rõ lý do: GNOME trả 4 khi không có ứng dụng, còn không có desktop thì một ứng dụng chạy rồi hỏng cũng cho ra 3. Khi đó engine hỏi `xdg-mime` kiểu của tệp rồi ứng dụng cho kiểu đó; câu trả lời
  trống mới là `NoApplication`. Không hỏi được thì là `Failed`, không đoán. Câu hỏi treo thì cả nhóm tiến trình của nó bị dừng, vì `xdg-mime` là đoạn shell gọi chương trình khác.
- **Không có desktop** thì `xdg-open` tự chạy ứng dụng và chỉ kết thúc cùng nó. Sau 5 giây engine trả lời `Ok`, rồi luồng đó chờ tiếp để tiến trình con không thành xác sống.
- Tiến trình con có nhóm riêng (Ctrl+C ở terminal không đóng ứng dụng vừa mở), và không nhận đầu vào hay đầu ra của ứng dụng.
- `xdg-open` tự nó là một đoạn shell, nên hai loại đường dẫn bị từ chối. Ký tự xuống dòng: nó tìm URL theo từng dòng. Dấu `\`: khi không nhận ra desktop, nó cho
  tên đi qua `echo`, và `echo` của `dash` coi `\c` là hết chữ, nên `a.jar\c.mp4` sẽ mở `a.jar` và qua mặt danh sách đuôi của ứng dụng.

### QĐ-4. macOS: `/usr/bin/open`

`NSWorkspace` cần thêm feature của `objc2-app-kit`, và phải gọi ở luồng chính. `open` chỉ có một mã thoát cho mọi lỗi, nên "không có ứng dụng" được nhận ra từ chữ nó in.
Chữ đó không phải một hợp đồng: đổi đi thì lỗi thành `Failed`.

### QĐ-5. `unsafe` trong một module thứ ba, sau cờ `open-file`

ADR 0024 QĐ-3 đòi một ADR cho mọi chỗ khác cần `unsafe`. Ở đây chỉ Windows cần, trong `platform/open_file/windows/win32.rs`. Vì vậy tính năng là một Cargo feature
tắt mặc định, dù không thêm gói nào. Ba lớp canh của ADR 0024 giữ nguyên, và `tools/check_boundaries.py` nay có ba module. Điều kiện S1, S2, S3 (kiểu tự dọn, không
rời luồng), S7 và S9 áp cho tệp này.

### QĐ-6. Engine không lọc loại tệp

Không danh sách đuôi nguy hiểm nào đầy đủ, và engine không biết ứng dụng định mở gì. Một bộ lọc không đủ còn tệ hơn không có, vì người viết ứng dụng sẽ dựa vào nó. Tài liệu
ở cả ba lớp nói rõ rằng ứng dụng phải có danh sách **được phép**, và không đưa vào đường dẫn không tin được. Ví dụ `open` của SDK làm như vậy.
Danh sách đó cũng chưa đủ cho tệp lạ: Windows chọn ứng dụng theo đuôi, còn desktop Linux xét cả nội dung, và khi không nhận ra desktop thì `xdg-mime` có thể chỉ xét nội dung (`file --mime-type`).

## 3. Hệ quả

- Giữa lúc kiểm tệp và lúc hệ thống mở nó, tệp có thể bị thay. Engine không chặn được: ứng dụng kia tự mở lại theo tên.
- Thoát ứng dụng trước khi có câu trả lời thì tệp có thể không mở.
- Trên Wayland cửa sổ của ứng dụng được mở có thể không lên trước: engine chưa gửi token kích hoạt.
- Windows có thể tự hỏi người dùng khi không biết loại tệp, và coi đó là đã mở; nếu không hỏi thì là `NoApplication`. Chưa thử cách nào xảy ra (bước W1).
- Trên Linux không có desktop, một luồng nhỏ còn chờ tới khi ứng dụng được mở đóng lại. Số luồng đó không bị giới hạn: tính chúng vào tám chỗ thì tám phim đang xem sẽ khoá tính năng.
- Tiến trình được chạy với `SIGCHLD` bị bỏ qua thì hệ tự dọn tiến trình con, và một tệp đã mở có thể bị báo `Failed`.

## 4. Mức đã kiểm

- Một lượt soát độc lập, không phải của tác giả, đã đối chiếu `win32.rs` với S1–S9 của ADR 0024 bằng cách đọc mã: S1, S2, S3, S7, S9 đạt; S4, S5, S6, S8 không áp dụng. Lượt đó cũng
  tìm ra lỗi dấu `\` ở QĐ-3. Lượt soát trước khi gộp tìm ra lỗi dấu cách ở cuối tên thư mục (QĐ-2) và tiến trình còn sót khi `xdg-mime` treo (QĐ-3).
- Test tự động: luật của Windows với shell giả, trên mọi hệ; `xdg-open`, `xdg-mime` và `open` giả bằng `sh`, gồm chương trình treo, chương trình sống lâu và ống bị giữ.
- Mã Win32 mới được biên dịch. Phần đọc câu trả lời của `open` chạy thử trên Linux, còn hàm chỉ có trên macOS chưa được biên dịch. **Chưa mở ứng dụng thật nào trên hệ nào.** Các bước: [`CHECK-OPEN-FILE.md`](../CHECK-OPEN-FILE.md).
