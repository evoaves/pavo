# ADR 0018 — Web platform: Pavo Engine và Pavo UI chạy trên trình duyệt (WASM + WebGPU)

- **Trạng thái:** Chấp nhận (2026-12-14)
- **Phạm vi duyệt:** hướng đi và QĐ-1..QĐ-13; gói việc từ E-W0 theo mục 4, xếp **sau** chuỗi E-D*/U-R* và không chặn Production desktop. Job CI wasm32, smoke test trình duyệt và phụ thuộc mới được quyết riêng khi gói việc tương ứng mở (mục 5).
- **Quyết định nền (2026-12-14):** (1) WASM + WebGPU; (2) dùng chung Pavo Engine và Pavo UI; (3) không tách repo `pavo-web`; (4) web chạy một luồng ban đầu; (5) chưa hỗ trợ WebGL ở giai đoạn đầu; (6) Gallery chạy component native qua WASM; (7) Web không chặn Production desktop tháng 12.
- **Ngày:** 2026-12-14
- **Phạm vi:**
  - Quyết định kiến trúc để `pavo-engine` và `pavo-ui` biên dịch sang `wasm32-unknown-unknown` và chạy trên WebGPU, dùng cho Gallery trực tiếp, playground, trình soạn chủ đề và sau này là ứng dụng web.
  - Quy tắc "sẵn sàng cho web" áp cho mã mới ngay từ bây giờ để không tạo thêm nợ.
  - **Ngoài phạm vi:** website tài liệu (HTML, giữ SEO và truy cập), cầu nối accessibility DOM, hỗ trợ WebGL làm đường lùi, thread thật trên web.
- **Nguồn đo:** hai lần `cargo check -p pavo-engine --target wasm32-unknown-unknown` (2026-12-14), và đọc mã (ghi `tệp:dòng`). Mọi chỗ ghi "đọc mã" là **chưa chạy**.
- **Ràng buộc:** Web **không** là điều kiện của bản Production desktop tháng 12; không tách repo `pavo-web`; không viết lại Pavo UI bằng JS; không egui/Tauri/WebView/JS runtime trong sản phẩm (mã Rust biên dịch sang WASM là mã của Pavo, không phải runtime JS).

---

## 1. Bối cảnh — hiện trạng đo được

### 1.1 Kết quả biên dịch thử (đo)

| Lần | Thay đổi | Kết quả |
|---|---|---|
| 1 | Không sửa gì | **Thất bại ở `arboard`** (8 lỗi E0433/E0425: crate clipboard không có nền tảng wasm). Cargo dừng ở phụ thuộc, nên chưa thấy lỗi của `pavo-engine` |
| 2 | **Chỉ trong bản thử:** `arboard` chuyển sang `cfg(not(target_arch = "wasm32"))` và một stub clipboard trả `Unavailable` | **Còn 1 lỗi** của `pavo-engine`: `platform/mod.rs:418` `E0631`: `ControlFlow::WaitUntil` của `winit` (nền web) nhận `web_time::Instant`, mã engine dùng `std::time::Instant` |

Ý nghĩa: số lỗi **biên dịch** rất ít (1, sau 1 phụ thuộc), nhưng đó là giai đoạn kiểm kiểu; các giai đoạn sau (mượn, liên kết) có thể thêm lỗi: **chưa kiểm**. Lỗi duy nhất đã lộ ra cùng một nguyên nhân gốc với rủi ro chạy: `std::time::Instant::now()` **panic** trên `wasm32-unknown-unknown`.

### 1.2 Điểm chặn lúc CHẠY (đọc mã, chưa chạy)

| Điểm | Vị trí | Hệ quả trên web |
|---|---|---|
| Chặn chờ GPU | `pollster::block_on` ở `gpu/context.rs:272,285`, `gpu/surface.rs:57,65,473` | Không chặn được luồng chính; xin adapter/device phải bất đồng bộ |
| Đồng hồ | `Instant::now()` ở `platform/mod.rs:278,354,735…`, `gpu/context.rs:136`, `gpu/surface.rs:241,244` | Panic trên wasm32-unknown-unknown |
| Luồng | `std::thread::spawn` ở `gpu/lock.rs:154`; `std::thread::scope` ở `runtime/scheduler.rs:534`; `std::process::abort` ở `gpu/lock.rs:200` | Luồng thật cần `SharedArrayBuffer` (COOP/COEP); mặc định chạy một luồng |
| Clipboard | `platform/clipboard.rs` (`arboard`) | Thay bằng `navigator.clipboard` (bất đồng bộ, cần cử chỉ người dùng); đã nằm sau trait `ClipboardBackend` nên thay được |
| Font hệ thống và đĩa | `text/font.rs:134` (`std::fs::metadata`), font hệ thống | Không có font hệ thống: tải font qua mạng hoặc nhúng |
| Biến môi trường | `PAVO_REQUIRE_GPU` ở `gpu/context.rs:278` | Không có trên web |
| Cửa sổ | `winit` khai `default-features = false, features = ["rwh_06","x11","wayland"]` (`crates/pavo-engine/Cargo.toml:23`) | Backend web của `winit` 0.30 có sẵn; cần bộ tính năng theo nền tảng |

### 1.3 Phần tái dùng (đọc mã, chưa chạy trên web)
Bộ vẽ `wgpu` 31, layout, widget của pavo-ui và `cosmic-text` (shaping bằng font nạp từ byte) không phụ thuộc hệ điều hành; shader WGSL dùng chung nếu tương thích WebGPU (**chưa kiểm**).

---

### 1.4 Năm điểm chặn P1 (đã đối chiếu mã, chưa chạy)

| # | Phát hiện | Bằng chứng | Kết luận |
|---|---|---|---|
| P1-1 | Error scope của mỗi khung chặn bằng `pollster::block_on` | `gpu/scope.rs:22-23` (`memory.pop()`, `validation.pop()`); cùng kiểu ở `offscreen.rs:314-315`; đường vẽ và đổi cỡ đều đi qua `with_frame_scopes` | **Đúng.** Chỉ đổi khởi tạo GPU sang async là chưa đủ |
| P1-2 | Trait clipboard đồng bộ; hợp đồng đòi kết quả ngay sau sự kiện yêu cầu, trước sự kiện kế | `runtime/clipboard.rs:110-117` (`get_text`/`set_text` trả `Result` ngay) | **Đúng.** Đổi backend không đủ; cần mô hình yêu cầu treo |
| P1-3 | `winit` 0.30 web không phát sự kiện IME | Đọc `winit-0.30.13/src/platform_impl/web`: không có xử lý IME/composition (grep `ime` chỉ trúng `time`); `set_ime_allowed` không có nghĩa trên web | **Đúng.** Không thể dựa vào IME của `winit` web |
| P1-4 | Vòng đời dùng `run_app` và dọn sau khi vòng lặp kết thúc | `platform/mod.rs:126-159` (`event_loop.run_app(&mut runner)` rồi `runner.proxy.close()`); `winit` web có `EventLoopExtWebSys::spawn_app` (`platform/web.rs:184`), `run_app` trên web không trả về | **Đúng.** Cần vòng đời tường minh và mount/unmount |
| P1-5 | API texture đồng bộ trả `Result` sau error scope (ADR 0013); readback chờ đồng bộ | `offscreen.rs:466` `poll(wait_indefinitely())` rồi `recv()` | **Đúng.** Cần chốt hợp đồng trước Production để không phá API sau |

## 2. Quyết định

| QĐ | Nội dung | Lý do |
|---|---|---|
| QĐ-1 | Web là **một backend nền tảng** trong `pavo-engine` (cùng crate, `cfg(target_arch = "wasm32")`); `pavo-ui` giữ API. Không repo `pavo-web` | Tránh phân nhánh mã |
| QĐ-2 | **Dùng lại `runtime/time.rs` (đã có: `Clock`, `SystemClock`, hẹn giờ), không tạo mô-đun thời gian thứ hai.** Thêm vào đó **một** kiểu `Instant` (`pub use std::time::Instant` trên native, `pub use web_time::Instant` trên wasm) và `SystemClock::now` dùng nó; **mọi** nơi trong engine và ui lấy `Instant` từ `runtime::time`; `check_boundaries` cấm `std::time::Instant` ngoài tệp đó | Sửa tận gốc lỗi 1.1 và panic 1.2 bằng một điểm, trên chỗ thời gian đã sống |
| QĐ-3 | **Khởi tạo GPU bất đồng bộ qua một hàm duy nhất**: native bọc `pollster::block_on` ở **một** chỗ; web dùng `async` thật (`wasm_bindgen_futures`) và sự kiện `GpuReady` phát vào vòng lặp. **Chưa đủ: error scope, readback và vòng đời xem QĐ-9, QĐ-12, QĐ-13** | Hết `block_on` rải rác |
| QĐ-4 | Web chạy **một luồng**: `scheduler`/`gpu/lock` đặt sau `cfg`, bản web hợp tác (cooperative); `pavo-ui` không dùng `std::thread` | Luồng thật là tuỳ chọn sau (COOP/COEP) |
| QĐ-5 | **Thay thế bằng QĐ-10.** Chỉ thay backend là không đủ: trait hiện tại là đồng bộ và hợp đồng đòi kết quả ngay sau sự kiện yêu cầu (mục 1.4) | — |
| QĐ-6 | Font web: **không có font hệ thống**; `FontConfig` nạp từ byte (nhúng hoặc tải); tải bất đồng bộ báo bằng sự kiện; `text_generation` tăng khi font về | Đúng với `text_generation` |
| QĐ-7 | **Chỉ WebGPU** trong phiên bản đầu (không WebGL); bảng hỗ trợ trình duyệt do gói việc đo, không hứa trước | Giảm phạm vi; WebGPU phủ chưa đều (Safari, Firefox): **chưa kiểm** |
| QĐ-8 | **Thay thế bằng QĐ-11** (cầu nối nhập liệu DOM viết bằng Rust). `winit` web **không có** IME (mục 1.4). Cầu nối accessibility DOM vẫn là ADR riêng sau | IME là rủi ro lớn nhất |
| QĐ-9 | Error scope và xác nhận khung bất đồng bộ (mục 2.1) | P1-1 |
| QĐ-10 | Clipboard bất đồng bộ có bảng yêu cầu treo; sửa ADR 0016 QĐ-9 (mục 2.2) | P1-2 |
| QĐ-11 | Cầu nối nhập liệu DOM viết bằng Rust qua `web-sys`: composition, preedit/commit, chống nhập trùng (mục 2.3) | P1-3 |
| QĐ-12 | Vòng đời ứng dụng web và mount/unmount không rò rỉ (mục 2.4; mỗi module một canvas tại một thời điểm) | P1-4 |
| QĐ-13 | Ba nhóm API: đồng bộ, bất đồng bộ trên web, chỉ native; hợp đồng texture/readback (mục 2.5) | P1-5 |

### 2.1 QĐ-9 — Error scope và xác nhận khung (web)
- **Vấn đề:** `with_frame_scopes` đẩy hai scope (Validation, OutOfMemory), chạy `f`, rồi `block_on` hai `pop()`. Trên web không chặn được, nhưng lỗi GPU vẫn phải được báo và một khung chỉ "được xác nhận" khi các scope của nó đã trả về.
- **Hợp đồng:**
  1. Mỗi khung có `FrameCheck { frame_id, memory: PopFuture, validation: PopFuture }`. Hai `pop()` được **phát lệnh ngay sau `submit`, theo đúng thứ tự LIFO** (nội dung scope là ngăn xếp theo thiết bị); **chỉ phần chờ kết quả** là bất đồng bộ. **Chưa kiểm:** phải kiểm trong wgpu 31 rằng `pop()` có hiệu lực khi gọi, không phải khi poll lần đầu; nếu sai thì phải đẩy vòng đời scope vào một tác vụ nối tiếp.
  2. Kết quả vào `FrameAttemptOutcome` (R0-PROFILE) qua trạng thái mới `Unconfirmed -> Presented | Failed(kind)`; `FrameStats` của khung k được hoàn tất ở lượt vòng lặp sau. Native giữ đường đồng bộ `with_frame_scopes` (hành vi không đổi); web dùng đường bất đồng bộ.
  3. **Lan áp ngược (backpressure):** tối đa `N = 2` khung chưa xác nhận; khung k+N không được mã hoá trước khi khung k xác nhận.
  4. **Không giữ khoá GPU (`gpu/lock.rs`) qua `await`.** Khoá chỉ bao phần mã hoá và `submit`; mọi chờ kết quả xảy ra sau khi nhả khoá, trong tác vụ riêng (`spawn_local`).
  5. **Mất thiết bị (device lost):** `set_device_lost_callback` phát `PlatformEvent::GpuLost { reason }` (non_exhaustive); vòng đời chuyển `DeviceLost` (QĐ-12), khung treo bị đánh `Failed(DeviceLost)`, khôi phục dùng cùng hàm khởi tạo QĐ-3 rồi tạo lại tài nguyên (E-D5 của ADR 0017 là cùng cơ chế). Mất bề mặt (surface lost/outdated) xử lý như hôm nay ở `gpu/surface.rs`. Dùng chung tên sự kiện với native (ADR 0014 9.13; chưa có mã), **bỏ `GpuLost`**: lúc mất phát `Frame(GpuError(DeviceLost(lý do)))`, tạo lại xong phát `GpuRestored`, thôi thử phát `GpuUnavailable(Error)`. Bề mặt `Lost` theo hai nấc ở ADR 0014 9.13.4.
  7. **Quy lỗi GPU cho từng texture (ADR 0013 `TextureStatus`).** Error scope chung của khung **không** đủ để biết texture nào hỏng. Quy tắc: **mỗi thao tác tài nguyên (`create`/`update`) có cặp scope RIÊNG** (Validation + OutOfMemory): `push, tạo + ghi, pop` liền nhau trong lượt `App::event`, **ngoài** và **trước** scope của khung (không lồng; thứ tự pop LIFO đúng). Mỗi cặp ghi `OpCheck { op_id, texture, kind }`; kết quả của cặp nào chỉ quyết định texture của thao tác đó. **Không gộp thao tác khác texture vào một cặp** (mất quy lỗi). Hai thao tác trên cùng texture là hai cặp; bất kỳ cặp nào lỗi thì texture `Failed` (dính tới khi `destroy`, vì nội dung không còn xác định), dù thao tác sau thành công. Lỗi của scope **khung** mà không cặp thao tác nào báo lỗi là lỗi của khung, **không** quy cho texture nào (texture giữ `Ready`). Mất device: `Failed(DeviceLost)` cho mọi texture `Pending` qua callback mất device, không qua scope. **Chi phí/giới hạn:** tối đa `MAX_OP_SCOPES_PER_FRAME = 64` cặp mỗi khung (đề xuất, chưa đo); thao tác vượt trần xếp sang lượt kế (texture ở `Pending` lâu hơn), **không** gộp. Bộ đếm `op_scope_pairs`. **Kiểm:** nhiều thao tác trên nhiều texture trong một khung, tiêm lỗi vào đúng một ⇒ chỉ texture đó `Failed`, các texture khác `Ready`, thứ tự phân giải của các cặp không ảnh hưởng kết quả; thao tác lỗi rồi thao tác thành công trên cùng texture ⇒ vẫn `Failed`. **Hiện trạng (làm một phần):** tạo và cập nhật texture, tạo và ghi nhóm tứ giác (`quad_group_status`, ADR 0023), tạo lưới 3D có cặp scope riêng, kết quả đọc bất đồng bộ (`gpu/scope.rs`, `with_op_scopes`). Điểm "chưa kiểm" ở mục 1 đã đọc trong mã wgpu 31.0.1: `pop()` có hiệu lực khi gọi. Chưa làm: trần `MAX_OP_SCOPES_PER_FRAME` và bộ đếm `op_scope_pairs`. Chưa chạy trên trình duyệt.
  6. Lỗi OOM tạo `FrameAttemptOutcome::Failed(OutOfMemory)` và kích hoạt hạ ngân sách như đường native. Với target hiệu ứng (`EffectTransient`, nhóm Khung, không nằm trong `MemoryLedger`, ADR 0015 QĐ-3, QĐ-4), việc hạ đó là ngân sách hiệu dụng `B_eff` ở `FramePlan`, không đổi trần cứng `ResourceLedger`, thuộc phạm vi lớp/blur (ADR 0019 mục 8.2).
- **Hiện trạng mục 1 tới 3 (đã làm, `gpu/frame_check.rs`):** phần vẽ của mỗi khung web có cặp scope riêng, đóng ngay sau `submit`; câu trả lời được ghép với đúng lần thử của nó. Các khung được chốt theo thứ tự GỬI: câu trả lời của khung sau tới trước thì đợi khung trước. Đủ 2 khung chưa chốt thì `RedrawRequested` bị giữ lại, và được phát lại khi khung đầu có câu trả lời. Khung hỏng được báo bằng `PlatformEvent::Frame`, mỗi khung một lần; trước khung kế, bộ vẽ bỏ các tài nguyên có thể hỏng như ở native, bỏ cả `R`, và cấu hình lại bề mặt. **Khác bản thiết kế:** không thêm biến thể `Unconfirmed`. Trong lúc chờ, `FrameStats::outcome` ghi `Presented`; nếu khung hỏng và vẫn là lần thử gần nhất thì đổi thành `PresentedWithError`. **Còn lại:** cấu hình bề mặt và `present` trên web không có scope, lỗi của chúng vẫn tính vào khung kế. Đã kiểm bằng trình duyệt giả lập trong test; chưa chạy trên trình duyệt thật.

### 2.2 QĐ-10 — Clipboard bất đồng bộ và sửa ADR 0016
- **Hợp đồng mới (thay QĐ-9 của ADR 0016 phần "phát ngay sau sự kiện yêu cầu"):** kết quả của `request_clipboard_text` tới **sau** sự kiện yêu cầu, **theo thứ tự yêu cầu** (FIFO cho mỗi loại), **đúng một lần**, hoặc `ClipboardError::{Cancelled, TimedOut, NotAllowed}`. Native vẫn trả ngay (thoả hợp đồng yếu hơn).
- **Bảng yêu cầu treo:** `PendingClipboard { id, kind: Read|Write, issued_at, origin: EventOrigin }`; tối đa 8; hết hạn 5 giây thành `TimedOut`; đóng ứng dụng, `unmount`, hoặc mất focus của cửa sổ (đọc) thành `Cancelled`; kết quả tới sau khi đã huỷ bị bỏ.
- **Kết quả phải về ĐÚNG nơi yêu cầu, không chỉ kiểm focus cửa sổ.** Ví dụ: người dùng dán ở `TextInput A`, chuyển focus sang `B` trước khi clipboard trả về: văn bản **không** được vào `B`. Hai lớp:
  1. **Engine:** hợp đồng FIFO và **đúng một kết quả cho mỗi yêu cầu** (kể cả `Cancelled`/`TimedOut`/`NotAllowed`) cho phép ứng dụng ghép kết quả với yêu cầu bằng hàng đợi, không cần đổi hình dạng `PlatformEvent::ClipboardText`. (Phương án mạnh hơn: `request_clipboard_text` trả `ClipboardRequestId` và sự kiện mang id; đổi hình dạng sự kiện là phá API nhỏ, nên chốt **trước Production** nếu muốn; đề xuất giữ FIFO, chưa đổi.)
  2. **pavo-ui:** mỗi yêu cầu dán ghi `PasteRequest { widget: WidgetId, generation, focus_epoch, text_generation }` vào hàng đợi FIFO. Khi kết quả tới, kết quả chỉ được áp nếu **widget còn tồn tại cùng `generation`, vẫn đang giữ focus ở cùng `focus_epoch`** (không đổi focus, không đóng cửa sổ/layer modal chứa nó) và, tuỳ chọn của widget, `text_generation` chưa đổi; ngược lại **huỷ** (`Cancelled`, không dán ở đâu cả, không chuyển cho widget khác). Mất focus sang widget khác **tăng `focus_epoch`**; yêu cầu của `A` không bao giờ áp vào `B`. Hai yêu cầu liên tiếp (A rồi B) trả về đúng thứ tự FIFO, mỗi kết quả theo yêu cầu của nó.
  3. **Kiểm:** A yêu cầu dán, focus sang B, kết quả tới ⇒ A và B không đổi, đúng một `Cancelled`; A yêu cầu rồi vẫn focus A ⇒ dán vào A; A rồi B yêu cầu, kết quả FIFO ⇒ mỗi widget nhận phần của mình; widget bị huỷ/đóng modal trước kết quả ⇒ bỏ; kết quả `TimedOut`/`NotAllowed` ⇒ không dán, báo lỗi đúng widget.
- **Kích hoạt người dùng (user activation):** `navigator.clipboard.readText()/writeText()` chỉ được phép trong lượt xử lý của một cử chỉ DOM. Vì vậy backend web **phải gọi API trình duyệt ngay trong lượt của handler DOM đã sinh sự kiện** (không đợi hàng sự kiện Rust), dựa vào `EventOrigin` đã có (cử chỉ hợp lệ) để quyết định `NotAllowed` mà không hỏi trình duyệt. Không có cử chỉ thì không gọi.
- Sửa `runtime/clipboard.rs`: trait đổi thành hai bước `begin_read/begin_write -> Pending` rồi `poll/complete` (hoặc kênh hoàn tất); bộ nhớ headless giữ hành vi ngay lập tức. **ADR 0016 QĐ-9 cần ghi chú sửa theo điểm này.**

### 2.3 QĐ-11 — Cầu nối nhập liệu DOM (Rust, `web-sys`)
- `winit` web không phát IME/composition (mục 1.4). Pavo dựng **một phần tử nhập ẩn** (`<textarea>`) đặt tại hình chữ nhật caret do `set_ime_cursor_area` cung cấp, nằm trong vùng chứa canvas.
- **Sự kiện nghe:** `compositionstart/update/end`, `beforeinput`, `input`, `keydown/keyup`, `focus/blur`. Ánh xạ: `compositionupdate` thành `ImePreedit { text, cursor }`; `compositionend` thành `ImeCommit(text)`; `beforeinput`/`input` ngoài composition thành `TextInput` kèm nguồn; phím điều khiển thành `Key`.
- **Chống nhập trùng:** dùng cờ `isComposing` và `keyCode 229` để bỏ `keydown` trong composition; sau `compositionend`, bỏ `input` trùng bằng bộ dedup **cùng thiết kế với [nguồn của `TextInput`](../research/e-textsrc.md)** (`Key.text`, nguồn `Key` hay `ImeCommit`); có test kịch bản.
- **Tiêu điểm:** `set_ime_allowed(true)` thì focus phần tử ẩn; `false` thì blur trả focus cho canvas. Trên di động có bàn phím ảo: ngoài phạm vi phiên bản đầu.
- **Ngôn ngữ cần kiểm:** tiếng Việt (Telex, VNI), tiếng Nhật, tiếng Trung, trên Chrome, Edge, Firefox, Safari. **Không thể kiểm bằng CI**: cần ma trận kiểm tay. Cài bằng Rust (`web-sys`, `wasm-bindgen` closure), không viết lại UI bằng JS; mọi closure và listener được giữ trong một cấu trúc để gỡ khi `unmount` (QĐ-12).

### 2.4 QĐ-12 — Vòng đời ứng dụng web
- Trạng thái: **Created -> InitializingGpu -> Ready -> Running <-> Suspended**; từ Running hoặc Suspended có thể sang **DeviceLost -> Recovering -> Ready** (hoặc **Failed**); mọi trạng thái sang **Disposing -> Disposed**.
- Sự kiện ở các chuyển trạng thái trên, cùng tên với native (ADR 0014 9.13; chưa có mã): vào **DeviceLost** ⇒ `Frame(GpuError(DeviceLost))`; **Recovering -> Ready** ⇒ `GpuRestored`; **Recovering -> Failed** ⇒ `GpuUnavailable(Error)`. Web dùng lại lịch thử và giới hạn của native; phần tạo device phải bất đồng bộ (QĐ-3), thuộc E-W1b, ngoài đợt native.
- Web dùng `EventLoopExtWebSys::spawn_app` (vòng lặp của trình duyệt không trả về); `run`/`run_app` trên web là lỗi `Unsupported` có chủ đích.
- **Một canvas tại một thời điểm:** Với `winit` 0.30.13, mỗi module wasm chạy một canvas tại một thời điểm; gỡ là thoát cả vòng lặp và `destroy()` device (`stop_on_canvas`), gắn lại là tạo vòng lặp và device mới sau `stopped`. Thả riêng `Window` khi vòng lặp còn chạy không gỡ hàm nghe, vì `all_canvases` giữ `DispatchRunner`. `WebHost` nhiều canvas, `AppHandle` và `SharedGpu` hoãn tới A-2, khi winit sửa hoặc engine tự quản canvas. `stop_on_canvas` là Experimental; `data-pavo-state` thêm `stopped`. Đọc từ mã `winit` 0.30.13, chưa chạy trên trình duyệt.
- **API gắn và gỡ (hoãn tới A-2; hiện nay là `run_on_canvas` và `stop_on_canvas`, xem gạch "Một canvas" ở trên):** `mount(canvas: HtmlCanvasElement, config, app) -> AppHandle` và `AppHandle::unmount()` (idempotent, không panic khi gọi nhiều lần). Gallery đổi component bằng cách `unmount` rồi `mount`.
- **`unmount` phải:** huỷ mọi tác vụ `spawn_local` bằng token huỷ; gỡ mọi listener (QĐ-11 và canvas); xoá hẹn giờ (`Timers`) và `requestAnimationFrame`; huỷ yêu cầu treo (clipboard, font, QĐ-10); thả `Surface` và tài nguyên GPU, trả hết đặt trước của `MemoryLedger`; **dùng lại thiết bị chung** (hoãn tới A-2: hiện nay gỡ là `destroy()` device, gắn lại là device mới) (`SharedGpu`, ADR 0014) giữa các lần mount để không tạo lại adapter/device cho mỗi component.
- **Dữ liệu giữa trang và ứng dụng (không thêm API):** dữ liệu từ trang vào ứng dụng đi bằng hàm `wasm-bindgen` của chính ứng dụng cộng `Context::proxy()`/`Proxy::wake` (sự kiện `Woken`); mã của hình được bấm đi ra bằng lời gọi hàm JS từ `App`. Lý do: `Proxy` đã làm đúng việc này trên native, và engine không phải biết kiểu dữ liệu của ứng dụng. Ví dụ `web_map`. `wheel` của `winit` web không mang vị trí, nên engine tự đọc `offsetX`/`offsetY` cho `PlatformEvent::Scroll` (`platform/web.rs`, `WheelPosition`). Chưa chạy trên trình duyệt.
- **Kiểm:** mount/unmount 100 lần: số listener đang gắn không đổi, byte GPU của sổ cái về mức đầu, không tác vụ treo, không cảnh báo của trình duyệt.

### 2.5 QĐ-13 — Ba nhóm API (chốt hợp đồng trước Production)
| Nhóm | API | Trên web |
|---|---|---|
| **Đồng bộ** | layout, trạng thái, dựng `DisplayList`, `TextSystem::layout_text`, `text_generation`, `MemoryLedger`, `Timers` | Đồng bộ, như native |
| **Bất đồng bộ** | khởi tạo GPU (QĐ-3), kết quả error scope (QĐ-9), **readback** (`offscreen.rs:466` chờ đồng bộ: thêm `read_pixels_async` bằng `map_async`; web không có bản chặn), kết quả tạo/cập nhật texture, clipboard (QĐ-10), tải font | Kết quả qua sự kiện hoặc `Future`; native có thể giữ tiện ích đồng bộ |
| **Chỉ native** | `arboard`, font hệ thống, `std::fs`, `gpu/lock.rs` luồng nền, `process::abort`, `PollType::wait_indefinitely`, `PAVO_REQUIRE_GPU` | `cfg(not(wasm32))` hoặc `Error::Unsupported` |
- **Giới hạn của API đồng bộ trên native (ghi rõ):** bản bọc đồng bộ (`pollster::block_on`, `PollType::wait_indefinitely`, `recv()` chặn) chỉ tồn tại với `cfg(not(wasm32))`, **không** là một phần của hợp đồng nền tảng chung và chỉ bị loại ở bản 2.0 nếu có. Chúng **chặn luồng gọi** (ứng dụng native không được gọi từ vòng lặp sự kiện nếu muốn giữ khung mượt) và chỉ được dùng ở: mã khởi động, offscreen/headless, test, công cụ. Mã dùng chung không được gọi chúng. Tài liệu từng API phải ghi `Native-only, blocking`.
- **Quy tắc:** mọi API công khai mới phải được xếp vào một nhóm; thứ liên quan kết quả GPU phải có **hình dạng bất đồng bộ ngay từ đầu** (tạo trả tay cầm tức thì, lỗi hợp lệ hoá tới qua sự kiện hoặc `status()`; native có thể bọc thành `Result` đồng bộ).
- **Va chạm với ADR 0013:** các API tạo/cập nhật texture trả `Result` đồng bộ sau error scope phải được sửa theo quy tắc trên.

## 3. Quy tắc "sẵn sàng cho web" cho mã MỚI (hiệu lực ngay khi duyệt)
1. Không thêm `Instant::now`, `SystemTime`, `std::thread`, `pollster`, `std::fs`, `std::env`, `std::process` ngoài mô-đun nền tảng/seam tương ứng.
2. Mọi I/O (đĩa, mạng, clipboard, font) đi qua trait hoặc sự kiện bất đồng bộ, không trả giá trị đồng bộ nếu trên web phải chờ.
3. pavo-ui không phụ thuộc `std::time::Instant` trực tiếp: nhận thời gian từ host.
4. Kiểm bằng `cargo check --target wasm32-unknown-unknown` (job CI, mục 5).
5. **Smoke test trình duyệt** (từ E-W1, thêm vào job CI web): trình duyệt không đầu (Chromium) tải trang demo wasm, `mount` rồi `unmount` N lần, kiểm: không lỗi console, vẽ được một khung và đọc lại bằng `read_pixels_async` khớp ảnh tham chiếu, số listener không đổi (QĐ-12). WebGPU trên trình duyệt không đầu ở CI (SwiftShader/`--enable-unsafe-webgpu`) **chưa kiểm**: nếu không chạy được thì smoke test chỉ kiểm tải và `mount` không có GPU, phần vẽ để kiểm tay. Công cụ test (Playwright hoặc tương đương) chỉ là phụ thuộc phát triển, không vào sản phẩm.

## 4. Gói việc đề xuất
| Gói việc | Nội dung | Phụ thuộc |
|---|---|---|
| E-W0 | Seam thời gian (QĐ-2), `arboard` theo `cfg` + stub, biên dịch sạch `cargo check -p pavo-engine --target wasm32-unknown-unknown`; không đổi hành vi native (ảnh/golden y hệt) | — |
| E-W1 | Khởi tạo GPU bất đồng bộ (QĐ-3) và `WebHost` một vòng lặp nhiều canvas (QĐ-12; thử trước `with_canvas` nhiều cửa sổ); demo tam giác trong trang HTML tối thiểu; smoke test trình duyệt (3.5) | E-W0 |
| E-W1b | Error scope/khung bất đồng bộ + device lost (QĐ-9), vòng đời `mount/unmount` (QĐ-12), `read_pixels_async` (QĐ-13) | E-W1 |
| E-W2 | Luồng/scheduler theo `cfg` (QĐ-4), font web (QĐ-6), clipboard bất đồng bộ + sửa ADR 0016 (QĐ-10) | E-W1b |
| U-W1 | `pavo-ui` biên dịch wasm32; ví dụ Gallery một màn chạy trên web | E-W2 |
| E-W3/U-W2 | Cầu nối IME DOM (QĐ-11) + ma trận kiểm tay Việt/Nhật/Trung, bảng hỗ trợ trình duyệt đo thật, hiệu năng, kích thước gói wasm | U-W1 |
Hoàn thành chung: ảnh render web **khớp** ảnh native trong ngưỡng đã chốt (so pixel, chủ đề sáng/tối), không panic trong 10 phút chạy; ghi số khung/giây và kích thước gói.

## 5. Phụ thuộc, CI và ưu tiên
1. **Job CI** `cargo check --target wasm32-unknown-unknown` (chỉ engine trước, rồi ui) và, từ E-W1, **smoke test trình duyệt không đầu** (mục 3): đổi workflow nên quyết riêng.
2. Phụ thuộc `web-time` (MIT/Apache-2.0) và, ở E-W1, `wasm-bindgen`/`wasm-bindgen-futures`/`web-sys` (cùng giấy phép): qua `cargo deny`.
3. **Hợp đồng trước Production (QĐ-13):** chốt ngay hình dạng bất đồng bộ của API texture/readback/clipboard để không phá API sau Production (không cần triển khai web ngay).
4. Ưu tiên: **sau** chuỗi E-D*/U-R* và **không** chặn Production desktop.

## 6. Rủi ro / chưa kiểm
- Giai đoạn biên dịch sau kiểm kiểu chưa chạy: số lỗi thật có thể nhiều hơn 1.
- WebGPU chưa có ở mọi trình duyệt; hiệu năng và kích thước gói wasm chưa đo.
- IME (Telex/Unikey/Nhật), accessibility, bố cục chữ với font web chưa kiểm.
- `winit` web có thể đổi API giữa các phiên bản; ghim phiên bản.
