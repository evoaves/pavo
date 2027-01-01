# ADR 0024 — Icon khay hệ thống: engine tự viết phần nối, `unsafe` trong một module, API

> **Nói ngắn gọn**
> 1. Ứng dụng đặt được một icon ở khay hệ thống, có tooltip và một menu nhỏ, kể cả khi tiến trình không có cửa sổ.
> 2. **Engine tự viết phần khay.** Windows: gọi thẳng Win32 qua gói khai báo `windows-sys` của Microsoft. Linux: tự viết giao thức khay, giao
>    thức menu và (từ 1.3.0) phần D-Bus bên dưới. Bỏ `tray-icon`, `winmsg-executor`, `ksni`, rồi `zbus`.
> 3. Windows cần `unsafe`. Nó chỉ được nằm trong **một tệp**, trình biên dịch và CI cùng canh. Mọi nơi khác vẫn cấm.
> 4. Không còn ngoại lệ giấy phép Unlicense.
> 5. API công khai ở QĐ-6. Sau cờ `tray`, **tắt mặc định**.
> 6. Mã theo bản này đã có. Mới kiểm tay phần cơ bản trên Windows; **chưa chạy trên khay Linux thật** (`docs/CHECK-TRAY.md`).

- **Trạng thái:** Chấp nhận, API Experimental
- **Ngày:** 2026-12-27. **Sửa 2026-12-30** (bản 1.3.0): bỏ `zbus`, tự viết phần D-Bus mà khay cần (QĐ-2, QĐ-4, phương án 6)
- **Kiểm tay:** các bước W1–W15 và L1–L6 ở `docs/CHECK-TRAY.md`.
- **Thay bản đề xuất trước** của chính ADR này (dùng `tray-icon`, `winmsg-executor`, `ksni`), chưa từng được chấp nhận. Mã theo bản trước (dưới đây gọi là "bản dùng thư viện") không nằm trong repo này.
- **Liên quan:** ADR 0007 (giấy phép; văn bản không có trong repo này), ADR 0016 QĐ-9 (clipboard: đã loại cách tự viết Win32, và ghi rằng nới `unsafe` cần ADR
  riêng; đây là ADR đó, **chỉ cho khay**), ADR 0018 (web), ADR 0021 (trợ năng: cùng lý do không lộ kiểu của crate ngoài).
- "Đọc mã" là đọc đúng bản nêu tên, chưa chạy.

---

## 1. Bối cảnh

- Yêu cầu: icon có tooltip đổi được, bấm để mở ứng dụng, menu do ứng dụng định nghĩa, chạy trong tiến trình không có cửa sổ.
- Win32 đòi luồng tạo icon phải chạy vòng thông điệp. Khay trên Linux là giao thức StatusNotifierItem qua D-Bus, menu là giao thức `com.canonical.dbusmenu`;
  không cần cửa sổ.
- winit chỉ cho tạo một vòng lặp sự kiện trong đời tiến trình, nên khay không dùng chung vòng lặp với `platform::run` được.
- Bản dùng thư viện đã có đủ API, luồng khay, luật chữ và test. Hệ điều hành nằm sau trait nội bộ `Backend`, nên **chỉ phần nối phải viết lại**.
- Ba điểm yếu của bản dùng thư viện, đều là đọc mã:
  - `winmsg-executor` 0.3.2 một người bảo trì. Vòng thông điệp dừng sớm (`WM_QUIT`) thì `block_on` panic, và tác vụ dở có thể sống lâu hơn dữ liệu nó mượn.
  - `ksni` 0.4.0 bỏ qua lỗi gửi, nên mất D-Bus mà ứng dụng không biết; giấy phép Unlicense cần ngoại lệ.
  - Hàm nhận sự kiện của `tray-icon` và `muda` là toàn cục của tiến trình: ứng dụng dùng cùng bản có thể tranh sự kiện với engine.
- Ràng buộc: một workspace, một crate; API của hệ điều hành chỉ ở `platform`; kiểu của crate ngoài không lộ ra API công khai; `deny.toml` chỉ nhận giấy
  phép dễ dãi. `unsafe_code = "forbid"` cấp workspace (`Cargo.toml`) không cho `#[allow]` cục bộ, nên phải đổi (QĐ-3).

---

## 2. Quyết định

### QĐ-1 — Windows: gọi thẳng Win32 qua `windows-sys`

**Gói khai báo:** `windows-sys` 0.61, của Microsoft (kho `microsoft/windows-rs`), MIT OR Apache-2.0. Gói này chỉ có khai báo hàm, kiểu và hằng số.

- **Đã có trong `Cargo.lock`:** bản 0.61.2 (phát hành 2025-10-06), và **đã được biên dịch trên Windows** vì `arboard` (clipboard) dùng nó. Khai báo trực tiếp
  không thêm crate nào; chỉ bật thêm vài feature.
- Dùng 0.61, không dùng bản mới nhất 0.101: `arboard` 3.7.0 đòi dưới 0.62, nên 0.101 sẽ là thêm một bản nữa phải biên dịch trên Windows.
- `optional`, chỉ `cfg(windows)`, bật bằng cờ `tray`. Feature dự kiến: `Win32_Foundation`, `Win32_Graphics_Gdi`, `Win32_UI_Shell`,
  `Win32_UI_WindowsAndMessaging`, `Win32_UI_HiDpi`, có thể thêm `Win32_System_LibraryLoader`. Test đếm handle (`GetGuiResources`) cần thêm `Win32_System_Threading`.

**Hai tệp:**

| Tệp | Trách nhiệm | `unsafe` |
|---|---|---|
| `platform/tray/windows.rs` | Cài `Backend`: đổi trạng thái thành lời gọi, đổi cú bấm thành sự kiện | Cấm |
| `platform/tray/windows/win32.rs` | Bọc khoảng 20 hàm Win32 thành kiểu tự dọn (cửa sổ, icon, menu) và hàm **an toàn** | Chỗ duy nhất được phép |

**Cách chạy** (thiết kế, chưa chạy):

- Mỗi khay có một cửa sổ ẩn trên luồng của nó. Đó là cửa sổ cấp cao nhất, không phải loại chỉ nhận thông điệp: Windows báo Explorer khởi động lại
  (`TaskbarCreated`) bằng cách phát cho các cửa sổ cấp cao nhất.
- **Cửa sổ thuộc `block_on`, không thuộc `Backend`:** `block_on` tạo nó trước khi chạy `future` và huỷ nó sau khi `future` xong. `worker.rs` thả `Backend` mỗi lần dựng lại
  icon, nên thả `Backend` chỉ gỡ icon và menu. Không tạo được cửa sổ thì `create` trả `Unavailable`.
- **Vòng thông điệp tự viết:** `GetMessageW`, chuyển thông điệp, rồi chạy tiếp `future` của khay nếu có ai đánh thức. `future` nằm trên ngăn xếp của `block_on` và được
  mượn bình thường, nên không còn đường "tác vụ sống lâu hơn dữ liệu".
- **`WM_QUIT` không dừng khay:** vòng lặp bỏ qua nó và chạy tiếp; khay chỉ dừng khi `future` xong. Khi có test chứng minh thì bỏ lời cấm `PostQuitMessage`
  trong rustdoc của `Tray::new` và trong `docs/SDK.md`.
- **Đánh thức từ luồng khác:** `Waker` đặt dấu "cần chạy", rồi gửi một thông điệp riêng vào cửa sổ ẩn. Dấu "đã gửi" gộp nhiều lần thành một để không làm đầy hàng thông điệp.
  - `PostMessageW` thất bại thì **bỏ dấu "đã gửi"**, giữ dấu "cần chạy". Không bỏ thì mọi lần đánh thức sau bị gộp vào một thông điệp không tồn tại, và khay treo.
  - Vòng lặp xem dấu "cần chạy" trước **mỗi** lần chờ `GetMessageW`, vì vòng riêng của menu có thể đã lấy mất thông điệp. Chạy `future` thì xoá cả hai dấu trước.
- **Trạng thái của hàm xử lý cửa sổ nằm trong `thread_local`,** không phải con trỏ gửi kèm cửa sổ. Windows gọi hàm đó trên luồng đã tạo cửa sổ, và mỗi khay
  có luồng riêng. Cách này bỏ hẳn một nhóm `unsafe`, và không cần `SetWindowLongPtrW`, hàm mà `windows-sys` không khai cho Windows 32 bit.
- **Menu:** dựng bằng `CreatePopupMenu`, mở bằng `TrackPopupMenu` với `TPM_RETURNCMD`: lựa chọn là giá trị trả về, không đi qua hàng thông điệp. Gọi
  `SetForegroundWindow` trước và gửi `WM_NULL` sau, để bấm ra ngoài thì menu đóng. Toạ độ: xem phần DPI dưới đây.
- **Không còn hàm nhận sự kiện toàn cục:** hai khay, hay ứng dụng tự dùng `tray-icon`, không ảnh hưởng nhau.
- Giữ kiểu thông điệp chuột như `tray-icon` đang dùng, để luật bấm và nhấp đúp ở `tray/rules.rs` còn đúng.

**Cửa sổ bị đóng từ bên ngoài.** Chương trình khác gửi được `WM_CLOSE` tới cửa sổ cấp cao nhất, và cách xử lý mặc định (`DefWindowProcW`) là huỷ cửa sổ.

- Hàm xử lý **nuốt `WM_CLOSE`**: trả 0, không gọi `DefWindowProcW`. Khay chỉ đóng khi ứng dụng thả `Tray`.
- Cửa sổ vẫn bị huỷ ngoài ý engine (ví dụ mã của ứng dụng chạy trên luồng khay gọi `DestroyWindow`): khi nhận `WM_DESTROY`, hàm xử lý xoá số hiệu trong `Waker` và
  đánh dấu "mất cửa sổ". `block_on` xem dấu này trước mỗi lần chờ `GetMessageW`; thấy thì chạy `future` ngay, không chờ thông điệp nữa.
- `drive` thấy phần nối đã hỏng (hàm chờ mới của `Backend`, QĐ-2) và thử dựng lại. Không còn cửa sổ nên `create` trả `Unavailable`; ứng dụng nhận đúng một
  `Stopped { error }`, rồi `set_*` trả `Closed`. `GetMessageW` trả -1 cũng đi đường này: đánh dấu "mất cửa sổ" dù cửa sổ có thể vẫn còn, và `create` xem dấu đó. Engine không tự tạo cửa sổ mới.

**Explorer vắng mặt hoặc khởi động lại:**

- **`NIM_ADD` thất bại không phải lỗi**, kể cả lúc khởi động: ứng dụng có thể chạy trước Explorer. `Tray::new` vẫn thành công, engine nhớ "icon chưa có", chờ `TaskbarCreated` và tự thử lại (dưới đây).
- Khi icon chưa có, `set_*` (kể cả `set_menu`, từ 1.1.1) cập nhật trạng thái, rồi thử gỡ và thêm lại một lần. Vẫn không được thì chờ tiếp: `apply` trả `Ok`, không trả `Refused`.
- **`NIM_MODIFY` thất bại thì không gỡ icon** (đổi ở 1.1.1): thử `NIM_ADD` ngay một lần, phòng khi icon đã mất. Icon còn đó thì Windows từ chối lần thêm, nên không thành hai icon.
  Cả hai thất bại thì icon giữ hình cũ và engine tự thử lại. Bản 1.1.0 gỡ rồi mới thêm, nên Explorer bận là mất cả icon đang hiện.
- **Tự thử lại** (từ 1.1.1): Explorer chưa nhận trạng thái mới nhất thì thử lại sau 1, 2, 4, 8, 16 rồi 30 giây một lần, tới khi được. `set_*` thử ngay nhưng không dời giờ hẹn;
  `TaskbarCreated` thì tính lại từ 1 giây. Một luồng nhỏ ngủ rồi gọi `Waker`, không cần thêm `unsafe`. Thả `Tray` thì luồng đó thôi chờ, và không ai đợi nó.
- **Nhận `TaskbarCreated` thì gỡ icon cũ rồi mới thêm lại** từ trạng thái mới nhất, như `tray-icon`: thông điệp này có thể tới khi icon cũ vẫn còn. Hàm xử lý cửa sổ chỉ ghi
  nhận; việc gỡ và thêm chạy ngoài nó, nên menu đang mở thì đợi menu đóng.
- **Cho `TaskbarCreated` qua bộ lọc quyền** bằng `ChangeWindowMessageFilterEx(…, MSGFLT_ALLOW, …)` ngay sau khi tạo cửa sổ. Không có bước này, ứng dụng chạy quyền quản trị
  không nhận được thông điệp và mất icon. Chỉ mở đúng thông điệp này. Lời gọi thất bại thì khay vẫn chạy.
- Không có đường nào ở trên gửi `Stopped`, và **luật 10 giây ở QĐ-2 không áp cho Windows**. Nếu áp, ứng dụng đổi tooltip mỗi giây sẽ mất hẳn khay khi Explorer tắt vài giây (W10).
- `AvailabilityChanged` vẫn chỉ có trên Linux, như bản dùng thư viện.
- Explorer bận, không phải vắng mặt, thì không có `TaskbarCreated`: chỉ việc tự thử lại đưa icon trở về. Suy ra từ mã và kiểm bằng Explorer giả; **chưa tái hiện được với Explorer thật**.

**DPI.** Tiến trình nền không có cửa sổ thường chưa khai hỗ trợ DPI; khi đó Windows có thể phóng to menu thành mờ ở 150 % hay 200 %.

- **Chế độ DPI đặt cho riêng luồng khay:** gọi `SetThreadDpiAwarenessContext` với `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2` trước khi tạo cửa sổ ẩn. Không đổi chế độ của cả
  tiến trình: đó là quyền của ứng dụng. Windows từ chối thì dùng chế độ sẵn có của tiến trình và chạy tiếp.
- Hàm này có từ Windows 10 bản 1607, chế độ V2 từ bản 1703. Bật cờ `tray` thì cần ít nhất bản 1607.
- Hàm gọi lại của ứng dụng chạy trên luồng này nên cũng ở chế độ đó. Rustdoc phải ghi.
- **Icon:** đưa nguyên ảnh của ứng dụng (16 đến 256 điểm ảnh), để Explorer thu nhỏ, như bản dùng thư viện. Engine không tự đổi cỡ, nên không phải dựng lại icon khi tỷ lệ màn hình đổi.
  Tài liệu khuyên dùng ảnh từ 32 điểm ảnh. Kiểm tay cho thấy không đủ nét thì phải sửa điểm này.
- **Menu:** mở ở góc trên trái của icon, lấy từ `Shell_NotifyIconGetRect`; không lấy được thì ở con trỏ chuột (`GetCursorPos`). Cả hai là pixel vật lý nhờ chế độ trên, đưa thẳng cho
  `TrackPopupMenu`, không nhân chia tỷ lệ. Canh `TPM_LEFTALIGN | TPM_BOTTOMALIGN`, như `tray-icon`.

**Kiểm tay phải thêm** (W13, W14, W15):

- W5 ở 150 % và 200 %, trong tiến trình không cửa sổ và không khai DPI: chữ trong menu nét, menu nằm cạnh icon. Có hai màn hình khác tỷ lệ thì thử cả hai;
- W10 với ứng dụng chạy quyền quản trị;
- chạy ứng dụng khi Explorer đang tắt, rồi mở Explorer: icon hiện ra.

### QĐ-2 — Linux: tự viết StatusNotifierItem, dbusmenu và phần D-Bus bên dưới

**Gói:** không gói nào. Bản 1.1.0 tới 1.2.0 dùng `zbus` 6 (MIT); từ 1.3.0 không còn, kể cả trong test. Phần này **không cần `unsafe`**.

**Bốn tệp:**

| Tệp | Trách nhiệm |
|---|---|
| `platform/tray/linux.rs` | Cài `Backend`; luồng đọc; đăng ký và theo dõi khay của desktop |
| `platform/tray/linux/objects.rs` | Trả lời desktop: icon, menu, `Properties`, `Introspectable`, `Peer` |
| `platform/tray/linux/bus.rs` | Tìm địa chỉ của bus, xác thực, gửi |
| `platform/tray/linux/wire.rs` | Đọc và ghi kiểu dữ liệu, thông điệp |

Từ 2027-01-01 `platform/mod.rs` khai báo `bus.rs` và `wire.rs`, vì hộp thoại chọn tệp cũng dùng chúng (ADR 0031 QĐ-2).

**Dữ liệu từ bus là không tin cậy.** Tiến trình nào cùng phiên cũng gửi tới khay được. Đây là loại lỗi đã gặp ở `zbus` (RUSTSEC-2026-0740). Luật:

- Thân dài nhất được đọc vào bộ nhớ là 1 MiB, phần trường của header là 64 KiB, và độ dài được kiểm **trước** khi cấp phát. Dài hơn thì đọc bỏ từng khúc; lời gọi có header đúng
  thì nhận lỗi `LimitsExceeded`.
- Chữ ký tối đa 32 tầng mảng và 32 tầng cấu trúc, một giá trị tối đa 64 tầng kể cả variant. Đệ quy dừng ở các trần đó.
- Kiểm UTF-8, NUL, đường dẫn, tên, chữ ký, giá trị boolean, phần đệm bằng 0, và mảng kết thúc đúng ở cuối một phần tử.
- Thông điệp sai mà còn biết chỗ kết thúc thì **bỏ qua**, kết nối vẫn sống; loại, cờ và trường chưa biết cũng vậy. Chỉ bỏ kết nối khi không còn biết thông điệp kết thúc ở đâu (thứ tự
  byte hay số phiên bản lạ, dài hơn trần của giao thức).
- Trả lời xong một lời gọi mới đọc lời gọi sau, nên gửi dồn dập không làm đầy bộ nhớ bằng câu trả lời. Một câu trả lời dài tối đa 64 MiB.
- Hàng chờ có trần: 64 cú bấm chưa giao cho ứng dụng, 1024 tin chờ luồng khay. Quá thì bỏ. Token Wayland dài tối đa 4096 byte.

**Kết nối:**

- Địa chỉ là `DBUS_SESSION_BUS_ADDRESS`, có thể gồm nhiều địa chỉ cách nhau bằng `;`, thử lần lượt. Không có biến này thì là `$XDG_RUNTIME_DIR/bus`, rồi `/run/user/<mã người dùng>/bus`. Chỉ
  nối tới socket Unix (`path` và `abstract`).
- Xác thực `EXTERNAL` với danh tính rỗng: bus tự hỏi hệ điều hành ta là ai. Không phải gọi `geteuid`, nên không cần `unsafe`.
- Một luồng đọc mọi thông điệp và trả lời ngay. Gửi thì từ luồng nào cũng được, sau một khoá.
- Lúc kết nối, bus có 10 giây để trả lời mỗi lần đọc. Mỗi lần gửi có 5 giây; bus không đọc thì kết nối coi như mất, nên không luồng nào kẹt lại.

**Khác bản dùng `zbus`:** lời gọi có cờ `NO_REPLY_EXPECTED` mà sai thì không nhận lỗi (`zbus` vẫn gửi); lời gọi thiếu đường dẫn hay tên hàm bị bỏ qua thay vì nhận lỗi (bus không
chuyển loại này); lời gọi dài hơn 1 MiB bị từ chối; không nối qua `tcp:`; lời của lỗi `InvalidArgs` khác chữ. Tên lỗi, XML mô tả, thuộc tính và tín hiệu giữ nguyên, ghi lại từ
bản cũ thành test; riêng XML nay nói đúng rằng khay không phát `PropertiesChanged`.

**Nguồn đối chiếu:** lúc viết, luật lấy từ mã `zbus` 6.9. Sau đó một lượt soát riêng đã đối chiếu với đặc tả D-Bus. Ai sửa `wire.rs` thì nên đọc lại đặc tả.

**Người chấm của test là phần mềm của người khác,** vì bộ đọc và bộ ghi cùng sai một kiểu thì tự chúng không thấy:

- `dbus-daemon` nhận cùng các byte hỏng như bộ đọc của khay (`tests/tray_dbus_wire.rs`), và hai bên phải cùng phán quyết;
- `busctl` (sd-bus), `gdbus` (GLib) và `dbus-send` (libdbus) gọi khay; `busctl monitor` và `dbus-monitor` nghe. Thiếu công cụ thì test đỏ;
- khay chỉ được khác `dbus-daemon` ở bốn chỗ, đều theo lời đặc tả: bỏ qua loại thông điệp lạ, bỏ qua trường mã 10 (mã riêng của `dbus-daemon`), từ chối kiểu `h` khi không có tệp gửi
  kèm, và đòi tên riêng có dấu chấm.

**Engine viết:**

- giao diện `org.kde.StatusNotifierItem`: thuộc tính, `Activate`, `ProvideXdgActivationToken`, các tín hiệu báo đổi;
- giao diện `com.canonical.dbusmenu`: đọc cây menu và thuộc tính, `Event`, `EventGroup`, `AboutToShow`, `AboutToShowGroup`, hai tín hiệu báo đổi. Menu chỉ có một tầng;
- đăng ký với `org.kde.StatusNotifierWatcher`, theo dõi khay biến mất và trở lại, giữ cách làm riêng cho Flatpak và Snap;
- theo dõi cả **nơi hiển thị (host)**: có watcher mà không có host thì icon vẫn không hiện. Đọc `IsStatusNotifierHostRegistered` sau mỗi lần đăng ký, và nghe hai tín hiệu
  `StatusNotifierHostRegistered`, `StatusNotifierHostUnregistered`, như `ksni`. Ứng dụng nhận `available: true` chỉ khi có cả hai; thiếu một là `false`.

Desktop giả trong `tray_dbus.rs` của bản dùng thư viện luôn trả lời "có host", nên bỏ sót phần này thì test vẫn xanh. Phải thêm ca: có watcher mà không có host, host xuất hiện, host biến mất.

**Luật phải giữ từ bản cũ:**

- **Mã số của mục menu không dùng lại** khi menu đổi. Desktop có thể gửi cú bấm của menu cũ; nó phải bị bỏ, không được trúng mục khác.
- Token Wayland tới ngay trước cú bấm. `ksni` chờ nó tối đa 20 ms và bỏ token cũ hơn 1 giây; ta giữ hai số này.

**Phát hiện mất D-Bus:**

- Kết nối là của engine: luồng đọc gặp cuối dữ liệu hay lỗi thì đánh dấu và đánh thức luồng khay.
- Mất kết nối thì đi đúng đường đã có trong `worker.rs`: gỡ, dựng lại **một lần** từ trạng thái mới nhất. Không được thì ứng dụng nhận `Stopped { error }`, rồi
  `set_*` trả `Closed`. Lỗi gửi cũng tính là mất, không bỏ qua nữa.
- Dựng lại được mà mất lần nữa trong 10 giây (số đề xuất) thì dừng luôn, để không lặp mãi. Luật này **chỉ cho mất D-Bus**: không tính lần dựng lại vì một cập nhật bị từ
  chối, và không áp cho Windows (QĐ-1).
- Cần thêm vào `Backend` một hàm chờ "phần nối đã hỏng", mặc định không bao giờ xong. `drive` chờ nó cùng lúc với việc kế tiếp. Windows dùng nó cho "mất cửa sổ" (QĐ-1).
- **Giới hạn:** chỉ biết khi đầu kia đóng hoặc lỗi đường truyền. Bus treo mà không đóng thì chỉ lộ ra lúc kết nối, hoặc khi khay gửi mà bộ đệm đã đầy (5 giây).
- Phải có test: chạy một bus riêng, tắt nó khi khay đang chạy, đòi đúng một `Stopped`.

### QĐ-3 — `unsafe` chỉ trong một module

| | **(A) Crate riêng trong workspace** | **(B) `deny` cho cả crate, cho phép đúng một module** |
|---|---|---|
| Ai giữ ranh giới | Trình biên dịch: engine vẫn `forbid` | Trình biên dịch cho mọi bản không phải Windows + `tray`; script CI cho phần còn lại |
| "Một workspace, một crate" | Phá. `check_crate_dag` trong `tools/check_boundaries.py` báo lỗi mọi crate `pavo-*` khác engine, và mọi phụ thuộc `pavo-*` | Giữ |
| API của hệ điều hành chỉ ở `platform` | Nằm ngoài `platform`, ngoài phạm vi quét của script; phải mở rộng | Giữ nguyên |
| Bề mặt | Thêm một API công khai giữa hai crate, thêm một crate khi phát hành | Không có gì lộ ra |
| Điểm yếu | Nhiều luật phải đổi cho khoảng 400 dòng | `deny` cho phép `#[allow]` ở chỗ khác, nên phải có script canh |

**Chọn (B).** Nó giữ luật một crate và cổng `platform`. Điểm yếu bù bằng ba lớp:

1. **`Cargo.toml` gốc:** `unsafe_code` từ `"forbid"` thành `"deny"`.
2. **`lib.rs`:** `#![cfg_attr(not(all(windows, feature = "tray")), forbid(unsafe_code))]`. Mọi bản Linux, web, di động, và Windows không bật cờ vẫn bị **cấm tuyệt đối**;
   `#[allow]` ở đó là lỗi biên dịch. Đã thử tổ hợp này trên một tệp nhỏ với rustc 1.96: đúng như vậy.
   Dòng này chỉ phủ thư viện; `tests` và `examples` là crate riêng nên dựa vào lớp 1 và 3.
3. **`tools/check_boundaries.py`:** quét **mọi tệp `.rs` của crate** (bỏ comment và chuỗi), gồm cả `build.rs` và `benches` nếu sau này có. Từ khoá `unsafe` chỉ được có trong
   `platform/tray/windows/win32.rs`, và `allow(unsafe_code)` được có **tối đa một lần**, ở câu khai báo module đó (bước 1 ở mục 4 chưa có lần nào). Script cũng kiểm cấu hình
   của lớp 1 và 2 còn nguyên: `unsafe_code = "deny"` ở `Cargo.toml` gốc, `[lints] workspace = true` ở crate, và dòng `forbid` ở `lib.rs`. Có test cho cả trường hợp vi phạm.

Cùng script đó: thêm `zbus` vào danh sách API hệ điều hành (`windows_sys` đã có sẵn), và thêm `windows_sys`, `zbus` vào phép kiểm kiểu lộ ra API. Bốn tên cũ chỉ bỏ khỏi
script khi crate đó thật sự bị gỡ: `tray_icon`, `muda`, `winmsg_executor` ở bước 2, `ksni` ở bước 3.

**Quyền này chỉ cho khay.** Chỗ khác muốn `unsafe` (clipboard, khung cửa sổ, bộ đếm cấp phát) phải có ADR riêng. Đã có: ADR 0027, 0029 và 0030. Từ ADR 0030, lớp 2 là
`#![cfg_attr(not(windows), forbid(unsafe_code))]`, vì clipboard có trong mọi bản Windows. Từ ADR 0031 QĐ-3 (2027-01-02), bản Linux có cờ `file-dialog` cũng ở mức `deny`, cho một module.
[ADR 0027](0027-single-instance.md) là ADR như vậy: một module thứ hai, sau cờ `single-instance`.

**Điều kiện an toàn của `win32.rs`:**

| # | Điều kiện |
|---|---|
| S1 | Mỗi khối `unsafe` chỉ một lời gọi, có `// SAFETY:` nêu vì sao **từng** điều kiện của hàm đó đúng. Bật `clippy::undocumented_unsafe_blocks` và `clippy::multiple_unsafe_ops_per_block` ở mức `deny` |
| S2 | Hàm mà `windows.rs` gọi đều an toàn: gọi sai không gây lỗi bộ nhớ. Không đưa handle hay con trỏ ra ngoài module |
| S3 | Cửa sổ, icon, menu là kiểu tự dọn, một chủ, không `Clone`, không `Send`: tạo, dùng và huỷ trên luồng khay. Không có `unsafe impl Send` hay `Sync` |
| S4 | Thứ duy nhất đi sang luồng khác là số hiệu cửa sổ trong `Waker`, sau một khoá. Gửi thông điệp cũng dưới khoá đó. Xoá số hiệu dưới khoá rồi nhả khoá **trước** khi huỷ cửa sổ; cửa sổ bị huỷ ngoài ý engine thì xoá ngay khi nhận `WM_DESTROY`. Nhờ vậy không gửi nhầm vào cửa sổ khác dùng lại số đó |
| S5 | Windows gọi lại hàm xử lý ngay trong lúc ta đang gọi nó (lồng nhau), rõ nhất khi menu mở. Vì vậy không giữ khoá, `RefCell` hay `&mut` nào mà hàm xử lý cũng dùng khi gọi Win32. Ngoại lệ duy nhất: `PostMessageW` trong `Waker` (S4), vì nó chỉ xếp thông điệp vào hàng rồi trả về, không gọi hàm xử lý cửa sổ |
| S6 | Hàm xử lý cửa sổ không được panic ra ngoài: bọc `catch_unwind`. Hàm của ứng dụng không bao giờ chạy trong đó |
| S7 | Chuỗi là UTF-16 có số 0 ở cuối và sống hết lời gọi; tooltip chép vào ô 128 đơn vị có kiểm biên |
| S8 | Kích thước điểm ảnh được kiểm trước khi đưa con trỏ cho `CreateIcon` |
| S9 | Xét mọi giá trị trả về, và ghi rõ thất bại thì làm gì; không phải thất bại nào cũng là lỗi trả cho ứng dụng. `GetMessageW` trả -1 là lỗi, không phải "tiếp tục". `Shell_NotifyIconW` thất bại là "chưa có Explorer": chờ, không trả `Unavailable` (QĐ-1). `PostMessageW` thất bại thì bỏ dấu "đã gửi" |

**Cách kiểm:** test trên Windows ở CI (tạo và huỷ nhiều lần, hai khay, đánh thức từ nhiều luồng lúc đang đóng, `WM_QUIT` giữa chừng, đếm handle GDI và USER
trước và sau), rồi kiểm tay. Bắt buộc có thêm:

- gửi `WM_CLOSE` vào cửa sổ ẩn: khay vẫn chạy, `set_*` và đánh thức vẫn tới;
- huỷ cửa sổ từ chính luồng khay: đúng một `Stopped`, `set_*` trả `Closed`, thả `Tray` không treo;
- gửi thông điệp đánh thức thất bại một lần: lần đánh thức sau vẫn tới;
- `NIM_ADD` và `NIM_MODIFY` thất bại (giả lập): `Tray::new` và `set_*` vẫn `Ok`, không có `Stopped`; `TaskbarCreated` tới thì gỡ rồi thêm, đúng trạng thái mới nhất;
- cùng hai lỗi đó mà không có `TaskbarCreated`: icon và tooltip tự tới sau khi Explorer hết bận, icon đang hiện không bị gỡ, và thả `Tray` lúc đang chờ thì trả về ngay;
- dựng lại icon không huỷ cửa sổ; luồng khay ở đúng chế độ DPI.

Lời gọi Win32 mà test cần (gửi `WM_QUIT` và `WM_CLOSE`, huỷ cửa sổ, đếm handle) cũng nằm trong `win32.rs`, dưới `cfg(test)`. Miri không chạy được Win32, nên không thay được các bước này.

**Soát riêng:** `win32.rs` có một lượt soát chỉ cho nó, bởi người không viết nó, đối chiếu từng khối với S1–S9 và tài liệu Microsoft. Thay đổi nào sửa tệp này về sau cũng vậy.
Kết quả soát được ghi lại.

### QĐ-4 — Giấy phép và phụ thuộc

Bỏ `{ name = "ksni", allow = ["Unlicense"] }` khỏi `deny.toml`. pavo-ui và pavo-sdk cũng không cần thêm ngoại lệ.

| Bật cờ `tray` thì phải biên dịch thêm | Bản dùng thư viện | Theo ADR này |
|---|---|---|
| Windows | 6 crate | **0** |
| Linux | 25 crate | **0** từ 1.3.0 (có `zbus`: 18) |

Cột đầu đếm bằng `cargo tree` trên bản dùng thư viện.

Bốn điểm dưới đây viết cho lúc còn `zbus`. Từ 1.3.0 chúng chỉ còn là ghi chép:

- **Crate còn mới:** `zbus` và `zbus_macros` 6.8.0 ra ngày 2026-12-19, `zocket` 0.2.1 ngày 2026-12-11. Chúng cùng `async-trait` 0.1.92 đã được **hạ có chủ đích** từ các
  bản ra ngày 2026-12-26: đừng nâng lại chỉ vì có bản mới hơn.
- OSV không có cảnh báo nào cho `windows-sys` 0.61.2 và các crate mới còn lại (tra 2026-12-27). Với bản mới vài ngày, điều đó chưa nói lên nhiều.
- `zbus`, `zbus_macros`, `zocket`, `zruntime` cùng một người bảo trì chính. Tới 1.2.0 đây là phụ thuộc bên thứ ba lớn nhất của khay.
- `zbus_macros` và `async-trait` là macro thủ tục: mã của chúng chạy trên máy biên dịch.
- `Cargo.lock` của engine không bảo vệ ứng dụng dùng engine: mỗi ứng dụng phải tự ghim.
- Trước khi công bố bản có cờ `tray`: chạy lại `cargo deny check`, và xem các bản này có bị rút hay có bản vá không.

### QĐ-5 — Cờ `tray`, tắt mặc định

- `windows-sys` (phần khai báo trực tiếp) là `optional`, chỉ bật bằng cờ `tray`, chỉ trên Windows. Trên Linux cờ này không kéo gói nào.
- Cờ tắt thì không có `platform::tray`. Cờ bật thì có trên **mọi** nền tảng, để mã ứng dụng không phải viết `cfg`; nền không hỗ trợ trả `Unsupported`.
- CI biên dịch và test cả hai cách.

### QĐ-6 — API công khai giữ nguyên như bản dùng thư viện, mức Experimental

```rust
// pavo_engine::platform::tray

#[non_exhaustive]
pub struct TrayConfig { pub id: String, pub icon: DecodedImage, pub tooltip: String, pub menu: TrayMenu }
// new(id, icon), with_tooltip(text), with_menu(menu)

pub struct TrayMenu { /* riêng */ }
// new(), item(id, label), check_item(id, label, checked), disabled_item(label), separator()

#[non_exhaustive]
pub enum TrayEvent {
    #[non_exhaustive] Activated { activation_token: Option<String> },
    #[non_exhaustive] MenuItem { id: String, activation_token: Option<String> },
    #[non_exhaustive] AvailabilityChanged { available: bool },
    #[non_exhaustive] Stopped { error: TrayError },
}

pub struct Tray { /* riêng */ }        // Send + Sync; thả ra là gỡ icon
impl Tray {
    pub fn new(config: TrayConfig, on_event: impl FnMut(TrayEvent) + Send + 'static) -> Result<Self, TrayError>;
    pub fn set_tooltip(&self, text: impl Into<String>) -> Result<(), TrayError>;
    pub fn set_icon(&self, icon: DecodedImage) -> Result<(), TrayError>;
    pub fn set_menu(&self, menu: TrayMenu) -> Result<(), TrayError>;
}

#[non_exhaustive]
pub enum TrayError { InvalidConfig(String), Unsupported, Unavailable(String), Closed }
```

- **Hàm gọi lại, không phải biến thể `PlatformEvent`:** khay phải dùng được khi không có vòng lặp cửa sổ. Tiến trình có cửa sổ thì gửi vào kênh rồi gọi
  `Proxy::wake`.
- Hàm gọi lại chạy trên luồng của khay, từng sự kiện một, ngoài hàm xử lý của hệ điều hành, không giữ khoá nào. Gọi `set_*` hay thả `Tray` trong đó là
  hợp lệ. Nó panic thì icon được gỡ và `set_*` trả `Closed`; phần còn lại của tiến trình chạy tiếp. Ứng dụng biên dịch với `panic = "abort"` thì cả tiến
  trình dừng, như mọi panic khác.
- Sai cấu hình trả `InvalidConfig` như nhau trên mọi nền tảng, trước khi tạo luồng. Icon theo luật của `WindowConfig::with_icon`, mã theo luật của
  `WindowConfig::with_app_id`.
- Dấu chọn trong menu do ứng dụng giữ: bấm vào không tự đổi dấu.
- Kiểu của `windows-sys` không lộ ra API; `tools/check_boundaries.py` kiểm, và vẫn canh cả `zbus`.
- `pavo_engine::Error`, `Context`, `PlatformEvent` không đổi.
- Chữ ký không đổi, **rustdoc đổi:** bỏ các giới hạn không còn (hàm nhận sự kiện toàn cục, mất D-Bus không báo, cấm `PostQuitMessage`, phải khai DPI trong manifest),
  và ghi thêm `Stopped` khi mất D-Bus hay mất cửa sổ ẩn. `docs/SDK.md` sửa theo.

### QĐ-7 — Một luồng, một trạng thái mong muốn (như bản dùng thư viện)

- `Tray::new` tạo một luồng nền sở hữu icon. `set_*` chỉ ghi trạng thái mong muốn rồi đánh thức luồng; đổi nhiều lần liền nhau thì áp giá trị cuối.
- Trên Windows engine tự mở menu. Lời gọi đó chỉ trả về khi menu đóng, nên menu đang mở không bao giờ bị thay.
- Hệ điều hành từ chối một lần cập nhật thì engine dựng lại icon từ trạng thái mới nhất, một lần. Không dựng lại được thì ứng dụng nhận
  `Stopped { error }`, là sự kiện cuối cùng, và `set_*` trả `Closed`. Explorer vắng mặt không tính là từ chối (QĐ-1).
- Thả `Tray` chờ luồng tối đa 1 giây; thả từ chính luồng khay thì không chờ.
- Trên Linux có thêm một luồng đọc để trả lời desktop, nên desktop vẫn đọc được icon và menu khi hàm của ứng dụng đang chạy.

### QĐ-8 — Ngoài phạm vi

- ~~Ẩn cửa sổ xuống khay trong cùng tiến trình.~~ Đã có, xem QĐ-9.
- **macOS:** khay phải nằm ở luồng chính, trái với QĐ-7. `Tray::new` trả `Unsupported`, như web, Android và iOS.
- ~~Thông báo nổi.~~ Đã có, sau cờ riêng: [ADR 0028](0028-notifications.md). Nó thêm vài hàm vào `win32.rs`, theo cùng S1–S9.
- Menu con, icon trong menu, icon theo nền sáng/tối, icon nhấp nháy.

### QĐ-9 — Ẩn cửa sổ xuống khay, và biết chắc icon có đang hiện (thêm 2026-12-31)

- **`WindowCommand::Hide`** ẩn cửa sổ, `Raise` hiện lại. Chỉ nơi hệ thống ẩn được (`Context::can_hide_window`): Windows, macOS, X11. Wayland không có cách
  ẩn cửa sổ (winit bỏ qua lời gọi), nên lệnh bị bỏ qua thay vì giả vờ đã ẩn.
- **`TrayEvent::IconChanged { shown }`**, phải bật bằng `TrayConfig::with_icon_events`. `AvailabilityChanged` không đủ: chỉ có trên Linux, và im lặng khi mọi
  thứ ổn, nên ứng dụng không phân biệt được "có khay" với "chưa biết". Phải bật thì ứng dụng cũ không nhận sự kiện lạ.
- Windows: Explorer từ chối icon khoảng 3 giây mới tính là mất. Ngắn hơn thì cửa sổ nhảy ra mỗi lần Explorer bận.
- **Engine không tự mở lại cửa sổ khi icon mất**: khay và cửa sổ là hai phần độc lập, và khay chạy cả khi không có cửa sổ. `pavo-ui` nối hai phần
  (`sdk/docs/TRAY-DESIGN.md`).
- Còn hở: Explorer tắt mà không có gì đổi icon thì Windows không báo ai.

---

## 3. Các phương án

| Phương án | Được | Mất | Kết luận |
|---|---|---|---|
| **1. Tự viết: Win32 qua `windows-sys`, giao thức khay (tới 1.2.0 trên `zbus`)** | Bỏ ba thư viện khay và ngoại lệ giấy phép; sửa được lỗi `WM_QUIT` và việc mất D-Bus; Windows không thêm crate | Engine có `unsafe`; tự bảo trì hai phần nối | **Chọn** |
| 2. Giữ thư viện | Mã đã có; `tray-icon` có nhiều người dùng, đã gặp nhiều tình huống thật | Các điểm yếu ở mục 1 | Không chọn. Là **đường lùi** |
| 3. Chỉ thay `winmsg-executor`, giữ `tray-icon` | Ít mã hơn | Vẫn cần `unsafe` cho vòng thông điệp, vẫn còn hàm toàn cục | Không chọn: trả giá nới luật mà chỉ được một phần |
| 4. Gói `windows` thay cho `windows-sys` | Cũng của Microsoft, kiểu dễ dùng hơn, đã có trong lock qua `wgpu` | Hàm Win32 vẫn là `unsafe`; phải bật thêm feature của một gói lớn hơn | Không chọn: không bớt được `unsafe` |
| 5. Tự khai báo hàm Win32 | Không cần gói nào | Tự chép chữ ký và bố cục cấu trúc; sai một trường là lỗi bộ nhớ | Không chọn: `windows-sys` đã có sẵn |
| 6. **Tự viết cả giao thức D-Bus** | Bỏ `zbus` và các gói nó kéo | Xem dưới | Lúc đầu không chọn; **chọn từ 1.3.0** |

**Vì sao lúc đầu không tự viết D-Bus:**

- Nó lớn hơn hẳn phần khay: kết nối socket, xác thực, mã hoá kiểu dữ liệu, ghép lời gọi với trả lời, tên, tín hiệu, đọc và ghi đồng thời.
- Nó đọc dữ liệu từ tiến trình khác. Lỗi ở đây dễ thành treo, sập hoặc lỗ hổng, và ta phải tự theo dõi.
- Lợi ích nhỏ: `zbus` là MIT, được dùng rộng rãi, còn bảo trì, và chỉ được biên dịch trên Linux khi bật cờ.
- Phần Linux nằm sau `Backend`, nên sau này vẫn thay được `zbus` mà không đổi API.

**Vì sao đổi (2026-12-30):** chủ dự án quyết định. RUSTSEC-2026-0740 cho thấy rủi ro "đọc dữ liệu của tiến trình khác" vẫn có khi dùng thư viện, chỉ khác là ta không sửa được. Khay chỉ
cần một phần nhỏ của D-Bus: một kết nối, không mô tả tệp, không máy chủ, khoảng mười kiểu thân. Cái giá là ta tự theo dõi lỗi của phần này; các trần ở QĐ-2 và test phá hoại là để giữ nó nhỏ.

---

## 4. Các bước thực hiện

Chia ba bước, mỗi bước soát được riêng:

1. **Cổng trước:** đổi `forbid` thành `deny`, thêm ba lớp canh ở QĐ-3 và test của chúng. Lúc này chưa có dòng `unsafe` nào, và bốn tên crate cũ vẫn ở trong script.
2. **Windows:** `win32.rs`, `windows.rs`, test, soát riêng, kiểm tay, gồm các bước thêm ở QĐ-1. Gỡ `tray-icon`, `muda`, `winmsg-executor` khỏi manifest và script.
3. **Linux:** `linux.rs`, mất D-Bus, test, kiểm tay. Gỡ `ksni` khỏi manifest và script, cùng ngoại lệ giấy phép.

Bước 2 và 3 độc lập nhau. `CONTRIBUTING.md` mục 3 đổi cùng bước 1.

---

## 5. Hệ quả và rủi ro

| Rủi ro | Mức | Cách giảm |
|---|---|---|
| **Chưa kiểm đủ trên khay thật.** CI Windows chỉ chứng minh lời gọi thành công, CI Linux chỉ có desktop giả. Mới kiểm tay phần cơ bản trên Windows | **Cao** | Làm nốt các bước còn nợ ở `docs/CHECK-TRAY.md`. Kết quả có thể buộc sửa ADR này |
| Lỗi trong phần D-Bus tự viết: treo, sập, hiểu sai desktop | Trung bình | Trần và luật ở QĐ-2, test phá hoại so với `dbus-daemon` thật, bus giả gửi byte hỏng, gọi khay bằng `busctl`, `gdbus`, `dbus-send` |
| Lỗi bộ nhớ trong `win32.rs` | Trung bình | S1–S9, một tệp nhỏ, soát riêng |
| Mất các mẹo mà thư viện đã tích luỹ. Ví dụ `ksni` gửi hai lần một tín hiệu vì lỗi của thư viện menu bên KDE | Trung bình | Đọc lại mã `tray-icon` và `ksni` khi viết, lập danh sách mẹo và ghi rõ giữ hay bỏ cái nào. Mẹo vừa nêu là cho menu con, bản này không có |
| Desktop Linux khác nhau về cách bấm và đọc menu | Trung bình | Giữ `tray_dbus.rs` xanh, kiểm tay KDE và GNOME |
| Nới `forbid` mở đường cho `unsafe` ở chỗ khác | Thấp | Ba lớp canh ở QĐ-3 |
| Tự bảo trì khi Windows hay desktop đổi | Thấp, lâu dài | Phần nối nhỏ; còn đường lùi (phương án 2) |

- **GNOME không có khay sẵn.** Ứng dụng nhận `AvailabilityChanged { available: false }` và không được coi khay là đường duy nhất để mở lại giao diện.
- **Windows có thể để lại icon chết** khi tiến trình bị giết, tới khi rê chuột qua.
- Test khay trên Linux cần các công cụ D-Bus của hệ thống (`engine/CONTRIBUTING.md`).
- Công cụ đếm `unsafe` chạy trên ứng dụng sẽ thấy engine không còn là 0.
- API Experimental: từ 1.0, thay đổi không tương thích chờ bản 2.0.

**Chưa kiểm:**

- với Explorer thật: khởi động lại, vắng mặt lúc mở ứng dụng, bộ lọc quyền; menu ở 150 % và 200 %; bàn phím trên icon;
- mọi thứ trên KDE và GNOME thật;
- máy Windows của CI có Explorer hay không.

**Trả lời khi viết mã:**

- Tắt bus thật thì khay biết ngay sau khi `dbus-daemon` thoát.
- `WM_DESTROY` có thể tới ngay bên trong `GetMessageW`, và lời gọi đó không trả về khi hàng thông điệp trống. Vì vậy hàm xử lý gửi thêm `WM_NULL` cho luồng khay.

## 6. Còn mở

- Phát hiện Explorer tắt trong lúc cửa sổ đang ẩn (QĐ-9): chưa làm.
