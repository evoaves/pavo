# ADR 0027: Chỉ một bản chạy

- **Trạng thái:** Chấp nhận, API Experimental (2026-12-31).
- **Phạm vi:** `platform::instance` (`claim`, `Claim`, `Instance`, `Launch`, `InstanceError`), cờ `single-instance`.

## 1. Bối cảnh

Người dùng mở ứng dụng lần hai, thường kèm một tệp. Nhiều ứng dụng muốn bản đang chạy nhận tệp đó, thay vì có hai cửa sổ cùng ghi một chỗ.
Việc này cần một khoá và một đường truyền của hệ điều hành. Đường truyền là một cửa vào tiến trình đang chạy, nên phải giữ nó khỏi người dùng khác,
phiên khác, dữ liệu quá lớn và bên gửi không chịu gửi xong.

## 2. Quyết định

### QĐ-1. Khoá quyết định, đường truyền chỉ để nói chuyện

| | Khoá | Đường truyền |
|---|---|---|
| Windows | Mutex `Local\…` | Named pipe |
| Linux, macOS | `flock` trên một tệp | Unix socket cạnh tệp đó |
| Nền khác | Không có: `claim` luôn trả `First`, và không lần mở nào tới | |

- Hệ điều hành nhả khoá khi tiến trình chết, dù chết kiểu gì. Không ghi PID, không đoán xem bản cũ còn sống không.
- Ai giữ khoá thì được xoá socket còn sót lại và dựng cái mới. Tệp khoá không bao giờ bị xoá.
- Bản sau lặp "lấy khoá, không được thì gửi" tới khi một trong hai được. Bản đầu đang mở, đang thoát hay chết giữa chừng đều qua cùng một đường.

### QĐ-2. Bản sau chỉ thoát khi ứng dụng đã lấy lần mở

Câu trả lời đi lúc ứng dụng gọi `Instance::take`, không phải lúc luồng nghe nhận xong. Bản đầu thoát khi lần mở còn trong hàng thì kết nối đóng mà không
có câu trả lời; bản sau thử lại, lấy được khoá và tự mở cửa sổ. Không lần mở nào mất. Cái giá: bản sau đợi khi bản đầu bận, tối đa 10 giây, rồi báo
`NoAnswer`. Bên gửi đã bỏ cuộc thì `take` bỏ lần mở đó: người dùng đã thấy lỗi.

`NoAnswer` là lỗi chứ không phải "cứ mở thêm": ứng dụng xin chỉ một bản thường vì hai bản làm hỏng dữ liệu. `Unavailable` (không biết có bản nào không)
thì ứng dụng tự chọn; SDK báo lỗi rồi chạy tiếp.

### QĐ-3. Ai gửi được, và gửi bao nhiêu

- **Windows.** Tên ống chung cho cả máy, nên có bốn lớp: DACL chỉ cho SID của người dùng này; nhãn toàn vẹn cấm bên thấp hơn ghi; từ chối máy khác; so số
  phiên của bên gửi. Bên gửi cũng so phiên và người dùng của tiến trình đầu kia trước khi đưa tham số ra, và chỉ cho nó hỏi danh tính
  (`SECURITY_IDENTIFICATION`). Bản chạy bằng quyền quản trị có tên riêng, nên chương trình thường không đưa được tham số vào nó.
- **Linux, macOS.** Thư mục `pavo-instance` có quyền 0700, thuộc đúng người dùng này, không phải liên kết; sai một điều là `Unavailable`. Nó nằm trong
  `$XDG_RUNTIME_DIR`, không có thì `~/.cache`; macOS dùng `~/Library/Caches`, vì hệ thống dọn thư mục tạm của nó. Trên Linux tên còn tính theo màn hình
  (`WAYLAND_DISPLAY`, `DISPLAY`): hai phiên đồ hoạ của một người là hai bản. `XDG_SESSION_ID` không dùng được, vì tiến trình do trình quản lý dịch vụ của
  người dùng mở không có nó.
- **Giới hạn chung.** Thân tối đa 1 MiB; bên gửi có 2 giây cho cả thông điệp; tối đa 32 lần mở nằm chờ. Thông điệp sai bị bỏ mà không có câu trả lời.
- Chương trình khác của cùng người dùng vẫn gửi được nếu cố ý. Không chặn: nó cũng tự mở được ứng dụng với tham số bất kỳ.

### QĐ-4. `unsafe` trong một module thứ hai

ADR 0024 QĐ-3 đòi một ADR riêng cho mọi chỗ khác cần `unsafe`. Ở đây chỉ Windows cần, trong `platform/instance/windows/win32.rs`, và chỉ khi bật cờ
`single-instance`. Vì vậy tính năng là một Cargo feature tắt mặc định, dù không thêm gói nào: bản Windows không bật cờ vẫn `forbid(unsafe_code)`.

- Ba lớp canh của ADR 0024 giữ nguyên; `tools/check_boundaries.py` nay có danh sách hai module.
- Điều kiện S1, S2, S7, S9 của ADR 0024 áp cho tệp này. Handle nằm trong `OwnedHandle` hay `File`; đọc, ghi và mở ống dùng thư viện chuẩn.
- Ống đồng bộ, không dùng `OVERLAPPED`: hạn giờ khi đọc có được bằng cách hỏi `PeekNamedPipe` trước, nên không có bộ đệm nào phải sống qua một lời gọi.
- Linux và macOS không cần `unsafe`: `File::try_lock` của thư viện chuẩn và `geteuid` của `rustix`, gói đã có trong `Cargo.lock`.

### QĐ-5. Không chặn vòng lặp

Một luồng nghe; `attach` nhận `Proxy` để đánh thức vòng lặp bằng `Woken`, và `take` chỉ ghi một byte vào bộ đệm trống. `claim` thì có chờ, nên gọi trước khi
mở cửa sổ. Khi thả `Instance`, việc đánh thức luồng nghe là một lần nối vào chính nó.

## 3. Đã loại

- **D-Bus trên Linux:** engine đã nói được D-Bus cho khay, nhưng máy không có bus thì không dùng được, và macOS vẫn cần cách khác.
- **`WM_COPYDATA` tới cửa sổ của bản đầu:** cần cửa sổ đã mở, và chạy trên luồng giao diện.
- **Engine tự đưa cửa sổ lên:** chỉ ứng dụng biết lần mở đó có cần cửa sổ không. Trên Windows bản sau nhường quyền lên trước cho bản đầu
  (`AllowSetForegroundWindow`), để `WindowCommand::Raise` có tác dụng.

## 4. Mức đã kiểm

Test hai đầu trong một tiến trình và test hai tiến trình thật chạy trên Linux. Mã Windows mới qua clippy, mã macOS mới được biên dịch. CI chạy
test đó trên Windows và biên dịch mã macOS. Chưa thử với cửa sổ thật trên hệ nào.
