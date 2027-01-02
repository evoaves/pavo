# Hướng dẫn dùng SDK: pavo-engine

Tài liệu cho người dùng crate `pavo-engine` (`1.17.0`; `publish = false`). Đọc giới hạn đã biết ở [`RELEASE_NOTES.md`](RELEASE_NOTES.md) trước. Từ 1.0, API theo Semantic Versioning. Engine không biết widget; lớp UI (`pavo-ui`) nằm trên nó. Các câu "chưa thử", "chưa kiểm" tính tới 2026-12-27.
Tên mục trong tài liệu này khớp mã trong `crates/pavo-engine/src`. Rustdoc đầy đủ: `cargo doc -p pavo-engine --no-deps --open`.

Khối mã có dòng `use pavo_engine::...` biên dịch được khi chép vào một dự án; khối có `?` mà không có `fn` thì đặt trong một hàm trả `Result<(), pavo_engine::Error>`. Khối không có dòng đó là đoạn trích, chỉ để đọc.

## 1. Mô hình

- Event-driven: ứng dụng là một `impl App` nhận từng `PlatformEvent` trong `App::event(&mut self, event, ctx)`. Không có sự kiện thì không vẽ khung nào.
- Mọi toạ độ và kích thước là đơn vị logic (dp), gốc ở góc trên-trái. Đổi sang pixel vật lý chỉ ở ranh giới platform/renderer (`scale_factor` trong `Resized`).
- Chế độ vẽ (`RedrawMode`, đặt bằng `ctx.set_redraw_mode`):
  - `OnDemand` (mặc định): chỉ vẽ khi ứng dụng gọi `request_redraw` (hoặc hẹn khung) hoặc hệ điều hành yêu cầu.
    Cửa sổ thu nhỏ hoặc bị che thì mọi lời xin khung được giữ lại và gộp thành một `RedrawRequested` khi cửa sổ hiện lại, kể cả lời xin ngay trước khi ẩn mà khung chưa kịp vẽ; `Timer` và `Woken` vẫn đến. Đừng dựa vào `RedrawRequested` để chạy việc nền.
  - `Continuous`: vẽ lại sau mỗi khung theo nhịp vsync (animation, viewport). Theo thiết kế, khi cửa sổ bị che thì không xin khung mới (logic có test đơn vị); chưa đo trên cửa sổ thật bị che/minimize (xem [`research/core-acceptance-status.md`](research/core-acceptance-status.md), mục 5).
- Hợp đồng `draw`: chỉ present trong `RedrawRequested`. `ctx.draw(list)` ở sự kiện khác không present mà tự hẹn một `RedrawRequested`. Lần gọi `draw`/`clear` cuối thắng; không gọi thì giữ khung trước.
- `PlatformEvent` và `Error` là `#[non_exhaustive]`: `match` bên ngoài crate phải có nhánh `_`.
- `OffscreenConfig`, `HeadlessConfig`, `WindowConfig`, `ResourceBudget`, `ResourceStats` và `Diagnostics` cũng là `#[non_exhaustive]`: bên ngoài crate không dựng bằng struct literal; dùng `new`, `with_*` hoặc `default()`.
  - Chuyển mã cũ: `Struct { a, ..Default::default() }` cũng bị chặn (`E0639`). Viết `let mut cfg = Struct::default(); cfg.a = a;` (các trường vẫn công khai) hoặc dùng `new`/`with_*`.
  - Tách trường bằng pattern vẫn được, nhưng phải có `..`: `let ResourceStats { diagnostics, .. } = ctx.resource_stats();` (thiếu `..` là lỗi biên dịch; có `..` thì thêm trường mới sau này không làm vỡ mã).
- `GlyphReport` và `TextStats` (module `text`) cũng là `#[non_exhaustive]`. Engine trả về hai struct này, thường chỉ cần đọc trường; cần tự dựng (vd. trong test) thì `default()` rồi gán trường. So sánh cả struct với literal thì đổi sang so từng trường.
- `TextStyle` và `Span` (module `text`) cũng là `#[non_exhaustive]`.
  - Chuyển mã cũ: trước `TextStyle { size: 14.0, family, max_width: Some(200.0) }`, sau `TextStyle::new(14.0).with_family(family).with_max_width(200.0)`. Trước `Span { range, size: None, color: Some(c) }`, sau `Span::new(range).with_color(c)`. Pattern thêm `..`; đọc và gán trường không đổi.
- `NamedKey`, `Key`, `CursorIcon` (module `input`) và `Msaa` (module `graphics::msaa`) cũng là `#[non_exhaustive]`: `match` đầy đủ bên ngoài crate mà không có nhánh `_` là lỗi `E0004`. Dựng giá trị và so sánh (`==`, `matches!`) vẫn được.
  - Chuyển mã cũ: thêm nhánh `_`. Trước: `match k { NamedKey::Enter => a(), NamedKey::Escape => b(), /* ...đủ các phím... */ }`. Sau: `match k { NamedKey::Enter => a(), NamedKey::Escape => b(), _ => {} }`.
  - Biến thể `PlatformEvent::Key` có thêm trường `physical: PhysicalKey` và bản thân biến thể là `#[non_exhaustive]`. Bên ngoài crate: literal `PlatformEvent::Key { .. }` là lỗi `E0639`, pattern liệt kê trường mà thiếu `..` là lỗi. Đây là thay đổi phá vỡ cho mã còn dùng literal hoặc pattern không có `..`; mã đã theo hướng dẫn cũ (dựng bằng `PlatformEvent::key`, pattern có `..`) không phải sửa.
  - Chuyển mã cũ: dựng bằng `PlatformEvent::key(key, state, repeat, modifiers)` (chữ ký giữ nguyên; phím vật lý được đoán theo bố cục US) hoặc `PlatformEvent::key_with_physical(key, physical, state, repeat, modifiers)`; pattern thêm `..`. Trước: `PlatformEvent::Key { key, state, repeat, modifiers } => ..`. Sau: `PlatformEvent::Key { key, state, repeat, modifiers, .. } => ..`. Thêm trường sau này không làm vỡ mã đã chuyển.
- Các biến thể có trường khác của `PlatformEvent` (`Resized`, `SafeAreaChanged`, `SystemThemeChanged`, `PointerMoved`, `PointerButton`, `Scroll`, `ImePreedit`, `TextureStatus`), cùng `Modifiers`, `ScrollDelta`, `FontFamily` và `RedrawMode`, cũng là `#[non_exhaustive]`.
  - Chuyển mã cũ: dựng sự kiện bằng hàm cùng tên, vd. `PlatformEvent::pointer_moved(position)`, `PlatformEvent::pointer_button(button, state, position)`, `PlatformEvent::scroll(ScrollDelta::lines(0.0, 1.0), position)`; pattern thêm `..`. Trước `Modifiers { ctrl: true, ..Modifiers::default() }`, sau `Modifiers::new().with_ctrl(true)`. `match` trên `ScrollDelta`, `FontFamily`, `RedrawMode` thêm nhánh `_`.
- Đã xoá `graphics::image::ImageHandle`: không hàm công khai nào nhận hay trả kiểu này. Ảnh trên GPU là `TextureHandle`.
- `RectPrimitive` không còn `Copy` (có thêm trường `paint: Option<Arc<Paint>>` cho gradient), chỉ `Clone`. Mã chép ngầm thành lỗi "use of moved value"/"cannot move out of".
  - Chuyển mã cũ: thêm `.clone()` ở chỗ chép (`clone` không cấp phát, gradient nằm sau `Arc`). Trước: `Item::Rect(r) => list.push_rect(*r)`; `for _ in 0..n { list.push_rect(one); }`. Sau: `list.push_rect(r.clone())`; `list.push_rect(one.clone())`. Hình dựng tại chỗ (`list.push_rect(RectPrimitive::new(..))`) không phải sửa.

## 2. `App` và `Context`

```rust
// Nguồn: `crates/pavo-engine/src/runtime/event.rs`, bỏ doc comment.
pub trait App {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context);
}
```

Các lệnh điều khiển cửa sổ và vòng lặp của `Context` (ví dụ `exit`, `set_title`, `set_cursor`, `set_budget`, `request_clipboard_text`) là lệnh hoãn: có hiệu lực sau khi `event` trả về. Ngoại lệ có hiệu lực ngay trong cùng lần gọi: `load_font` (nạp font vào hệ thống chữ, dùng được ngay trong callback đó), `measure_text` (trả `Size` ngay), `layout_text` (trả `TextLayout` ngay) và các hàm texture (kết quả GPU tới sau, xem "Texture của ứng dụng (cửa sổ và headless)" ở mục 5). Ví dụ cửa sổ tối thiểu (nguồn: doctest "Bắt đầu nhanh" ở `lib.rs`; cửa sổ thật nên chỉ biên dịch trong doctest, `no_run`):

```rust
use pavo_engine::display_list::{DisplayList, RectPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::platform::{self, App, Context, PlatformEvent, WindowConfig};

struct Hello;

impl App for Hello {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::CloseRequested => ctx.exit(),
            PlatformEvent::Resized { .. } => ctx.request_redraw(),
            PlatformEvent::RedrawRequested => {
                let mut list = DisplayList::new();
                list.push_rect(
                    RectPrimitive::new(
                        Rect::new(Point::new(20.0, 20.0), Size::new(200.0, 120.0)),
                        Color::rgb(0.2, 0.5, 0.9),
                    )
                    .rounded(12.0),
                );
                ctx.draw(list);
            }
            _ => {}
        }
    }
}

fn main() -> Result<(), pavo_engine::Error> {
    platform::run(
        WindowConfig::new("Hello", Size::new(640.0, 360.0)),
        Hello,
    )
}
```

Phương thức của `Context`:

| Phương thức | Việc làm |
|---|---|
| `request_redraw()` | Yêu cầu thêm một khung `RedrawRequested`. |
| `request_redraw_after(delay)` / `request_redraw_at(deadline)` | Hẹn một khung; trả `Result<TimerId, Error>`. |
| `set_timer_after(delay)` / `set_timer_at(deadline)` | Hẹn một `PlatformEvent::Timer(id)` (một lần; muốn lặp thì hẹn lại); trả `Result<TimerId, Error>`. |
| `cancel_timer(id)` | Huỷ hẹn chưa bắn, có hiệu lực ngay, kể cả với hẹn đã đến hạn cùng loạt mà chưa được phát; `false` nếu id lạ, đã bắn hoặc đã huỷ. |
| `proxy()` | `Proxy` để luồng nền gọi `wake()` hoặc `request_redraw()`. |
| `set_redraw_mode(mode)` | Đổi `OnDemand`/`Continuous`; giữ cho tới khi đổi lại. |
| `draw(list)` / `clear(color)` | Đặt nội dung khung hiện tại (xem hợp đồng ở mục 1). |
| `exit()` | Thoát vòng lặp. |
| `set_cursor(icon)` | Đặt hình con trỏ chuột (`CursorIcon`): `Default`, `Pointer`, `Text`; **Experimental:** `ColResize` (vạch chia dọc, kéo ngang) và `RowResize` (vạch chia ngang, kéo dọc). Lệnh hoãn, lần gọi cuối trong một sự kiện thắng; hình giữ tới khi đổi lại, nên rời vạch chia thì đặt lại `Default`, còn đang kéo thì giữ hình đổi cỡ. Headless không làm gì. Xem thử: `cargo run -p pavo-engine --example input`. |
| `set_title(title)` | Đổi tiêu đề cửa sổ sau khi `event` trả về (`impl AsRef<str>`); lần gọi cuối thắng; chỉ gọi hệ điều hành khi tiêu đề đổi. Lọc ký tự điều khiển, cắt ở 1024 ký tự và chỉ duyệt 8192 ký tự đầu vào (xem dưới); headless không làm gì. |
| `window_command(command)` | **Experimental.** Kéo, thu nhỏ, mở lại, phóng to, khôi phục cửa sổ, mở menu hệ thống, xin chú ý ở thanh tác vụ (`WindowCommand`); lệnh hoãn, lần gọi cuối trong một sự kiện thắng; headless không làm gì. Xem "Thanh tiêu đề tự vẽ" dưới. |
| `set_ime_cursor_area(rect)` | Báo vùng ô đang nhập cho IME (`Result`; headless không làm gì). |
| `set_ime_allowed(bool)` | Bật/tắt IME của cửa sổ; lệnh hoãn, lần gọi cuối thắng, chỉ áp khi giá trị đổi; mặc định `true`; headless hợp lệ và không làm gì. |
| `set_clipboard_text(text)` | Ghi văn bản vào clipboard sau khi `event` trả về; lần gọi cuối thắng; chỉ áp khi cửa sổ có focus; `Err(ClipboardError::TooLarge)` ngay nếu quá 16 MiB. Xem "Clipboard" dưới. |
| `request_clipboard_text()` | Xin đọc clipboard; kết quả đến bằng `PlatformEvent::ClipboardText` ngay sau sự kiện này; chỉ đọc khi đang xử lý `Key`/`PointerButton` và cửa sổ có focus. |
| `request_clipboard_files()` | **Experimental.** Như trên, cho danh sách tệp đã chép trong trình quản lý tệp; kết quả đến bằng `PlatformEvent::ClipboardFiles`. |
| `request_clipboard_image(limits)` | **Experimental**, Windows, Linux và macOS. Xin ảnh trên clipboard; ảnh đến SAU bằng `PlatformEvent::ClipboardImage`, vì được giải mã ở luồng khác. Xem "Clipboard" dưới. |
| `open_file_dialog(dialog)` | **Experimental**, cần Cargo feature `file-dialog`. Mở hộp thoại chọn tệp của hệ điều hành; `true` thì có đúng một `PlatformEvent::FileDialogClosed` theo sau. Xem "Hộp thoại chọn tệp" dưới. |
| `open_with_default_app(path)` | **Experimental**, cần Cargo feature `open-file`. Mở một tệp bằng ứng dụng mặc định của hệ điều hành; `Ok` thì có đúng một `PlatformEvent::FileOpened` theo sau. **Tệp chương trình sẽ được chạy.** Xem "Mở tệp bằng ứng dụng mặc định" dưới. |
| `open_in_browser(url)` | **Experimental**, cần Cargo feature `open-file`. Mở một liên kết `http://` hay `https://` bằng trình duyệt; `Ok` thì có đúng một `PlatformEvent::LinkOpened` theo sau. Xem "Mở liên kết bằng trình duyệt" dưới. |
| `accessibility_active()` | **Experimental.** Có trình đọc màn hình (hay chương trình UI Automation khác) đã hỏi cửa sổ này chưa. Chưa thì đừng dựng cây. Xem "Trợ năng" dưới. |
| `set_accessibility_tree(tree)` | **Experimental.** Đưa cây trợ năng, thay cả cây trước; lệnh hoãn, lần gọi cuối thắng; `Err(InvalidAccessibilityTree)` ngay nếu cây sai và cây cũ giữ nguyên; chưa bật thì bỏ qua và trả `Ok`. |
| `measure_text(text, &style)` | Kích thước (dp) của chữ khi dàn theo `style`. |
| `layout_text(text, &style, &spans)` | **Experimental.** Bố cục (dp) của chữ có span, bằng đúng font sẽ vẽ nó: kích thước, con trỏ, `hit_test`, vùng chọn. Lỗi như `TextSystem::layout_text`. |
| `load_font(bytes)` / `font_by_name(name)` | Nạp font từ bộ nhớ vào hệ thống chữ của vòng lặp, có hiệu lực ngay; tìm lại theo tên họ. Nên gọi ở sự kiện đầu (mỗi lần nạp xoá cache bố cục). |
| `system_font(family)` / `is_monospace(id)` | Xin `FontId` cho font của hệ điều hành theo tên họ (vd. `"Consolas"`); face có tự khai báo đơn cách không. |
| `font_families()` / `find_font(name)` | **Experimental.** Danh sách họ font đang dùng được (hệ điều hành và font app nạp), xếp theo tên: tên, có tự khai đơn cách không, các độ đậm và kiểu nghiêng. `find_font` nhận đúng tên đó và cấp `FontId`. Không mở tệp, không quét lại đĩa: font cài sau khi mở app không có trong danh sách. Font biến thiên chỉ hiện độ đậm mặc định. Web chỉ có font app nạp. |
| `set_generic(family, id)` / `set_font_config(config)` | Gán `SansSerif`/`Serif`/`Monospace` cho một font; đặt danh sách dự phòng, chế độ `Strict`/`Fallback` và độ tương phản của chữ (`TextContrast`). |
| `safe_area_insets()` | **Experimental.** Phần mỗi cạnh cửa sổ bị hệ thống che (`EdgeInsets`, dp); desktop và web luôn 0. Xem "Vùng an toàn" dưới. |
| `system_theme()` | **Experimental.** Chế độ sáng/tối của hệ điều hành (`Option<SystemTheme>`); `None` là không biết. Xem "Tuỳ chọn cửa sổ" dưới. |
| `window_material()` | **Experimental.** Vật liệu nền đang lộ ra được (`Option<WindowMaterial>`); `None` là không xin, hoặc máy không có. Xem "Tuỳ chọn cửa sổ" dưới. |
| `resource_stats()` | Ảnh chụp `ResourceStats` lúc bắt đầu sự kiện. |
| `set_budget(budget)` | Đặt `ResourceBudget` cho các khung và lời gọi texture sau sự kiện này. |
| `create_texture(&image)` / `update_texture(texture, (x, y), &image)` / `destroy_texture(texture)` | Tạo, cập nhật, huỷ texture của ứng dụng; có hiệu lực ngay, kết quả GPU tới bằng `TextureStatus`. Xem "Texture của ứng dụng (cửa sổ và headless)" ở mục 5. |
| `create_texture_blocking(&image)` / `update_texture_blocking(texture, (x, y), &image)` | Như trên nhưng trả kết quả GPU ngay trong lời gọi; chỉ native. |
| `texture_info(texture)` / `texture_status(texture)` / `max_texture_dimension()` | Đọc kích thước, byte, trạng thái của texture; cạnh lớn nhất (`None` khi chưa có bộ vẽ). |

`PlatformEvent` có các nhóm: vòng đời (`CloseRequested`, `Resized { size, scale_factor }`, `SafeAreaChanged { insets }` (**Experimental**), `SystemThemeChanged { theme }` (**Experimental**), `RedrawRequested`, `FocusChanged`, `MaximizedChanged(bool)`), input (`PointerMoved`, `PointerLeft`, `PointerButton`, `Scroll`, `Pinch { phase, center, scale }` (**Experimental**), `FilesHovered { paths }`, `FilesDropped { paths }`, `FilesHoverCancelled` (**Experimental**), `Key`, `ModifiersChanged`), văn bản (`TextInput`, `ImeEnabled`, `ImeDisabled`, `ImePreedit`), và `Woken`, `Timer(TimerId)`, `Frame(FrameOutcome)`, `ClipboardText(Result<String, ClipboardError>)`, `ClipboardFiles(Result<Vec<PathBuf>, ClipboardError>)` (**Experimental**), `TextureStatus { texture, status }` (thao tác GPU của một texture đã có kết quả: `Ready` hoặc `Failed`; phát sau khi `App::event` trả về, không cần vẽ khung, tối đa một sự kiện mỗi texture mỗi lượt, không phát cho texture đã huỷ và không tự xin khung; xem "Texture của ứng dụng (cửa sổ và headless)" ở mục 5), `AccessibilityRequested`, `AccessibilityAction { target, action }` (**Experimental**, xem "Trợ năng"), `GpuRestored` và `GpuUnavailable(Error)` (sau khi mất thiết bị GPU; xem "Mất GPU ở cửa sổ" ở mục 8 và "Mất GPU ở headless" ở mục 5). Kiểu input nằm ở `pavo_engine::input`. `NamedKey` gồm Enter, Escape, Tab, Backspace, Delete, Space, bốn mũi tên, Home/End, PageUp/PageDown, Insert, ContextMenu, Pause, PrintScreen, ScrollLock, CapsLock, NumLock và F1-F24; phím ký tự là `Key::Character(text)`; phím có tên mà engine chưa hỗ trợ là `Key::Unidentified`.

**Cảm ứng và bút.** Trên Windows, Android, iOS và web, ngón chạm đầu tiên đóng vai con trỏ và nút chính của chuột; trên Windows đầu bút cũng vậy. Không có sự kiện chạm riêng:

- chạm: `PointerMoved`, rồi `PointerButton` nhấn `Primary`; kéo: `PointerMoved`;
- nhấc: `PointerButton` nhả `Primary`, rồi `PointerLeft`;
- lần chạm bị huỷ: `PointerLeft` TRƯỚC, rồi mới nhả `Primary`. Ứng dụng nên bỏ lần bấm khi nhận `PointerLeft` lúc nút còn giữ, để lần nhả theo sau không kích hoạt gì;
- các ngón khác bị bỏ qua tới khi ngón đầu nhấc lên và có một lần chạm mới, trừ khi bật chụm hai ngón.

**Chụm hai ngón (Experimental).** Bật bằng `WindowConfig::with_pinch(true)`; mặc định tắt. Khi bật:

- ngón thứ hai chạm: lần nhấn của ngón đầu bị huỷ (`PointerLeft`, rồi nhả `Primary`), rồi `Pinch` với `PinchPhase::Started`;
- hai ngón di chuyển: `Moved`. `center` là điểm giữa hai ngón (dp), nên kéo hai ngón cũng thấy ở đây. `scale` tính từ lúc `Started`, KHÔNG từ sự kiện trước: nhớ mức phóng và điểm nội dung dưới `center` lúc `Started`, rồi tính mỗi `Moved` từ đó;
- một ngón nhấc hoặc bị huỷ: `Ended`. Ngón còn lại không làm gì tới khi có ngón khác chạm. Ngón thứ ba trở đi bị bỏ qua, nhưng thế chỗ khi một ngón của cặp nhấc (`Ended`, rồi `Started`);
- trong trình duyệt, `Ctrl` + con lăn tới dưới dạng `Started`, `Moved`, `Ended` liền nhau thay cho `Scroll`, và bị bỏ trong lúc hai ngón đang chụm. Chrome, Edge và Firefox báo chụm touchpad theo cách đó; Safari chưa kiểm. Trên native, `Ctrl` + con lăn vẫn là `Scroll`, còn chụm touchpad chưa được hỗ trợ: trên macOS cú chụm bị bỏ qua, Windows và Linux chưa kiểm.

Dựng sự kiện trong test bằng `PlatformEvent::pinch(..)`; pattern phải có `..`. Mã mẫu ở rustdoc của `PlatformEvent::Pinch`; ví dụ chạy được: `web_map`, `map_quads`. Chưa thử trên màn cảm ứng hay touchpad thật.

Riêng Windows, engine tự huỷ lần chạm khi cửa sổ mất focus (trước `FocusChanged(false)`), khi ứng dụng mở menu hệ thống bằng `WindowCommand::show_menu`, và khi người dùng nhấn Alt+Space (trước `Key` của Space), vì khi đó lần nhấc ngón có thể không tới. Giới hạn: vuốt không cuộn; không có sự kiện chạm thô từng ngón hay lực bút; nút bên thân bút không thành nút phụ; giữ lâu không thành nút phụ mà vẫn là `Primary` đang giữ, ứng dụng muốn mở menu ngữ cảnh thì tự hẹn giờ; bút lơ lửng không phát `PointerMoved`; engine không phân biệt bút với ngón, nên khi bật chụm, bút và một ngón cùng chạm được coi là hai ngón; `WindowCommand::Drag` và dải đổi cỡ của `WindowFrame::Custom` chỉ dùng được bằng chuột; khi Windows huỷ một lần chạm (vd. nhận ra lòng bàn tay), winit có thể báo như nhấc ngón, tức là thành một lần bấm; chuột rê trong lúc chạm vẫn phát `PointerMoved`, còn chuột rời cửa sổ thì không phát `PointerLeft` (`PointerLeft` lúc đang chạm luôn là của lần chạm). Linux và macOS chưa hỗ trợ. Chưa thử trên máy có màn cảm ứng hay bút.

**Kéo thả tệp (Experimental).** Kéo tệp từ trình quản lý tệp vào cửa sổ thì ứng dụng nhận, không cần bật gì:

- `FilesHovered { paths, .. }`: tệp vừa rê vào cửa sổ. Một sự kiện cho cả lần kéo, dù có nhiều tệp;
- rồi `FilesDropped { paths, .. }` khi thả, hoặc `FilesHoverCancelled` khi rê ra hay huỷ. Không sự kiện nào tự xin khung. Riêng X11 có thể thiếu sự kiện kết thúc này, nên vùng tô sáng cần thêm cách tắt khác (vd. ở `PointerMoved` kế tiếp).

Không có vị trí thả: winit 0.30 không báo, và không có `PointerMoved` trong lúc kéo. Nên coi cả cửa sổ là một vùng nhận. Đường dẫn có thể là thư mục, và tệp có thể không mở được. Có trên Windows, X11 và macOS; Wayland, web và di động thì không. Trong test, dựng bằng `PlatformEvent::files_hovered(..)` và `files_dropped(..)`; pattern phải có `..`. Mã mẫu ở rustdoc của `PlatformEvent::FilesHovered`. Chưa thử kéo thật.

**Phím logic và phím vật lý.** `PlatformEvent::Key { key, physical, state, repeat, modifiers, .. }` có hai định danh:

- `key: Key` là phím LOGIC, đã tính Shift và bố cục (`"1"`, `"!"`, `"a"` trên AZERTY ở vị trí Q của US). Dùng cho văn bản (thật ra văn bản đến qua `TextInput`) và phím tắt theo chữ (`Ctrl+C`).
- `physical: PhysicalKey` là VỊ TRÍ phím, không đổi theo Shift, Caps Lock, bố cục hay IME. Tên theo bàn phím US (chuẩn `KeyboardEvent.code` của W3C): chữ `KeyA`..`KeyZ`, số `Digit0`..`Digit9`, dấu câu (`Minus`, `Equal`, `BracketLeft`, `Semicolon`, `Quote`, `Comma`, `Period`, `Slash`, `Backquote`, `Backslash`, `IntlBackslash`, `IntlRo`, `IntlYen`), `Space`/`Enter`/`Tab`/`Backspace`/`Escape`/`CapsLock`/`ContextMenu`, phím bổ trợ trái/phải (`ShiftLeft`, `ControlRight`, `AltLeft`, `SuperRight`, ...), điều hướng, `PrintScreen`/`ScrollLock`/`Pause`, bàn số (`NumLock`, `Numpad0`..`Numpad9`, `NumpadAdd`, `NumpadEnter`, ...) và `F1`..`F24`. Phím mà nền tảng đặt tên nhưng engine chưa có tên (media, `F25`+, `Lang1`, ...) là `PhysicalKey::Unnamed(thứ tự)` (thứ tự do engine cấp, khác `0`, có thể đổi giữa các bản); phím nền tảng không đặt tên là `PhysicalKey::Unidentified(mã quét gốc)`, giữ nguyên mã hệ điều hành báo (không bao giờ trùng với `Unnamed` vì là biến thể khác); riêng `0` là mã dành cho "thiếu mã hoặc mã 0 của nguồn": `Unidentified(0)` gồm cả trường hợp hệ điều hành không báo mã lẫn mã gốc đúng bằng `0` (vd. `Xkb(0)`), và không phân biệt được hai trường hợp đó. Cả hai ổn định trong một lần chạy; `Unnamed` khác nhau giữa các phím, còn `Unidentified` chỉ phân biệt các phím có mã hữu dụng (khác `0`) trong cùng một nguồn; chỉ để so sánh (không phải hợp đồng). `PhysicalKey` là `Copy + Eq + Hash`, `#[non_exhaustive]`; ánh xạ từ hệ điều hành là một `match`, không cấp phát.

GHÉP nhấn với nhả bằng `physical`, không bằng `key`. Ví dụ: nhấn Shift+1 ra `key = "!"`, thả Shift trước rồi nhả phím 1 thì lần nhả có `key = "1"`; ghép theo `key` không tìm thấy lần nhấn của `"!"` và ứng dụng tưởng phím còn giữ (kẹt phím). Cả hai sự kiện có `physical = Digit1`:

```rust
use pavo_engine::input::{ButtonState, Key, PhysicalKey};
use pavo_engine::platform::PlatformEvent;

#[derive(Default)]
struct HeldKeys {
    /// Phím đang giữ: (vị trí, phím logic lúc NHẤN).
    held: Vec<(PhysicalKey, Key)>,
}

impl HeldKeys {
    /// Mục của phím này. `Unidentified(0)` không phân biệt phím nên so thêm phím logic;
    /// các vị trí khác chỉ so vị trí.
    fn find(&self, physical: PhysicalKey, key: &Key) -> Option<usize> {
        let unknown = PhysicalKey::Unidentified(0);
        self.held.iter().position(|(p, k)| *p == physical && (physical != unknown || k == key))
    }

    /// Trả phím logic lúc nhấn khi ghép được lần nhả.
    fn on_event(&mut self, event: &PlatformEvent) -> Option<Key> {
        match event {
            // Mất focus: hệ điều hành có thể không gửi lần nhả, nên bỏ hết phím đang giữ.
            PlatformEvent::FocusChanged(false) => {
                self.held.clear();
                None
            }
            PlatformEvent::Key { key, physical, state, .. } => match state {
                ButtonState::Pressed => {
                    // Giữ phím logic của lần nhấn ĐẦU: sự kiện lặp (`repeat`) có thể mang phím
                    // logic khác (đã thả Shift) và không được ghi đè.
                    if self.find(*physical, key).is_none() {
                        self.held.push((*physical, key.clone()));
                    }
                    None
                }
                // Nhả "1" sau khi nhấn "!" (kể cả khi có lần lặp "1" ở giữa): tìm thấy theo `Digit1`, trả "!".
                ButtonState::Released => {
                    let index = self.find(*physical, key)?;
                    Some(self.held.remove(index).1)
                }
            },
            _ => None,
        }
    }
}
```

`Unidentified(0)` không phân biệt phím (vd. hệ điều hành không báo mã, mã gốc đúng bằng `0`, hoặc sự kiện tổng hợp với ký tự ngoài bố cục US): ví dụ trên khoá riêng cho trường hợp này theo cặp (`physical`, phím logic lúc nhấn), nên hai phím logic khác nhau cùng mang `Unidentified(0)` không dùng chung một mục và nhả phím này không xoá mục của phím kia. Giới hạn: với `Unidentified(0)` phím logic của lần nhả phải trùng lần nhấn (thả Shift giữa chừng sẽ không ghép được), vì không còn thông tin nào khác để ghép. Mất focus (`FocusChanged(false)`) thì hệ điều hành có thể không gửi lần nhả: ví dụ xoá tập phím đang giữ khi mất focus.

Sự kiện tổng hợp (test, kịch bản): `PlatformEvent::key(..)` đoán `physical` theo bố cục US (phím có tên ra phím cùng tên; ký tự ASCII ra phím gõ ra nó, `"!"` là `Digit1`, `"A"` là `KeyA`; còn lại `Unidentified(0)`); cần giá trị cụ thể thì dùng `PlatformEvent::key_with_physical(..)`. Cả hai có `text: None`; lần nhấn sinh chữ thì thêm `.with_text("a")` (xem dưới).

**Nguồn của `TextInput`.** Chữ tới từ hai nguồn: `KeyEvent.text` của một lần nhấn phím, và commit của IME. Cả hai là cùng biến thể `TextInput(String)`; mỗi lần gõ chỉ tới một lần (khi phím và IME báo cùng một chuỗi liên tiếp, engine chỉ phát chuỗi tới trước). Nguồn đọc từ trường `text: Option<String>` của `PlatformEvent::Key`:

- `Some(t)`: lần nhấn này sinh chữ; engine phát `TextInput(t)` NGAY SAU `Key` đó (chỉ phản hồi `ClipboardText` của chính `Key` đó có thể chen giữa; app gọi `exit` thì không phát). Cam kết "liền nhau" này có trên đường cửa sổ (cùng callback winit) và ở headless cho mọi cặp phím/chữ hợp lệ: do `type_text` sinh, hay tự dựng (kịch bản bắt buộc `TextInput` cùng mốc, đứng liền sau `Key`, và driver phát cả cặp trong cùng một bước, nên không hẹn giờ hay khung nào chen giữa). `TextInput` mà kịch bản đặt ở chỗ khác (mốc khác, có sự kiện khác chen) không phải chữ của phím; nếu `Key` đứng trước nó lại báo `text: Some` thì kịch bản bị từ chối.
- `None`: không có `TextInput` nào thuộc lần nhấn này: lần nhả (luôn `None`), phím không sinh chữ (Enter, Tab, mũi tên, `Ctrl+C`...), phím mà IME đang xử lý (trên Windows là `Key::Unidentified`, `VK_PROCESSKEY`), hay phím có chữ trùng một commit IME vừa tới (chữ đó đã tới trước, dưới dạng độc lập).

Quy tắc: `TextInput(t)` là chữ của phím khi và chỉ khi nó tới ngay sau một `Key` nhấn có `text == Some(t)` (không tính `ClipboardText`); mọi `TextInput` khác là văn bản ĐỘC LẬP (IME commit, hoặc `TextInput` mà kịch bản headless đưa thẳng vào). Ví dụ: lớp UI nuốt lần nhấn Space của một nút thì cũng nuốt `TextInput(" ")` theo sau (chữ của phím), nhưng phím chốt chữ của IME (`text: None`) bị nuốt thì commit tới ngay sau vẫn là độc lập và tới widget đang focus. Mẫu cài đặt (doctest ở tài liệu `PlatformEvent::TextInput`):

```rust
use pavo_engine::platform::PlatformEvent;

/// Chữ mà lần nhấn vừa rồi báo trước.
#[derive(Default)]
struct TextSource {
    announced: Option<String>,
}

impl TextSource {
    /// `Some(true)`: chữ của phím; `Some(false)`: văn bản độc lập; `None`: không phải `TextInput`.
    fn on_event(&mut self, event: &PlatformEvent) -> Option<bool> {
        match event {
            PlatformEvent::Key { text, .. } => self.announced = text.clone(),
            PlatformEvent::TextInput(text) => return Some(self.announced.take().as_ref() == Some(text)),
            // Phản hồi clipboard của chính `Key` có thể chen giữa: giữ nguyên.
            PlatformEvent::ClipboardText(_) => {}
            _ => self.announced = None,
        }
        None
    }
}
```

Trường `text` là cộng thêm (biến thể `Key` đã `#[non_exhaustive]`): mã dựng bằng constructor và pattern có `..` không phải sửa, và luồng sự kiện không đổi (cùng `Key`, cùng `TextInput`, cùng thứ tự). Thứ tự thật giữa commit và phím chốt chữ trên Windows chưa kiểm (quy tắc đúng với mọi thứ tự); lý do chọn thiết kế và các phương án đã loại: `docs/research/e-textsrc.md`.

`Frame(FrameOutcome)` chỉ phát khi khung không phải `Success { presented: true }`, và không tự gây khung mới: đừng vẽ lại vô điều kiện mỗi lần nhận nó. Khung chỉ chờ GPU trả byte của texture đã huỷ thì engine tự thử lại, giãn nhịp dần, và `ResourceExhausted` chỉ phát một lần cho cả chuỗi chờ. Khung bị từ chối hẳn (không vừa ngân sách dù byte chờ đã về) thì lần thử nào cũng phát `ResourceExhausted`, nhưng lời xin khung sau đó được phục vụ giãn nhịp dần từ 8 tới 128 ms; huỷ texture, đổi ngân sách hoặc đổi cỡ cửa sổ đưa nhịp về 8 ms và phục vụ ngay lời xin đang chờ. Bề mặt cửa sổ liên tiếp không cấp ảnh (`Lost`, `Outdated`) hay khung hỏng trước present (`Failed`) cũng vậy: lần thử lại đầu tiên ngay, các lần sau giãn nhịp từ 8 tới 128 ms, cho tới khi vẽ được, cửa sổ đổi cỡ, hoặc có bề mặt mới (ứng dụng chạy lại, `GpuRestored`). Ngoại lệ: ở đường cửa sổ, mất thiết bị GPU mà chưa khung nào báo thì `Frame(GpuError(Error::DeviceLost(..)))` đến ngay, không cần `RedrawRequested` (mục 8).

### Tuỳ chọn cửa sổ (Experimental)

Mục này là Experimental (còn ít được thử). Không đặt gì thì cửa sổ như trước.

```rust
use pavo_engine::geometry::Size;
use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::platform::WindowConfig;

fn config(icon: DecodedImage) -> WindowConfig {
    WindowConfig::new("App", Size::new(960.0, 600.0))
        .with_min_size(Size::new(480.0, 320.0))
        .with_icon(icon)
}

/// Hộp thoại cỡ cố định.
fn dialog() -> WindowConfig {
    WindowConfig::new("Tuỳ chọn", Size::new(420.0, 260.0)).with_resizable(false)
}
```

- **Cỡ nhỏ nhất** (`with_min_size`, dp, vùng client): giới hạn cho người dùng khi kéo mép. Cạnh 0 là không giới hạn chiều đó. Lớn hơn `size` thì cửa sổ mở ở cỡ nhỏ nhất. `Resized` vẫn có thể nhỏ hơn (cửa sổ thu nhỏ, trình xếp ô của Linux), nên bố cục vẫn phải chịu được cỡ bé.
- **Không đổi cỡ** (`with_resizable(false)`): không kéo mép và không phóng to được; `WindowCommand::Maximize` bị bỏ qua, `ToggleMaximize` chỉ còn bỏ phóng to. Cỡ vẫn có thể đổi khi sang màn hình khác tỷ lệ.
- Cả hai áp cho khung hệ thống lẫn khung tự vẽ. Khung tự vẽ không đổi cỡ được thì không có dải 4 dp ở mép: chuột ở đó thuộc về ứng dụng.
- **Biểu tượng** (`with_icon`): ảnh RGBA8 đã giải mã (`DecodedImage::from_rgba8`, hoặc `decode_png`), vuông, cạnh 16 đến 256 pixel. Hệ thống tự thu phóng.
- **Mã ứng dụng** (`with_app_id("org.example.Viewer")`), chỉ có tác dụng trên Linux: `app_id` của Wayland, `WM_CLASS` của X11. Đặt bằng tên tệp `.desktop`, bỏ đuôi, để màn hình nền lấy đúng tên và biểu tượng. Không đặt thì như trước.
- **Giá trị xấu**: `platform::run` trả lỗi trước khi mở cửa sổ, trên mọi nền tảng. `size` hoặc cỡ nhỏ nhất âm hay không hữu hạn, biểu tượng sai cỡ: `Error::InvalidSize`. Mã ứng dụng sai quy tắc (xem rustdoc của `with_app_id`): `Error::Window`.
- **Theme hệ thống**: `ctx.system_theme()` trả `Some(SystemTheme::Light)`, `Some(SystemTheme::Dark)`, hoặc `None` khi hệ thống không cho biết. Có giá trị từ sự kiện đầu tiên; `PlatformEvent::SystemThemeChanged { theme, .. }` phát khi người dùng đổi, và không tự xin khung. Engine chỉ báo, không đổi màu gì hộ ứng dụng.
- **Vật liệu nền** (`with_material(WindowMaterial::Mica)` hoặc `Acrylic`), chỉ có trên Windows 11 22H2 trở lên. Vật liệu hiện ở chỗ khung trong suốt, nên xoá khung bằng màu có alpha 0: `ctx.clear(Color::new(0.95, 0.95, 0.95, 0.0))`. Nơi không có vật liệu thì không lỗi: engine coi alpha của màu đó là 1, nên hãy chọn RGB làm nền đặc, đừng để RGB bằng 0 (là nền đen). Vật liệu theo chế độ sáng/tối của hệ thống, nên chỉ bật khi ứng dụng cũng theo `ctx.system_theme()`. `ctx.window_material()` cho biết có lộ ra được không; đọc lại ở `GpuRestored`. Không đổi được lúc cửa sổ đang mở. Khung có nền trong suốt tốn thêm một ảnh cỡ cửa sổ và một lượt vẽ; khung nền đặc thì không, trừ trên vài card cũ. Mới chạy trên một máy có card NVIDIA.

| Nền tảng | Cỡ nhỏ nhất, không đổi cỡ | Biểu tượng | Theme hệ thống |
|---|---|---|---|
| Windows | Có | Thanh tiêu đề, thanh tác vụ, Alt+Tab | Có; đang bật tương phản cao thì là `Light` |
| macOS (chưa chạy) | Có | Không, lấy từ gói ứng dụng | Có |
| Linux X11 | Có, tuỳ trình quản lý cửa sổ; Xfwm4 vẫn cho đổi cỡ và phóng to cửa sổ cố định | Có, tuỳ trình quản lý cửa sổ | `None` |
| Linux Wayland | Có | Không, lấy từ tệp `.desktop` | `None` |
| Web | Không, trang đặt cỡ canvas | Không, trang đặt favicon | Có |
| Android, iOS | Không, cửa sổ phủ màn hình | Không | `None` |

Tuỳ chọn không có tác dụng thì bị bỏ qua, không lỗi. Bảng suy từ mã, chưa kiểm trên cửa sổ thật: cách kiểm ở "Cần kiểm tay" (mục 9). Headless không có cửa sổ nên chỉ giả lập theme, bằng `InputScript` (mục 5).

### Thanh tiêu đề tự vẽ (Experimental)

Mục này là Experimental (còn ít được thử). Mặc định không đổi gì: cửa sổ mở với khung của hệ điều hành.

`WindowConfig::with_frame(WindowFrame::Custom)` bỏ thanh tiêu đề của hệ điều hành; ứng dụng vẽ thanh của mình trong vùng client và điều khiển cửa sổ bằng `ctx.window_command(..)`. Ví dụ chạy được: `cargo run -p pavo-engine --example custom_frame`.

```rust
use pavo_engine::geometry::{Point, Size};
use pavo_engine::input::{ButtonState, PointerButton};
use pavo_engine::platform::{Context, PlatformEvent, WindowCommand, WindowConfig, WindowFrame};

fn config() -> WindowConfig {
    WindowConfig::new("App", Size::new(960.0, 600.0)).with_frame(WindowFrame::Custom)
}

/// Vùng trống của thanh tiêu đề; `press` là chỗ nhấn trái, `None` nếu không giữ.
fn title_bar(event: &PlatformEvent, press: &mut Option<Point>, ctx: &mut Context) {
    match event {
        PlatformEvent::PointerButton { button: PointerButton::Primary, state, position, .. } => {
            *press = (*state == ButtonState::Pressed && position.y < 36.0).then_some(*position);
        }
        PlatformEvent::PointerMoved { position, .. } => {
            // Chờ rê quá 4 dp: kéo ngay lúc nhấn sẽ làm hỏng nhấp đúp.
            if press.is_some_and(|p| (position.x - p.x).hypot(position.y - p.y) > 4.0) {
                ctx.window_command(WindowCommand::Drag);
            }
        }
        PlatformEvent::PointerButton {
            button: PointerButton::Secondary,
            state: ButtonState::Released,
            position,
            ..
        } if position.y < 36.0 => ctx.window_command(WindowCommand::show_menu(*position)),
        _ => {}
    }
}
```

| Lệnh | Việc làm |
|---|---|
| `Drag` | Kéo cửa sổ theo chuột. Bị bỏ qua nếu nút trái không giữ. Kéo bắt đầu được thì ứng dụng nhận ngay một `PointerButton` nhả nút trái, và lần nhả thật không được giao nữa: mỗi lần nhấn vẫn có đúng một lần nhả. |
| `Minimize`, `Maximize`, `Restore`, `ToggleMaximize` | `Restore` chỉ bỏ phóng to, không mở lại cửa sổ đã thu nhỏ. |
| `Raise` | Mở lại cửa sổ nếu nó đang thu nhỏ, đưa lên trước và xin focus. Dùng khi phải hỏi người dùng, vd. còn việc chưa lưu mà `CloseRequested` tới lúc cửa sổ thu nhỏ. Lệnh lấy focus của ứng dụng đang dùng, nên chỉ gửi để đáp lại người dùng. |
| `WindowCommand::show_menu(điểm)` | Menu hệ thống tại điểm (dp). Windows và Wayland; nơi khác không làm gì. Gửi ở lần NHẢ nút phải: gửi lúc nhấn thì ứng dụng mất lần nhả. |
| `RequestAttention` | Xin chú ý mà không lấy focus, vd. việc nền đã xong trong lúc người dùng ở ứng dụng khác. Tự hết khi cửa sổ có focus; cửa sổ đang có focus thì không làm gì. |
| `Hide` | Ẩn cửa sổ (Experimental): rời màn hình, thanh tác vụ và Alt+Tab, ứng dụng chạy tiếp. Chỉ `Raise` hiện lại. Bị bỏ qua khi `Context::can_hide_window()` là `false`. |

- Đang thu nhỏ thì mọi lệnh trừ `Minimize`, `Raise`, `Hide` và `RequestAttention` bị bỏ qua. Đang ẩn thì chỉ `Raise` có tác dụng. Gọi `exit` trong cùng sự kiện thì lệnh bị bỏ.
- `Raise` có thể bị hệ thống từ chối (Windows, trình quản lý cửa sổ X11) và không làm gì trên Wayland, Android, iOS; trên web thì canvas nhận focus. Engine không báo lần từ chối và không tự xin chú ý thay cho nó, nên đừng coi là người dùng đã thấy cửa sổ: đổi thêm tiêu đề bằng `set_title`. Suy từ mã winit; trên cửa sổ thật mới kiểm một phần, trên Windows 11 ("Cần kiểm tay", mục 9).
- `RequestAttention` hiện ra thế nào là do hệ thống: Windows đánh dấu nút ở thanh tác vụ, macOS nảy icon ở Dock một lần, X11 đặt cờ "khẩn" cho trình quản lý cửa sổ, Wayland cần `xdg-activation` và tuỳ desktop. Android, iOS, web và headless không làm gì. Suy từ mã winit, **chưa thử trên desktop thật nào**.
- Cửa sổ chỉ hiện sau khung đầu tiên. Lệnh gửi trước đó (vd. `Maximize` ở `Resized` đầu tiên) được giữ lại, lệnh cuối thắng, và chạy ngay khi cửa sổ hiện.
- `PlatformEvent::MaximizedChanged(bool)` đến ngay trước `Resized` khi cửa sổ được phóng to hoặc thôi phóng to: dùng nó để đổi biểu tượng nút. Cửa sổ mở ra coi như `false`. Sự kiện này có với cả khung hệ thống.
- **Đổi cỡ do engine lo** (Windows, Linux): dải 4 dp sát mép, phần gần góc 12 dp đổi cỡ hai chiều. Chuột trong dải không tới ứng dụng: vào dải thì ứng dụng nhận `PointerLeft`, nhấn và cuộn trong dải bị bỏ. Đừng đặt thứ cần bấm ở đó; **thanh cuộn sát mép phải phải chừa lề ít nhất 4 dp**, nếu không nó bị che một phần. Không có dải khi đang phóng to, hoặc khi cửa sổ mở với `with_resizable(false)`.
- **Nút đóng**: gọi cùng một hàm với `PlatformEvent::CloseRequested`. `exit` thoát ngay, không phát `CloseRequested`, nên nút gọi thẳng `exit` sẽ bỏ qua hộp hỏi lưu của ứng dụng.
- **Hộp thoại che thanh tiêu đề**: engine không biết hộp thoại nào đang mở. Muốn vẫn kéo được cửa sổ thì ứng dụng phải xét thanh tiêu đề trước hộp thoại.
- **Windows**: vẫn có bóng và góc bo (Windows 11). Hệ điều hành vẽ một vạch 1 px ở mép trên và hàng pixel cuối bị cắt: đừng vẽ viền 1 px sát đáy. Trong lúc menu hệ thống mở hoặc đang kéo, vòng lặp do Windows giữ: khung có thể đứng. Hẹn giờ vẫn chạy khi đang kéo và khi menu hệ thống đang hiện, kể cả menu do `WindowCommand::show_menu` mở (trên Windows 11 ngày 2026-12-24, hẹn `exit` chạy đúng khi menu chuột phải của `custom_frame` đang mở). Menu đó mở ngay sau khi ứng dụng xử lý xong sự kiện; lời xin mới trong lúc nó còn mở, trong lúc menu Alt+Space mở hoặc đang kéo cửa sổ thì bị bỏ. `exit` gọi trong những lúc đó đóng menu, dừng kéo rồi thoát ngay (kiểm tay ngày 2026-12-24 đạt `exit` ở cả ba trường hợp và `show_menu` khi menu Alt+Space đang mở; `show_menu` khi đang kéo chưa kết luận). Bảng Snap Layouts khi rê lên nút phóng to chưa có.
- **macOS**: hệ điều hành vẫn vẽ ba nút ở góc trên trái, đè lên nội dung; đừng vẽ nút của mình và chừa khoảng 78 dp bên trái (chưa đo). **Linux**: không bóng, không góc bo. Cả hai chưa kiểm trên máy thật.
- **Bàn phím và trình đọc màn hình**: engine không đụng Alt+Space, Alt+F4, Win+mũi tên. Trình đọc màn hình chỉ thấy nút tự vẽ khi ứng dụng đưa nó vào cây trợ năng ("Trợ năng"), còn nút của hệ thống thì luôn thấy; đó là một lý do `System` là mặc định.

### Clipboard

Văn bản UTF-8, đọc danh sách tệp và đọc ảnh (cuối mục này). Không có HTML, primary selection X11. Kiểu ở `pavo_engine::clipboard`: `ClipboardError` (`#[non_exhaustive]`: `Unavailable`, `NotAllowed`, `NotText`, `NoFiles`, `TooLarge { len }`, `Os(String)`) và `MAX_CLIPBOARD_TEXT_BYTES` = 16 MiB (cho cả ghi và đọc).

- **Ghi** là lệnh hoãn: `ctx.set_clipboard_text(text)` kiểm độ dài ngay (`Err(TooLarge)`, lệnh trước đó giữ nguyên), áp sau `event`, lần gọi cuối thắng, chỉ áp khi cửa sổ có focus (theo `FocusChanged` cuối cùng; chưa nhận `FocusChanged` nào thì coi là có). Lỗi ghi của hệ điều hành KHÔNG được báo. Ghi rồi xin đọc trong cùng sự kiện chỉ chắc chắn đọc thấy văn bản vừa ghi khi hệ điều hành ghi thành công. Nếu hệ điều hành từ chối ghi (lỗi không được báo) mà yêu cầu đọc đủ điều kiện (cử chỉ `Key`/`PointerButton` và cửa sổ có focus), đọc trả nội dung clipboard lúc đó, có thể là nội dung cũ. Ghi bị bỏ vì không focus thì yêu cầu đọc cùng sự kiện cũng không đủ điều kiện (cùng cổng focus): kết quả là `Err(NotAllowed)`, không thấy nội dung cũ.
- **Đọc** là yêu cầu: `ctx.request_clipboard_text()`, rồi nhận `PlatformEvent::ClipboardText(result)` ngay sau sự kiện đã xin, trước mọi sự kiện input/hẹn giờ kế tiếp và (nếu sự kiện đã xin là `RedrawRequested` có `Frame`) TRƯỚC `Frame` của chính khung đó. Phản hồi không mang mã yêu cầu, nên thứ tự là thứ duy nhất để ghép: các phản hồi luôn đến theo đúng thứ tự yêu cầu. Nếu cả callback `RedrawRequested` và callback `Frame` cùng xin đọc thì app nhận `ClipboardText` (của `RedrawRequested`), `Frame`, rồi `ClipboardText` (của `Frame`). Gọi `exit` thì không nhận thêm sự kiện nào, kể cả phản hồi đang chờ.
- **Cổng cử chỉ + focus:** chỉ đọc khi yêu cầu được gửi trong lúc xử lý `Key` hoặc `PointerButton` (nhấn hoặc nhả) và cửa sổ có focus; ngược lại `Err(NotAllowed)` và clipboard không bị đọc. Dán bằng phím tắt hay chuột giữa được phép; đọc từ hẹn giờ, `TextInput` hay yêu cầu không có cử chỉ (vd. OSC 52 trong terminal) bị từ chối. Yêu cầu gửi trong chính `ClipboardText` bị bỏ qua (không có kết quả) để không thành vòng lặp.
- **Kết quả đọc:** `Ok(text)` đúng từng byte, không rỗng; `Err(NotText)` khi không có văn bản hoặc văn bản rỗng; `Err(TooLarge { len })` khi quá 16 MiB (nội dung bị bỏ; xem phạm vi của trần ngay dưới); `Err(Unavailable)` khi không mở được clipboard (vd. Linux không có display); `Err(Os(..))` cho lỗi khác (vd. tiến trình khác đang giữ clipboard). Đọc chạy đồng bộ trên luồng vòng lặp: clipboard rất lớn có thể làm chậm một khung. Trên Linux, ứng dụng kia không trả lời thì lời đọc chờ khoảng 4 giây cho mỗi kiểu văn bản, tối đa 24 giây; trên đường Wayland chỉ một kiểu được hỏi, nên khoảng 4 giây im lặng là thôi. **Phạm vi của trần 16 MiB:** trên Linux và Windows, văn bản dài hơn bị từ chối trước khi engine chép nó; `len` trên Linux có thể nhỏ hơn độ dài thật (luôn quá trần), trên Windows là độ dài thật (và Windows có thể đã tự đưa dữ liệu vào tiến trình). Trên macOS, trần chỉ giới hạn dữ liệu TRẢ CHO ỨNG DỤNG, không giới hạn lượng backend hệ điều hành đọc hay cấp phát: backend (`arboard`) trả trọn chuỗi rồi engine mới so độ dài và bỏ nếu quá. Chi phí đó với clipboard lớn hơn 16 MiB chưa đo.
- **Quyền riêng tư:** engine không log nội dung; `Debug`/`Display` của `ClipboardError` không chứa nội dung. `Debug` của sự kiện `ClipboardText(Ok(..))` thì có in văn bản: app đừng log nó.
- **Headless:** clipboard trong bộ nhớ của lần chạy, bắt đầu rỗng (đọc ngay thì `Err(NotText)`), không chạm clipboard của hệ thống; luôn coi là có focus; cổng cử chỉ vẫn áp với sự kiện của `InputScript`. `ClipboardText` không đưa được vào kịch bản (`Error::InvalidEvent`).
- **Cài đặt:** trên Windows đường cửa sổ gọi thẳng Win32, mỗi lần đọc hay ghi mở clipboard rồi đóng ngay; clipboard đang bị chương trình khác giữ thì thử lại 5 lần cách nhau 5 ms (ảnh: 10 lần), rồi trả `Os`. Trên Linux nó dùng mã của engine, nói Wayland qua `wayland-client` và X11 qua `x11rb`; trên macOS nó dùng `arboard` 3.7 (`default-features = false`). Hai hệ này giữ clipboard suốt vòng đời cửa sổ. Linux: ở lần dùng đầu, engine chọn một đường cho văn bản và giữ tới khi cửa sổ đóng: Wayland nếu compositor có `ext-data-control-v1` hay `zwlr_data_control_manager_v1`, không thì X11 hay XWayland (không có cả hai thì `Unavailable`). Danh sách tệp luôn đi X11 hay XWayland. Trên Wayland, kiểu được hỏi là `text/plain;charset=utf-8`, rồi `UTF8_STRING`, rồi các tên khác của văn bản thuần (`text/plain`, `TEXT`, `STRING`), sau cùng là kiểu văn bản đầu tiên mà ứng dụng kia đưa ra, kể cả `text/html` hay JSON. Nội dung đã chép mất khi cửa sổ đóng, trừ khi có trình quản lý clipboard: trên X11, lúc đóng, engine nhờ nó giữ hộ và chờ tối đa 100 ms (văn bản dài: 100 ms từ lần nó lấy gần nhất, cả việc tối đa 4 giây); trên Wayland nó phải tự lấy từ trước. Phần Linux mới thử bằng X server giả và compositor giả, chưa trên desktop thật. Web (`wasm32`): clipboard hệ thống chưa được hỗ trợ (clipboard của trình duyệt là scheduler web). Trên `wasm32`, `platform::run` trả `Error::EventLoop` trước khi dựng backend cửa sổ nên app không tới được clipboard hệ thống; backend cửa sổ trên `wasm32` là một stub mà đọc/ghi đều trả `Unavailable` (`Unavailable` chỉ là kết quả của stub đó). Headless trên `wasm32` vẫn dùng clipboard trong bộ nhớ như trên native.

```rust
// Trong `App::event` (đầy đủ ở doctest của `Context::request_clipboard_text`).
match event {
    PlatformEvent::Key { key: Key::Character(c), state: ButtonState::Pressed, modifiers, .. }
        if modifiers.ctrl && modifiers.shift && c.eq_ignore_ascii_case("v") =>
    {
        ctx.request_clipboard_text();
    }
    PlatformEvent::ClipboardText(Ok(text)) => { /* dán `text` */ }
    PlatformEvent::ClipboardText(Err(error)) => eprintln!("không dán được: {error}"),
    _ => {}
}
```

**Danh sách tệp (Experimental).** `ctx.request_clipboard_files()`, rồi nhận `PlatformEvent::ClipboardFiles(result)`. Cùng cổng cử chỉ và focus với văn bản.

- `Ok(paths)` không rỗng, đường dẫn tuyệt đối, có thể là thư mục; `Err(NoFiles)` khi clipboard không có tệp. Không giới hạn số tệp.
- Muốn nhận cả chữ lẫn tệp khi dán: xin cả hai trong cùng sự kiện, `ClipboardText` tới trước. Xin trong chính phản hồi thì bị bỏ qua.
- Không biết người dùng đã chép hay cắt: đừng xoá tệp gốc. Chưa ghi được danh sách tệp.
- Lời đọc chặn vòng lặp: trên X11 tối đa khoảng 4 giây khi ứng dụng giữ clipboard không trả lời, lâu hơn nếu xin cả chữ. Linux có thể thiếu tệp mà không báo (tên không phải UTF-8, `file://máy/...`). `Debug` in đường dẫn, đừng log.
- Windows, macOS, X11 (Wayland qua XWayland). Web và di động: `Err(Unavailable)`; headless: `Err(NoFiles)`. Chưa thử với trình quản lý tệp thật.

**Ảnh (Experimental, Windows, Linux và macOS).** `ctx.request_clipboard_image(DecodeLimits::default())`, rồi nhận `PlatformEvent::ClipboardImage(result)`. Cùng cổng cử chỉ và focus với văn bản.

- `Ok(image)` là `DecodedImage`, đưa thẳng cho `create_texture`. Ảnh tới sau vài sự kiện khác vì được giải mã ở luồng khác; lời từ chối thì tới ngay sau sự kiện đã xin (trên Linux chỉ `NotAllowed`; mọi câu trả lời khác tới sau).
- `Err(NoImage)`: clipboard không có ảnh đọc được. `Err(Image(Error::Budget))`: vượt `limits`; dữ liệu quá lớn thì không được chép, hoặc bị cắt ở giới hạn khi hệ thống không cho biết trước cỡ (Wayland, ảnh lớn trên X11). `Err(Image(Error::Image))`: ảnh hỏng hoặc kiểu lạ.
- Mỗi lúc một ảnh. Lời xin được nhận khi câu trả lời của nó sẽ tới sau: Windows và macOS khi đã chép dữ liệu, Linux là mọi lời không bị `NotAllowed` (cả khi rốt cuộc không có ảnh). Chưa có câu trả lời đó thì lời xin mới bị bỏ: không đọc gì, `limits` của nó không dùng, không sự kiện nào trả lời, kể cả `NotAllowed`. `ClipboardImage` không nói nó trả lời lời xin nào: đó là lời đã nhận, với `limits` của lời đó. Nhiều lời trong một sự kiện là một, lấy `limits` của lời cuối. Câu từ chối tới ngay (web, Android, iOS, headless cũng vậy) không chặn lời sau.
- Windows: đọc định dạng `PNG`, rồi `CF_DIBV5` (16, 24, 32 bit, không nén). Alpha bằng 0 khắp nơi là ảnh đục. Linux và macOS: chỉ PNG. Bỏ qua hồ sơ màu.
- Linux đọc ở luồng khác, không chặn vòng lặp. Ứng dụng kia im lặng 10 giây, chưa gửi xong sau 30 giây, hay đóng giữa chừng: `Err(Os(..))` (ảnh tới thiếu trên Wayland: `Err(Image(Error::Image))`).
- Phiên Wayland dùng giao thức `ext-data-control-v1`, hay `zwlr_data_control_manager_v1` trên compositor wlroots cũ; compositor không có giao thức nào trong hai (GNOME) thì đi qua XWayland, không có cả XWayland thì `Err(Unavailable)`. Có compositor chỉ cho XWayland thấy clipboard khi một cửa sổ X11 có focus: khi đó là `Err(NoImage)`. Chưa thử trên desktop Linux thật.
- macOS đọc ở vòng lặp, như văn bản; mới kiểm biên dịch, chưa chạy trên máy Mac.
- Web, di động: `Err(Unavailable)`; headless: `Err(NoImage)`. Chưa ghi được ảnh.

### Hộp thoại chọn tệp (Experimental)

Bật Cargo feature `file-dialog` của `pavo-engine` (tắt mặc định). Trên Windows và trên Linux cờ này thêm một module `unsafe`; trên macOS nó thêm crate `rfd`: phát hành cho macOS thì kèm [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md).

```rust
// Trong `App::event` (đầy đủ ở doctest của `Context::open_file_dialog`).
let dialog = FileDialog::open_file().with_filter("Images", &["png", "jpg"]);
if !ctx.open_file_dialog(dialog) { /* đang có hộp thoại khác, hoặc nền này không có */ }
// Sau đó:
PlatformEvent::FileDialogClosed(Ok(paths)) => { /* không rỗng */ }
PlatformEvent::FileDialogClosed(Err(FileDialogError::Cancelled)) => { /* người dùng huỷ */ }
PlatformEvent::FileDialogClosed(Err(error)) => { /* không mở được: báo người dùng */ }
```

- `FileDialog::open_file()`, `open_files()`, `open_folder()`, `save_file()`; thêm `with_title`, `with_directory`, `with_file_name`, `with_filter`. `save_file` chỉ trả đường dẫn, không ghi gì. Trên Windows, engine đổi `/` trong đường dẫn của `with_directory` thành `\`: hộp thoại của Windows có thể bỏ qua thư mục viết với `/`.
- Vòng lặp vẫn chạy khi hộp thoại mở. Mỗi lúc một hộp thoại.
- Huỷ (`Cancelled`) và lỗi (`Failed`) là điều hệ thống nói ra trên Windows và Linux, không đoán theo thời gian. **Giới hạn:** trên Linux, câu trả lời "kết thúc cách khác" của portal có hai nghĩa: tới trong 100 ms là `Failed`, muộn hơn là `Cancelled`. Trên macOS `rfd` không báo lỗi, nên engine coi "không chọn gì" tới trong 100 ms là `Failed`; từ chối chậm hơn thì vẫn ra `Cancelled`.
- Trên Linux hộp thoại đến từ portal của desktop. Portal không có, từ chối hay không nhận lời xin trong 25 giây thì hỏi `zenity`; thiếu cả hai là `Failed`. Portal đã nhận rồi biến mất cũng là `Failed`. Hộp thoại của portal gắn với cửa sổ của ứng dụng, trên X11 và trên Wayland. **Giới hạn:** trên Wayland cần compositor có `xdg-foreign`; không có, hay nó không trả lời trong 1 giây, thì hộp thoại có thể nằm sau cửa sổ, và cửa sổ vẫn nhận phím, chuột. Cửa sổ Wayland sống tới khi hộp thoại đóng, kể cả khi vòng lặp đã kết thúc. Mới thử với compositor giả.
- **Giới hạn:** chọn một mục không có đường dẫn tệp (vd. ảnh trên điện thoại cắm USB ở Windows, URI từ portal không phải `file://` ở Linux) cũng ra `Cancelled`. Chọn nhiều tệp: một mục như vậy làm cả lượt ra `Cancelled` trên Windows; trên Linux mục đó bị bỏ khỏi danh sách.
- Headless, web, Android, iOS: `open_file_dialog` trả `false`. Kịch bản headless chứa được `FileDialogClosed`, để thử cách ứng dụng xử lý câu trả lời.
- Đã chạy bằng script trên Windows 11. Trước bản 1.3.0 đã thử tay trên một máy Windows 11: chọn thư mục, chọn nhiều tệp, chọn chỗ lưu; chưa bấm Huỷ bằng tay. Những lần đó là với `rfd`; mã mới của Windows và Linux chưa ai thử với hộp thoại thật. macOS chưa chạy. Các bước: [`CHECK-FILE-DIALOG.md`](CHECK-FILE-DIALOG.md).

### Mở tệp bằng ứng dụng mặc định (Experimental)

Bật Cargo feature `open-file` (tắt mặc định, không thêm gói nào).

> **Mở một chương trình là chạy nó.** Trên Windows lời gọi này chạy `.exe`, `.bat`, `.cmd`, `.msi`, `.lnk`, `.js` và mọi loại mà bấm đúp chạy được; hệ khác cũng có những loại như vậy. Engine **không** lọc loại tệp. Ứng dụng phải tự quyết loại nào được mở, bằng danh sách đuôi **được phép** (danh sách đuôi cấm không bao giờ đủ), và không đưa vào đường dẫn không tin được: từ tài liệu, tin nhắn, tệp nén hay mạng. Đuôi được phép **không** làm tệp lạ thành an toàn: Windows xét đuôi, còn desktop Linux xét cả nội dung, nên `film.mp4` có thể mở bằng thứ không phải trình phát.

```rust
// Trong `App::event` (đầy đủ ở doctest của `Context::open_with_default_app`).
if may_open(&path) && let Err(error) = ctx.open_with_default_app(&path) { /* Unsupported hay Busy; không có sự kiện */ }
// Sau đó, đúng một lần cho mỗi lời gọi trả `Ok`:
PlatformEvent::FileOpened { result: Ok(()), .. } => { /* hệ thống đã nhận tệp */ }
PlatformEvent::FileOpened { result: Err(OpenFileError::NoApplication), .. } => { /* chưa cài ứng dụng nào cho loại này */ }
PlatformEvent::FileOpened { path, result: Err(error) } => { /* NotFound, Failed(lý do) */ }
```

- Chỉ nhận đường dẫn của một tệp đang có. URL bị coi là tên tệp nên ra `NotFound`; thư mục bị từ chối; không có tham số.
- Không chặn vòng lặp. Tối đa tám tệp và liên kết đang mở cùng lúc, quá thì `Busy`. Thoát trước khi có câu trả lời thì tệp có thể không mở.
- `Ok` là hệ thống đã nhận, không phải ứng dụng kia đã hiện được tệp.
- Windows: `ShellExecuteExW`. Không biết loại tệp thì Windows có thể tự hỏi người dùng, và đó cũng là `Ok`. Nhận đường dẫn dài và dạng `\\?\`, trừ tên mà shell hiểu thành tên khác (tệp hay thư mục kết thúc bằng dấu chấm hoặc dấu cách, tên thiết bị ở dạng `\\?\`): `Failed`. Ứng dụng được mở có đọc nổi đường dẫn dài không là việc của nó.
- Linux: `xdg-open`; không có nó thì `Unsupported`. Nó còn chạy sau 5 giây thì coi là đã mở. Đường dẫn có ký tự xuống dòng hay dấu `\`: `Failed`, vì `xdg-open` có thể hiểu thành tệp khác. macOS: `/usr/bin/open`.
- Headless, web, Android, iOS: `Unsupported`. Kịch bản headless chứa được `FileOpened`.
- **Mức đã kiểm:** test tự động với hệ thống giả; mã Windows mới được biên dịch, mã riêng của macOS thì chưa. Chưa mở ứng dụng thật nào. Các bước: [`CHECK-OPEN-FILE.md`](CHECK-OPEN-FILE.md).

### Mở liên kết bằng trình duyệt (Experimental)

Cùng Cargo feature `open-file`. Dùng được cho liên kết trong nội dung không tin được, như một câu trả lời chat:

```rust
// Trong `App::event`, khi người dùng bấm vào liên kết (đầy đủ ở doctest của `Context::open_in_browser`).
if let Err(error) = ctx.open_in_browser(&target) { /* bị từ chối, Unsupported hay Busy; không có sự kiện */ }
// Sau đó, đúng một lần cho mỗi lời gọi trả `Ok`:
PlatformEvent::LinkOpened { result: Err(error), .. } => { /* NoApplication, Failed(lý do) */ }
```

- **Chỉ `http://` và `https://`**, chữ hoa hay thường, có tên máy, tối đa 2048 byte. Mọi thứ khác là lỗi nêu lý do: `NotWeb`, `NoHost`, `TooLong`, hay `Character(ký tự)` khi có khoảng trắng, ký tự điều khiển, ký tự đảo chiều chữ hay không hiện gì, hoặc một trong `"<>\^{|}` và dấu huyền ngược. Engine không sửa và không mã hoá hộ.
- **Phần trước đường dẫn phải nói rõ máy nào:** `https://bank.example@other.example/` mở `other.example`, nên `@` ở đó là `UserName` (sau tên máy thì `@` là ký tự thường). Tên máy chỉ có chữ, số, `-`, `.`, `_`, không có `%`, ký hiệu hay chữ toàn hình; cổng phải là số.
- Liên kết sai bị từ chối như nhau trên mọi nền, kể cả headless. `open_file::check_link` là chính phép kiểm đó, cho ứng dụng muốn biết trước.
- **Trang được mở vẫn có thể xấu.** Chỉ gọi khi người dùng bấm, và hiện cả đích: chữ của liên kết và nơi nó dẫn tới là hai thứ, và chữ của bảng chữ cái khác có thể trông như chữ Latin.
- Không chặn vòng lặp. Tệp và liên kết dùng chung tám chỗ. `Ok` là hệ thống đã nhận liên kết, không phải trang đã hiện. Nếu người dùng hay hệ thống đã chọn một ứng dụng khác cho địa chỉ web thì ứng dụng đó mở ra.
- Windows: `ShellExecuteExW`; Linux: `xdg-open`, không có nó thì `Unsupported`; macOS: `/usr/bin/open`. Headless, web, Android, iOS: `Unsupported`. Kịch bản headless chứa được `PlatformEvent::link_opened(url, result)`.
- **Mức đã kiểm:** test tự động với hệ thống giả. Chưa mở trình duyệt thật nào. Các bước: [`CHECK-OPEN-FILE.md`](CHECK-OPEN-FILE.md).

### Chỉ một bản chạy (Experimental)

Bật Cargo feature `single-instance` (tắt mặc định, không thêm gói nào). `claim` gọi trước khi mở cửa sổ:

```rust
use pavo_engine::platform::instance::{Claim, Launch, claim};

match claim("org.example.Viewer", &Launch::of_this_process())? {
    Claim::First(instance) => { /* giữ `instance` trong ứng dụng rồi mở cửa sổ */ }
    _ => return Ok(()), // bản đang chạy đã nhận tham số
}
// Trong `App::event`: `instance.attach(ctx.proxy())` ở sự kiện đầu; ở `PlatformEvent::Woken` thì lấy hết `instance.take()`.
```

- `Launch` có `arguments()` (không gồm tên chương trình) và `directory()`; nối hai thứ để ra đường dẫn đúng.
- Bản sau chỉ thoát khi ứng dụng của bản đầu đã `take`. Bản đầu thoát trước đó thì bản sau thành bản đầu. Quá 10 giây: `InstanceError::NoAnswer`.
- Engine không tự đưa cửa sổ lên: gửi `WindowCommand::Raise`. Trên Wayland lệnh đó không làm gì.
- Chỉ cùng người dùng gửi được. Windows: còn phải cùng phiên và cùng mức quyền (nâng quyền hay không). Linux: mỗi màn hình (`WAYLAND_DISPLAY`, `DISPLAY`) một bản.
- Tối đa 1 MiB tham số, 2 giây để gửi xong, 32 lần mở nằm chờ.
- macOS: Finder và Dock tự đưa bản đang chạy lên mà không mở tiến trình thứ hai, nên không có `Launch` nào; engine chưa báo tệp được mở theo cách đó.
- Web, Android, iOS và hệ khác: `claim` luôn trả `First`, không có lần mở nào tới.
- **Mức đã kiểm:** test tự động trên Linux, có hai tiến trình thật. Mã Windows và macOS mới được biên dịch. Chưa thử với cửa sổ thật.

### Icon khay (Experimental)

Cần cờ `tray` (tắt mặc định): `pavo-engine = { ..., features = ["tray"] }`. Trên Windows phần lớn các bước đã chạy bằng script; trên Linux mới chạy với một desktop giả ([`CHECK-TRAY.md`](CHECK-TRAY.md)).

```rust,ignore
use pavo_engine::platform::tray::{Tray, TrayConfig, TrayEvent, TrayMenu};

let menu = TrayMenu::new().item("open", "Open").separator().item("quit", "Quit");
let config = TrayConfig::new("org.example.App", icon).with_tooltip("Running").with_menu(menu);
let (send, events) = std::sync::mpsc::channel();
let tray = Tray::new(config, move |event| { let _ = send.send(event); })?;
for event in events {
    match event {
        TrayEvent::Activated { .. } => open_window(),
        TrayEvent::MenuItem { id, .. } if id == "open" => open_window(),
        TrayEvent::MenuItem { id, .. } if id == "quit" => break,
        _ => {}
    }
}
```

- **Không cần cửa sổ.** `Tray` có luồng riêng, không tạo vòng lặp sự kiện, GPU hay font. Thả nó ra thì icon mất.
- **Hàm gọi lại** chạy trên luồng của khay, từng sự kiện một. Hãy trả về nhanh: gửi vào kênh rồi thôi. Trong đó gọi `set_tooltip`, `set_icon`, `set_menu` hay thả `Tray` đều được. Nó panic thì chỉ khay dừng, và các hàm `set_*` trả `TrayError::Closed`; ứng dụng biên dịch với `panic = "abort"` thì cả tiến trình dừng.
- **Khay tự dừng:** hệ thống từ chối một lần cập nhật rồi từ chối cả icon mới, cửa sổ ẩn của khay trên Windows bị huỷ, hay mất kết nối D-Bus trên Linux, thì ứng dụng nhận `Stopped { error }`, là sự kiện cuối cùng. Muốn thử lại thì thả `Tray` và tạo cái mới. Trên Linux, engine tự kết nối lại một lần trước khi báo; mất lần nữa trong 10 giây thì dừng luôn. D-Bus bị treo mà không đóng kết nối thì engine không biết.
- **Có cửa sổ trong cùng tiến trình:** gửi vào kênh rồi gọi `Proxy::wake`, đọc kênh khi nhận `PlatformEvent::Woken`. `platform::run` chỉ gọi được một lần: muốn icon còn sau khi vòng lặp kết thúc thì để tiến trình nền giữ khay, giao diện là tiến trình riêng.
- **Ẩn cửa sổ xuống khay:** `WindowCommand::Hide`, hiện lại bằng `Raise`. Chỉ ẩn khi icon đang hiện, không thì người dùng không còn đường mở lại: bật `TrayConfig::with_icon_events(true)`, ẩn sau `IconChanged { shown: true }`, và gửi `Raise` khi nhận `shown: false` hay `Stopped`. `pavo-ui` tự làm các việc này (`UiCx::hide_to_tray`). Wayland không ẩn được cửa sổ (`Context::can_hide_window`).
- **Luôn có mục mở ứng dụng trong menu:** vài desktop Linux mở menu khi bấm trái thay vì gửi `Activated`.
- **Linux có thể không có khay** (GNOME cần phần mở rộng AppIndicator). Khi đó `Tray::new` vẫn thành công và ứng dụng nhận `AvailabilityChanged { available: false }`; đừng ẩn giao diện lúc này. Không có D-Bus phiên thì là `TrayError::Unavailable`.
- **Dấu chọn** của `check_item` là của ứng dụng: bấm vào không tự đổi, muốn đổi thì gọi `set_menu`. Mã mục phải khác rỗng và không trùng.
- **Icon** vuông, cạnh 16 đến 256 pixel, nên từ 32 trở lên để nét ở tỷ lệ màn hình cao. **Tooltip** là chữ thuần; Windows hiện tối đa 127 đơn vị UTF-16.
- `activation_token` (chỉ Linux, Wayland): đặt vào biến `XDG_ACTIVATION_TOKEN` của tiến trình mở cửa sổ. Cửa sổ của engine chưa đọc biến này.
- Windows: cần Windows 10 bản 1607 trở lên. Luồng khay tự đặt chế độ DPI theo từng màn hình (hàm gọi lại cũng chạy ở chế độ đó), nên không phải khai DPI trong manifest. Explorer chưa chạy hay khởi động lại thì icon tự hiện khi nó sẵn sàng. Explorer bận nên chưa nhận icon, tooltip hay ảnh mới thì engine tự thử lại sau 1, 2, 4… giây, cách nhau tối đa 30 giây, tới khi được; icon đang hiện vẫn giữ nguyên trong lúc đó. Cả hai trường hợp không có sự kiện nào. Tiến trình bị giết có thể để lại icon tới khi rê chuột qua.
- macOS, web, Android, iOS: `TrayError::Unsupported`.

### Thông báo của hệ thống (Experimental)

Cần cờ `notifications` (tắt mặc định, kéo theo `tray`): `pavo-engine = { ..., features = ["notifications"] }`. **Chưa thử với thông báo thật nào** ([`CHECK-NOTIFICATIONS.md`](CHECK-NOTIFICATIONS.md)).

```rust,ignore
use pavo_engine::platform::notification::{Notification, NotificationEvent, Notifier};

let notifier = Notifier::new()?; // giữ lại chừng nào còn muốn nhận cú bấm
let done = Notification::new("Backup finished", "1204 files").with_app_name("Backup").with_click(true);
notifier.send(done, move |event| { let _ = send.send(event); })?;
// ở nơi đọc kênh:
match event {
    NotificationEvent::Sent { .. } => {}
    NotificationEvent::Failed { error, .. } => eprintln!("{error}"),
    NotificationEvent::Clicked { .. } => open_window(),
    _ => {}
}
```

- **Không chặn.** `send` xếp hàng rồi trả về; một luồng riêng nói chuyện với hệ thống và chạy hàm gọi lại. Hãy trả về nhanh từ hàm đó; nó panic thì `Notifier` dừng. Quá 16 thông báo đang chờ thì `Busy`.
- **`Sent` là hệ thống đã nhận**, không phải người dùng đã thấy. Không hệ nào báo khi thông báo bị tắt hay bị giữ lại.
- **Chữ thuần:** markup hiện nguyên văn, ký tự điều khiển bị bỏ. Tiêu đề tối đa 63 đơn vị UTF-16 (`TITLE_LIMIT`), nội dung 255 (`BODY_LIMIT`); dài hơn thì bị cắt và có `…`. Không có chữ nào thì `Empty`.
- **Windows:** mỗi thông báo có một icon tạm ở khay, mang tên tệp chạy và icon chung. Bấm được trong tối đa 60 giây, cùng lúc tối đa bốn cái, và mất khi thả `Notifier`. Explorer vắng hay bận thì `Failed`.
- **Linux:** cần máy chủ thông báo của desktop, và máy chủ có khả năng `actions` thì cú bấm mới về (`Sent { click }` cho biết). Mỗi lời gọi chờ tối đa 5 giây rồi `TimedOut`; thông báo vẫn có thể hiện ra sau đó.
- Đừng để cú bấm là đường duy nhất tới một việc: người dùng có thể đóng thông báo.
- macOS, web, Android, iOS: `Notifier::new` trả `NotificationError::Unsupported`.

### Trợ năng (Experimental)

Trình đọc màn hình không thấy gì trong một cửa sổ chỉ có hình vẽ. Ứng dụng đưa cho engine một cây "đây là nút Lưu, đây là ô Họ tên", engine nối nó với UI Automation của Windows. Nền khác chưa có: `accessibility_active()` luôn `false`, không lỗi. Kiểu nằm ở `pavo_engine::accessibility`. Dùng pavo-ui thì không phải làm phần này: nó tự dựng cây.

```rust
PlatformEvent::AccessibilityRequested => self.send_tree(ctx),
PlatformEvent::AccessibilityAction { target, action, .. } => {
    // Giao diện có thể đã đổi từ lúc trình đọc hỏi: kiểm lại rồi mới làm, bằng đúng hàm mà chuột và phím dùng.
    if target == SAVE && action == AccessAction::Press && self.can_save() {
        self.save();
    }
    self.send_tree(ctx);
}
```

- **Bật theo nhu cầu.** Chưa ai hỏi thì engine không giữ gì và `accessibility_active()` là `false`. Khi có chương trình hỏi, engine phát `AccessibilityRequested` một lần: đưa cây ngay trong sự kiện đó. Từ đó gửi lại cả cây mỗi khi nội dung, vị trí hay focus đổi; engine tự so và chỉ báo phần khác. Đừng đợi `RedrawRequested`: cửa sổ thu nhỏ không có khung nào. Windows không báo khi trình đọc tắt, nên đã bật thì bật tới khi cửa sổ đóng.
- **Cây.** `AccessTree::new(gốc, focus)` rồi `push(id, node)`. Node dựng bằng `AccessNode::new(role)` và `with_*`; khung tính bằng dp trong cửa sổ, engine lo tỷ lệ. Gốc nên là `AccessRole::Window`, không đặt tên thì engine điền tiêu đề cửa sổ. Id do ứng dụng cấp; đừng dùng lại id của thứ đã mất. Mỗi node phải khai hành động nó nhận (`with_action`), kể cả `Focus`.
- **Cây được kiểm trước khi giao:** gốc và focus phải có trong cây, mỗi node một cha, không vòng, số hữu hạn, trong các trần `MAX_ACCESS_NODES`, `MAX_ACCESS_TEXT_BYTES`, `MAX_ACCESS_DEPTH`, `MAX_ACCESS_RUN_CHARACTERS` (255). Gốc được đổi giữa hai cây. Sai thì `Err(InvalidAccessibilityTree)`, không panic.
- **Ô nhập** cần con là các `TextRun` (một đoạn cho mỗi dòng nhìn thấy, dòng dài thì nhiều đoạn nối bằng `with_next_on_line`), nếu không trình đọc không đọc được từng ký tự. Vị trí ký tự lấy từ bảng vị trí con trỏ của chữ. Đoạn rỗng chỉ dùng cho ô không có chữ. Chữ kết thúc bằng ngắt dòng thì dòng cuối trống là một đoạn có đúng một `\n` giả: không đưa nó vào giá trị của ô, và coi vị trí sau nó là cuối chữ.
- **Hành động** tới ở luồng vòng lặp, tối đa 64 yêu cầu chờ, quá thì bỏ. Nó không phải cử chỉ người dùng: `request_clipboard_text` trong đó trả `NotAllowed`.
- **Riêng tư.** Mọi chương trình cùng phiên đăng nhập có thể dùng UI Automation đều đọc được cây, gồm cả chữ trong ô nhập. Đừng đưa mật khẩu hay bí mật vào cây. `Debug` của cây và của hành động không in nội dung.
- **Giới hạn đã biết.** Chương trình cùng phiên đăng nhập gửi giá trị là UTF-16 hỏng (nửa cặp surrogate) qua UI Automation (`IValueProvider::SetValue`) thì AccessKit panic và tiến trình dừng. Engine không chặn được; phải sửa ở AccessKit. Biết từ đọc mã, chưa thử.
- **Giấy phép.** Bản Windows chứa ba crate `accesskit*`, có phần lấy từ Chromium. Mọi ứng dụng, trên mọi hệ điều hành, phải kèm [`THIRD_PARTY_NOTICES.md`](../THIRD_PARTY_NOTICES.md) khi phát hành, vì bản nào cũng chứa dữ liệu của Unicode.
- **Headless:** `HeadlessConfig::with_accessibility(true)` coi như có trình đọc hỏi ngay sau `Resized` đầu tiên; `HeadlessRunner::run_with_accessibility` đưa mỗi cây hợp lệ cho hàm gọi lại; `InputScript` nhận `PlatformEvent::accessibility_action(...)`.

Chưa nghe thử bằng Narrator hay NVDA trên bản này: các bước phải làm ở [`CHECK-ACCESSIBILITY.md`](CHECK-ACCESSIBILITY.md). Kiểm tự động trên Windows: `tools/accessibility/uia_check.ps1` và `uia_stress.ps1`, với ví dụ `accessibility_window`. `uia_tree.ps1 -Id <mã tiến trình>` in cây mà Windows nhận được từ một cửa sổ đang chạy.

### Android (Experimental)

Trên Android, `platform::run` trả `Error::EventLoop`: vòng lặp cần `AndroidApp`. Ứng dụng là thư viện `cdylib` xuất `android_main(android_app: AndroidApp)` và gọi `platform::android::run(android_app, config, app)`; `AndroidApp` nằm ở `platform::android`. Engine bật `NativeActivity`. Module này chỉ có khi biên dịch cho Android. Đã chạy trên một điện thoại arm64, Android 13, từ mã trong repo, không vá thêm (2026-12-24): khởi động, chữ sans và đơn cách, dấu tiếng Việt và chữ số đúng, khoảng 145 khung/giây trên màn hình 144 Hz. Chưa xem chữ serif và bộ nhớ khi nạp phông. iOS chưa chạy lần nào.

### Vùng an toàn (Experimental)

Trên điện thoại, cửa sổ phủ cả màn hình nên thanh trạng thái, thanh điều hướng và tai thỏ che một phần nội dung. `ctx.safe_area_insets()` trả lề bị che ở bốn cạnh (`geometry::EdgeInsets { left, top, right, bottom }`, dp, không âm), tính theo cửa sổ:

```rust
PlatformEvent::Resized { .. } | PlatformEvent::SafeAreaChanged { .. } => {
    self.padding = ctx.safe_area_insets();
    ctx.request_redraw();
}
```

- Engine không tự thu nhỏ vùng vẽ và không dịch toạ độ: vẽ nền tràn cả cửa sổ, đặt nội dung và nút bấm bên trong các lề.
- `Resized` đầu tiên đã có giá trị đúng nếu hệ thống đã báo. `PlatformEvent::SafeAreaChanged { insets, .. }` chỉ phát khi giá trị khác lần báo trước (mốc đầu là 0), sau `Resized` nếu cả hai cùng đổi, và không tự xin khung. Xoay máy 180° không đổi cỡ nên chỉ có sự kiện này.
- Desktop và web luôn 0 và không phát sự kiện. Trang web tự đặt canvas trong vùng an toàn bằng CSS `padding: env(safe-area-inset-*)`.
- Kiểm trong test: đưa `SafeAreaChanged` vào `InputScript` (mục 5).

Giới hạn:

- **Android 15 trở lên với `targetSdk` 35** (chưa kiểm): hệ thống ép vẽ tràn viền, và nguồn mà engine đọc (`content_rect` của `NativeActivity`) có thể bằng cả cửa sổ, khi đó lề là 0 dù thanh hệ thống vẫn che. Tạm giữ `targetSdk` 34.
- **Bàn phím ảo**: lề dưới trên Android có thể gồm cả bàn phím và engine không tách ra được. Đừng dùng lề này để đoán bàn phím đang mở.
- **iOS chưa chạy** trên máy thật hay simulator: mới biên dịch và đọc mã winit.
- Lúc đang xoay, engine giữ giá trị cũ tới khi cỡ cửa sổ và vùng nội dung khớp nhau; màn hình gần vuông có thể nhận một giá trị sai trong một lượt rồi tự đúng.

Cách kiểm trên điện thoại: mục "Vùng an toàn" trong "Cần kiểm tay" (mục 9).

**Huỷ `Activity` và thoát.** Mọi điều trong phần này suy từ mã winit 0.30.13 và android-activity 0.6.1, CHƯA thử trên máy.

- **Khai `configChanges`.** Mặc định Android huỷ rồi tạo lại `Activity` khi cấu hình đổi (xoay máy, đổi cỡ, chế độ tối, ngôn ngữ, ...). Khai để `Activity` được giữ lại:

  ```xml
  <activity android:name="android.app.NativeActivity"
      android:configChanges="orientation|screenSize|screenLayout|smallestScreenSize|keyboard|keyboardHidden|navigation|density|uiMode|locale|layoutDirection|fontScale">
  ```

- **Vì sao.** Khi `Activity` bị huỷ, android-activity giữ luồng giao diện Java chờ tới khi `android_main` trả về, còn winit chỉ ghi cảnh báo cho `MainEvent::Destroy` và chạy tiếp. Dự kiến ứng dụng treo (ANR) rồi bị hệ thống dừng. Ứng dụng không nhận sự kiện nào báo việc này. `configChanges` không ngăn được mọi lần huỷ (vd. tuỳ chọn nhà phát triển "Don't keep activities", hệ thống thu hồi `Activity` chạy nền), nên lưu trạng thái ngay khi nó đổi.
- **Thoát.** Android không gửi `CloseRequested`: vòng lặp chỉ dừng khi ứng dụng gọi `exit` (hoặc engine lỗi). Nút Back không tự đóng `Activity` (winit nhận là đã xử lý); nó tới ứng dụng là `PlatformEvent::Key` với `physical: PhysicalKey::Unidentified(4)` và `key: Key::Unidentified`.
- **Mở lại trong cùng tiến trình.** `android_main` trả về thì `Activity` đóng nhưng tiến trình có thể còn sống. Lần mở sau gọi `android_main` lần nữa, và winit không cho tạo vòng lặp thứ hai: `run` trả `Error::EventLoop` (`RecreationAttempt`). Muốn lần mở sau chạy được thì lưu trạng thái rồi gọi `std::process::exit(0)` sau khi `run` trả về.

## 3. Hẹn giờ và luồng nền

`Proxy` (`pavo_engine::scheduler::Proxy`) là `Clone + Send + Sync`. Luồng nền gọi `wake()` thì ứng dụng nhận `PlatformEvent::Woken` (nhiều `wake` trước khi vòng lặp xử lý gộp thành một). `wake()` trả lỗi khi vòng lặp đã đóng: luồng nền nên dừng, không panic. Hẹn giờ (`TimerId`) nằm ở `pavo_engine::scheduler::TimerId`.

Nguồn: `examples/runtime_window.rs` (chạy bằng `cargo run -p pavo-engine --example runtime_window`, cần màn hình):

```rust
PlatformEvent::Resized { .. } => {
    if !self.started {
        self.started = true;
        let proxy = ctx.proxy();
        std::thread::spawn(move || {
            // `wake` lỗi nghĩa là vòng lặp đã đóng: luồng nền dừng, không panic.
            while proxy.wake().is_ok() {
                std::thread::sleep(Duration::from_millis(500));
            }
        });
        match ctx.request_redraw_after(Duration::from_secs(1)) {
            Ok(_) => println!("hẹn một khung sau 1 giây"),
            Err(e) => eprintln!("không hẹn được khung: {e}"),
        }
    }
    ctx.request_redraw();
}
```

Hẹn lỗi (`Error::Budget`) khi tràn `Instant` hoặc quá nhiều hẹn đang chờ.

**Ảnh JPEG (Experimental).** `decode_jpeg(&data, &limits)` trả `DecodedImage` như `decode_png`, cùng `DecodeLimits`.

- Đọc được: baseline, extended và progressive, mã Huffman, 8 bit; xám hoặc YCbCr, tỷ lệ lấy mẫu 1, 2 hoặc 4 mỗi chiều (4:4:4, 4:2:2, 4:2:0, 4:4:0, 4:1:1). CMYK, RGB không đổi màu, mã số học, 12 bit, lossless và hierarchical trả `Error::Image` nêu lý do. Bỏ qua hồ sơ màu.
- `decode_jpeg` giữ điểm ảnh như trong tệp và bỏ qua hướng EXIF. Ảnh chụp để cho người xem thì dùng `decode_jpeg_upright`: ảnh được xoay hay lật theo EXIF, và rộng, cao là của ảnh đã xoay.
- Ảnh progressive cần giữ hệ số của cả ảnh tới lượt quét cuối: thêm 3 byte mỗi điểm ảnh với 4:2:0, 6 byte với 4:4:4. Phần này tính chung với ảnh ra vào `max_decoded_bytes`, nên cùng một giới hạn thì ảnh progressive lớn nhất đọc được nhỏ hơn.
- Tệp hỏng hay bị cắt là lỗi, không trả ảnh dở dang. Tối đa 100 lượt quét.

**Giải mã ảnh ở luồng nền.** `create_texture` nhân alpha và ghi dữ liệu trên luồng gọi, và giải mã PNG hay JPEG còn lâu hơn. Để luồng UI không khựng: luồng nền giải mã rồi gửi `DecodedImage` qua kênh và gọi `wake()`; ứng dụng nhận `Woken` thì lấy hết ảnh trong kênh (nhiều `wake` gộp thành một `Woken`) và tạo texture. Kết quả GPU tới sau bằng `TextureStatus`. Nguồn: doctest của `Proxy::wake`:

```rust
use std::sync::mpsc::{Receiver, channel};

use pavo_engine::graphics::image::{DecodeLimits, DecodedImage, decode_png};
use pavo_engine::graphics::texture::{TextureHandle, TextureStatus};
use pavo_engine::platform::{App, Context, PlatformEvent};

#[derive(Default)]
struct Viewer {
    decoded: Option<Receiver<DecodedImage>>,
    shown: Option<TextureHandle>,
}

impl Viewer {
    fn open(&mut self, png: Vec<u8>, ctx: &mut Context) {
        let (sender, receiver) = channel();
        let proxy = ctx.proxy();
        self.decoded = Some(receiver);
        std::thread::spawn(move || match decode_png(&png, &DecodeLimits::default()) {
            Ok(image) => {
                // Lỗi ở đây nghĩa là ứng dụng đã đóng.
                if sender.send(image).is_ok() {
                    let _ = proxy.wake();
                }
            }
            Err(e) => eprintln!("không giải mã được: {e}"),
        });
    }
}

impl App for Viewer {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::Woken => {
                while let Some(image) = self.decoded.as_ref().and_then(|r| r.try_recv().ok()) {
                    match ctx.create_texture(&image) {
                        Ok(texture) => {
                            if let Some(old) = self.shown.replace(texture) {
                                let _ = ctx.destroy_texture(old);
                            }
                        }
                        Err(e) => eprintln!("không tạo được texture: {e}"),
                    }
                }
            }
            PlatformEvent::TextureStatus { status: TextureStatus::Ready, .. } => ctx.request_redraw(),
            _ => {}
        }
    }
}
```

**Kiểu thời điểm.** Mọi `Instant` mà engine nhận hoặc trả (`Context::set_timer_at`, `Context::request_redraw_at`, `scheduler::Scheduler`, đồng hồ `time::Clock`) là `pavo_engine::time::Instant`. Trên native nó CHÍNH LÀ `std::time::Instant` (cùng kiểu, dùng lẫn được, không tốn thêm gì); trên web (`wasm32`) là `web_time::Instant`, vì `std::time::Instant::now()` panic trên `wasm32-unknown-unknown`. Thư viện và ứng dụng muốn biên dịch cho web nên dùng `pavo_engine::time::Instant` thay cho `std::time::Instant`.

**Tiêu đề cửa sổ.** `ctx.set_title(impl AsRef<str>)` có hiệu lực sau khi `event` trả về; gọi nhiều lần trong một sự kiện thì lần cuối thắng. Engine nhớ tiêu đề đã áp (ban đầu là `WindowConfig::title`) và chỉ gọi hệ điều hành khi chuỗi đổi, nên có thể gọi mỗi sự kiện mà không gọi hệ điều hành thừa. Vì tiêu đề thường đến từ dữ liệu không tin cậy (vd. chuỗi OSC của chương trình chạy trong terminal), engine lọc trước khi áp: BỎ ký tự điều khiển C0/C1 (gồm `\x1b`, `\n`, `\r`, `\t`, DEL), U+2028/2029 và các ký tự định dạng hai chiều (U+061C, U+200E, U+200F, U+202A..202E, U+2066..2069); rồi cắt còn tối đa 1024 ký tự Unicode ở ranh giới grapheme (cụm bị cắt ngang thì bỏ nguyên cụm). Ký tự bị bỏ, không thay bằng khoảng trắng. `WindowConfig::title` cũng qua bộ lọc này lúc mở cửa sổ. Chi phí lọc mỗi lần gọi bị chặn: chỉ duyệt tối đa 8192 ký tự đầu vào đầu tiên (kể cả ký tự bị lọc; phần sau bị bỏ) và chuỗi không bị sao chép. Chữ Việt có dấu, emoji và ZWJ được giữ nguyên. Headless: hợp lệ, không làm gì. Cần kiểm tay: tiêu đề tiếng Việt hiển thị đúng trên cửa sổ thật (xem `runtime_window`: nhấn phím để đổi tiêu đề).

## 4. `DisplayList`

`DisplayList` là dữ liệu thuần (không cần GPU), vẽ theo thứ tự thêm vào. `Primitive` (`#[non_exhaustive]`) có chín biến thể dùng được: `Rect`, `Text`, `Viewport`, `Clip`, `Segment`, `Path`, `Image`, `Quads` và `Scene3d` (hai biến thể cuối **Experimental**, xem "Nhóm tứ giác và camera 2D" và "Cảnh 3D" bên dưới). Biến thể `Layer` là `#[doc(hidden)]`: ngoài crate không dựng được và bộ vẽ chưa vẽ.

- Rect: `RectPrimitive::new(rect, fill)`, thêm `.rounded(r)`, `.bordered(width, color)`, `.with_paint(paint)` (gradient, xem "Gradient" bên dưới), `.with_shadow(shadow)` và `.with_inner_shadow(shadow)` (xem "Bóng" bên dưới). Bán kính và độ dày viền được kẹp vào `[0, min(w, h) / 2]`. Struct là `#[non_exhaustive]`: dùng hàm dựng, không dùng cú pháp literal. `RectPrimitive` là `Clone` nhưng KHÔNG `Copy`: chép bằng `.clone()` (không cấp phát).
- Chữ: `TextPrimitive::new(origin, text, color, TextStyle)`; `TextStyle::new(size)` (sans-serif, không xuống dòng), `.with_max_width(max_width)`, `.with_family(FontFamily)` (hai tên cũ `.wrapped(..)`, `.family(..)` còn dùng được nhưng đã `#[deprecated]`, và chỉ bị xoá ở 2.0), `.with_weight(FontWeight)`, `.with_style(FontStyle)` (Experimental, xem "Chữ đậm và nghiêng" ở mục 6), `.with_align(TextAlign)` và `.with_direction(TextDirection)` (Experimental, xem "Canh lề" và "Hướng chữ" ở mục 6); cỡ không hợp lệ thì không vẽ, lớn hơn `MAX_FONT_DP` bị kẹp. Cỡ, màu, độ đậm, kiểu nghiêng, họ font theo khoảng byte: `TextPrimitive::with_spans`.
- Viewport: `ViewportPrimitive::new(rect, background, content)` vẽ `content` (toạ độ cục bộ) vào texture riêng rồi ghép tại `rect`. Viewport lồng trong viewport bị bỏ qua và đếm ở `Diagnostics::viewports_skipped` (mỗi lần vẽ một lần). Viewport nằm hoàn toàn ngoài clip hoặc ngoài đích không tốn texture, không tính vào ngân sách và không bị đếm. Nền viewport có thể trong suốt hoặc bán trong suốt. Nền viewport trong suốt: nội dung (kể cả bán trong suốt) trong viewport ra cùng màu như khi vẽ thẳng lên nền bên dưới (trong sai số làm tròn 8 bit). Nền viewport bán trong suốt cũng tham gia phép ghép: bên trong `rect`, kết quả như phủ màu nền viewport lên nền bên dưới rồi vẽ nội dung lên trên (trong sai số làm tròn 8 bit), nên nói chung KHÁC với vẽ nội dung thẳng lên nền bên dưới (trừ khi nền viewport trong suốt).
- Màu và alpha: `Color` là sRGB alpha thẳng (không nhân trước). Bên trong, engine đổi sang màu tuyến tính đã nhân alpha (premultiplied) và trộn theo công thức `nguồn + đích·(1 − alpha nguồn)` cho mọi hình, chữ, ảnh glyph màu, màu xoá và viewport; mã hoá sRGB khi ghi đích.
- Clip: `ClipGroup::new(ClipShape::Rect(rect), content)` (`Result`; `Error::InvalidClip` nếu hình không hữu hạn/rỗng hoặc lồng sâu hơn `display_list::MAX_CLIP_DEPTH` = 16); thêm bằng `push_clip`. Cạnh của `ClipShape::Rect` cứng theo pixel, không khử răng cưa; clip lồng nhau giao với clip cha.
- Clip bo góc: `ClipGroup::new(ClipShape::rounded_rect(rect, radius), content)`, một bán kính cho cả bốn góc (kẹp về `0` đến nửa cạnh ngắn; NaN thành 0). Cắt mọi loại nội dung: hình, bóng, chữ, path, ảnh, viewport.
  - Mép khử răng cưa và không làm tròn về lưới pixel, khác `Rect`. Hình nền `RectPrimitive` bo góc cùng `rect` và cùng bán kính có cùng mép với clip.
  - Lồng nhiều nhất `display_list::MAX_ROUNDED_CLIP_DEPTH` (4) clip bo góc, tính cả bán kính 0 và xuyên segment; nội dung viewport tính lại từ 0. Quá trần thì `ClipGroup::new` trả `Error::InvalidClip`: ứng dụng nên lùi về `ClipShape::Rect`. Trần có thể tăng ở bản sau.
  - Giới hạn: độ phủ nhân vào TỪNG lệnh vẽ, nên khi nhiều hình đục chồng nhau trong clip, màu của hình bên dưới lộ ra ở mép, dày khoảng 1 pixel. Dễ thấy khi hai màu tương phản mạnh (hàng trắng trên thẻ đỏ). Tránh bằng cách đặt cạnh clip trùng lưới pixel (chỉ còn ở góc), hoặc dùng `ClipShape::Rect` khi góc vuông.
  - Clip có toạ độ hay cạnh vượt 2^15 pixel chỉ cắt theo hộp ngoài, góc vuông.
  - Mỗi tập clip còn tác dụng tốn 256 byte `instance_bytes` mỗi khung, không thêm target hay pass. Thiếu `ResourceBudget` thì nhóm chỉ cắt theo hộp ngoài, đếm ở `Diagnostics::over_budget`, và `render` trả `Error::Budget`.
- Segment: `SegmentPrimitive::new(SegmentKey(k), content)` (`content`: `DisplayList` hoặc `Arc<DisplayList>`), thêm bằng `push_segment`. Segment vẽ đúng như `content` đặt tại chỗ (cùng clip, cùng thứ tự); nó chỉ đánh dấu một nhánh có danh tính để engine tính damage. Giữ nguyên `Arc` của nhánh không đổi giữa hai khung thì engine so con trỏ, không so nội dung, và dùng lại nguyên bản ghi damage của cả nhánh (không ghi lại, không tính biên bên trong); dựng lại `Arc` với nội dung y hệt vẫn đúng nhưng phải so sâu và ghi lại. Khoá phải khác nhau giữa các segment anh em cùng một mức (trong cùng list, xuyên qua nhóm clip); còn khoá trùng trong một mức thì MỌI khung đó tính damage toàn khung, kể cả khi dãy khoá không đổi hay khoá trùng nằm trong nhánh không đổi (đếm ở `FrameStats::duplicate_segment_keys`). Duyệt mọi lệnh lá xuyên segment: `DisplayList::iter_flat()` (không đệ quy; nhóm clip và viewport trả nguyên khối như `iter()`). Độ sâu lồng của mọi list có trần `display_list::MAX_SEGMENT_DEPTH` (64), áp lúc dựng: segment, nhóm clip và viewport đều tính một tầng, tính chung (lệnh lồng nằm thẳng trong list là độ sâu 1; nội dung viewport không tính lại từ 0). `push` (và mọi `push_*`) kẹp: lệnh lồng nằm sâu hơn trần bị bỏ cùng nội dung, không panic; mỗi lệnh ngoài cùng bị bỏ trong phần được vẽ được đếm ở `Diagnostics::nested_too_deep` mỗi lần vẽ. `DisplayList::depth()` trả độ sâu lồng hiện tại. Nhờ trần này, chép, in (`{:?}`), so sánh, huỷ, vẽ và tính damage an toàn với list dựng từ cây lồng sâu bất kỳ. Nhánh bị kẹp mất phần dùng lại damage (nội dung segment được chép riêng), nên cây UI nên nông hơn trần.
- Path: `PathPrimitive::fill(path, FillRule, color)` hoặc `PathPrimitive::stroke(path, StrokeStyle, color)`, thêm bằng `push_path` (xem "Path" bên dưới).
- Ảnh: `ImagePrimitive::new(texture, rect)`, thêm `.with_source(PixelRegion)`, `.with_sampling(ImageSampling::Linear | Nearest)`, `.with_opacity(0.0..=1.0)`, rồi `push_image`. `texture` là texture của chính bộ vẽ (mục 5, "Texture của ứng dụng"). Đích theo lưới pixel như viewport (gốc làm tròn, cỡ làm tròn lên, bỏ phần dư tới 1/256 px); cạnh ảnh không khử răng cưa. `Linear` (mặc định) không lấy màu ngoài vùng nguồn. Ảnh thu nhỏ quá hai lần bị răng cưa (không có mipmap). Ảnh nhìn thấy được mà không vẽ được (texture đã huỷ, của bộ vẽ khác, `Failed`, vùng nguồn rỗng sau khi kẹp) bị bỏ và đếm ở `Diagnostics::images_skipped`. Thiếu `ResourceBudget` thì cũng đếm ở đó và `render` trả `Error::Budget`.
- Chưa hỗ trợ trong display list: gradient cho chữ hay viền, bóng cho chữ hay path, clip theo path, blur.

### Gradient

Hình chữ nhật tô được gradient tuyến tính (`LinearGradient`) hoặc xuyên tâm (`RadialGradient`) của module `graphics::gradient`, bằng `RectPrimitive::with_paint`:

```rust
use pavo_engine::display_list::{DisplayList, RectPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::gradient::{GradientStop, LinearGradient, Spread};

let card = Rect::new(Point::new(20.0, 20.0), Size::new(200.0, 120.0));
let top = Color::rgb(0.25, 0.45, 0.95);
let bottom = Color::rgb(0.10, 0.20, 0.55);
// Toạ độ gradient TUYỆT ĐỐI, cùng hệ với `card`: từ cạnh trên tới cạnh dưới của hình.
let gradient = LinearGradient::new(
    Point::new(0.0, 20.0),
    Point::new(0.0, 140.0),
    vec![GradientStop::new(0.0, top), GradientStop::new(1.0, bottom)],
    Spread::Clamp,
)
.expect("gradient hợp lệ");
let mut list = DisplayList::new();
list.push_rect(
    RectPrimitive::new(card, top) // `top` là màu lùi
        .rounded(12.0)
        .bordered(1.0, Color::new(1.0, 1.0, 1.0, 0.3))
        .with_paint(gradient),
);
```

- **Toạ độ** `start`/`end`, `center`/`radius` tính bằng dp trong cùng hệ toạ độ với `rect` (tuyệt đối), không tương đối với góc hình: dời hình thì phải dời cả toạ độ gradient, nếu không hình sẽ thấy một phần khác của gradient.
- **Màu**: stop là `Color` (sRGB, alpha thẳng); nội suy ở Linear RGB premultiplied, nên đỏ trong suốt sang xanh đặc đi qua xanh nửa trong suốt, không qua xám. Hai stop trùng `offset` cho chuyển cứng. `Spread::{Clamp, Repeat, Reflect}`.
- **Giới hạn**: mỗi gradient 2 đến 32 stop (`MAX_GRADIENT_STOPS`; sai thì `Error::InvalidGradient` lúc dựng). Mỗi khung có trần nội bộ 65 536 stop tải lên GPU, tính chung mọi lớp (lớp chính và mỗi viewport); trong một lớp, các hình dùng cùng một gradient (cùng bảng stop dùng chung qua `clone`, cùng hình học, cùng spread) chỉ tải một lần. Hai gradient dựng riêng với nội dung y hệt KHÔNG được gộp.
- **Phương án lùi**: không vẽ được gradient thì hình vẫn được vẽ, tô `fill` (cùng hình, cùng bo góc, cùng viền), và `Diagnostics::effects_skipped` (cộng dồn) cùng `FrameStats::effects_skipped` (của lần thử) tăng một. Ba lý do: gradient làm tổng stop của khung vượt trần (lùi theo thứ tự vẽ, tất định); ngân sách (`ResourceBudget`) đủ chỗ cho hình nhưng không đủ cho dữ liệu gradient; device không có storage buffer ở fragment shader (bộ vẽ hiện tại luôn xin giới hạn mặc định có storage buffer, nên trên desktop chưa gặp). Lùi không phải lỗi: không cộng `over_budget`, `OffscreenRenderer::render` vẫn trả `Ok`. Với damage (`FrameStats`), lùi vì trần stop hay vì ngân sách được tính như hình bị bỏ: toàn khung ở lần thử đó và lần sau (gradient lùi hay không còn tuỳ số stop của các hình khác trong khung và ngân sách, không chỉ tuỳ chính hình đó). Hình không đủ chỗ cho chính nó thì bị bỏ như hình tô đặc (`rects_dropped`, `over_budget`, offscreen `Err(Budget)`). Vì vậy hãy đặt `fill` là màu đại diện của gradient. Lý do cụ thể chưa được công khai.
- **Viền**: dải chuyển giữa viền và nền (khử răng cưa) của hình có gradient được trộn ở màu premultiplied; hình tô đặc trộn dải đó ở alpha thẳng. Hai cách khác nhau CHỈ ở dải viền/nền và chỉ khi alpha của viền và của nền khác nhau; trong nền, trên viền và ở cạnh ngoài thì như nhau.
- **Độ chính xác**: GPU tính bằng `f32` ở tâm từng pixel vật lý. Đã kiểm sai số ≤ 3/255 mỗi kênh so với `LinearGradient::sample`/`RadialGradient::sample` (CPU, `f64`) ở bốn scale (1, 1,25, 1,5, 2), với pixel trong `[0, 4096)²` px, `|t| ≤ 9` tại pixel đó, hai offset khác nhau liền kề cách nhau ≥ 0,05, trong ba nhóm hình học (`O` là điểm đầu hay tâm, `L` là `|end − start|` hay bán kính, dp): `O` trong `[900, 1100]²` với `L` 10–100 (tuyến tính) hay 5–300 (xuyên tâm), pixel cách `O` tới khoảng 900; `|O|` từ 1e3 tới 1e20 (tuyến tính tới 1e19) với `|O| / L` từ 0,2 tới 9, gồm tâm và bán kính cùng lớn như `1e20`/`1e19`; các ô golden và ca thêm trên GPU. Pixel có `t` cách chuyển cứng hay chỗ nối `Repeat` dưới `1e-4 · (1 + |t|)` có thể lấy màu bên này hoặc bên kia (không so). Ngoài các nhóm đó chưa kiểm: sai số tăng theo `(|p| + |O|) / L` (gradient rất ngắn đặt xa gốc) và khi stop sát nhau hơn. Toạ độ hữu hạn bất kỳ vẫn cho màu hữu hạn, `Clamp` đúng màu đầu mút khi `t` ra ngoài `[0, 1]` quá sai số (kể cả tâm hay điểm đầu rất xa); `Repeat`/`Reflect` không giữ đúng pha khi `|t|` rất lớn. Chi tiết: rustdoc của `RectPrimitive`, mục "Gradient".
- **Chi phí**: dữ liệu gradient là 16 B + 20 B mỗi stop cho mỗi gradient khác nhau trong lớp (1 000 gradient 8 stop: 176 000 B), tính vào ngân sách instance, `FrameStats::instance_bytes`/`bytes_uploaded`; mỗi khung, mỗi lớp có gradient tạo một buffer dữ liệu gradient và một buffer instance riêng cho hình gradient (`buffers_created`). Pipeline gradient được tạo lười ở khung đầu tiên có gradient (khung đó tốn thêm một lần biên dịch shader); app không dùng gradient không tốn gì thêm. Hình tô đặc và hình gradient dùng hai pipeline, nên xen kẽ hai loại làm tăng số lượt vẽ. Chưa đo thời gian GPU thật (lavapipe trên CI chỉ dùng để kiểm đúng/sai và bộ đếm).
- Test chạy trên `OffscreenRenderer` (lavapipe). Cửa sổ dùng cùng bộ vẽ nhưng chưa kiểm trên cửa sổ thật; trên trình duyệt (WebGPU) chưa chạy thử.

### Path

`Path` dựng bằng `graphics::path::PathBuilder` (`move_to`, `line_to`, `quad_to`, `cubic_to`, `close`, `finish`; path không hợp lệ là `Error::InvalidPath` lúc dựng). Vẽ bằng `PathPrimitive::fill(path, FillRule::NonZero | FillRule::EvenOdd, color)` hoặc `PathPrimitive::stroke(path, StrokeStyle, color)`, thêm `.with_offset(Point)` và `.with_paint(paint)`, rồi `push_path`. `PathStyle`, `FillRule`, `LineJoin`, `LineCap` là `#[non_exhaustive]`.

```rust
use pavo_engine::display_list::{DisplayList, PathPrimitive};
use pavo_engine::geometry::{Color, Point};
use pavo_engine::graphics::path::{FillRule, PathBuilder, StrokeStyle};

let mut builder = PathBuilder::new();
builder
    .move_to(Point::new(0.0, 0.0))
    .line_to(Point::new(40.0, 0.0))
    .line_to(Point::new(20.0, 30.0))
    .close();
let triangle = builder.finish().expect("path hợp lệ");
let mut list = DisplayList::new();
list.push_path(
    PathPrimitive::fill(triangle.clone(), FillRule::NonZero, Color::rgb(0.9, 0.2, 0.2))
        .with_offset(Point::new(10.0, 10.0)),
);
list.push_path(PathPrimitive::stroke(
    triangle,
    StrokeStyle::new(2.0).expect("độ rộng hợp lệ"),
    Color::BLACK,
));
```

- **Toạ độ**: dp, cùng hệ với hình chữ nhật, cộng `offset`. Bộ vẽ tessellate path ở pixel vật lý (sai số làm phẳng 0,05 px, lớn hơn với path rất lớn) rồi dịch lưới theo `offset` làm tròn về lưới 1/256 px. Đổi `offset` không tessellate lại.
- **Cache lưới**: lưới giữ qua khung theo từng `Path` đã dựng (bản `clone` dùng chung), kiểu và scale. Giữ `Path` qua các khung để dùng lại lưới; dựng lại một path cùng nội dung là path mới và được tessellate lại. Cache có trần nội bộ 8 MiB (CPU) áp cho byte hạch toán của phần không ghim: sau mỗi khung, cache giữ tối đa `max(8 MiB, byte của các lưới dùng ở khung đó)`; tập của chính khung đang vẽ được vượt trần (khung cần nhiều hơn 8 MiB lưới thì cache giữ đủ tập đó, lưới không dùng ở khung đó bị thu hồi cuối khung). Cache được ghi nhận ở sổ cái bộ nhớ dưới tên `"pavo.path_mesh"`, loại `CacheKind::Other`, từ khung đầu tiên có path. Áp lực `Low` thu hồi lưới không dùng ở khung gần nhất, `Hidden` xoá hết. Path nằm hẳn ngoài vùng vẽ (clip, đích) không được tessellate.
- **Cạnh**: ở `Msaa::Off` mỗi pixel lấy một mẫu ở tâm, nên cạnh path có răng cưa. Path tô bán trong suốt không đậm lên ở chỗ nối tam giác, ở mọi độ dịch: bộ vẽ làm tròn độ dịch về bội 1/256 px, bỏ các tam giác bị lật khi đỉnh snap về lưới đó, và tô lại biên của lưới nào có tam giác bị bỏ. Đây là kết quả kiểm, không phải chứng minh: trong 2.000 lưới ngẫu nhiên và 2.000 mũi tên xoay của test, không lưới nào có nút 1/256 px bị phủ hai lần. Còn hai ngoại lệ, ở đó vài pixel có thể đậm hơn: (1) hiếm khi thư viện tessellate tự sinh lưới chồng mà không có tam giác lật (1 trên 20.000 lưới của một khảo sát); (2) path rất phức tạp mà lượt tô lại vượt trần công của một path, trần đỉnh, trần chỉ số hay trần 4.096 cặp đoạn chồng hộp bao (đếm trên cạnh đã làm phẳng, nên một path không quá lớn như nhiều vành khuyên đồng tâm cũng có thể vượt): path vẫn được vẽ, bằng lưới chỉ lọc. Bảo đảm này giả định GPU snap đỉnh về lưới 1/256 px, mới đối chiếu trên bộ vẽ phần mềm llvmpipe. Lưới nét có thể chồng lên chính nó (chỗ nối, chỗ nét tự cắt), nên nét bán trong suốt có thể đậm hơn ở đó. Ở `Msaa::X4` path vẽ ở 4 mẫu như mọi hình; ở `Msaa::Auto` chỉ pass (lớp chính hay viewport) có path vẽ 4 mẫu (mục 5, "MSAA"). Ở 4 mẫu, vị trí của bốn mẫu trong pixel do adapter quyết định; engine không đặt hay kiểm chúng lúc chạy. Kết quả so ảnh sau chỉ áp cho adapter mà phép dò của test cho đúng tập bốn vị trí chuẩn `(6,2) (14,6) (2,10) (10,14)`/16 (bộ vẽ phần mềm llvmpipe đã kiểm): ở đó ảnh khớp tham chiếu CPU 4 mẫu của cùng lưới trong 3/255 mỗi kênh, trừ pixel có mẫu nằm sát cạnh (tối đa 3 pixel mỗi ảnh golden). Adapter có vị trí mẫu khác vẫn vẽ 4 mẫu, chỉ mép khác đôi chút. Path tô gradient chưa kiểm ở 4 mẫu.
- **Paint**: `with_paint(Paint::Solid(c))` (hay một `Color`) đặt màu `c`. `with_paint` nhận gradient (`LinearGradient`, `RadialGradient`) cho cả tô lẫn nét. Toạ độ của gradient nằm trong hệ toạ độ của path (cùng hệ với các điểm của `Path`) và dịch theo `offset`: dời path bằng `offset` thì gradient đi theo, không cần dựng lại. Màu lấy ở tâm pixel vật lý (ở `Msaa::Off`, mỗi pixel một mẫu), cùng độ chính xác với gradient trên hình chữ nhật (mục "Gradient"). Chỗ lưới nét chồng lên chính nó, gradient bán trong suốt được trộn hai lần, như màu đặc bán trong suốt. Trong một lớp, dữ liệu gradient được dùng chung khi cùng bảng stop (cùng gradient qua `clone`), cùng loại và spread, và cùng header đã quy về pixel của lớp; header gồm cả phần dịch theo `offset`. Hai `offset` khác nhau thường cho hai header nên tải hai lần, nhưng không phải luôn vậy: gradient tuyến tính ngang (điểm đầu và điểm cuối cùng `y`) không phụ thuộc phần dịch theo trục Y, nên hai `offset` chỉ khác nhau theo Y cho cùng header và dùng chung dữ liệu (gradient dọc: tương tự theo trục X).
- **Nét đứt (Experimental)**: `StrokeStyle::new(2.0)?.with_dash(Dash::new(8.0, 4.0)?)` vẽ nét dài 8 dp, cách nhau 4 dp, đo dọc theo path (đường cong tính theo độ dài cung).
  - *Đầu nét và góc*: `cap` áp cho hai đầu của mỗi nét. `Round` và `Square` làm nét dài thêm nửa độ rộng ở mỗi đầu, nên khoảng trống hẹp đi đúng một độ rộng nét. Góc nằm trong một nét giữ kiểu nối.
  - *Đường con*: mỗi đường con bắt đầu lại mẫu. Ở đường con khép kín, nét chạy tới điểm đầu được nối liền với nét bắt đầu ở đó. Mẫu không tự co giãn cho vừa chu vi; muốn đều thì chọn chu vi là bội của `length + gap`. Đường con dài 0 không vẽ gì khi có nét đứt, kể cả với đầu `Round` hay `Square` (SVG vẽ một chấm ở đó).
  - *Làm nét chạy*: đổi `Dash::with_offset(offset)` mỗi khung (offset tăng thì nét lùi về đầu path, như `stroke-dashoffset` của SVG). **Mỗi giá trị offset là một lưới mới**, tessellate lại cả path; đổi `PathPrimitive::offset` hay màu thì không. Offset tự quay vòng sau `length + gap`, nên cho offset nhảy theo vài bước cố định (vd. 8 bước mỗi chu kỳ) thì từ vòng thứ hai lấy lại lưới trong cache, miễn là cache còn giữ. Ở cửa sổ và headless, nếu các path phải dựng lại trong một khung vượt ngân sách công của khung thì path đầu tiên vẫn được vẽ, path sau bị hoãn. Path bị hoãn mà offset đổi mỗi khung có thể không hiện mãi, vì khung nào nó cũng là lưới mới nên không được tính là đã chờ: giữ tổng số nét đang chạy dưới vài nghìn.
  - *Giới hạn*: `Dash::new` trả `Error::InvalidPath` khi độ dài hay khoảng bằng 0, âm, NaN hoặc vô cực. Lúc vẽ, nét hay khoảng nhỏ hơn 1/8 pixel vật lý thì path bị bỏ (`paths_dropped`). Một path có tối đa 16.384 nét, kể cả nét ngoài màn; nhiều hơn, hoặc vượt trần công, thì bị bỏ như path quá phức tạp. Đường rất dài thì chia thành nhiều path để phần ngoài màn không phải dựng.
  - Chưa đo thời gian dựng lưới nét đứt. Nét liền không đổi.
- **Phương án lùi của gradient**: gradient không vẽ được mà path vẫn vẽ được thì path được vẽ (cùng lưới), tô `color`, và `Diagnostics::effects_skipped` tăng một. Lý do: device có storage buffer ở fragment shader nhưng giới hạn binding nhỏ hơn dữ liệu gradient lớn nhất (656 B, gradient 32 stop); gradient làm tổng stop của khung vượt trần (chung với hình chữ nhật); buffer paint của lớp còn chỗ cho bản ghi màu 32 B của path nhưng không đủ cho bản ghi cộng dữ liệu gradient; ngân sách đủ cho lưới và bản ghi nhưng không đủ cho dữ liệu gradient. Lùi không phải lỗi: không cộng `over_budget`, `render` vẫn `Ok`. Với damage, lùi vì trần stop của khung, vì chỗ của buffer paint trong lớp hay vì ngân sách được tính như path bị bỏ (khung sau vẽ lại toàn bộ, như hình chữ nhật); lùi vì device thì không. Device không có storage buffer ở fragment shader, hay buffer paint của lớp không còn 32 B cho bản ghi màu, thì không có màu lùi: path bị bỏ (mục "Khi path không được vẽ").
- **Chi phí**: mỗi path vẽ trong khung tốn `12 × số đỉnh + 4 × số chỉ số + 32` byte, cộng dữ liệu gradient (16 B + 20 B mỗi stop) khi gradient chưa có trong lớp, tính vào `ResourceBudget` (`max_cpu_bytes` và GPU) cùng instance của các hình khác, `FrameStats::instance_bytes` và `bytes_uploaded`. Mỗi lớp có path thêm hai buffer (đỉnh, chỉ số), đếm ở `ResourceStats::buffers_created`. Lưới path lớn (trên 4 KiB) không đổi thì chỉ tải lên GPU một lần: từ khung thứ hai lưới có buffer riêng và được giữ qua khung, nên `bytes_uploaded` không đếm nó nữa (`instance_bytes` và ngân sách của khung thì vẫn tính). Lưới phải tải lại khi `Path`, kiểu, `offset`, scale, cỡ đích hay thứ tự bản ghi màu trong lớp đổi. Các buffer này chiếm tối đa 128 MiB và chỉ dùng phần còn thừa của `ResourceBudget`: chúng nhường chỗ trước khi có hình nào bị bỏ, được thả sau 8 khung có vẽ mà không dùng tới chúng (cửa sổ đứng yên thì vẫn giữ), và thả hết khi có áp lực bộ nhớ. Số byte đang giữ: `ResourceStats::gpu_path_bytes`, và mục `"pavo.path_buffers"` (loại `CacheKind::Other`) của sổ cái bộ nhớ. Mỗi khung mà mọi path lớn cùng dời thì vẫn tải hết như trước. Đỉnh của path lớn (trên 4 KiB) được tính ngay lúc ghi vào buffer GPU, nên công đó nằm ở `upload_ns`, không ở `encode_ns`. List không có path không tạo pipeline hay buffer nào cho path.
- **Ngân sách công mỗi khung (cửa sổ và headless)**: công tessellation của một khung có trần nội bộ (4.000.000 đơn vị của mô hình công, khoảng 4 ms trên máy đo). Path vượt trần bị hoãn: khung này vẽ lưới gần nhất của cùng path và kiểu, kéo giãn (kể cả path không phóng, ví dụ khi scale của cửa sổ đổi), hoặc không vẽ nó nếu cache không còn lưới nào như vậy; `Diagnostics::paths_deferred` tăng một, và engine tự xin khung tiếp (mỗi khung, path chờ lâu nhất trong số path đã bị hoãn 4 khung được vẽ bất kể trần). Hai bảo đảm riêng: (1) *hội tụ, có điều kiện*: nếu list (gồm kiểu, clip), scale và cỡ đích không đổi, cửa sổ không chuyển sang `MemoryPressure::Hidden` và không path nào bị từ chối vì thiếu ngân sách, mọi path có kết quả sau tối đa `N` khung, `N` là số path chưa có lưới trong cache ở khung đầu; (2) *số khung tự xin, không điều kiện*: số khung engine tự xin liền nhau luôn bị chặn, nên không lặp vô tận. Mỗi chuỗi tự xin không quá số path bị hoãn ở khung đầu chuỗi; nếu list đổi (tập `Path` được vẽ khác khung trước) đúng ở một khung engine tự xin, cùng scale và cỡ đích, khung đó mở chuỗi mới đếm theo số path hoãn của list mới, tối đa 4 lần trong một đợt khung tự xin liền nhau. Ngoài điều kiện của (1) (ví dụ list đổi mỗi khung), engine có thể hết lượt tự xin khi vẫn còn path hoãn: path đó chỉ được vẽ ở khung do ứng dụng hay sự kiện xin sau đó. `OffscreenRenderer::render` không có trần này: mọi path được vẽ trong một lần gọi.
- **Gộp nhiều hình vào một path tô**: hình nằm sát nhau hay có khe hở đều được. Hai hình chung cạnh nên dùng cùng toạ độ ở đỉnh chung. Đỉnh tính riêng cho từng hình, chỉ lệch nhau cỡ sai số làm tròn `f32`, cũng được: khi tô, bộ vẽ coi hai đỉnh cách nhau không quá `2^-21` lần toạ độ lớn nhất của path (và không quá 1/512 px) là một. Lệch nhiều hơn thế là khe hở hay chỗ chồng thật. Path có từ hai đa giác lồi (không quá 16 cạnh) trở lên, hay path vượt trần khi tô chung, được bộ vẽ tự tách thành các phần không chồng nhau và tô riêng từng phần; hình đúng như tô chung với cả hai luật tô. Khi đỉnh của một hình nằm giữa cạnh của hình kế bên (vd. gạch so le): path không vượt trần thì được tô chung; path vượt trần thì bộ vẽ chèn đỉnh đó vào cạnh của hình kế bên rồi tách, nên cạnh chung vẫn kín. Trong test, tường gạch so le 5.000 viên vẽ được. Bộ vẽ chỉ chèn khi mọi hình sát nhau trong path là đa giác lồi không quá 16 cạnh, không chồng nhau, và đỉnh cách cạnh không quá 1/512 px. Không đủ điều kiện (vd. có hình lõm hay đường cong sát tường, hay khe hở thật dưới 1/64 px) thì path vẫn bị tách mà không chèn đỉnh: dọc cạnh đó có thể hở hay phủ hai lần vài mẫu lẻ (khe dưới 1/128 px), và tường từ khoảng 2.000 viên có thể vượt trần. Muốn tránh thì tự chèn đỉnh vào cạnh của hình kế bên, hoặc chia ra vài path. Đa giác lồi tách riêng được thì không dùng chung đỉnh trong lưới với hình kề, nên lưới ô kề nhau tốn tới khoảng 4 lần số đỉnh so với tô chung (xem "Chi phí"). Phép tách nhận ra hai hình rời nhau khi hộp bao của chúng không chạm nhau, hoặc khi cả hai là đa giác không quá 16 cạnh và có một cạnh ngăn được chúng (chung cạnh, chung đỉnh vẫn tính là rời). Trong test, lưới 5.000 tứ giác xoay vẽ được; đa giác lõm tốn hơn nhiều, giới hạn khoảng 1.000 tới 2.000 hình. Hình chồng nhau, lồng nhau, hay đường cong có hộp bao chạm nhau vẫn phải tô chung. Nhiều hình hơn thế thì chia ra vài path.
- **Biểu đồ dài**: tô chung tốn theo số cạnh cùng nằm ở một độ cao. Path vượt trần khi tô chung và khi tách phần thì bộ vẽ thử quét theo chiều ngang, tốn theo số cạnh cùng nằm ở một cột. Trong test, biểu đồ gấp khúc 10.000 điểm và đường sóng 300 đoạn cong vẽ được. Hình có nhiều đoạn cong uốn mạnh mà vẫn vượt trần thì bộ vẽ tính lại theo số đoạn làm phẳng thật, rồi làm phẳng thô hơn, tới bốn lần sai số thường (0,2 px thay cho 0,05 px): trong test, vùng tô 1.000 và 1.500 đoạn cong bậc ba uốn mạnh vẽ được theo cả hai hướng, 3.000 đoạn thì vẫn bị bỏ. Hình có nhiều cạnh ở cả hai chiều vẫn có thể vượt trần.
- **Biết path bị bỏ**: so `Diagnostics::paths_dropped` (`Context::resource_stats()` hay `OffscreenRenderer::resource_stats()`, trường `diagnostics`) trước và sau khung. Bộ đếm cộng dồn và không nói path nào; khi cần biết, vẽ thử riêng từng path bằng `OffscreenRenderer::render`: path quá phức tạp trả `Error::Budget`.
- **Khi path không được vẽ** (đếm ở `Diagnostics::paths_dropped`, không im lặng):
  - không vừa `ResourceBudget`, hoặc path quá phức tạp (vượt trần đỉnh, trần chỉ số, 16.000.000 đơn vị công của một path, hay khi tô có hơn 4.096 cặp cạnh thẳng cắt, chạm hoặc chồng nhau và cặp có đường cong chồng hộp bao; xem "Gộp nhiều hình"): cộng thêm `over_budget`, và `OffscreenRenderer::render` trả `Error::Budget` như hình không vừa ngân sách;
  - toạ độ sau khi nhân scale (gồm `offset`) không hữu hạn hay vượt 10.000.000 px, hoặc `StrokeStyle` gán thẳng trường không hợp lệ (vd. độ rộng NaN): không `over_budget`, `render` vẫn `Ok`;
  - device không có storage buffer ở fragment shader (bản ghi màu của path nằm trong storage buffer, nên cả path màu đặc cũng bị bỏ), buffer paint của lớp không còn 32 B cho bản ghi màu, hay buffer đỉnh hoặc chỉ số của lớp vượt giới hạn của device (hiếm): không `over_budget`, `render` vẫn `Ok`. Hai trường hợp sau phụ thuộc các path trước trong lớp nên khung được tính như có primitive bị bỏ (damage toàn khung); thiếu storage thì không.
- **Damage**: path đổi (nội dung, kiểu, màu, paint hay `offset`) làm bẩn hộp bao lưới (gồm cả bề rộng nét) ở vị trí cũ và mới. Path nằm trong segment cũng vậy: segment con và segment anh em không đổi không bị tính; chỉ các lệnh không thuộc segment con của cùng mức (cùng segment, hay cùng gốc list) được so chung một khối, nên hộp của chúng gộp với hộp của path. Ảnh của render target bền vững (`with_retained_target(true)`) có path bằng ảnh vẽ thẳng từng byte ở `Msaa::Off`, `Msaa::X4` và `Msaa::Auto`.
- **Chi phí so sánh**: để tính damage, engine so list của khung với list khung trước. Khi phép so gặp hai `Path` cùng số nhận dạng (cùng `Path` hay bản `clone` của nó), chúng bằng nhau mà không so các đoạn. Phép so từng đoạn (chi phí theo số đoạn) chỉ xảy ra khi damage so hai `Path` khác số nhận dạng, ví dụ một path dựng lại cùng nội dung; damage không đi vào segment giữ nguyên `Arc` nội dung, nên path trong đó không bị so. Lưới path được cache theo số nhận dạng: path dựng lại (số nhận dạng mới) chỉ bị tessellate lại khi nó đi tới bước dựng lưới; path bị cull (ngoài clip) hay bị bỏ trước bước đó thì không. Số đo của engine chỉ có cho một cảnh test (hai path được vẽ, dựng lại cùng nội dung: mỗi path bị so ít nhất một lần và tessellate lại), không phải số chung. Path lớn nên giữ `Path` qua khung, hoặc nằm trong segment mà nội dung (`Arc`) được giữ nguyên.
- Test chạy trên `OffscreenRenderer` (bộ vẽ phần mềm), so với tham chiếu CPU của cùng lưới ở 4 scale. Phép so có dung sai, không phải từng byte: mỗi kênh lệch tối đa 3/255 (hay nằm trong khoảng làm tròn khi trộn), pixel có mẫu sát cạnh không được so; với gradient (G-4) còn bỏ pixel sát điểm gián đoạn của gradient, và test đòi tổng số pixel bỏ tối đa 1 %. Cửa sổ dùng cùng bộ vẽ nhưng chưa xem trên cửa sổ thật; trình duyệt chưa chạy.

### Phóng chữ và path

`Zoom` (mô-đun `geometry`) phóng một đoạn chữ hay một path **sau khi** đã dàn chữ và chia lưới: `TextPrimitive::with_zoom(zoom)` phóng quanh `origin`, `PathPrimitive::with_zoom(zoom)` phóng quanh gốc (0, 0) của path rồi mới cộng `offset`. `Zoom` có hai số:

- `factor`: cỡ trên màn (8.0 là 800 %);
- `detail`: hệ số dùng để dựng ảnh glyph và lưới. Bằng `factor` thì nét; khác `factor` thì hình đã dựng được kéo giãn.

```rust
use pavo_engine::display_list::{DisplayList, TextPrimitive};
use pavo_engine::geometry::{Color, Point, Zoom};
use pavo_engine::text::TextStyle;

let label = |zoom| {
    TextPrimitive::new(Point::new(20.0, 10.0), "Tiêu đề", Color::BLACK, TextStyle::new(48.0))
        .with_zoom(zoom)
};
let mut list = DisplayList::new();
// Đang phóng từ 100 % tới 250 %: giữ `detail` của lần nét gần nhất, không dựng lại gì.
list.push_text(label(Zoom::new(2.5).with_detail(1.0)));
// Đã dừng phóng: nét lại.
list.push_text(label(Zoom::new(2.5)));
```

- **Đang phóng** chỉ đổi `factor`: không dàn lại chữ, không thêm ảnh glyph (trừ glyph vừa vào khung), không chia lại lưới, nên không tốn ngân sách công của path. Dời thì đổi `origin` hay `offset`.
- **Dừng phóng** dùng `Zoom::new(factor)`. Ở cửa sổ và headless, lưới mới có thể phải chờ vài khung vì ngân sách công; trong lúc chờ, engine vẽ lưới gần nhất của cùng path và kiểu, kéo giãn, và vẫn đếm ở `paths_deferred`. Cache lưới đã bỏ mất lưới cũ (trần 8 MiB) thì path vắng mặt như path bị hoãn thường. Chữ cũng vậy: atlas đầy thì khung đó vẽ ảnh glyph cỡ khác nếu còn, vẫn đếm ở `glyphs_dropped`, và khung sau xoá atlas rồi dựng lại. Cả tập glyph đang hiện không vừa atlas thì xem "Giới hạn".
- **Chữ**: xuống dòng và mọi khoảng cách giữ như ở cỡ gốc, nhân đúng `factor`. `MAX_FONT_DP` chỉ kẹp cỡ gốc. Ảnh glyph không lớn hơn 512 px mỗi em (hoặc cỡ gốc, nếu cỡ gốc lớn hơn); quá cỡ đó thì kéo giãn, nên hơi mờ. Glyph rộng hơn cả atlas ở cỡ này thì dùng ảnh nhỏ hơn. `TextSystem::measure`, caret và chọn chữ trả số đo chưa phóng: tự nhân `factor`.
- **Giới hạn**: atlas chữ 2048 × 2048 và atlas glyph màu 1024 × 1024 vẫn có hạn. Vài chục chữ, hay vài emoji, khác nhau cùng hiện ở gần 512 px mỗi em thì không vừa. Khi đó một số glyph dùng ảnh nhỏ hơn (chia đôi dần, không dưới 64 px mỗi em) và kéo giãn, nên mờ hơn nhưng không mất và không đếm ở `glyphs_dropped`. Chúng giữ ảnh nhỏ đó tới lần xoá atlas kế tiếp, kể cả khi glyph khác đã rời màn hình. Cửa sổ có thể xin hai khung vẽ lại để chia chỗ. Chỉ khi ảnh nhỏ nhất cũng không vừa thì glyph mới bị bỏ và đếm.
- `factor` hay `detail` không hữu hạn hoặc `<= 0`: path bị bỏ và đếm ở `paths_dropped`, chữ không được vẽ.
- Chưa đo thời gian khung trên GPU thật.

### Bóng

Hình chữ nhật (bo góc hay không) mang được một bóng ngoài (`with_shadow`, như CSS `box-shadow`) và một bóng trong (`with_inner_shadow`, như CSS `box-shadow: inset`). Cả hai dùng kiểu `graphics::effect::BoxShadow`. Bóng được tính giải tích trong shader: không texture, không render target trung gian.

```rust
use pavo_engine::display_list::{DisplayList, RectPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::effect::BoxShadow;

let card = Rect::new(Point::new(20.0, 20.0), Size::new(200.0, 120.0));
let mut list = DisplayList::new();
// Bóng thứ hai của thẻ: một hình trong suốt cùng hình học, chỉ mang bóng, thêm TRƯỚC thẻ (vẽ dưới thẻ).
list.push_rect(
    RectPrimitive::new(card, Color::new(0.0, 0.0, 0.0, 0.0))
        .rounded(12.0)
        .with_shadow(BoxShadow::css(0.0, 1.0, 3.0, 0.0, Color::new(0.0, 0.0, 0.0, 0.12))),
);
list.push_rect(
    RectPrimitive::new(card, Color::WHITE)
        .rounded(12.0)
        // Như CSS `box-shadow: 0 8px 24px rgba(0, 0, 0, 0.25)`: blur 24 dp ⇒ σ = 12 dp.
        .with_shadow(BoxShadow::css(0.0, 8.0, 24.0, 0.0, Color::new(0.0, 0.0, 0.0, 0.25)))
        // Bóng trong: dịch 2 dp xuống, σ = 3 dp.
        .with_inner_shadow(BoxShadow::new(Point::new(0.0, 2.0), 3.0, Color::new(0.0, 0.0, 0.0, 0.2))),
);
```

- **Tham số** (dp, như mọi độ dài khác; nhân `scale` ra pixel vật lý, không làm tròn): `offset` (vectơ dịch), `sigma` (độ lệch chuẩn Gaussian; `BoxShadow::css` nhận "blur radius" của CSS và lấy σ = blur / 2), `spread` (nới mỗi cạnh, âm thì co), `color` (sRGB alpha thẳng). σ bị kẹp vào `[0, MAX_EFFECT_SIGMA_DP]` (64 dp), NaN thành 0; `offset`/`spread` không hữu hạn thành 0. Kẹp ở hàm dựng và lại lúc vẽ (trường công khai gán thẳng được); kẹp không phải lỗi, không được đếm.
- **Bóng ngoài**: hình bóng là hình dịch `offset`, nới `spread`, bán kính góc `r + spread` (không âm). Bóng bị cắt trong vùng của chính hình: hình trong suốt hay bán trong suốt không để lộ bóng bên dưới nó, nên hình trong suốt chỉ mang bóng là cách thêm bóng thứ hai, thứ ba.
- **Bóng trong**: "lỗ" là hình co `spread`, bán kính `r − spread` (không âm), dịch `offset`; bóng là màu bóng trừ đi Gaussian của lỗ, chỉ trong vùng bên trong **viền** (hình không viền: cả hình). Lỗ rỗng (`spread` lớn) thì cả vùng đó tô màu bóng.
- **Thứ tự vẽ**: bóng ngoài, rồi hình (nền, gradient, viền), rồi bóng trong; mọi thứ nằm đúng vị trí của hình trong thứ tự của list và chịu cùng clip.
- **Khác CSS**: bán kính bóng luôn là `r ± spread` (CSS dùng công thức khác khi bán kính nhỏ hơn `|spread|`; ví dụ hình góc vuông có `spread > 0` thì ở đây góc bóng bo bán kính `spread`). Một bóng mỗi loại mỗi hình; gọi `with_shadow` lần nữa thì bóng sau thay bóng trước. `with_shadow`/`with_inner_shadow` không phải `const fn`.
- **σ rất nhỏ**: σ dưới 0,25 px vật lý vẽ bóng sắc (cạnh khử răng cưa 1 px như cạnh của hình). Khi σ đi qua ngưỡng đó, pixel ở mép bóng nhảy một bậc nhỏ (theo mô hình CPU của shader, khoảng 21/255 độ phủ ở pixel mép, bóng màu đen đặc; trên GPU mới chỉ kiểm là pixel mép có đổi, chưa đo độ lớn); hoạt ảnh làm σ đi qua 0,25 px có thể thấy bước nhảy này.
- **Miền số** (pixel vật lý, sau khi nhân `scale`): `offset`, `spread` và σ bị kẹp vào `±2^14` px (16.384 px) trước mọi phép hình học, và bóng vẽ ra là bóng đúng của tham số đã kẹp (ví dụ `spread` một triệu px quanh hình nhỏ vẽ như `spread` 16.384 px; `offset` `f32::MAX` dời bóng 16.384 px). Hình (toạ độ, `x + rộng`, `y + cao` nhân `scale`) phải nằm trong `±2^15` px (32.768 px, khoảng 8 màn hình 4K), rộng và cao không quá `2^15` px, và hữu hạn; hình ngoài miền thì bóng của nó bị bỏ và đếm `effects_skipped` (hình vẫn vẽ như thường). Lý do: dữ liệu vẽ 32 bit chỉ đủ chính xác khi mọi số của hình bóng nhỏ hơn `2^16` px; trong miền, đầu vào hình học được lượng tử về lưới `2^-32` px (lệch tối đa `2^-33` px), hình bóng tính chính xác trên số nguyên rồi mới làm tròn về 32 bit, mỗi số lệch tối đa `2^-9` px (độ phủ lệch tối đa khoảng 0,8/255 mỗi số, 1,6/255 mỗi cạnh). Không có phép cắt hay xấp xỉ nào khác.
- **Khi nào bóng không được vẽ** (không phải lỗi, không đếm): alpha của màu bằng 0; bóng ngoài có hình bóng rỗng (`spread` âm co hết); bóng sắc (σ dưới ngưỡng) có `offset` bằng 0 và `spread <= 0` (nằm trọn dưới hình); quad của bóng nằm hẳn ngoài vùng vẽ (clip), ví dụ hình bóng dời ra ngoài đích, cũng không tốn gì. Riêng hình ngoài miền số (mục trên) thì bóng bị bỏ và **được đếm** `effects_skipped`. Còn lại bóng được vẽ và đếm, kể cả lỗ của bóng trong rỗng hay dời ra xa (tô kín vùng trong viền) và lỗ phủ kín (không để lại gì).
- **Phương án lùi**: ngân sách (`ResourceBudget`) không đủ cho hình cùng các bóng của nó thì MỌI bóng của hình đó bị bỏ, `Diagnostics::effects_skipped`/`FrameStats::effects_skipped` cộng số bóng bị bỏ; không cộng `over_budget`. Sau đó hình đi đúng đường của hình không bóng: hình chỉ được vẽ khi ngân sách còn đủ cho chính nó (và có thể lùi tiếp như mọi hình gradient), khi đó `OffscreenRenderer::render` vẫn trả `Ok`. Không đủ cả cho hình thì hình cũng bị bỏ như mọi hình (`rects_dropped`, `over_budget`, `render` trả `Error::Budget`); các bóng đã cộng vào `effects_skipped` vẫn được tính. Damage (`FrameStats`) của lần thử đó và lần sau là toàn khung, như hình bị bỏ.
- **Bộ đếm và chi phí**: `FrameStats::shadows` là số bóng đã vẽ trong lần thử (ngoài và trong cộng lại; bóng bị bỏ, bóng nằm ngoài clip hay bóng đi phương án lùi không tính). Mỗi bóng là một instance 96 B, tính vào ngân sách instance, `FrameStats::instance_bytes`/`bytes_uploaded`; mỗi khung, mỗi lớp có bóng tạo thêm một buffer instance bóng (`buffers_created`). Pipeline bóng được tạo lười ở khung đầu tiên có bóng; app không dùng bóng không tốn gì thêm (cùng shader, cùng buffer, cùng ảnh). Bóng dùng pipeline riêng, nên xen kẽ hình có bóng và hình không bóng làm tăng số lượt vẽ. Chưa đo thời gian GPU thật (lavapipe chỉ dùng để kiểm đúng/sai và bộ đếm).
- **Độ chính xác**: đã kiểm trên GPU (lavapipe), bốn scale (1, 1,25, 1,5, 2), σ 0,5; 4; 16; 48 dp, so với phép tính tham chiếu trên CPU: rect góc vuông lệch tối đa 1/255 (ngưỡng kiểm 3/255), rect bo góc, `spread`, `offset`, bóng trong, có và không viền lệch tối đa 1/255, hình đục mang cả hai bóng lệch tối đa 2/255 (ngưỡng kiểm 6/255). Chưa kiểm trên cửa sổ thật và trình duyệt.

Nguồn: `examples/viewport.rs` (viewport trong cảnh UI):

```rust
list.push_viewport(ViewportPrimitive::new(
    VIEWPORT,
    Color::rgb(0.07, 0.08, 0.11),
    viewport_content(t, frame),
));
```

Nguồn: `examples/screenshot.rs` (rect bo góc, viền, chữ):

```rust
list.push_rect(
    RectPrimitive::new(rect(380.0, 20.0, 160.0, 100.0), Color::WHITE)
        .rounded(16.0)
        .bordered(4.0, Color::rgb(0.1, 0.3, 0.8)),
);
```

Ví dụ dựng clip: `ClipGroup::new(ClipShape::Rect(r), content)` như trong `crates/pavo-engine/tests/clip.rs` (hàm `clip`); clip bo góc ở hàm `golden_list` cùng tệp.

Dựng display list không cần GPU (nguồn: doctest cuối "Bắt đầu nhanh" ở `lib.rs`):

```rust
use pavo_engine::display_list::{DisplayList, RectPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};

let mut list = DisplayList::new();
list.push_rect(
    RectPrimitive::new(
        Rect::new(Point::new(8.0, 8.0), Size::new(80.0, 32.0)),
        Color::rgb(0.2, 0.5, 0.9),
    )
    .rounded(6.0),
);
assert_eq!(list.len(), 1);
```

### Nhóm tứ giác và camera 2D (Experimental)

Dùng khi có hàng nghìn tới 100.000 hình chữ nhật xoay được, mỗi hình một màu, cùng nằm trên một mặt phẳng rồi dịch, phóng, xoay (vd. các lô trên bản đồ). Nhóm nằm sẵn trên GPU: đổi camera chỉ tải 256 byte cho mỗi lệnh vẽ, dù nhóm có bao nhiêu hình.

```rust,ignore
use pavo_engine::graphics::quads::{Camera2d, Quad, QuadGroupPrimitive};

// Trong `event`: tạo một lần, giữ tay cầm.
let lots = vec![
    Quad::new([500_010.0, 1_200_020.0], [8.0, 20.0], Color::rgb(0.8, 0.7, 0.5)).with_rotation(0.3),
    // ...
];
self.group = Some(ctx.create_quads(&lots)?);

// Tô lại hai lô, bắt đầu từ lô số 7: tải đúng 8 byte.
ctx.set_quad_colors(group, 7, &[Color::rgb(1.0, 0.8, 0.0); 2])?;
ctx.request_redraw();

// Trong `draw`: camera là tham số của lệnh vẽ.
let camera = Camera2d::new([500_000.0, 1_200_000.0], 2.0); // 2 dp cho mỗi đơn vị bản đồ
list.push_quads(QuadGroupPrimitive::new(group, map_rect, camera));
list.push_text(TextPrimitive::new(camera.to_screen(map_rect, lots[0].center), "A-01", ink, style));
```

- Lời gọi có trên cả `Context` (cửa sổ, headless) và `OffscreenRenderer`: `create_quads(&[Quad])`, `update_quads(group, first, &[Quad])`, `set_quad_colors(group, first, &[Color])`, `set_quad_edges(group, first, &[QuadEdges])` (chỉ cho viền, xem dưới), `destroy_quads(group)`. Có hiệu lực ngay; ứng dụng tự xin khung.
- `Quad`: tâm (`f64`), cỡ, góc xoay quanh tâm, màu. Toạ độ cỡ hàng triệu vẫn chính xác: engine giữ gốc riêng cho mỗi nhóm, ở giữa nhóm. Sai số tăng theo khoảng cách tới gốc: dưới 1 mm trong bán kính 8 km (đơn vị là mét), khoảng 1 cm ở 100 km. Bản đồ rộng hơn thì chia thành nhiều nhóm.
- Hình rất lớn trên màn hình: GPU tính mép bằng `f32`, nên độ phủ ở pixel mép lệch dần theo cạnh hình sau khi phóng (px vật lý). Lệch tối đa theo mô phỏng: 0,0002 tới 1.000 px, 0,0012 tới 10⁴ px, 0,013 tới 10⁵ px, 0,14 (khoảng 36/255) tới 10⁶ px. Bên trong hình không bị ảnh hưởng. Chưa kiểm cạnh trên 10⁶ px; cần mép đẹp ở mức phóng đó thì chia hình thành nhiều hình nhỏ hơn.
- `Camera2d::new(center, zoom)`: `center` nằm ở giữa `rect` của lệnh vẽ; `zoom` là dp cho mỗi đơn vị bản đồ; `.with_rotation(radians)`. Trục y hướng xuống, góc dương quay theo chiều kim đồng hồ. Bản đồ có y hướng lên thì đổi dấu y và góc.
- `to_screen(rect, point)` và `to_map(rect, point)` đổi qua lại giữa bản đồ và màn hình: đặt chữ, dò lô dưới con trỏ, phóng quanh con trỏ.
- Nhóm nằm trong thứ tự vẽ như mọi primitive: thêm trước thì ở dưới, thêm sau thì ở trên. Trong nhóm, hình sau đè hình trước. Bị cắt theo `rect` và mọi clip cha.
- Số hình của nhóm cố định lúc tạo. Ẩn một hình: đặt alpha 0 hoặc cỡ 0. Thêm bớt: tạo nhóm mới.
- Tốn 28 byte GPU mỗi hình (2,8 MB cho 100.000), tính vào `ResourceBudget` và `gpu_bytes_held`. `update_quads` tải 28 byte mỗi hình, `set_quad_colors` tải 4 byte. Bộ đệm CPU của engine cho mỗi lần tải tối đa 384 KiB, không tăng theo cỡ nhóm.
- Nhóm rỗng, số không hữu hạn, cỡ âm, đoạn vượt nhóm ⇒ `Error::InvalidSize`; thiếu ngân sách ⇒ `Error::Budget`; tay cầm đã huỷ hay của bộ vẽ khác ⇒ `Error::InvalidHandle`; mất device ⇒ `Error::DeviceLost`. Trên web GPU hết bộ nhớ không phải lỗi của lời gọi: đọc `quad_group_status(group)` (dưới đây). Lệnh vẽ nhóm không vẽ được thì bị bỏ và đếm ở `Diagnostics::quad_groups_skipped`.
- **Trạng thái** (Experimental): `quad_group_status(group)` trả `QuadGroupStatus::{Pending, Ready, Failed(QuadGroupFailure)}`. Trên desktop lỗi GPU là lỗi của chính lời gọi, nên nhóm có được luôn `Ready`. Trên web lời gọi tạo hay ghi trả `Ok` trước khi trình duyệt trả lời: nhóm là `Pending` (vẫn vẽ được), rồi `Ready`, hoặc `Failed` nếu GPU từ chối lần tạo hay một lần ghi. Không có sự kiện báo: khi một khung lỗi (`PlatformEvent::Frame`), hỏi trạng thái từng nhóm để biết nhóm nào phải huỷ. Nhóm `Failed` không được vẽ, không ghi được nữa (`Error::InvalidHandle`) và vẫn tính byte tới khi `destroy_quads`. Mới kiểm bằng giả lập trên native, chưa kiểm trong trình duyệt.
- Mất GPU: tạo lại nhóm khi nhận `PlatformEvent::GpuRestored`, như texture.
- Chưa có: bo góc, bỏ phần ngoài khung nhìn trên CPU. Hai hình chung cạnh lộ nền ở mép khi cạnh không trùng biên pixel: tới 25 % màu nền (hai hình đen sát nhau trên nền trắng có thể hiện một vạch xám khoảng 137/255). Muốn kín thì bật `.with_seamless(true)` (dưới đây) hoặc cho hai hình chồng lên nhau khoảng 1 px. Mới đo trên một máy (RTX 5060, Windows, Edge và bản desktop): 100.000 hình tốn 0,2–0,4 ms CPU mỗi khung trên web, pass GPU khoảng 0,1 ms trên desktop. Chưa thử Chrome, card tích hợp và điện thoại.
- `QuadGroupPrimitive::with_seamless(true)` (Experimental, mặc định tắt): hình **đục** chung cạnh không lộ nền, ở mọi góc xoay và mức phóng trong giới hạn chính xác `f32` của nhóm (xa gốc nhóm và phóng rất lớn thì khe có thể hiện lại); không thêm pass, bộ nhớ hay byte tải. Đổi lại mỗi cạnh to thêm khoảng 0,3 px, cạnh dưới 2 px to thêm tới khoảng 0,6 px (bề rộng này có thể đổi ở bản sau); ở mép ngoài của dãy lô, đầu mỗi cạnh chung có thể có một chấm đậm mờ. Hình bán trong suốt không đổi (vẫn có vạch ở cạnh chung). Khe **thật** giữa hai hình hẹp đi khoảng 0,6 px: đo trên RTX 5060, khe 4 px còn thấy 86 %, 2 px còn 70 %, 1 px còn 39 %, từ 0,6 px trở xuống gần như mất. Cờ áp cho cả lệnh vẽ, nên hình lát kín và hình có khe thật phải nằm ở hai nhóm.
  - **Bật** khi lô đục, thật sự chung cạnh và cạnh ngắn từ khoảng 2 px vật lý trở lên.
  - **Tắt** khi lô nhỏ hơn mức đó mà có khe hở: các lô sẽ dính vào nhau. Bật tắt theo mức phóng được ở từng khung, không tải lại gì.
  - Toàn cảnh có lô dưới 1 px: vẽ khối phố thay cho từng lô. Tuỳ chọn này không chữa vân moiré.
- `QuadGroupPrimitive::with_min_size(dp)` (Experimental, mặc định tắt): cạnh nào trên màn ngắn hơn số này thì vẽ dài đúng bằng nó, tính riêng từng cạnh, tâm và góc giữ nguyên. Dùng cho đường và điểm mốc, để thu nhỏ vẫn thấy: `with_min_size(3.0)` giữ đường dày ít nhất 3 dp. Hình cỡ 0 hay alpha 0 vẫn ẩn.
  - Hình to lên thì đè hàng xóm: nhóm lô dày đặc sẽ dính thành mảng, hãy vẽ khối phố thay cho lô. Khúc cong ghép từ nhiều thanh ngắn phình ra một chút, vì cạnh ngắn của mỗi thanh cũng được nới.
  - Số này áp cho cả lệnh vẽ: mọi hình trong nhóm dày ít nhất như nhau. Muốn đường chính dày hơn đường nhỏ khi thu nhỏ thì tách thành hai nhóm.
  - **Bấm trúng hình:** engine không dò hình. Muốn bấm trúng phần đang thấy thì so với `max(size, min_size / zoom)` cho mỗi cạnh, theo đơn vị bản đồ; bỏ qua hình cỡ 0 hay alpha 0 vì chúng bị ẩn; mã mẫu ở rustdoc của `with_min_size`.
- `QuadGroupPrimitive::with_outline(dp, màu)` (Experimental, mặc định tắt): viền nằm bên trong mép mỗi hình, bề rộng trên màn không đổi khi phóng (muốn tính theo mét thì truyền `mét * zoom`). Hình không to ra; hình hẹp hơn hai lần bề rộng thì toàn màu viền.
  - Màu viền phủ **lên** màu của hình và hình giữ alpha của nó. Vì vậy một màu mờ chung, vd. đen alpha 0,35, cho mỗi hình một viền sẫm theo màu của chính nó. Màu trộn ở không gian tuyến tính: muốn trông như nhân các kênh sRGB với 0,65 thì dùng đen alpha khoảng 0,6. Viền của `RectPrimitive` thì khác: nó thay màu nền.
  - Mỗi lệnh vẽ một màu và một bề rộng. Hình cần viền khác thì đặt ở nhóm khác. Hai hình chung cạnh có hai viền nằm sát nhau, nên vạch ở giữa dày gấp đôi. Muốn bỏ vạch đó thì chọn cạnh như dưới đây.
- `set_quad_edges(group, first, &[QuadEdges])` (Experimental): chọn cạnh nào của từng hình có viền, để nhà ghép từ nhiều lô không hiện vạch ở giữa. Mặc định đủ bốn cạnh; `update_quads` và `set_quad_colors` không đổi cạnh.

  ```rust,ignore
  // Hai lô sát nhau của một nhà, lô số 7 bên trái và lô số 8 bên phải.
  let edges = [QuadEdges::ALL.without(QuadEdges::RIGHT), QuadEdges::ALL.without(QuadEdges::LEFT)];
  ctx.set_quad_edges(group, 7, &edges)?;
  list.push_quads(
      QuadGroupPrimitive::new(group, map_rect, camera)
          .with_seamless(true) // không bật thì chỗ hai lô gặp nhau còn vạch nền mờ
          .with_outline(1.0, Color::new(0.0, 0.0, 0.0, 0.6)),
  );
  ```

  - Tên cạnh theo trục của hình **trước khi xoay**: `TOP` là phía `-y`, `RIGHT` là phía `+x`; hình xoay thì cạnh xoay theo. Bản đồ có y hướng lên đã đổi dấu y thì kiểm lại `TOP` và `BOTTOM`.
  - Góc chỉ có một cạnh viền: dải viền chạy thẳng tới hết hình, nên viền của hai lô cạnh nhau nối liền.
  - `with_seamless` chỉ có tác dụng với hình **đục** (alpha 1): nhà có màu mờ vẫn còn vạch nền ở cạnh chung.
  - Lô được `with_min_size` nới ra thì đè lên nhau, nên cạnh chung và viền gần đó lệch khỏi chỗ thật.
  - Tải 4 byte mỗi hình được nêu. Lần đầu bỏ một cạnh, cả nhóm tốn thêm 4 byte GPU **mỗi hình** (0,4 MB cho 100.000) tới khi huỷ nhóm; thiếu ngân sách ⇒ `Error::Budget`. Nhóm không dùng thì không tốn gì.
  - **Nhà hình L hay bậc thang:** mỗi cạnh chỉ có hai lựa chọn, có viền trọn hoặc không. Cạnh chỉ chung **một phần** với lô kia thì phải tách hình tại chỗ hết chung, nếu không sẽ thừa vạch bên trong hoặc thiếu viền bên ngoài. Ở góc lõm, viền thiếu một ô vuông cạnh bằng bề rộng viền; viền dày thì đặt thêm một hình vuông nhỏ ở đó.
- `QuadGroupPrimitive::with_outline_dash(nét, hở)` (Experimental, mặc định nét liền): viền của `with_outline` thành nét đứt, tính bằng dp nên không đổi khi phóng. Ví dụ công trường: `.with_outline(1.5, ink).with_outline_dash(6.0, 4.0)`. Khoảng hở hiện màu của hình.
  - Mỗi cạnh bắt đầu và kết thúc bằng nửa nét, nên góc luôn liền và nét chạy tiếp sang lô bên cạnh khi hai cạnh thẳng hàng. Nét và khoảng hở co giãn cùng tỷ lệ cho vừa khít từng cạnh; vì vậy khi phóng, cạnh có thêm hay bớt nét. Dịch và xoay thì nét đứng yên.
  - Cạnh đã tắt viền bằng `set_quad_edges` thì cũng không có nét. Nét nhỏ hơn pixel hoà thành viền nhạt đều.
  - Khoảng hở 0 là nét liền; nét dài 0 mà khoảng hở lớn hơn 0 là không có viền. Không có `offset` để làm nét chạy: cần thì dùng `StrokeStyle::with_dash` của path.
- `with_min_size`, `with_outline` và `with_outline_dash` đổi được ở từng khung, dùng cùng `with_seamless`, không thêm pass, bộ nhớ hay byte tải. Số âm hay không hữu hạn thì lệnh vẽ bị bỏ và đếm ở `Diagnostics::quad_groups_skipped`. Mới kiểm trên bộ vẽ phần mềm.

Ví dụ chạy được: `map_quads` (100.000 lô, dịch, phóng, xoay, tô màu lô được nhấn; phố có cỡ nhỏ nhất, lô có viền khi phóng lớn, nhà ba lô chỉ có viền ngoài).

### Cảnh 3D (Experimental)

`Primitive::Scene3d` vẽ một cảnh lưới tam giác vào một ô chữ nhật của khung 2D. **Mới đo thời gian trên một GPU thật (RTX 5060, Vulkan): 1.000 vật khoảng 0,7 ms mỗi khung, 10.000 vật khoảng 5,1 ms (đo khi mỗi vật còn là một lệnh vẽ, chưa đo lại). Ảnh và bộ nhớ mới kiểm trên bộ vẽ phần mềm, cửa sổ thật chưa kiểm, và trên web mới biên dịch.** API là Experimental. Kiểu nằm ở `pavo_engine::graphics`.

```rust,no_run
use pavo_engine::display_list::DisplayList;
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::{Camera3d, Light3d, MeshData, Object3d, Scene3dPrimitive};
use pavo_engine::offscreen::{OffscreenConfig, OffscreenRenderer};

let mut renderer = OffscreenRenderer::new(OffscreenConfig::new())?;
// Vị trí và pháp tuyến của từng đỉnh, rồi ba chỉ số cho mỗi tam giác.
let triangle = MeshData::new(
    vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
    vec![[0.0, 0.0, 1.0]; 3],
    vec![0, 1, 2],
)?;
let mesh = renderer.create_mesh(&triangle)?;

let camera = Camera3d::new([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0], 0.8, 0.1, 100.0)?;
let light = Light3d::new([0.0, 1.0, 1.0], 0.8, 0.2);
let cell = Rect::new(Point::new(20.0, 20.0), Size::new(200.0, 150.0));
let scene = Scene3dPrimitive::new(cell, camera, light, [Object3d::new(mesh, Color::rgb(0.9, 0.4, 0.1))])
    .with_background(Color::rgb(0.1, 0.1, 0.15));

let mut list = DisplayList::new();
list.push_scene3d(scene);
# Ok::<(), pavo_engine::Error>(())
```

- **Lưới.** `create_mesh(&MeshData)`, `destroy_mesh(mesh)`, `mesh_status(mesh)` có ở `Context` và `OffscreenRenderer`. Dữ liệu sai thì `MeshData::new` trả `Error::InvalidScene`; tối đa 4.194.304 đỉnh và chừng đó tam giác mỗi lưới. Lưới bất biến: muốn đổi hình thì tạo lưới mới rồi huỷ lưới cũ. `MeshHandle` là `Copy`, thả tay cầm không huỷ gì.
- **Trạng thái.** Lưới `Pending` vẫn vẽ được. Trên desktop `create_mesh` trả về là biết ngay `Ready` hay `Failed(MeshFailure)`; trên web là `Pending` cho tới khi trình duyệt trả lời, sau khi `event` đã trả về (mới kiểm bằng giả lập trên native). Không cần đợi `Ready` rồi mới vẽ. Không có sự kiện nào báo trạng thái lưới.
- **Toạ độ.** Thuận tay phải, Y hướng lên. `fov_y` là góc mở dọc, tính bằng radian. `Object3d::with_transform` nhận ma trận 4×4 **theo cột** (`transform[3]` là phép dời), hàng cuối phải là (0, 0, 0, 1). Mỗi vật một màu, có thể thêm một ảnh, luôn đục.
- **Ảnh trên vật.** Mỗi đỉnh cần một toạ độ ảnh: `MeshData::new(…)?.with_uvs(uvs)?`, (0, 0) là góc trên-trái của ảnh như glTF. Vật nhận ảnh bằng `Object3d::with_texture(ObjectTexture::new(texture))`, `texture` là texture của chính bộ vẽ (mục 5, "Texture của ứng dụng").
  - Màu vật nhân vào ảnh, trong màu tuyến tính: màu trắng thì thấy nguyên ảnh. Chỗ ảnh trong suốt hiện màu vật.
  - `ObjectTexture::with_sampling` chọn `Linear` (mặc định) hoặc `Nearest`; `with_wrap` chọn `TextureWrap::Repeat` (mặc định) hoặc `Clamp` cho phần ngoài `[0, 1]`, chung cho cả hai chiều.
  - Không có mipmap. Ảnh thu nhỏ được lấy tới 4 mẫu mỗi chiều: đủ tới 8 texel mỗi pixel, xa hơn thì có thể lấp lánh khi xoay. Mô hình luôn nhỏ trên màn hình thì nên dùng ảnh nhỏ. Thời gian GPU của việc này chưa đo.
  - Lưới không có toạ độ ảnh, hay texture đã huỷ, hỏng, của bộ vẽ khác: vật bị bỏ và đếm ở `Diagnostics::mesh_draws_skipped`, không tự lùi về màu.
  - Toạ độ ảnh tốn 8 byte mỗi đỉnh, tính vào ngân sách như lưới. `update_texture` làm vẽ lại đúng các ô có vật mang ảnh đó.
- **Đèn.** Một đèn hướng và ánh sáng nền. `diffuse` hay `ambient` âm hoặc không hữu hạn tính là 0.
- **Thứ tự.** Ô nằm trên nội dung 2D vẽ trước nó và dưới nội dung vẽ sau. Trong ô, vật che nhau theo độ sâu. Nền ô mặc định trong suốt.
- **Nhiều vật.** Các vật đứng liền nhau trong danh sách và dùng chung một `MeshHandle` cùng một `ObjectTexture` (hoặc cùng không có ảnh) được vẽ bằng một lệnh, mỗi vật vẫn có ma trận và màu riêng. Engine không đổi thứ tự vật để gộp, vì khi hai mặt trùng nhau tuyệt đối thì vật đứng trước thắng (trừ khi một mặt có ảnh và một mặt không: khi đó không hứa mặt nào thắng). Cảnh có nhiều vật thì xếp các vật cùng lưới, cùng ảnh cạnh nhau. `FrameStats::batches` cho biết số lệnh vẽ của khung.
- **Khử răng cưa.** Cạnh vật chỉ mịn ở `Msaa::X4` hoặc `Msaa::Auto` (4 mẫu mỗi ô); ở `Msaa::Off`, tức mặc định, cạnh có răng cưa. Mỗi pixel của ô tốn 36 byte ở 4 mẫu và 8 byte ở 1 mẫu.
- **Thiếu ngân sách.** Từng ô tự hạ từ 4 xuống 1 mẫu (`Diagnostics::effects_degraded`), vẫn thiếu thì ô bị bỏ (`scenes_skipped`); phần 2D giữ nguyên. `scenes_skipped` không cộng vào `over_budget`. Vật có tay cầm lưới đã chết, lưới hỏng hay ma trận sai thì chỉ vật đó bị bỏ (`mesh_draws_skipped`).
- **Mất GPU.** Mọi `MeshHandle` và `TextureHandle` cũ thành `Error::InvalidHandle`. Ứng dụng tạo lại lưới từ `MeshData`, và ảnh trên vật, khi nhận `GpuRestored` (mục 8).
- **Không có:** đọc tệp mô hình (ví dụ `model_viewer` có bộ đọc `.glb` riêng), mipmap, ảnh pháp tuyến hay ảnh nào khác ngoài ảnh màu, bóng đổ, vật trong suốt, hoạt hình xương, và tia chọn vật (ví dụ tự làm).

**Kiểm không cần GPU:** `graphics::SimulatedGpu` (Experimental) cấp `TextureHandle` và `MeshHandle` theo luật của bộ vẽ (tay cầm chết, kích thước, `DeviceLost`) nhưng không vẽ gì. `lose()` rồi `restore()` giả lập mất GPU; `draws(&object)` cho biết bộ vẽ có vẽ vật đó không. Không có ngân sách và không có lỗi đến muộn. Dùng cho host giả của lớp trên; muốn kiểm cả chuỗi sự kiện và ảnh thì dùng `InputScript::with_gpu_loss` (mục 5).

Ví dụ: `scene3d_headless` và `model_viewer` (mục 10).

## 5. Headless và offscreen

- `headless::run(config, app, on_frame)` chạy cùng một `App` không cửa sổ. Mỗi khung có `draw`/`clear` được vẽ bằng `OffscreenRenderer` (tạo lười ở khung đầu hoặc ở lần tạo texture đầu tiên) và đưa cho `on_frame(&Image)`. App không bao giờ vẽ và không tạo texture thì không cần adapter GPU. Nhưng `headless::run` tạo `TextSystem::new()?` ngay lúc khởi tạo, nên máy không có font hệ thống thì trả `Error::Font` ngay, kể cả app không vẽ gì.
- **Khung vượt ngân sách dừng lần chạy, khác cửa sổ.** Khung có primitive bị bỏ vì ngân sách (`Diagnostics::over_budget` tăng) làm `run` trả `Error::Budget` ở chính khung đó; khung đó không tới `on_frame`. Áp cho mọi loại primitive không vừa `ResourceBudget`, và cho path quá phức tạp dù ngân sách còn chỗ (mục 4, "Khi path không được vẽ"). Cửa sổ thì bỏ primitive đó, đếm và vẫn hiển thị khung. Path chỉ bị hoãn vì hết công của khung (`Diagnostics::paths_deferred`) không phải lỗi: runner tự xin khung sau, như cửa sổ. Không có cấu hình đổi hành vi này.
- `HeadlessConfig::new(size)` rồi ghi đè trường: `scale_factor` (mặc định 1), `time: TimeMode::{Real, Virtual}`, `duration: Option<Duration>`, `prefer_software`, `max_events` (mặc định `DEFAULT_MAX_EVENTS`; vượt thì `Error::Budget`, chặn app tự xin khung mãi), `msaa` (mặc định `Msaa::Off`; xem "MSAA" bên dưới).
- Kịch bản input: `HeadlessRunner::new(config).with_script(script).run(app, on_frame)` bơm sự kiện input vào app tại các mốc thời gian (tính từ lúc bắt đầu chạy, theo đồng hồ đã chọn). `headless::run(config, app, on_frame)` giữ nguyên và bằng `HeadlessRunner::new(config).run(app, on_frame)`.
  - `InputScript::new()`, `push(at, event)` hoặc `with(at, event)` (nối chuỗi) thêm một sự kiện; trả `Error::InvalidEvent` nếu là sự kiện do engine sở hữu (`RedrawRequested`, `Woken`, `Timer`, `Frame`, `ClipboardText`, `TextureStatus`, `GpuRestored`, `GpuUnavailable`; thông báo lỗi chỉ nêu tên biến thể, không chứa dữ liệu của sự kiện), hoặc là `ImePreedit` có `cursor` sai hợp đồng (đầu > cuối, vượt độ dài `text`, hay nằm giữa một ký tự UTF-8; đường cửa sổ đổi cursor sai thành `None`, còn kịch bản từ chối để lỗi của test lộ ra), hoặc là `Key` có `text` mà đường cửa sổ không bao giờ phát (`text` ở lần nhả, chuỗi rỗng, có ký tự điều khiển, hay phím tắt: Ctrl không kèm Alt, Alt không kèm Ctrl (trừ macOS), hoặc Logo; Ctrl+Alt là AltGr nên được; cùng bộ lọc với đường cửa sổ; thông báo lỗi không chứa chuỗi), hoặc là `SafeAreaChanged` có lề âm hay không hữu hạn. Sự kiện trùng mốc giữ thứ tự đã thêm. `len`, `is_empty`. Kịch bản có trần `headless::MAX_SCRIPT_EVENTS` (1 000 000, bằng `DEFAULT_MAX_EVENTS`): thêm quá trần thì `push`/`with`/`type_text` trả `Error::Budget`. `push` thêm theo mốc tăng dần là O(1). Ngoài các trường hợp trên, `push` nhận mọi sự kiện, kể cả `Resized` có kích thước 0/âm/NaN (khung vẽ sau đó làm `run` trả `Error::InvalidSize`, không panic); biến thể `PlatformEvent` mới phải được quyết định rõ trong `engine_owned_name` mới biên dịch được, không tự lọt vào kịch bản.
  - `type_text(at, text, step)` (trả `Result`) gõ từng ký tự: `Key` nhấn, `TextInput`, `Key` nhả, đúng thứ tự như đường cửa sổ, cách nhau `step`. Lần nhấn sinh chữ có `text: Some(ký tự)` (chữ có nguồn là phím, xem mục 2, "Nguồn của `TextInput`"); lần nhả và phím không sinh chữ có `text: None`. Dấu cách là `NamedKey::Space`; `\n`/`\t` là `Enter`/`Tab` và không sinh `TextInput`. Phím vật lý theo bố cục US, giống nhau ở lần nhấn và lần nhả của một ký tự (`'a'`/`'A'` là `KeyA`, `'!'` là `Digit1`, ký tự ngoài bố cục US như `'ấ'` là `Unidentified(0)`); không có phím bổ trợ. Số sự kiện (2 hoặc 3 mỗi ký tự) được tính trước khi cấp phát; vượt `MAX_SCRIPT_EVENTS` thì `Error::Budget`, không cấp phát gì cho chuỗi đó.
  - `with_key(at, key, physical, state, modifiers)` thêm một sự kiện phím (không lặp) với phím vật lý tường minh, vd. mô phỏng nhấn Shift+1 (`"!"`, `Digit1`), `ModifiersChanged` thả Shift, rồi nhả phím 1 (`"1"`, `Digit1`). Lần nhấn có `text: None`.
  - `with_ime_commit(at, text)` thêm commit của IME: app nhận `TextInput(text)` nguyên văn, kịch bản đánh dấu nội bộ đó là commit (văn bản độc lập, không bao giờ là chữ của phím). Hai thứ tự mà Windows có thể sinh: phím chốt chữ không chữ (`with_key(.., Key::Unidentified, ..)`) rồi `with_ime_commit` cùng mốc; hoặc `with_ime_commit` rồi phím có cùng chữ với `text: None` (đường cửa sổ đã bỏ chữ trùng của phím). Kịch bản tự dựng lần nhấn có chữ thì dùng `PlatformEvent::key(..).with_text(..)` rồi `TextInput` cùng chuỗi, cùng mốc, liền sau.
  - `SafeAreaChanged { insets }` (**Experimental**) giả lập vùng an toàn: từ sự kiện đó `ctx.safe_area_insets()` trả `insets`; trước đó là 0. Đặt ở `Duration::ZERO` thì tới ngay sau `Resized` đầu tiên. Kịch bản được phát nguyên văn, nên giá trị trùng giá trị cũ vẫn được phát (cửa sổ thì không).
  - `SystemThemeChanged { theme }` (**Experimental**) giả lập theme hệ thống: từ sự kiện đó `ctx.system_theme()` trả `Some(theme)`; trước đó là `None`. Cách đặt mốc và phát nguyên văn như `SafeAreaChanged`.
  - `with_gpu_loss(at)` (**Experimental**): GPU mất ở mốc `at` rồi có lại ngay. App nhận `Frame(GpuError(Error::DeviceLost(..)))`, `TextureStatus` của các texture còn chờ, `GpuRestored`, rồi một `RedrawRequested`; tay cầm texture cũ thành `Error::InvalidHandle`. Là một sự kiện của kịch bản (`len`). Không mô phỏng khoảng chờ, giới hạn số lần mất hay `GpuUnavailable`; app chưa vẽ và chưa tạo texture thì vẫn không cần adapter. GPU đang mất thật và chưa có lại ở mốc `at` thì sự kiện này bị bỏ qua.
  - `with_texture_failure(at, failure)` (**Experimental**): từ mốc `at`, thao tác tạo hay cập nhật texture kế tiếp mà engine nhận sẽ hỏng với `failure` (`TextureFailure::OutOfMemory` hoặc `Validation`), để kiểm app xử lý `TextureStatus::Failed`. Mỗi lần gọi làm hỏng một thao tác, dùng theo thứ tự trong kịch bản. App không nhận sự kiện riêng cho bước này, chỉ thấy kết quả như lỗi GPU thật: `Pending` rồi `Failed`; bản `*_blocking` trả `Err`. Lời gọi bị từ chối ngay và lỗi GPU thật không tiêu lỗi này; lỗi chưa dùng còn nguyên qua lần GPU mất rồi có lại. Các bước mốc 0 đứng đầu kịch bản có hiệu lực trước `Resized` đầu tiên, nên trúng cả texture tạo ở đó. Là một sự kiện của kịch bản (`len`), không tính vào `max_events`. `DeviceLost` trả `Error::InvalidEvent`: dùng `with_gpu_loss`. `OffscreenRenderer` dùng trực tiếp không có bước tương đương.
  - Kịch bản là NGUYÊN VĂN những gì app nhận: headless không sửa, không bỏ, không gán nguồn, không mô phỏng khử trùng của IME. Thay vào đó `run` KIỂM rằng đường cửa sổ có thể phát chuỗi `Key`/`TextInput` của kịch bản, và trả `Error::InvalidEvent` nêu vị trí sự kiện (không chứa văn bản) trước khi app nhận bất cứ gì: (a) `Key` nhấn có `text: Some(t)` phải có `TextInput(t)` (thêm bằng `with`/`push`) cùng mốc, đứng liền sau; (b) commit mà đường cửa sổ sẽ nuốt (cùng chuỗi với chữ của phím vừa tới, chưa qua lần nhả) bị từ chối: bỏ commit, hoặc đổi thứ tự hay chuỗi; (c) bộ lọc chữ của phím (kiểm ở `push`); (d) chữ mà kịch bản khai là có nhưng khử trùng của đường cửa sổ sẽ nuốt (vd. commit `a` rồi phím báo `text: Some("a")` trước lần nhả nào) thì lỗi. Mốc được kiểm trước (mốc tràn vẫn là `Error::Budget`), và kiểm trước khi dựng `TextSystem` nên không cần font. Bảng đầy đủ: rustdoc của `InputScript` (mục "Text") và `docs/research/e-textsrc.md`.
  - Ngữ nghĩa: sự kiện kịch bản phát sau `Resized` đầu tiên. Mỗi bước driver phát đúng một việc (sự kiện kịch bản, hẹn giờ, `Woken`, một sự kiện `TextureStatus` hoặc khung), với MỘT ngoại lệ: `Key` nhấn có `text` và `TextInput` liền sau nó là một việc, phát cùng bước như đường cửa sổ phát cả hai trong một callback winit (không hẹn giờ hay khung nào chen giữa; phím làm app thoát thì `TextInput` không được phát; mỗi sự kiện của cặp vẫn tính riêng vào `max_events`). Việc đã đến hạn có cặp (mốc, thứ tự tạo) nhỏ nhất, đọc lại mọi nguồn sau mỗi callback, kể cả khi đồng hồ thật vượt nhiều mốc. Hòa mốc: kịch bản trước, rồi hẹn giờ và khung theo thứ tự tạo (khung xin trong callback được tạo khi callback trả về). Nhờ vậy hẹn tự đặt lại `0 ms` không bỏ đói khung đang chờ. Quy tắc đầy đủ ở mục "Delivery order" trong rustdoc của `HeadlessRunner`. Mỗi sự kiện kịch bản tính vào `max_events`. Một `Resized` trong kịch bản đổi kích thước/tỉ lệ của các khung sau. Khung chờ luôn ở `min(mốc khung chờ, mốc yêu cầu)`: yêu cầu khung rõ ràng (`request_redraw`, hẹn redraw, `Proxy::request_redraw`) sớm hơn khung đang chờ thì đặt lại khung sớm hơn (vd. `Continuous`: hẹn redraw 5 ms đưa khung chờ 16,667 ms về 5 ms); không sớm hơn thì gộp. Việc có mốc sau `duration` không được phát, kể cả khi đồng hồ thật đã vượt `duration`. Ở `TimeMode::Virtual` kết quả xác định với kịch bản không có `Proxy` gọi từ luồng khác; yêu cầu `Proxy` từ luồng khác được nhận ở đầu mỗi bước và lúc nó tới do lịch chạy luồng quyết định, nên chỉ xác định nếu luồng đó tự đồng bộ với driver.
  - **Mất GPU ở headless.** GPU mất thật (driver khởi động lại, thiết bị bị huỷ) thì runner tạo lại bộ vẽ như cửa sổ, cùng thứ tự sự kiện, cùng lịch thử và giới hạn ("Mất GPU ở cửa sổ", mục 8); app nạp lại texture trong `GpuRestored`. Trong lúc chờ, các việc khác vẫn được phát, trừ khung. Khác cửa sổ: (1) engine thôi thử thì app nhận `GpuUnavailable`, rồi `run` trả chính lỗi đó, không có lần thử thêm khi focus; (2) hết `duration` mà GPU chưa có lại thì `run` trả `Error::DeviceLost`; (3) ở `TimeMode::Virtual` lịch thử theo đồng hồ ảo, nên các lần thử đi liền nhau mà không chờ thật: card cần vài giây mới sẵn sàng thì dùng `TimeMode::Real`; (4) GPU hết bộ nhớ trong một khung vẫn làm `run` trả `Error::Budget`. App gọi `exit` thì `run` trả `Ok`, trừ khi chính khung được vẽ trong lần gọi đó mất GPU (vd. `draw` rồi `exit` để chụp một ảnh): không có ảnh, `run` trả `Error::DeviceLost`. Đã kiểm bằng giả lập, chưa kiểm với mất GPU thật.
  - Lưu ý: hết kịch bản, không còn hẹn giờ và `duration = None` ở chế độ ảo thì vòng lặp chờ `Proxy::wake` mãi; đặt `duration` hoặc để app gọi `exit`.
- `TimeMode::Virtual`: đồng hồ ảo nhảy tới hẹn kế tiếp, không ngủ; chạy trong mili-giây và xác định (với điều kiện nêu ở trên về `Proxy` từ luồng khác). `duration` tính theo đồng hồ đã chọn.
- `prefer_software` ép dùng adapter phần mềm (WARP/lavapipe), không phụ thuộc GPU thật của máy. Nó KHÔNG bảo đảm ảnh giống hệt nhau giữa các máy: `headless::run` luôn dùng `TextSystem::new()` (font hệ thống), nên cảnh có chữ phụ thuộc font của máy, và bản thân adapter phần mềm có thể khác nhau giữa các phiên bản/nền tảng (golden đo trên lavapipe so với WARP lệch tối đa 1/255, xem [`research/offscreen-golden.md`](research/offscreen-golden.md)). Cần ảnh xác định thì dùng `OffscreenRenderer` với `TextSystem::deterministic()`/`with_font_data` (mục 6).

Nguồn: doctest thứ hai "Bắt đầu nhanh" ở `lib.rs` (`no_run`, vì cần GPU):

```rust
use std::time::Duration;

use pavo_engine::Error;
use pavo_engine::display_list::{DisplayList, RectPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::headless::{self, HeadlessConfig, TimeMode};
use pavo_engine::platform::{App, Context, PlatformEvent};

struct Still;

impl App for Still {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::Resized { .. } => ctx.request_redraw(),
            PlatformEvent::RedrawRequested => {
                let mut list = DisplayList::new();
                list.push_rect(RectPrimitive::new(
                    Rect::new(Point::new(8.0, 8.0), Size::new(40.0, 20.0)),
                    Color::rgb(1.0, 0.0, 0.0),
                ));
                ctx.draw(list);
            }
            _ => {}
        }
    }
}

fn main() -> Result<(), Error> {
    let config = HeadlessConfig::new(Size::new(96.0, 48.0))
        .with_time(TimeMode::Virtual)
        .with_duration(Some(Duration::from_millis(100)));
    let mut frames = 0;
    match headless::run(config, Still, |_image| frames += 1) {
        Err(Error::NoAdapter(reason)) => println!("SKIPPED: no GPU adapter ({reason})"),
        other => other?,
    }
    println!("{frames} frames");
    Ok(())
}
```

Vẽ một display list ra ảnh, không qua `App`: `OffscreenRenderer::new(OffscreenConfig::new().with_prefer_software(prefer_software))?` rồi `.render(&list, size, scale_factor, clear, Option<&mut TextSystem>)` trả `Image` (RGBA 8 bit sRGB, alpha thẳng, hàng liên tục, gốc ở góc trên-trái; kích thước `ceil(size * scale_factor)` pixel, bỏ phần dư tới 1/256 px do sai số `f32`: 25 dp ở scale 1,2 là 30 px). Pixel bán trong suốt (nền xoá trong suốt) được đổi về alpha thẳng trên CPU lúc đọc về, nên RGB là màu gốc chứ không phải màu đã nhân alpha; sai số làm tròn tăng khi alpha nhỏ. Với pixel là một lần ghi màu thẳng `C` có alpha đúng bằng một mã `alpha` (thang 0..255, `0 < alpha < 255`) lên nền trong suốt, RGB đọc về lệch `C` tối đa `⌈0,5 · 255 / alpha⌉` mã: số nguyên làm tròn LÊN (vd. alpha 253: 1 mã, alpha 128: 1 mã, alpha 32: 4 mã); số thực `0,5 · 255 / alpha` chưa làm tròn lên không phải là giới hạn. Nhiều lớp bán trong suốt chồng nhau, hay mép khử răng cưa (alpha không rơi đúng một mã), cộng thêm sai số làm tròn của mỗi lần ghi, nên có thể lệch hơn. Pixel alpha 0 luôn có RGB 0. `text` có thể là `None` nếu list không có chữ; có chữ mà `None` thì `Error::Font`. Mất thiết bị GPU (driver reset, device bị huỷ) đã được ghi nhận (callback mất device của wgpu đã chạy) trước lần gọi thì `render` trả `Error::DeviceLost` ở lần gọi đó và mọi lần sau, không panic, không vẽ; mất giữa lần vẽ thì xem mục 8. GPU hết bộ nhớ trong lần vẽ là `Error::Budget`; lần vẽ gặp lỗi GPU không trả ảnh, và lần gọi sau tạo lại các tài nguyên có thể đã hỏng. `Image` có `encode_png()` (trả byte PNG trong bộ nhớ, không qua tệp; panic nếu một cạnh bằng 0 hoặc `rgba` không đúng `width * height * 4` byte, chỉ có thể gặp ở ảnh tự dựng hoặc đã sửa), `write_png(path)` (cùng các byte đó, ghi ra tệp), `pixel(x, y)` (panic nếu `x >= width` hoặc `y >= height`), `max_channel_diff(&other)`; `OffscreenRenderer::adapter_name()` cho tên adapter.

Nguồn: `examples/screenshot.rs` (chạy bằng `cargo run -p pavo-engine --example screenshot -- ra.png --software`):

```rust
let mut renderer = OffscreenRenderer::new(OffscreenConfig::new().with_prefer_software(software))?;
let mut text = TextSystem::new()?;
let image = renderer.render(
    &scene(),
    Size::new(560.0, 280.0),
    scale,
    Color::rgb(0.12, 0.12, 0.14),
    Some(&mut text),
)?;
image.write_png(&output)?;
```

### Texture của ứng dụng (offscreen)

`OffscreenRenderer` giữ texture do ứng dụng tải lên (kiểu ở module `graphics::texture`). Vẽ texture bằng `Primitive::Image` (mục 4) trong `OffscreenRenderer::render` của chính bộ vẽ đó. Cửa sổ và headless dùng các lời gọi tương ứng của `Context`, xem mục kế tiếp.

- `create_texture(&image) -> Result<TextureHandle, Error>`: `image` là `graphics::image::DecodedImage` (RGBA8 sRGB, alpha thẳng). Texture lưu màu tuyến tính đã nhân alpha (texel đục giữ nguyên byte, alpha 0 thành 0). Mỗi cạnh phải trong `1..=max_texture_dimension()` (giới hạn của device, thường 8192, có thể nhỏ hơn giới hạn của bộ giải mã ảnh) ⇒ ngược lại `Error::InvalidSize`.
- `update_texture(texture, (x, y), &image)`: thay vùng kích thước `image` tại `(x, y)`; vùng phải nằm trọn trong texture (`Error::InvalidSize`). `Error::Budget` khi: thiếu `max_cpu_bytes` cho bộ đệm tạm của ảnh có alpha (nâng ngân sách hoặc dùng ảnh nhỏ hơn); texture đã có 1.024 thao tác chờ kết quả GPU (1.024 lần tạo/cập nhật mà chưa phân giải): gọi `flush_resources` hoặc `render` rồi thử lại; hoặc GPU không xong việc đã gửi trong 10 s khi kho phải đẩy upload chờ (xem **Ngân sách**): thử lại sau. Mọi lỗi trả về không đổi gì.
- `destroy_texture(texture)`: huỷ ở mọi trạng thái, kể cả sau khi mất device; lần hai ⇒ `Error::InvalidHandle`. `TextureHandle` là `Copy`; thả tay cầm không huỷ gì.
- `texture_info(texture) -> Result<TextureInfo, Error>` (`width`, `height`, `bytes`, `status`): tay cầm đã huỷ, giả hay của bộ vẽ khác ⇒ `Error::InvalidHandle`; mất device ⇒ `Error::DeviceLost`. `texture_status(texture)` trả riêng trạng thái, cùng lỗi. Hai hàm này chỉ đọc, không phân giải gì.
- `flush_resources() -> Result<Vec<(TextureHandle, TextureStatus)>, Error>`: phân giải mọi thao tác đang chờ mà không cần vẽ, rồi trả mọi chuyển trạng thái **chưa báo**, gồm cả những cái mà `render` hay bản `*_blocking` đã phân giải. Mỗi texture tối đa một mục, mang trạng thái lúc gọi; texture đã huỷ không có mục. Không submit, không chờ GPU chép xong.
- `create_texture_blocking(&image)`, `update_texture_blocking(texture, (x, y), &image)` (chỉ native, không có trên `wasm32`): như bản thường rồi phân giải ngay riêng texture đó; `Ok` ⇒ đã `Ready`. Lỗi GPU thành `Err`: hết bộ nhớ ⇒ `Error::Budget`, validation ⇒ `Error::Device`, mất device ⇒ `Error::DeviceLost`. Lần tạo hỏng tự huỷ texture (byte của nó về sau lần `render` kế tiếp). Lần cập nhật hỏng để texture ở `Failed`, và lỗi có thể là của một `update_texture` trước đó còn chờ. Loại lỗi không cho biết lời gọi bị từ chối hay GPU báo lỗi: gọi `texture_status`, thấy `Failed` thì huỷ rồi tạo lại.
- **Hai pha.** Lời gọi tạo/cập nhật làm việc GPU **đồng bộ** trên luồng gọi: kiểm phần CPU (kích thước, vùng, ngân sách, tay cầm; lỗi trả `Err` và không đổi gì), nhân alpha, tạo texture và/hoặc ghi dữ liệu, rồi chờ lấy kết quả error scope của chính thao tác đó; `create_texture` còn có thể chờ GPU xong việc đã gửi khi phải thu hồi byte của texture đã huỷ (xem **Ngân sách**). Lời gọi không chờ GPU chép xong (trừ khi phải đẩy upload chờ, xem **Ngân sách**). **Trạng thái công khai** chỉ đổi ở một **mốc công bố**: lần `render` hoặc `flush_resources` kế tiếp, hay chính lời gọi `*_blocking`. Ảnh trỏ tới texture `Pending` hay `Ready` thì được vẽ. Trước đó `TextureStatus::Pending`; sau đó `Ready`, hoặc `Failed(TextureFailure::{OutOfMemory, Validation, DeviceLost})`. Lỗi GPU của một lần tạo hay cập nhật chỉ làm hỏng **chính** texture đó; nhiều cập nhật trước một mốc công bố cho một kết quả (lỗi đầu tiên thắng). Texture `Failed` không cập nhật được nữa (`Error::InvalidHandle`): huỷ rồi tạo lại.
- **Ngân sách.** Texture dùng chung `ResourceBudget` với `render`: vượt `max_gpu_bytes` ⇒ `Error::Budget`; ảnh có alpha cần thêm bộ đệm CPU tạm bằng cỡ ảnh, tính theo `max_cpu_bytes` trong lúc gọi. Byte của texture tính vào `ResourceStats::gpu_bytes_held` từ lúc tạo tới khi GPU xong với nó sau khi huỷ (lần `render` kế tiếp). Khi thiếu chỗ, `render` tự chờ GPU một lần để lấy lại byte đó; `create_texture` chỉ chờ khi đó là thứ duy nhất còn thiếu (thiếu ngân sách GPU mà byte chờ trả đủ bù, và CPU tạm vừa); nếu lần thử lại sau khi chờ vẫn lỗi, byte đã lấy lại không quay về nên `gpu_bytes_held` có thể đã giảm. Mỗi lần chờ có hạn 10 s; hết hạn ⇒ `Error::Budget`, không đổi gì. Dữ liệu tải lên (bản sao staging của GPU, giữ tới khi GPU chép xong) **không** tính vào `ResourceBudget`: kho đếm nó và, khi còn dữ liệu chờ mà một lần tạo hay cập nhật sẽ đưa tổng vượt 64 MiB, submit và chờ GPU trước lần ghi đó. Một lần ghi lớn hơn 64 MiB (vd. ảnh 8192² RGBA = 256 MiB) vẫn được nhận khi không còn gì chờ: trần thực tế là `max(64 MiB, cỡ một lần ghi)`. Trần chặn tổng byte chờ tích lại qua nhiều lần ghi, không chặn cỡ của một lần ghi. Giảm ngân sách không thu hồi texture đã có.
- **Mất device.** Tạo, cập nhật (kể cả bản `*_blocking`), `texture_info`, `texture_status` ⇒ `Error::DeviceLost`; `destroy_texture` vẫn `Ok`. `flush_resources` còn trả hết các chuyển trạng thái chưa báo (texture có thao tác chờ thành `Failed(DeviceLost)`, lỗi đã có trước đó giữ nguyên), rồi mới ⇒ `Error::DeviceLost`.

```rust
use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::offscreen::{OffscreenConfig, OffscreenRenderer};

let mut renderer = OffscreenRenderer::new(OffscreenConfig::new())?;
let image = DecodedImage::from_rgba8(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 128])?;
let texture = renderer.create_texture(&image)?;
renderer.update_texture(texture, (1, 0), &DecodedImage::from_rgba8(1, 1, vec![0, 255, 0, 255])?)?;
for (texture, status) in renderer.flush_resources()? {
    println!("{texture:?}: {status:?}");
}
renderer.destroy_texture(texture)?;
```

### Texture của ứng dụng (cửa sổ và headless)

`Context` có cùng các lời gọi như `OffscreenRenderer` ở mục trên, trừ `flush_resources`: `create_texture`, `update_texture`, `destroy_texture`, `texture_info`, `texture_status`, `create_texture_blocking`, `update_texture_blocking` (hai hàm cuối chỉ native) và `max_texture_dimension() -> Option<u32>`. Kích thước, định dạng, lỗi và ngân sách như ở đó. Điểm khác:

- **Có hiệu lực ngay** trong `event`, không phải lệnh hoãn. Riêng `set_budget` vẫn là lệnh hoãn: lời gọi tạo trong cùng sự kiện dùng ngân sách cũ, dù gọi trước hay sau `set_budget`.
- **Kết quả tới bằng `PlatformEvent::TextureStatus`**, không cần vẽ khung nào. Trong một `event`, texture vừa tạo hay cập nhật là `Pending` (trừ bản `*_blocking`). Sau khi `event` trả về, engine phân giải mọi thao tác chờ rồi phát tối đa một sự kiện cho mỗi texture, mang trạng thái lúc phát. Texture tạo hay cập nhật trong lúc nhận sự kiện này được báo ở lượt sau. Khung vẽ ngay sau `event` có thể đã dùng trạng thái mới trước khi sự kiện tới. Texture đã huỷ không có sự kiện.
- **Headless tạo bộ vẽ lười**: ở lần tạo texture đầu tiên hoặc ở khung đầu tiên. Máy không có adapter thì chính `create_texture` trả `Error::NoAdapter`. Ứng dụng không vẽ và không tạo texture thì không cần adapter. Trước lần tạo đầu tiên, `max_texture_dimension` trả `None` và các hàm nhận tay cầm trả `Error::InvalidHandle`.
- **Byte sau khi huỷ, ở cửa sổ.** `gpu_bytes_held` chưa giảm ngay: cần ít nhất hai khung sau lần huỷ, và GPU đã xong khung đầu. Engine không tự xin khung để làm việc này, nên cửa sổ đứng yên giữ byte tới khi có thêm khung hoặc tới khi một lần tạo thiếu chỗ. Muốn byte về sớm thì tự xin vài khung.
- **Lời gọi có thể chờ GPU** trên luồng UI, tối đa 10 giây: khi thiếu ngân sách mà byte của texture đã huỷ đủ bù, hoặc khi ghi quá 64 MiB mà GPU chưa chép xong (vd. ghi nhiều mà không vẽ khung nào). Cửa sổ vẽ đều và GPU theo kịp thì không chờ. Ảnh lớn nên giải mã ở luồng nền (mục 3). Nhóm tứ giác và lưới 3D theo cùng luật.
- **Trên web không lời gọi nào chờ GPU** (mới kiểm bằng giả lập trên native, chưa kiểm trong trình duyệt). Thiếu ngân sách mà chỉ byte của tài nguyên đã huỷ mới bù đủ thì lời gọi trả `Error::Budget`: vẽ một khung rồi thử lại ở sự kiện sau. Muốn thay một nhóm lớn trong cùng sự kiện thì để ngân sách đủ chỗ cho cả bản cũ lẫn bản mới. Trần 64 MiB không áp dụng.
- **Trên web, kết quả GPU tới muộn hơn** (mới kiểm bằng giả lập trên native, chưa kiểm trong trình duyệt). Texture, nhóm tứ giác và lưới 3D là `Pending` cho tới khi trình duyệt trả lời, có thể sau vài lượt. Khi đó texture phát `TextureStatus` với `Ready` hoặc `Failed`, còn `quad_group_status` và `mesh_status` đổi mà không có sự kiện. Khung vẽ tài nguyên hỏng trước khi có câu trả lời cũng có thể lỗi.
- **Mất device**: mọi lời gọi trả `Error::DeviceLost`, trừ `destroy_texture`. Texture còn thao tác chờ nhận một `TextureStatus` với `Failed(DeviceLost)`; texture đã `Ready` thì không. Ở cửa sổ, engine tự tạo lại GPU rồi phát `PlatformEvent::GpuRestored`: từ đó mọi tay cầm cũ là `Error::InvalidHandle` (kể cả với `destroy_texture`) và ứng dụng phải tạo lại texture của mình, xem "Mất GPU ở cửa sổ" ở mục 8.
- Chạy `OffscreenRenderer` ở luồng khác cùng lúc với cửa sổ đang vẽ là **chưa kiểm**: cửa sổ chỉ lấy khoá toàn cục mà các `OffscreenRenderer` dùng chung lúc tạo và lúc thả GPU, không lấy khi vẽ khung hay dùng texture.

Xem mã mẫu ở "Giải mã ảnh ở luồng nền" (mục 3) và ví dụ `texture_window`.

### Render target bền vững (offscreen)

`OffscreenConfig::new().with_retained_target(true)` bật render target bền vững `R`: một texture cỡ bằng ảnh giữ ảnh của khung trước. Mặc định TẮT: mọi khung vẽ thẳng lên đích như trước, không tạo texture nào thêm.

- **Đường vẽ.** Bật cờ thì mỗi `render` chọn đường: không có gì đổi thì chỉ chép `R` sang ảnh (`RenderPath::RetainedCopyOnly`); damage nhỏ (< 25 % khung) thì chỉ xoá và vẽ lại các vùng hỏng của `R` rồi chép (`RetainedPartial`); còn lại vẽ toàn khung lên `R` rồi chép (`RetainedFull`), hoặc vẽ thẳng (`RenderPath::Direct`) khi khung đổi cỡ (`DirectReason::Resizing`), khi không cấp được `R` (`NoBudget`), hay khi damage lớn (≥ 25 % khung) kéo dài 4 khung liền (`LargeDamageStreak`), hay khi mấy lần vẽ đủ lên `R` gần nhất không khung nào dùng lại (`UnusedTarget`); sau khi mất device `render` trả `Error::DeviceLost` và không vẽ gì (xem mục 8). Ảnh bằng ảnh vẽ thẳng từng byte; điều này mới kiểm trên lavapipe (Vulkan phần mềm), chưa kiểm trên GPU thật hay WARP. Khung có lớp chính vẽ 4 mẫu, và khung vừa đổi số mẫu, không đi đường một phần. Khung một phần bớt việc vẽ của GPU: viewport ngoài vùng hỏng không vẽ lại, lượt vẽ chỉ còn phần chạm vùng hỏng; instance của cả danh sách vẫn được dựng trên CPU và tải lên. Mọi khung qua `R` tốn thêm một lần chép cỡ ảnh. Đặt mỗi phần giao diện hay đổi trong một segment riêng để damage nhỏ.
- **Ngưỡng TẠM (sẽ chốt bằng benchmark).** Ngưỡng damage lớn 25 %, số khung liền 4 (`LargeDamageStreak`), 6 lần gieo phí và 1 tới 64 khung bị lỡ trước khi gieo lại (`UnusedTarget`), 8 khung chờ sau lỗi cấp `R`, và `K_SCENE = 60` đều là số tạm, chưa đo; chỉ có hiệu lực khi bật cờ. `K_SCENE` (số khung `R` còn được muốn sau pass đọc cảnh) hiện không có tác dụng vì chưa có pass đọc cảnh. Các số này là tham số nội bộ, không cấu hình được qua `OffscreenConfig` hay API nào khác, không thuộc API ổn định, và có thể đổi khi benchmark chốt ngưỡng chốt: đừng dựa vào giá trị cụ thể. Benchmark chốt ngưỡng đo và chốt ngưỡng chính thức trước khi damage rendering mở cho cửa sổ.
- **Trạng thái `R`.** `SceneTargetState::{Absent, Stale, Valid}`: `R` bị bỏ (Vắng) khi đổi cỡ, mất device, tắt cờ, hạn mức `GpuLayer` của nó tụt dưới byte của nó, hay `ResourceBudget` thiếu chỗ GPU theo phép nhận chỗ (xem **Bộ nhớ**). Mất device, hạn mức tụt và tắt cờ được xử lý ở đầu MỖI lần `render`, kể cả lần trả lỗi trước khi vẽ (thiếu `TextSystem`, kích thước sai, thiếu ngân sách). Mất device là vĩnh viễn với bộ vẽ đó: `R` không được cấp lại (Vắng, 0 byte, `scene_targets_created` không tăng) và mọi lần `render` từ đó trả `Error::DeviceLost`; muốn vẽ lại thì tạo bộ vẽ mới; nội dung thành Cũ sau khung đi thẳng, khung có lỗi GPU (error scope) hoặc có primitive bị bỏ, và khung kế gieo lại `R`. Lỗi GPU ở chính lần `render` vừa cấp `R` coi là không cấp được `R`: `R` bị bỏ ngay (Vắng) và 8 khung kế đi thẳng (`NoBudget`) trước khi thử cấp lại, trừ khi `ResourceBudget` đổi (số 8 là tạm, benchmark chốt ngưỡng chốt).
- **Bộ nhớ.** `R` cỡ bằng ảnh, 4 byte mỗi pixel, tính vào `ResourceBudget` (`ResourceStats::gpu_bytes_held`, `scene_target_bytes`) và vào sổ cái bộ nhớ (cache `"pavo.scene_target"`, loại `GpuLayer`, sàn hạn mức bằng byte của `R` khi giữ). Mỗi bước tạo tài nguyên mới (atlas màu, texture viewport, texture của ứng dụng, ảnh đích) hay thêm instance xin chỗ một lần: vừa khi vẫn giữ `R` ⇒ giữ `R`; chỉ vừa khi bỏ `R` ⇒ `R` bị bỏ TRƯỚC rồi mới làm; không vừa kể cả khi bỏ `R` ⇒ bước đó bị bỏ, và `R` bị bỏ TRƯỚC nếu byte của nó góp vào phần thiếu GPU (chỉ thiếu ngân sách CPU thì giữ `R`, vì bỏ nó không giúp gì). Vì vậy tổng không vượt `ResourceBudget` lúc nào và không primitive nào bị bỏ khi bỏ `R` là đủ chỗ; sổ từ chối thì khung đi thẳng và `MemoryStats::direct_no_budget_frames`/`ResourceStats::direct_no_budget_frames` tăng một.
- **Số liệu.** `FrameStats::render_path`, `direct_reason`, `damage_fraction` (`a` = pixel damage sau khi gộp vùng / pixel của khung; 1 khi damage *kích hoạt toàn khung* (`full_redraw`: khung đầu, đổi cỡ, scale, màu xoá hay thế hệ chữ, atlas, có primitive bị bỏ…); 0 khi lần thử không vẽ hoặc ở mức `Off`, dù ở `Off` bộ chọn dùng `a = 1`). `a` mô tả damage, không mô tả *đường vẽ toàn khung*: khung không đổi gì có `a = 0` và thường đi `RetainedCopyOnly`, nhưng vẫn đi `RetainedFull` khi `R` không dùng lại được (vd. sau khung lỗi), nên khung `RetainedFull` có thể có `a` bất kỳ. Tiếp theo: `scene_target`, `scene_target_bytes`; `ResourceStats::scene_targets_created`, `scene_seeds`, `scene_copies`.
- Mức đo `Off` không tính damage nên mọi khung có `a = 1`: sau 4 khung, bộ vẽ đi thẳng cho tới khi bật lại mức đo.

```rust
use pavo_engine::offscreen::{OffscreenConfig, OffscreenRenderer};
use pavo_engine::profile::RenderPath;

use pavo_engine::display_list::DisplayList;
use pavo_engine::geometry::{Color, Size};

let mut renderer = OffscreenRenderer::new(OffscreenConfig::new().with_retained_target(true))?;
let image = renderer.render(&DisplayList::new(), Size::new(64.0, 32.0), 1.0, Color::BLACK, None)?;
assert_eq!(renderer.last_frame_stats().render_path, Some(RenderPath::RetainedFull));
```

### MSAA (offscreen, headless và cửa sổ)

`graphics::msaa::Msaa::{Off, X4, Auto}` chọn số mẫu mỗi pixel cho các pass vẽ của bộ vẽ (`X4`: mọi pass; `Auto`: chỉ pass có path; ô 3D xin 4 mẫu ở cả hai, xem "Cảnh 3D" ở mục 4): `OffscreenConfig::with_msaa(Msaa::X4)`, `HeadlessConfig::with_msaa(Msaa::X4)` hoặc `WindowConfig::with_msaa(Msaa::X4)`, chỉ đặt lúc tạo. Mặc định `Off`, và engine không tự bật ở đâu cả.

- **Khi nào nên bật.** Hình chữ nhật, bo góc, viền, gradient, bóng, chữ và viewport của engine tự khử răng cưa trong shader hoặc nằm đúng biên pixel, nên ảnh `X4` giống ảnh `Off`: lệch tối đa một mã 8 bit mỗi kênh trên nền đục (llvmpipe: 0 pixel lệch ở 82 ảnh thử). Giao diện thường bật `X4` chỉ tốn thêm bộ nhớ và băng thông, KHÔNG đẹp hơn. `X4` dành cho hình học có cạnh là cạnh tam giác, tức path (`PathPrimitive`); giao diện có path nên dùng `Auto` thay cho `X4`.
- **`Auto`.** Pass của lớp chính hay của một viewport có ít nhất một path được vẽ thì vẽ 4 mẫu như `X4`; mọi pass khác vẽ 1 mẫu như `Off`. Attachment chỉ cấp cho các cỡ pass có path: viewport không path cùng cỡ với viewport có path vẫn vẽ 1 mẫu. Khung không path không hỏi ngân sách, không cấp attachment, không tạo pipeline 4 mẫu và giống `Off` từng byte. Biến thể 4 mẫu của các pipeline cảnh (hình, chữ, chữ màu, ghép) được tạo khi LẦN ĐẦU cấp được attachment cho một pass có path, không phải ở khung đầu có path: khung có path mà thiếu chỗ (vẽ 1 mẫu) chưa tạo gì. "Cấp được" là cấp đồng bộ: ngân sách đủ cho mọi attachment của khung và từng texture attachment đã được tạo, nhưng GPU chưa xác nhận. Pipeline được tạo ngay sau đó, trước khi vẽ. GPU báo lỗi cấp phát (hết bộ nhớ thật) bất đồng bộ, ở cuối lần vẽ, khi pipeline đã có: attachment lỗi bị thả, pipeline 4 mẫu cũng bị bỏ vì có thể hỏng cùng lỗi đó; vài khung sau vẽ 1 mẫu rồi thử lại, và lần thử lại tạo lại pipeline. Phần này mới kiểm bằng test tiêm cờ lỗi của error scope (GPU không lỗi thật). Pipeline 4 mẫu của gradient, path và bóng được tạo ở pass 4 mẫu đầu tiên cần chúng. Thiếu chỗ (**Thiếu ngân sách**) thì cả khung vẽ 1 mẫu (path răng cưa) và đếm như `X4`; khung không path không bao giờ đếm. Với render target bền vững, số mẫu của pass lớp chính quyết định: lớp chính có path vẽ 4 mẫu, nên khung thêm hay bỏ path ở lớp chính vẽ lại toàn bộ `R`; path chỉ trong viewport không đổi số mẫu của lớp chính.
- **Adapter không hỗ trợ.** `X4` và `Auto` cần 4 mẫu và resolve ở định dạng đích. Không có thì `OffscreenRenderer::new` trả `Error::Unsupported(..)` nêu tên adapter và định dạng; headless trả lỗi đó ở khung đầu được vẽ; `platform::run` trả nó khi tạo cửa sổ. Cửa sổ hỏi khả năng của định dạng mà bề mặt của nó chọn (định dạng sRGB đầu tiên mà bề mặt báo, không có thì định dạng đầu tiên), có thể khác định dạng của offscreen, nên một máy có thể có `X4` ở offscreen mà không có ở cửa sổ. Engine không âm thầm vẽ 1 mẫu: app tự tạo lại với `Msaa::Off` nếu muốn. `Off` không hỏi gì.
- **Bộ nhớ.** Mỗi cỡ khác nhau của các pass XIN 4 mẫu trong khung cần một attachment `rộng × cao × byte mỗi pixel của định dạng đích × 4 mẫu`. Ở `X4` mọi pass đều xin: đích và mỗi cỡ viewport. Ở `Auto` chỉ pass có path xin: một cỡ chỉ có ở pass không path không cần attachment (khung không path không cần gì). Các số sau là của định dạng 4 byte mỗi pixel (đích offscreen `Rgba8UnormSrgb`, bề mặt sRGB 8 bit): 31,6 MiB ở 1920×1080, 56,3 MiB ở 2560×1440. Bề mặt cửa sổ không báo định dạng sRGB nào có thể chọn định dạng 8 byte mỗi pixel (vd. `Rgba16Float`): gấp đôi, 63,3 MiB ở 1920×1080, 112,5 MiB ở 2560×1440. Nhiều viewport cùng cỡ dùng chung một. Byte tính vào `ResourceBudget` và `gpu_bytes_held` theo số danh nghĩa, kể cả trên GPU giữ attachment trong bộ nhớ tile.
- **Thiếu ngân sách.** Khung không đủ chỗ cho MỌI attachment của nó thì cả khung vẽ ở 1 mẫu, giống `Off` từng byte. Không trả lỗi, không bỏ primitive nào vì MSAA; `Diagnostics::effects_degraded` tăng một, ở mọi mức đo; `FrameStats::effects_degraded` của khung là 1 khi mức đo từ `ProfileLevel::Counters` (mặc định) trở lên, còn ở `ProfileLevel::Off` luôn là 0 ("không đo"). Khung sau tự thử lại. GPU từ chối cấp attachment (hết bộ nhớ) thì lần `render` đó trả `Error::Budget`, rồi một số khung kế vẽ 1 mẫu (đếm như trên) trước khi thử lại.
- **Giữ qua khung.** Attachment rảnh nằm trong cache `"pavo.viewport_pool"` và được giữ cho khung sau khi hạn mức `GpuLayer` của nó còn chỗ; không còn thì attachment được tạo lại mỗi khung (thấy ở `targets_created`) và ảnh không đổi. Attachment rảnh được thả theo cùng luật với texture viewport không dùng (mục 7, "Pool viewport": giữ tới 2 khung và tới 1 giây kể từ lúc thôi dùng). Vì vậy ở `Auto`, ngay sau một khung có path vẽ 4 mẫu, các khung không path vẫn giữ attachment của khung đó và `gpu_bytes_held` cao hơn `Off` đúng bằng byte của chúng; khi chúng hết hạn, byte giữ trở về bằng `Off`.
- **Render target bền vững.** Dùng chung được với `with_retained_target(true)`: `R` luôn 1 mẫu, nhận ảnh đã resolve.
- **Cửa sổ.** Mỗi khung của cửa sổ `X4` cần thêm một attachment cỡ bề mặt (và mỗi cỡ viewport), byte theo định dạng của bề mặt như ở **Bộ nhớ**, cùng ngân sách và cùng luật hạ xuống 1 mẫu như trên. Giữa hai khung, attachment chỉ được giữ khi hạn mức `GpuLayer` còn chỗ (**Giữ qua khung**); không còn thì nó được tạo lại mỗi khung. Bề mặt mà trình ghép cần alpha thẳng (`PostMultiplied`) resolve vào đích trung gian (màu nhân trước) rồi mới chia alpha, nên ảnh như `Off`. Định dạng bề mặt không phải sRGB: resolve lấy trung bình trên giá trị đã mã hoá, mép hơi tối hơn. Cửa sổ thật mới xem tay một phần: trên Windows 11 (ví dụ `msaa_window`), `X4` mở và đổi cỡ được, ảnh như `Off`, `effects_degraded` đứng ở 0. Bề mặt `PostMultiplied` ở `X4` chưa xem trên cửa sổ thật (chỉ kiểm bằng texture đại diện bề mặt trên adapter phần mềm).
- **Clip trên llvmpipe cũ.** Driver phần mềm llvmpipe LLVM 15.0.7 (Mesa 23.2.1) áp sai scissor ở 4 mẫu: nội dung của một nhóm clip lem ra 1 pixel ở cạnh TRÊN và cạnh TRÁI. Lỗi ở driver (tái hiện không cần engine), không có ở llvmpipe LLVM 22.1.2 và WARP. Máy ảo hay CI dùng driver cũ đó nên để `Off`.

```rust
use pavo_engine::Error;
use pavo_engine::graphics::msaa::Msaa;
use pavo_engine::offscreen::{OffscreenConfig, OffscreenRenderer};

let config = OffscreenConfig::new().with_msaa(Msaa::X4);
let renderer = match OffscreenRenderer::new(config) {
    Err(Error::Unsupported(reason)) => {
        eprintln!("không có MSAA 4x: {reason}");
        OffscreenRenderer::new(config.with_msaa(Msaa::Off))?
    }
    other => other?,
};
```

## 6. Chữ

- `TextSystem::new()?` nạp font hệ thống: kết quả dàn chữ phụ thuộc máy; lỗi `Error::Font` nếu máy không có font nào.
  - Android: nạp mọi font trong `/system/fonts`. `SansSerif` = Roboto, `Serif` = Noto Serif, `Monospace` = Droid Sans Mono; hãng máy bỏ các font này thì engine thử vài họ quen thuộc khác, rồi chọn font chữ thường có trên máy, không báo lỗi. Cần đúng một font thì nạp bằng `load_font` và gán bằng `set_generic`.
  - iOS (CHƯA CHẠY trên máy iOS, mới suy từ mã): engine nạp `/System/Library/Fonts` (gồm thư mục con). `SansSerif` = Helvetica Neue, `Serif` = Times New Roman, `Monospace` = Menlo, thiếu thì chọn như Android. Không chọn họ ẩn (tên bắt đầu bằng dấu chấm, vd. San Francisco).
  - Bộ nhớ: lúc nạp, engine chỉ đọc vài bảng nhỏ của mỗi tệp và giữ đường dẫn cùng thông tin mặt chữ. Tìm glyph dự phòng thì đọc thêm bảng ký tự của các font được hỏi. Tệp của font dùng để dàn hay vẽ được đọc trọn vào RAM của tiến trình, không ánh xạ; engine giữ tối đa 64 MiB tệp như vậy (tệp dùng gần nhất luôn được giữ), quá mức đó thì bỏ tệp lâu không dùng và đọc lại khi cần. Một tệp trên 512 MiB không được đọc. `TextStats::system_font_bytes` là tổng kích thước tệp trên đĩa, KHÔNG phải bộ nhớ đang dùng. Chưa đo trên máy thật.
- `TextSystem::deterministic()` không có font nào và không đọc font hệ thống (locale cố định); phải nạp font bằng `load_font` trước khi dàn chữ. `TextSystem::with_font_data(bytes)?` = `deterministic` + nạp một font (TTF/OTF/TTC), cả `SansSerif`, `Serif`, `Monospace` đều trỏ về font đó. Golden cần xác định thì dùng `OffscreenRenderer::render` với một trong hai `TextSystem` này; `headless::run` không nhận `TextSystem` từ ngoài mà luôn dùng `TextSystem::new()` (font hệ thống), nên không dùng nó cho golden có chữ.
- Font app: `load_font(bytes)` (cũng có ở `Context::load_font`, vào đúng hệ thống chữ mà bộ vẽ dùng) cấp `FontId`; `system_font(tên_họ)` cấp `FontId` cho font hệ điều hành theo tên chính xác, phân biệt hoa thường (vd. `"Cascadia Mono"`, `"Consolas"`; không tốn ngân sách byte; `None` nếu máy không có font đó, hệ thống là `deterministic()`, hoặc đã đủ `MAX_FONTS` mà face chưa có id. Khi đã đủ `MAX_FONTS`, vẫn tra lại được face đã có id, kể cả qua một tên họ khác của face đó; `font_by_name(tên)` khi trùng tên giữa font app nạp và font hệ thống thì trả font app, còn `system_font(tên)` luôn trả id hệ thống riêng); `is_monospace(id)` đọc cờ đơn cách của font. `FontFamily::Font(id)` dàn chữ bằng đúng face của `id` khi face đó khác các face cùng họ ở weight, kiểu hoặc độ giãn; hai face trùng cả họ lẫn ba thuộc tính đó thì engine không phân biệt được (khoá của bố cục chỉ có họ và thuộc tính), và `validate`/bộ đếm glyph dự phòng theo face thực sự được dùng. Font nạp đầu tiên chỉ tự thành `SansSerif`/`Serif`/`Monospace` ở hệ thống không có font hệ thống (`deterministic()`, `with_font_data`); ở `TextSystem::new()` và ở đường cửa sổ/headless thì không: gán rõ bằng `set_generic`. `App::event` trả `()` nên không dùng `?` trực tiếp trong đó: đặt phần có thể lỗi vào hàm trợ giúp trả `Result` (như doctest của `Context::system_font`) rồi xử lý lỗi ở callback. Ví dụ chọn font đơn cách cho terminal: `fn pick_monospace(ctx: &mut Context) -> Result<(), Error> { if let Some(id) = ctx.system_font("Cascadia Mono").or_else(|| ctx.system_font("Consolas")) { ctx.set_generic(FontFamily::Monospace, id)?; } Ok(()) }`, gọi ở sự kiện đầu của `App::event`: `if let Err(e) = pick_monospace(ctx) { eprintln!("{e}"); }`.
- Dàn chữ và con trỏ: `layout_text` trả `Result<TextLayout, TextLayoutError>` (lỗi khi cỡ chữ không hợp lệ, span sai/rỗng/chồng nhau/lệch ranh giới UTF-8, chưa nạp font, hoặc vi phạm chế độ `Strict`; `TextLayoutError` là `#[non_exhaustive]`); `TextLayout` (có `size`, `line_count`, `line_baselines`, `caret_rect`, `hit_test`, `selection_rects`; `line_baselines` cho mỗi dòng hiển thị một baseline, tính bằng dp từ đỉnh hộp chữ, dòng trống cũng có; lúc vẽ, baseline được làm tròn tới pixel vật lý); đo nhanh bằng `measure` hoặc `Context::measure_text`. Ngắt dòng cứng theo một quy tắc cho cả đo, bố cục và vẽ, có span hay không: `\r\n` là một ngắt; `\n`, `\r`, U+001C..U+001E, U+0085, U+2029 mỗi ký tự là một ngắt; chuỗi kết thúc bằng dấu ngắt có thêm một dòng trống cuối. `max_width` đặt đúng bằng bề rộng `measure` trả về thì không rớt dòng ở mọi scale (giới hạn được nới 1/16384); giá trị trên 1.000.000 dp coi như không giới hạn. Chỉ số trong chuỗi là UTF-8 byte offset; đổi giữa byte/char/grapheme/UTF-16 bằng module `text_index`.
- **Chữ đậm và nghiêng (Experimental).** Đặt cho cả đoạn bằng `TextStyle::with_weight(FontWeight::BOLD)`, `TextStyle::with_style(FontStyle::Italic)`, hoặc cho một khoảng bằng hai hàm cùng tên của `Span`. Đo, bố cục, con trỏ và vẽ dùng cùng một face. Mặc định `NORMAL`/`Normal` là "không đổi": dùng đúng face mà `FontFamily` đã chọn, kể cả khi `Font(id)` là một tệp Bold. Khi font không có đúng face:
  - Thiếu face đậm: dùng face có độ đậm gần nhất trong cùng họ (quy tắc CSS). KHÔNG có đậm giả, nên họ chỉ có Regular thì chữ đậm vẽ y như Regular; không báo lỗi, kể cả ở `FontMode::Strict`, và không đếm là dự phòng. Font app: nạp cả tệp Bold cùng họ bằng `load_font`. Font biến thiên có trục `wght` dùng đúng giá trị, kẹp vào trục.
  - Thiếu face nghiêng: face thẳng được xiên 14° khi vẽ; số đo, con trỏ và vùng chọn không đổi.
  - Ký tự mà face đó không có: lấy từ họ mà chữ thường dùng ở đúng chỗ đó (thứ tự dự phòng không đổi), với face đậm/nghiêng của họ ấy nếu face đó có ký tự này, không thì với face mà chữ thường dùng; đếm vào `GlyphReport::fallback`. Đoạn như vậy được dàn một lần như đoạn khác (`TextStats::shapes`).
- **Họ font theo khoảng (Experimental).** `Span::with_family(FontFamily)` đổi họ font của một khoảng, vd. mã nguồn trong câu văn: `Span::new(4..14).with_family(FontFamily::Monospace)`. Mọi khoảng trên một dòng chung một đường gốc; chiều cao dòng theo cỡ chữ, không theo họ font. Đo, con trỏ và vẽ cùng theo họ đó; trong `App::event`, đo chữ có span bằng `Context::layout_text`. Hai bên chỗ đổi họ được shaping riêng, nên không có kerning hay ligature đi qua đó. Font thiếu ký tự và chế độ `Strict` theo cùng quy tắc như `TextStyle::with_family`.
- **Độ tương phản của chữ (Experimental).** Engine trộn màu trong không gian tuyến tính, nên mép chữ tối trên nền sáng dễ nhạt và mảnh. Mặc định `TextContrast::Enhanced` tăng độ phủ ở mép của chữ tối, đo cho gần bằng chữ xám của DirectWrite; chữ có độ chói tuyến tính từ 0,24 trở lên vẽ như cũ. Engine không biết màu nền, nên chữ tối trên nền tối cũng đậm lên. `set_font_config(FontConfig::default().with_contrast(TextContrast::Linear))` tắt việc này; `set_font_config` thay cả cấu hình, nên giữ danh sách dự phòng đang dùng. Số đo chữ, bố cục và emoji màu không đổi. Chữ khử răng cưa bằng thang xám, không có ClearType. So bằng mắt: `cargo run -p pavo-engine --example text_contrast`.
- **Canh lề (Experimental).** `TextStyle::with_align(TextAlign)` đặt cho cả đoạn chữ, không theo span. `measure`, bố cục, con trỏ, `hit_test`, vùng chọn và hình vẽ cùng theo một vị trí. Ví dụ: `examples/text_align.rs`.

  | Giá trị | Dòng trái sang phải | Dòng phải sang trái |
  |---|---|---|
  | `Start` (mặc định) | trái | phải |
  | `Left` | trái | trái |
  | `Center` | giữa | giữa |
  | `Right` | phải | phải |
  | `End` | phải | trái |

  - Khung để canh là `max_width`; không đặt thì là dòng dài nhất của cả đoạn, nên chữ một dòng không dời chỗ. Muốn canh giữa một nhãn trong nút thì đặt `max_width` bằng bề rộng nút.
  - Số đo không đổi: `size().width` vẫn là dòng dài nhất, nên có `max_width` thì chữ có thể nằm ngoài nó. Chừa chỗ rộng bằng `max_width`.
  - Dòng rộng hơn khung không bị dời: dòng trái sang phải bám mép trái, dòng phải sang trái bám mép phải.
  - Dấu cách cuối dòng cứng tính vào bề rộng của dòng, như trong `measure`: với `Right`, dấu cách cuối nằm sát mép chứ không phải chữ cuối. Dấu cách ở chỗ xuống dòng mềm không tính; gõ thêm dấu cách ở đó thì phần thừa có tính nếu còn vừa khung.
  - Dòng trống coi như trái sang phải, trừ khi đặt `TextDirection::Rtl`: con trỏ ở mép trái (`Start`, `Left`), ở giữa (`Center`) hoặc ở mép phải (`Right`, `End`).
- **Hướng chữ (Experimental).** `TextStyle::with_direction(TextDirection)` đặt hướng đọc cho cả đoạn chữ. `Auto` (mặc định) dò riêng từng dòng cứng theo ký tự có hướng đầu tiên. Đặt `Rtl` khi chữ không tự nói lên hướng của nó, vd. câu tiếng Do Thái mở đầu bằng tên Latin hay chỉ có số: `TextStyle::new(14.0).with_direction(TextDirection::Rtl)`.
  - Hướng quyết định thứ tự của các đoạn khác hướng, của số và dấu câu, và quyết định `TextAlign::Start`/`End`, kể cả ở dòng trống. Chữ cái bên trong một từ vẫn theo hướng của chính nó.
  - Đo, ngắt dòng, vẽ, con trỏ, `hit_test` và vùng chọn cùng theo hướng đó. Chuỗi không bị thêm ký tự nào, nên mọi chỉ số byte giữ nguyên.
  - Ứng dụng tự mô tả chữ cho trình đọc màn hình thì đặt cùng hướng bằng `AccessTextRun::with_direction`; với `Rtl`, vị trí của mỗi ký tự tính từ mép phải.
  - Ứng dụng tự đặt con trỏ trên bề rộng tự đo thì hỏi `visual_order(line, direction)`: các phần của một dòng từ trái sang phải, mỗi phần kèm hướng đọc của nó, đúng thứ tự mà engine vẽ. Nó không cần font. `TextLayout` đã tự biết điều này.
- **Chữ phải sang trái (Ả Rập, Do Thái).** Hướng của mỗi dòng cứng tự dò, hoặc do ứng dụng đặt (xem trên). Không đặt canh lề (xem trên) thì dòng LTR canh trái, dòng RTL canh phải:
  - Không đặt `max_width`: dòng RTL canh theo mép phải của hộp chữ (`TextLayout::size`), mọi dòng nằm trong hộp.
  - Có `max_width`: dòng RTL canh theo mép phải của `max_width`. `size().width` vẫn là bề rộng dòng dài nhất, nên chữ RTL có thể nằm ngoài nó: chừa chỗ rộng bằng `max_width`.
  - Con trỏ ở ranh giới hai đoạn khác hướng có hai vị trí (chọn bằng `Affinity`); một vùng chọn có thể là nhiều hình chữ nhật trên cùng dòng.
- Chọn font cho emoji: ký tự mà Unicode mặc định hiện như emoji, và ký tự kèm U+FE0F (❤️, 1️⃣), lấy từ font emoji hay font màu khi có, kể cả khi font đã xin có hình đen trắng của nó. Kèm U+FE0E thì font chữ được ưu tiên. Ký tự khác, như ❤ hay ☎ đứng một mình, theo thứ tự dự phòng thường. Feature `legacy-text` không xét các dấu này.
- Emoji màu, theo định dạng của glyph trong font:

  | Định dạng | Kết quả |
  |---|---|
  | Bitmap CBDT, sbix | Vẽ màu |
  | COLR v0 | Vẽ màu |
  | COLR v1 có kèm bản ghi v0 cho glyph đó (Segoe UI Emoji 1.70 của Windows 11: đủ cả 3487 glyph) | Vẽ màu bằng lớp v0, không có gradient của v1 |
  | Chỉ COLR v1 (vd. bản COLRv1 của Noto Color Emoji) | Vẽ màu trên CPU: gradient, biến đổi, trộn lớp. "Màu chữ" trong bảng màu là xám cố định, như COLR v0. Glyph lớn hơn 1024 pixel, hỏng, hoặc quá nhiều chi tiết (trần 16384 nút và trần công tô): để trống, đếm ở `Diagnostics::glyphs_unsupported`. Công tô tăng theo cỡ, tính bằng pixel vật lý: emoji nặng nhất của Noto để trống từ khoảng 400 px (200 dp ở màn hình 2x); ở 512 px có 2 emoji trống (trong 3993 và 4012 của hai bản) |
  | SVG | Vẽ màu trên CPU, một ảnh cho mỗi glyph: hình cơ bản, `path`, `g`, `use`, tô và nét đặc hay gradient thẳng, tròn, `opacity`, `clip-path` có một hình, màu của bảng CPAL (`var(--colorN, ...)`), tài liệu nén gzip. "Màu chữ" (`currentColor`) là xám cố định, như COLR. Có thứ khác ảnh hưởng tới hình (chữ, ảnh, bộ lọc, mặt nạ, hoạ tiết, `<style>`, nét đứt), tài liệu hỏng hay dài hơn 1 MiB sau khi giải nén, hoặc vượt trần như COLR v1: để trống cả glyph, đếm ở `Diagnostics::glyphs_unsupported`. Chưa thử với font emoji SVG thật |
  | VARC (thành phần biến thiên, bản nháp của chuẩn) | Để trống đúng bề rộng của glyph, đếm ở `Diagnostics::glyphs_unsupported` |
  | Không font nào có ký tự | Glyph `.notdef` của font: thường là ô vuông, có font để trống (Be Vietnam Pro); đếm ở `GlyphReport::missing` |
- Glyph bắt bộ vẽ làm quá nhiều việc (font hỏng, hoặc font cố ý làm treo ứng dụng) để trống và đếm ở `Diagnostics::glyphs_unsupported`. Giới hạn áp cho thành phần lồng nhau của nét `glyf` (đa số tệp `.ttf`) và nét CFF, CFF2 (đa số tệp `.otf`): chương trình con lồng nhau, `blend` qua quá nhiều vùng, DICT quá dài. Font thường không chạm giới hạn này. Font chỉ có nét CFF mà bảng CFF không đọc được thì mọi glyph để trống; font có nét `glyf` tốt thì bảng CFF không được dùng tới. Glyph của bảng VARC luôn để trống, ở cả font `glyf` lẫn CFF. Vẫn chỉ nên nạp font từ nguồn tin cậy.
- Headless (`headless::run`) luôn tạo `TextSystem::new()?` bên trong, nên chữ trong cảnh headless dùng font hệ thống, và máy không có font hệ thống thì `headless::run` trả `Error::Font` ngay khi khởi tạo, kể cả app không vẽ.

## 7. Tài nguyên

- `ResourceBudget::new(max_gpu_bytes, max_cpu_bytes)` (mặc định 1 GiB mỗi loại) là ƯỚC TÍNH tài nguyên mà engine tự quản lý, không phải giới hạn tuyệt đối RAM/VRAM. Đặt bằng `Context::set_budget` (cửa sổ, headless) hoặc `OffscreenRenderer::set_budget`.
- Vượt ngân sách: `OffscreenRenderer::render` trả `Error::Budget`. Đường cửa sổ không trả lỗi từ `draw`: engine bỏ phần vượt, đếm trong `Diagnostics` và báo qua `PlatformEvent::Frame(FrameOutcome)` (`ResourceExhausted` khi bỏ phần vượt/atlas không đủ chỗ/GPU hết bộ nhớ; `GpuError(Error)` khi lỗi validation/thiết bị hoặc bề mặt hỏng liên tục; `NeedsRetry` khi cần vẽ lại). Sự kiện chỉ phát khi khung không phải `Success { presented: true }`, xem mục 2.
- `ResourceStats::gpu_bytes_held` gồm cả texture của ứng dụng, kể cả texture đã huỷ mà byte chưa về (xem hai mục "Texture của ứng dụng" ở mục 5). **Experimental:** ba trường tách riêng phần này:

  | Trường | Nghĩa |
  |---|---|
  | `textures` | Số texture chưa huỷ, kể cả `Pending` và `Failed`. Tăng mãi là dấu hiệu quên `destroy_texture`. |
  | `texture_bytes` | Byte GPU của các texture đó (`rộng × cao × 4` mỗi texture). |
  | `pending_release_bytes` | Byte đã huỷ nhưng chưa trả về ngân sách; chỉ tính texture. Lưới 3D và nhóm tứ giác, kể cả thứ đã huỷ mà byte chưa về, chỉ thấy ở `gpu_bytes_held`. |

  Hai số byte không chồng nhau và đều đã nằm trong `gpu_bytes_held`: đừng cộng thêm. Đọc số liệu không chờ GPU và không làm byte về sớm hơn. `Context::resource_stats()` là ảnh chụp lúc bắt đầu sự kiện, nên texture tạo hay huỷ trong chính sự kiện đó chỉ thấy ở sự kiện sau; `OffscreenRenderer::resource_stats()` trả số ngay lúc gọi.

- **Experimental:** `ResourceStats::gpu_layer_bytes` là byte GPU của mọi texture mà engine vẽ vào: lớp, viewport, attachment nhiều mẫu và chiều sâu, và render target bền vững (`scene_target_bytes` là một phần của nó). Tính cả texture rảnh đang giữ cho khung sau. Số này đã nằm trong `gpu_bytes_held`: đừng cộng thêm. Đỉnh byte target tạm mà một khung cần là `FrameStats::transient_peak_bytes`.
- **Experimental:** `ResourceStats::gpu_path_bytes` là byte GPU của lưới path lớn giữ qua khung (mục "Path", "Chi phí"). Số này đã nằm trong `gpu_bytes_held`: đừng cộng thêm.
- `Diagnostics` đếm cái bị bỏ vì giới hạn (không im lặng): `glyphs_dropped`, `texts_skipped`, `glyphs_unsupported`, `viewports_skipped`, `rects_dropped`, `paths_dropped`, `over_budget`, `nested_too_deep`; `paths_deferred` đếm path hoãn sang khung sau vì hết công tessellation của khung (cửa sổ và headless; xem "Path" ở mục 4); thêm `effects_skipped` đếm hiệu ứng vẽ bằng phương án lùi (hiện là gradient tô bằng `fill`, xem "Gradient" ở mục 4, và gradient trên path tô bằng `color`; không có gì bị bỏ), và `effects_degraded` đếm khung xin `Msaa::X4` (hay khung có path ở `Msaa::Auto`) mà phải vẽ ở 1 mẫu (xem "MSAA" ở mục 5; không có gì bị bỏ, không cộng vào `over_budget`), kể cả mỗi ô 3D phải hạ xuống 1 mẫu. **Experimental:** `scenes_skipped` đếm ô 3D bị bỏ (không cộng vào `over_budget`), `mesh_draws_skipped` đếm vật 3D bị bỏ (xem "Cảnh 3D" ở mục 4). Đọc qua `ResourceStats::diagnostics`, lấy từ `Context::resource_stats()` hoặc `OffscreenRenderer::resource_stats()`.
- Bộ nhớ đệm bố cục chữ (`TextSystem`, dùng chung cho `measure`, `layout_text` và vẽ) giữ tối đa 2048 bố cục và tối đa 32 MiB bộ nhớ (byte thật đếm theo cấu trúc, tính cho cả hai vùng bên dưới; xem cuối mục này); văn bản dài hơn 16 KiB không vào cache. Còn chỗ thì mục mới vào vùng chính (LRU). Đã đầy thì chuỗi thấy lần đầu vào vùng thử (LRU, tối đa 64 mục và 4 MiB, lấy chỗ của mục cũ nhất vùng chính) và được ghi vào bộ lọc bit "đã thấy" cố định 16 KiB (nhớ khoảng 4096-8192 lần ghi gần nhất); trúng ở vùng thử thì lên vùng chính; chuỗi đã thấy mà trượt thì vào thẳng vùng chính. Nhờ vậy chữ đổi mỗi khung (chỉ dùng một lần) chủ yếu xoay vòng trong vùng thử và không làm dàn chữ chậm hơn cache 64 mục cũ (số đo ở `docs/research/term-grid-bench.md`). Nhưng vùng chính KHÔNG được bảo đảm nguyên vẹn khi cache đã đầy: (a) một lần, lúc vùng thử lớn lên, nó lấy chỗ của tối đa 64 mục cũ nhất của vùng chính (hoặc phần tương ứng của 4 MiB nếu giới hạn byte chặn trước); (b) mỗi chuỗi vào thẳng vùng chính (chuỗi đã thấy mà bị đẩy khỏi vùng thử, hoặc chuỗi chưa từng thấy mà bộ lọc báo nhầm "đã thấy") loại thêm một mục cũ nhất của vùng chính. Xác suất báo nhầm cho chuỗi chưa từng thấy là khoảng 1,4% khi một thế hệ của bộ lọc đầy và tối đa khoảng 2,7% khi cả hai thế hệ đầy, nên churn kéo dài loại trung bình 1,4-2,7 mục cũ nhất của vùng chính cho mỗi 100 chuỗi mới, và mục không được tra lại trong thời gian dài (vd. màn hình cũ không vẽ nữa) dần bị thay thế; mục được vẽ mỗi khung luôn ở đầu LRU nên không bị loại theo đường này. Hằng nội bộ, chưa cấu hình được. Chi phí của một mục là byte THẬT đếm theo cấu trúc: dung lượng các `Vec` của bố cục đã shape và đã dàn dòng, chuỗi, span, glyph đã dàn khi đã vẽ, điểm dừng caret khi đã hỏi caret, phần cố định của cache. Phần dựng lười (điểm dừng caret do `caret_rect`/`hit_test`/`selection_rects` dựng trên `TextLayout` lấy từ cache) được cộng ở thao tác kế tiếp của cache (`measure`, `layout_text`, vẽ) rồi cache đuổi về giới hạn, cả khi `TextSystem` dùng độc lập không qua vòng lặp; vì vậy tổng có thể vượt giới hạn tạm thời bằng đúng phần lười vừa dựng cho tới thao tác đó; sai số so với RSS đo được trên bộ chuỗi cố định (Việt, Latin, CJK, emoji; 20/200/2000 byte) là trong khoảng −13% đến +9% (`docs/research/r0-mem.md`). Ước lượng cũ của #87 (6 KiB + 192 B x độ dài chuỗi) thấp hơn thật tới khoảng 2 lần ở bố cục đã vẽ, nên với cùng trần 32 MiB cache nay chứa ít mục hơn trước khoảng bằng tỉ lệ đó: cỡ 400 mục cho hàng terminal 200 byte đã vẽ (khoảng 80 KB mỗi mục), cỡ 40-50 mục cho chuỗi 2000 byte. Cache giữ mục cho đến khi 2048 mục hoặc tổng 32 MiB (hoặc hạn mức của nó trong sổ cái nếu nhỏ hơn, xem dưới), cái nào chạm trước. Điều kiện: (1) sức chứa phụ thuộc độ dài chuỗi và việc bố cục đã vẽ hay chưa; (2) mỗi tổ hợp khác nhau của chuỗi, span, cỡ, họ font, độ đậm, kiểu nghiêng, `max_width` và scale là một mục riêng, nên cùng một chuỗi dàn ở hai chiều rộng chiếm hai mục; (3) tập làm việc được duyệt tuần tự theo vòng mà lớn hơn sức chứa thì không có bảo đảm trúng: có thể trúng một phần ở vài vòng đầu nhưng về lâu dài có thể shape lại gần như mọi lần, như LRU; (4) khi cache đã đầy, một màn hình mới có hơn 64 chuỗi khác nhau (hoặc hơn 4 MiB) shape thêm một lần ở lần vẽ thứ hai cho phần không vừa vùng thử, rồi trúng từ lần vẽ thứ ba; màn hình mới vừa vùng thử (vd. cuộn vài hàng mỗi khung) chỉ shape một lần. Hệ quả: màn hình tĩnh có tập primitive chữ khác nhau nằm trong sức chứa đó vẽ lại mà không shape lại (`TextStats::shapes` không tăng). Dữ liệu font và font đã mở nằm ngoài con số này.
- Hình và glyph nằm hoàn toàn ngoài vùng nhìn hoặc ngoài clip không ghi instance, không dùng ngân sách và không bị đếm ở `Diagnostics`. Glyph ngoài clip cũng không được rasterize và không chiếm atlas. Ngoại lệ là glyph của font màu ở gần mép: nó được rasterize một lần để biết cỡ, và nếu chữ có mức phóng thì vẫn chiếm atlas. Đoạn chữ chắc chắn ở xa clip thì không được dàn, nên không vào bộ nhớ đệm bố cục và không tăng `TextStats::shapes`. "Xa" tính theo số đo của font, độ dài đoạn chữ và `max_width`: đoạn càng dài thì càng phải xa hơn. Đoạn có ký tự mà font yêu cầu không có thì luôn được dàn, vì chưa biết font dự phòng nào sẽ được dùng. Danh sách dài vẫn nên chỉ đưa vào `DisplayList` các dòng nhìn thấy.
- Cache glyph tối đa 4096 mục và atlas mặt nạ R8 2048x2048: đầy giữa khung thì phần còn lại của khung đó không được vẽ (được đếm, khung sau xoá cache; chữ có mức phóng thì xem "Phóng chữ và path" ở mục 4). Glyph màu (CBDT, sbix, COLR) nằm ở atlas RGBA8 1024x1024 riêng (4 MiB), chỉ tạo khi gặp glyph màu đầu tiên và còn ngân sách; không đủ chỗ hoặc ngân sách thì glyph màu đó bị bỏ và đếm. Glyph lớn hơn cả atlas của nó (mặt nạ quá 2048 px, màu quá 1024 px mỗi cạnh) để trống và đếm ở `glyphs_unsupported` mỗi lần gặp: phần còn lại của khung vẫn vẽ, offscreen vẫn trả ảnh, atlas không bị xoá. Khi atlas đầy, ảnh glyph COLR v1 được giữ ở CPU (cache `"pavo.glyph_image"`, loại `CacheKind::Other`, trần 16 MiB) để khung sau không phải vẽ lại; atlas chứa đủ thì thả hết. Chữ thường ở atlas riêng, nên không phải rasterize lại mỗi khung khi chỉ atlas màu đầy.

### 7.1 Sổ cái bộ nhớ cache

- Mỗi vòng lặp (`platform::run`, `headless::run`/`HeadlessRunner`) có một `memory::MemoryLedger`; `Context` mượn nó. Cache của engine đăng ký sẵn: `"pavo.text_layout"` (loại `TextLayout`) và, khi có bộ vẽ, `"pavo.viewport_pool"` (loại `GpuLayer`). `"pavo.scene_target"` (loại `GpuLayer`, giữ byte của `R`) KHÔNG đăng ký sẵn: chỉ đăng ký khi bật render target bền vững (mục 5; cờ mặc định tắt, khi tắt không có cache này nên không chia lại hạn mức `GpuLayer` của pool viewport). Bộ vẽ cửa sổ (`platform::run`) và bộ vẽ headless không bao giờ bật cờ, nên sổ của chúng không có `"pavo.scene_target"`. `OffscreenRenderer` dùng độc lập giữ sổ riêng với hồ sơ mặc định và chỉ đăng ký cache này khi tạo bằng `OffscreenConfig::with_retained_target(true)`; cờ chỉ đặt lúc tạo. Bật cờ thì hạn mức `GpuLayer` chia giữa pool viewport và `R`. Sổ chỉ KẾ TOÁN: không cấp phát và không bao giờ giải phóng bộ nhớ của app. `ResourceBudget` vẫn là trần cứng của bộ vẽ, độc lập với sổ.
- Hồ sơ (`MemoryProfile`, mặc định `Balanced`) cho hạn mức theo loại (`memory::limit_for`): `UiLayout` 4/8/16 MiB, `DisplayList` 4/16/32 MiB, `GpuLayer` 16/64/128 MiB (LowMemory/Balanced/Performance); `TextLayout` 32 MiB ở mọi hồ sơ cho tới khi cache chữ có hạn mức riêng theo hồ sơ (chưa làm); `Atlas`, `Other` chỉ ghi nhận (vô hạn). Đổi bằng `Context::set_memory_profile` (lệnh hoãn, cache của engine đuổi ngay sau đó). Hạn mức của một cache đổi ở mọi lần sổ chia lại: đăng ký/hủy cache cùng loại, đổi trọng số, đổi hồ sơ, áp lực. Cache của engine (chữ, pool viewport) cắt về hạn mức hiện tại sau MỖI lần app xử lý sự kiện (và trước khi app nhận `MemoryPressure`); pool viewport còn tự cắt cuối mỗi khung.
- Cache của app: `register_cache(CacheDesc::new(tên, loại).with_instance(..).with_weight(..).with_min_bytes(..))` trả `CacheHandle` (không `Clone`; trùng `(tên, bản thể)` đang sống thì `CacheError::DuplicateName`; tên bắt đầu bằng `"pavo."` dành cho cache của engine, kể cả khi chưa đăng ký, nên luôn `CacheError::ReservedName`). Hạn mức loại chia cho các cache cùng loại theo trọng số, có sàn (`cache_quota`). Giao thức: gọi `try_reserve(&handle, byte)` TRƯỚC khi giữ thêm bộ nhớ, với `byte` là bộ nhớ app THỰC SỰ giữ chứ không phải độ dài nội dung (`Vec::capacity()` có thể lớn hơn `len()`, vùng chứa cũng tăng dung lượng ngầm; ví dụ giữ hàng dạng `Box<[u8]>` trong `LinkedList` để `len == capacity` và tính cả nút); `Denied { shortfall }` thì tự đuổi mục cũ nhất của mình tới khi trả đủ `shortfall` (`release`) rồi hỏi lại MỘT lần; vẫn bị từ chối thì không lưu (tính kết quả, dùng rồi bỏ). Mỗi khung có thể `report_cache(&handle, byte_thật, số_mục)` để đối chiếu. Hủy bằng `unregister_cache(handle)` (`Result<(), CacheHandle>`: handle không thuộc sổ này thì được trả lại trong `Err`, cache ở sổ gốc vẫn đăng ký); drop handle mà không hủy thì sổ quét ra ở đầu sự kiện kế tiếp và đếm `MemoryStats::caches_orphaned`. Handle của sổ khác: `Denied`, không đổi gì, đếm `invalid_handle_uses`. Ví dụ đầy đủ ở doctest của `Context::register_cache`.
- Áp lực: cửa sổ bị che (`Occluded`) hoặc thu nhỏ (kích thước 0) LIÊN TỤC 30 giây ("ẩn lâu"; ngưỡng là đề xuất chưa đo, có thể đổi) ⇒ `MemoryPressure::Hidden`: hạn mức hạ về hàng LowMemory và `GpuLayer` về 0. Hiện lại trước ngưỡng thì huỷ đếm, không phát gì (che thoáng qua không thả cache GPU); chuyển giữa bị che và thu nhỏ mà không hiện lại vẫn tính là ẩn liên tục. Vòng lặp tự thức dậy ở mốc 30 giây, không cần sự kiện khác. Hiện lại sau khi đã `Hidden` ⇒ `Normal` ngay. Cache của engine đuổi đồng bộ TRƯỚC khi app nhận `PlatformEvent::MemoryPressure(mức)`; app cắt cache của mình theo `cache_quota` trong lần xử lý đó. `MemoryPressure` KHÔNG phải tín hiệu duy nhất: hạn mức của cache app còn giảm khi cache khác cùng loại đăng ký, đổi trọng số hoặc đổi hồ sơ (`set_memory_profile` áp sau khi `App::event` trả về, không phát sự kiện). Vì vậy app so phần mình giữ với `cache_quota` hiện hành ở ĐẦU mỗi sự kiện và cắt nếu vượt (O(1) khi không vượt); thay đổi trong một lần xử lý được cắt chậm nhất ở đầu sự kiện kế tiếp. Ví dụ: doctest của `Context::register_cache`. Headless không có cửa sổ: đưa `PlatformEvent::MemoryPressure` vào `InputScript` (driver áp mức vào sổ trước khi phát). Hạn mức giảm thì phần vượt `H_k − L_k` của một loại không lớn hơn mức giảm và không tăng thêm cho tới khi các chủ cache đuổi.
- Cache chữ theo cùng luật: đặt trước mỗi mục trước khi lưu và glyph đã dàn trước khi dựng; bị từ chối thì đuổi LRU rồi hỏi lại; vẫn bị từ chối thì không lưu (chữ vẫn đúng, chỉ shape lại lần sau). Pool viewport: texture dùng trong khung là bộ nhớ làm việc (trần cứng quyết); muốn giữ qua khung thì cuối khung phải đặt trước trong loại `GpuLayer`, không được thì không giữ (khung sau tạo lại); texture đã đặt trước từ khung cũ cũng bị cắt cuối khung nếu hạn mức đã giảm, nên sau mỗi khung phần pool giữ ≤ hạn mức hiện tại. Texture không dùng được giữ tới 2 khung và tới 1 giây kể từ lúc thôi dùng (`N_IDLE = 2`, `T_IDLE = 1 s`, đồng hồ của host; headless `TimeMode::Virtual`: thời gian ảo), rồi bị thả ở khung hay sự kiện kế tiếp, kể cả sự kiện không vẽ (engine không tự thức dậy để thả). Sau mỗi sự kiện, headless so đồng hồ với mốc hết tuổi sớm nhất của pool (O(1)) và chỉ khoá GPU để thả khi đã tới mốc hoặc vượt hạn mức; cửa sổ duyệt các texture của pool (vài texture, mỗi viewport một).
- Số liệu: `Context::memory_stats()` (hồ sơ, áp lực, từng cache, từng loại), `memory_profile()`, `memory_pressure()`. Chi phí: `try_reserve`/`release`/`report_cache`/`cache_quota` là O(1), không cấp phát (khoảng 24-71 ns trên máy đo, `docs/research/r0-mem.md`).

### Profiler khung

Module `profile`. Engine ghi số đo của MỖI lần thử khung vào một `FrameStats` (`#[non_exhaustive]`, `Copy`) và không giữ lịch sử: công cụ tự gom rồi tổng hợp.

- **Lần thử và id.** Mỗi `RedrawRequested` (cửa sổ, headless) và mỗi lần gọi `OffscreenRenderer::render` là MỘT lần thử. `frame_attempt_id` tăng đúng một mỗi lần thử (từ 1), kể cả lần thử bị bỏ, lỗi hay thử lại; `presented_frame_id` là `Some(id)` chỉ khi CHÍNH lần thử đó present (offscreen: `render` trả `Ok`), id present đếm riêng từ 1. `outcome: FrameAttemptOutcome` nói vì sao: `Presented`, `PresentedNeedsRetry` (atlas tràn, khung sau thử lại), `PresentedWithError` (lỗi scope sau present), `NotDrawn` (app không gọi `draw`/`clear`), `SkippedHidden` (bị che hoặc cỡ 0), `SurfaceLost`/`SurfaceOutdated`/`SurfaceTimeout`, `Failed` (lỗi trước present; offscreen: mọi `Err`). `SkippedNoDamage` dành cho đường damage sau này, hiện không sinh ra. `FrameOutcome` của `PlatformEvent::Frame` không đổi.
- **Đọc.** `Context::frame_stats()` là lần thử gần nhất ĐÃ KẾT THÚC, chụp lúc sự kiện bắt đầu (trong `RedrawRequested` là lần thử trước lần đang chạy). `Context::frame_attempt_id()` là `Some(id)` chỉ trong `RedrawRequested` (lần thử bắt đầu trước khi app được gọi): UI ghi đúng số này, không tự `+ 1` từ `frame_stats()`. Offscreen: `OffscreenRenderer::last_frame_stats()`.
- **Mức đo `ProfileLevel`.** `Context::set_profile_level(level)` (lệnh hoãn, áp từ lần thử KẾ TIẾP), `OffscreenConfig::with_profile_level`, `OffscreenRenderer::set_profile_level`. `Off`: chỉ id và `outcome`. `Counters` (mặc định): thêm bộ đếm tất định (`primitives`, `batches`, `passes`, `instance_bytes`, `bytes_uploaded`, `buffers_created` (buffer INSTANCE và buffer dữ liệu gradient, cùng bộ đếm với `ResourceStats::buffers_created`; không gồm buffer đọc ảnh offscreen hay buffer của profiler), `shapes`, `layout_cache_hits`, `effects_skipped`, `effects_degraded` (0 hoặc 1 mỗi lần thử); `instance_bytes` và `bytes_uploaded` gồm cả byte dữ liệu gradient), không gọi `Instant::now`. `Timings`: thêm thời gian CPU (`frame_ns`, `encode_ns`, `upload_ns`, `acquire_ns`, `present_ns`, `present_interval_ns`; `acquire`/`present` chỉ có ở cửa sổ). `GpuTimings`: thêm `gpu: Option<GpuSample>` bằng timestamp query khi device có `TIMESTAMP_QUERY`. Bộ đếm bằng 0 ở `Off` nghĩa là "không đo" (`FrameStats::level` cho biết mức). Mẫu GPU chỉ được công bố ở `GpuTimings`: hạ mức khi còn mẫu đang bay thì engine vẫn thu mẫu về (không rò vòng query) nhưng `FrameStats` ở mức thấp hơn có `gpu` là `None`, `gpu_samples_dropped` bằng 0 (mẫu đó mất, không hoãn sang lần sau).
- **Số GPU về trễ.** Ở cửa sổ, engine KHÔNG BAO GIỜ chờ GPU: timestamp ghi vào một vòng 3 bộ query, đọc về ở các lần thử sau, khi chúng submit (engine không gọi `device.poll` để lấy mẫu). Mẫu được gắn vào `FrameStats::gpu` của lần thử đang kết thúc lúc số về, còn `GpuSample::attempt_id` là lần thử ĐÃ submit: ghép theo `attempt_id`, không theo vị trí. Nhiều mẫu về cùng lúc thì giữ mẫu mới nhất, mẫu cũ hơn đếm ở `gpu_samples_dropped` (khung cửa sổ gặp lỗi GPU bỏ mọi mẫu chưa thu và cũng đếm chúng ở đó); pass không đo được (quá 16 pass mỗi lần thử, hoặc cả vòng đang bận) đếm ở `gpu_passes_untimed`. `FrameReport` ghép số này theo lần thử gốc của mẫu: mẫu của lần thử có pass không đo vẫn vào `gpu_ns` nhưng được đếm ở `gpu_partial`/`gpu_passes_untimed` và bảng đánh dấu hàng GPU "một phần" (thời gian đó thấp hơn thời gian khung thật). Lần thử có pass không đo mà không có mẫu nào (vd. cả vòng query bận) không vào `gpu_ns`; chúng được đếm riêng ở `gpu_unsampled`/`gpu_unsampled_passes_untimed` và bảng in dòng "GPU BỎ ĐO". Offscreen có mẫu ngay trong `FrameStats` của chính lần `render` (nó vốn chờ GPU lúc đọc ảnh về). Cửa sổ xin `TIMESTAMP_QUERY` khi adapter có (theo hồ sơ device của GPU dùng chung, SharedGpu). Timer đồng bộ cũ `OffscreenRenderer::set_gpu_timing`/`take_gpu_time_ns` giữ nguyên API: mỗi render pass có một cặp timestamp trong lần submit duy nhất của khung (tối đa 2.048 pass mỗi khung được đo, pass vượt trần không được đo); khi nó bật thì vòng của profiler nhường (`gpu` là `None`). Mỗi lần thử khung (cửa sổ, headless, offscreen) đã encode khung thì submit lên GPU đúng một lần: các pass viewport, lớp chính, pass chia alpha của cửa sổ, lệnh chép đọc ảnh về và resolve timestamp nằm chung một command encoder. Lần thử dừng trước khi encode khung thì không submit: `SkippedHidden` (bị che hoặc cỡ 0), `NotDrawn` (app không vẽ), `SurfaceLost`/`SurfaceOutdated`/`SurfaceTimeout` (không lấy được texture bề mặt), và `Failed` trả sớm (vd. mất device); `Failed` vì lỗi phát hiện sau khi vẽ thì đã submit. Riêng khung bị từ chối vì đích trung gian của bề mặt `PostMultiplied` không vừa ngân sách, khi còn byte của texture đã huỷ, gửi một submit rỗng (không tính là submit của khung) để các byte đó về được; byte vừa về đủ chỗ thì khung vẽ ngay trong lần thử đó. Lần vẽ bị bỏ để vẽ lại vì atlas đầy không submit phần đã encode (lần vẽ lại submit một lần).
- **Tổng hợp.** `FrameReport::from_stats(&[FrameStats])` bỏ bản ghi trùng id (đọc `frame_stats()` ở nhiều sự kiện là bình thường), đếm id thiếu (`missing_attempts`, không nội suy), đếm theo `outcome`, tính `Percentiles` (p50/p95/p99 theo hạng gần nhất, và max) cho thời gian CPU trên các lần thử đã present và cho GPU theo `GpuSample::attempt_id`; `Display` in bảng Markdown. Ví dụ `frame_report` (mục 10).
- **Damage.** Từ mức `Counters`: `full_redraw`, `damage_rects`, `damage_px`, `damage_px_merged`, `duplicate_segment_keys` cho biết vùng pixel vật lý mà ảnh của lần vẽ này có thể khác lần vẽ trước của cùng bộ vẽ (cửa sổ hoặc `OffscreenRenderer`). Texture đổi nội dung, hỏng hay bị huỷ cũng là damage, kể cả khi danh sách giữ nguyên: `resource_damage_rects` đếm số vùng do nguyên nhân đó (trước khi gộp; ảnh trong viewport tính cả viewport). Cửa sổ, và offscreen không bật `with_retained_target`, chỉ BÁO damage và vẫn vẽ toàn bộ mọi khung; offscreen bật cờ đó thì dùng damage để chọn đường vẽ và chỉ vẽ lại vùng hỏng (mục 5). Vùng hỏng được GỘP thành nhiều nhất K hình chữ nhật, và `damage_rects` đếm số hình sau gộp. Phép gộp đi TỪNG BƯỚC, mỗi bước thay hai nhóm bằng hình bao chung, và mỗi nhóm được coi là cả hình bao của nó. Phần thừa của một bước là số pixel hình bao chung có thêm so với hợp của hai hình bao nhóm. Một bước được làm khi phần thừa đó không quá một ngưỡng phần trăm diện tích hình bao chung. Khoảng trống đã lấp ở bước trước được tính như pixel của nhóm, nên ngưỡng giới hạn từng bước, không giới hạn tổng số pixel không hỏng của hình sau gộp: gộp dây chuyền có thể vượt ngưỡng. Còn hơn K nhóm thì gộp tiếp cặp thừa ít pixel nhất; hơn 32 vùng hỏng khác nhau thì gộp thẳng thành một hình bao. K = 8 và trần 32 vùng đã chốt; ngưỡng 25 % còn TẠM, chờ benchmark đường vẽ một phần. Phép gộp tất định (cùng tập vùng, kể cả khác thứ tự hay có vùng lặp lại, cho cùng kết quả) và không bao giờ làm mất pixel hỏng. `damage_px` là diện tích hỏng THẬT (hợp các vùng trước gộp); `damage_px_merged` là diện tích hợp các hình sau gộp, luôn `>= damage_px`; toàn khung thì cả hai bằng rộng × cao. Damage đi theo segment (mục 4): nhánh không đổi không tốn damage; đổi cỡ, scale, màu xoá, hệ thống/thế hệ chữ, atlas glyph đầy hay primitive bị bỏ (ngân sách) thì toàn khung. `Off` không ghi, và lần thử ghi đầu tiên sau `Off` là toàn khung.
- **Đường vẽ.** Từ mức `Counters`: `render_path` (`RenderPath`), `direct_reason` (`DirectReason`, chỉ khi đi thẳng), `damage_fraction`, `scene_target` (`SceneTargetState`), `scene_target_bytes`. Cửa sổ luôn `Direct`/`Disabled`; offscreen xem "Render target bền vững" ở mục 5.
- **Render target.** Từ mức `Counters` (`0` ở `Off`): `targets_created` là số texture render target bộ vẽ tạo trong lần thử (texture viewport, `R`, và attachment nhiều mẫu ở `Msaa::X4` hay `Msaa::Auto`; khung dùng lại texture giữ từ khung trước không tạo gì, nên khung ổn định là `0`); `transient_peak_bytes` là đỉnh byte target tạm (texture viewport, và attachment nhiều mẫu ở `Msaa::X4` hay `Msaa::Auto`) mà kế hoạch của khung cần cùng lúc (mỗi viewport sống tới pass của lớp cha, nên ở `Msaa::Off` bằng tổng byte viewport của khung; `R` không tính; vẽ lại vì atlas đầy lấy lớn nhất của hai lần vẽ); `pinned_over_quota_bytes` là nợ hạn mức `GpuLayer` của texture đang được khung dùng: hạn mức giảm GIỮA khung (áp lực, cache khác đăng ký) mà texture viewport giữ từ khung trước hay `R` đang được khung đọc/ghi thì không thả được ngay; số đo cuối khung là `max(0, giữ − hạn mức)` của phần đó. Nợ được trả ngay cuối lần thử: texture viewport rảnh vượt hạn mức bị thả, `R` vượt hạn mức bị bỏ (khung sau vẽ thẳng), nên trước khung kế tiếp mọi cache của bộ vẽ ở trong hạn mức. Bình thường nợ là `0`.
- **Không dùng thời gian làm cổng CI**: test chỉ so bộ đếm và id.

```rust
use pavo_engine::platform::{App, Context, PlatformEvent};
use pavo_engine::profile::{FrameReport, FrameStats, ProfileLevel};

struct Probe {
    stats: Vec<FrameStats>,
}

impl App for Probe {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if let PlatformEvent::Resized { .. } = event {
            ctx.set_profile_level(ProfileLevel::Timings);
        }
        self.stats.push(ctx.frame_stats()); // trùng id được FrameReport bỏ
        // ... phần còn lại của app ...
    }
}

impl Probe {
    fn report(&self) -> String {
        FrameReport::from_stats(&self.stats).to_string()
    }
}
```

### 7.2 Bản phát hành không lộ đường dẫn máy build

Mặc định, tệp chạy bản release chứa đường dẫn tuyệt đối của máy build trong thông báo panic (và trong thông tin gỡ lỗi, nếu bật): thư mục cargo, thư mục dự án, và qua đó thường cả tên người dùng. Cài đặt của engine nằm trong repo engine và KHÔNG áp dụng cho ứng dụng. Ứng dụng tự đặt trong `Cargo.toml` ở gốc workspace của mình:

```toml
[profile.release]
trim-paths = "object"
```

- Cần cargo 1.101 trở lên. Giá trị là chuỗi: `true` bị từ chối. Cargo 1.96 từ chối manifest có khoá này.
- Cargo cũ hơn: dùng `--remap-path-prefix`, một cờ cho mỗi gốc cần giấu (thư mục người dùng, thư mục dự án). Đặt `RUSTFLAGS` thay cho `build.rustflags` trong cấu hình cargo, không cộng thêm.

  ```sh
  RUSTFLAGS="--remap-path-prefix=$HOME=/build --remap-path-prefix=$PWD=/app" cargo build --release
  ```

- Không che được đường dẫn mà mã tự nhúng, vd. `env!("CARGO_MANIFEST_DIR")`. Hãy tìm tên người dùng và thư mục dự án trong tệp chạy trước khi phát hành.
- Engine kiểm bằng `cargo test -p pavo-engine --release --test release_paths`.

## 8. Lỗi

`pavo_engine::Error` (`#[non_exhaustive]`, có `Display` và `std::error::Error`; không lộ kiểu của `wgpu`/`winit`). Các biến thể hiện có: `EventLoop`, `Window`, `Surface`, `NoAdapter`, `Device`, `DeviceLost`, `Font`, `InvalidSize`, `Image`, `Budget`, `InvalidClip`, `InvalidHandle`, `InvalidPath`, `InvalidGradient`, `InvalidScene` (**Experimental**: dữ liệu lưới hoặc camera 3D sai), `InvalidEvent` (sự kiện không được phép đưa vào kịch bản headless), `Unsupported` (adapter không có khả năng mà cấu hình đòi hỏi, hiện chỉ `Msaa::X4` và `Msaa::Auto`; xem "MSAA" ở mục 5). Mỗi biến thể mang một `String` chi tiết.

`Error::Device(..)` có hai nguồn: không tạo được thiết bị GPU (`OffscreenRenderer::new`, `platform::run`), và lỗi GPU báo lúc chạy (vd. lỗi validation).

`Error::DeviceLost(..)` là mất thiết bị (device lost: driver reset, device bị huỷ) sau khi đã tạo được nó, ở mọi đường: `render`, thao tác texture, khung cửa sổ, và lúc `OffscreenRenderer::new` hay `platform::run` tạo bộ vẽ. Chuỗi bên trong là lý do của wgpu, chỉ để đọc: phân biệt bằng biến thể (`matches!(e, Error::DeviceLost(_))`), đừng so chuỗi. Engine biết qua callback mất device của wgpu và kiểm ở đầu MỖI lần `OffscreenRenderer::render`, trước mọi việc chạm GPU (chi phí mỗi lần: một lần đọc nguyên tử). Mất device đã được ghi nhận (callback đã chạy) trước lần kiểm đó thì `render` trả `Error::DeviceLost`, ở lần gọi đó và mọi lần sau: không vẽ, không panic, lần thử là `Failed`; `R` (nếu bật) bị bỏ và trả sổ. `render` kiểm lại MỘT lần sau khi vẽ và đọc byte về, trước khi dựng ảnh; có lỗi GPU thì không trả ảnh, và lỗi trả về theo thứ tự: (1) GPU hết bộ nhớ ⇒ `Error::Budget`, kể cả khi thiết bị cũng đã mất (lần gọi sau mới trả `Error::DeviceLost`); (2) mất thiết bị mà callback đã chạy tới lần kiểm này ⇒ `Error::DeviceLost`; (3) lỗi validation ⇒ `Error::Device`. Callback chạy sau lần kiểm này thì lần gọi ấy vẫn trả ảnh đã đọc xong, và lần gọi sau trả `Error::DeviceLost`. Device mất đúng lúc engine đang chờ GPU cũng thành `Error::DeviceLost`; nhưng wgpu báo nó bằng một panic mà engine bắt lại, nên panic hook của ứng dụng vẫn chạy, và ứng dụng build `panic = "abort"` sẽ sập ở đó. Các thao tác texture cũng trả `Error::DeviceLost`, trừ `destroy_texture` vẫn `Ok` (xem "Texture của ứng dụng" ở mục 5). `OffscreenRenderer` không tự tạo lại thiết bị: thả bộ vẽ cũ TRƯỚC rồi mới tạo bộ vẽ mới và nạp lại texture. `*r = OffscreenRenderer::new(..)?` là sai thứ tự, vì bộ vẽ cũ còn sống lúc tạo cái mới; giữ nó trong `Option`, gán `None` rồi mới gọi `new`. Đường cửa sổ không trả `Error` từ `draw`: mất device được báo qua `PlatformEvent::Frame(FrameOutcome::GpuError(Error::DeviceLost(..)))` và engine tự tạo lại GPU (xem "Mất GPU ở cửa sổ" ngay dưới). Khung đang vẽ báo nó; nếu chưa khung nào báo thì vòng lặp tự thức và phát đúng một `Frame` như vậy, trừ khi app đang thoát. Giới hạn: wgpu chỉ phát hiện mất device khi engine gọi nó, nên app đứng yên hoàn toàn chỉ biết ở lần engine dùng GPU kế tiếp (vẽ, đổi cỡ cửa sổ).

**Mất GPU ở cửa sổ.** Engine tự tạo lại GPU, không cần bật gì. Thứ tự sự kiện: `Frame(GpuError(Error::DeviceLost(..)))` một lần, `TextureStatus` của các texture còn chờ kết quả, rồi `GpuRestored` và một `RedrawRequested`; hoặc `GpuUnavailable(lỗi)` nếu engine thôi thử.

```rust
use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::graphics::texture::TextureHandle;
use pavo_engine::platform::{App, Context, PlatformEvent};

struct Viewer {
    photo: DecodedImage,
    texture: Option<TextureHandle>,
}

impl App for Viewer {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            // Tay cầm cũ đã chết: tạo lại từ ảnh mà ứng dụng còn giữ.
            PlatformEvent::GpuRestored => self.texture = ctx.create_texture(&self.photo).ok(),
            // Cửa sổ còn sống nhưng không vẽ được: lưu dữ liệu, báo người dùng.
            PlatformEvent::GpuUnavailable(why) => eprintln!("GPU unavailable: {why}"),
            _ => {}
        }
    }
}
```

- **Ứng dụng phải làm:** tạo lại texture (và lưới 3D) trong `GpuRestored`; khung vẽ ngay sau đó đã dùng được chúng. Ảnh còn dùng tay cầm cũ thì bị bỏ và đếm ở `Diagnostics::images_skipped`. Engine không giữ bản sao ảnh. Nếu GPU mất vì hết bộ nhớ, hãy nạp lại dần hoặc ít hơn: nạp lại đủ như cũ có thể làm mất GPU lần nữa. Đọc lại `max_texture_dimension`: GPU mới có thể là card hay backend khác. Font, bố cục chữ, hẹn giờ, ngân sách (`set_budget`) và các bộ đếm cộng dồn của `ResourceStats` giữ nguyên.
- **Trong lúc chưa có GPU:** chuột, phím, hẹn giờ, đổi cỡ vẫn tới. `RedrawRequested` không phát; mọi lời xin khung gộp thành khung sau `GpuRestored`. Tạo, cập nhật, hỏi texture trả `Error::DeviceLost`, `destroy_texture` trả `Ok`, `max_texture_dimension` trả `None`.
- **Các lần thử:** ngay khi mất, rồi thưa dần, số lần có hạn; lần trước kéo dài thì lần sau vẫn chờ đủ khoảng của nó, tính từ lúc lần trước hỏng. Mỗi lần thử chặn luồng UI trong lúc tạo GPU, và ghi một dòng ra stderr (lý do, card trước và sau, kết quả). Card thật tạm vắng mặt thì engine chờ nó, chỉ lần thử cuối mới nhận bộ vẽ phần mềm. Đã nhận bộ vẽ phần mềm thì engine không tự quay về card thật: phải mở lại ứng dụng, hoặc GPU mất lần nữa.
- **Thôi thử (`GpuUnavailable`)** khi hết số lần thử, khi chính card cũ không còn hỗ trợ cấu hình (`Error::Unsupported`, vd. `Msaa::X4`), khi GPU mất quá nhiều lần trong thời gian ngắn, hoặc khi không thả được GPU cũ: thư viện đồ hoạ panic, hay driver hết bộ nhớ hoặc không trả lời (`Error::Device`; ca này là trạng thái cuối, phải mở lại ứng dụng, và panic hook của ứng dụng vẫn chạy). Ngoài ca đó thì chưa chắc là trạng thái cuối: engine thử thêm đúng một lần mỗi khi cửa sổ được focus hoặc hiện lại. Được thì `GpuRestored` tới (đóng thông báo lỗi ở đó); hỏng thì không phát gì thêm.
- **Bề mặt cửa sổ hỏng hẳn** (tạo lại nó không được, hoặc đổi định dạng) đi cùng đường này; khi đó `Frame` mang `Error::Surface`.
- **Windows:** ứng dụng còn giữ `OffscreenRenderer` trên cùng card thì cửa sổ có thể không tạo lại được GPU, vì hệ thống không cho tạo thiết bị mới khi thiết bị đã mất còn bị giữ. Thả nó khi nó trả `Error::DeviceLost` hoặc khi nhận `Frame` báo mất thiết bị.
- **Kiểm trong test:** `InputScript::with_gpu_loss(at)` (Experimental) làm GPU mất rồi có lại ở headless, với cùng chuỗi sự kiện, để kiểm việc nạp lại texture. Xem mục 5.
- **Đóng ứng dụng khi driver treo:** trên Windows và Linux với Direct3D 12 hay Vulkan, engine ẩn cửa sổ rồi chờ driver thả GPU tối đa 5 giây; quá hạn thì ghi một dòng ra stderr và `platform::run` vẫn trả về như thường. Sau đó, `OffscreenRenderer::new` trong cùng tiến trình trả `Error::Device` chừng nào việc thả đó chưa kết thúc: driver treo ngay trong lời gọi thả, hoặc việc thả còn chờ một `OffscreenRenderer` khác dùng xong GPU. Nếu GPU chỉ không làm xong việc trong hạn chờ thì engine để rò thiết bị cũ và việc thả kết thúc; từ đó `new` lại thử tạo thiết bị như thường, dù GPU có thể còn treo. Bình thường thì không phải chờ. OpenGL, Metal và Android không có hạn này.
- **Phạm vi kiểm:** bằng giả lập (huỷ thiết bị ở tầng wgpu, bộ vẽ giả), gồm một test huỷ thiết bị hai lần trên một cửa sổ thật (chạy ở CI Windows, WARP). Chưa kiểm với driver khởi động lại hay card bị rút thật.

`platform::run` có thể trả `Error::Budget`, `Error::DeviceLost` hoặc `Error::Device` khi GPU lỗi lúc tạo bộ vẽ của cửa sổ: `Error::Budget` nếu GPU hết bộ nhớ, `Error::DeviceLost` nếu mất thiết bị, còn lại `Error::Device`. Lỗi đến sau khi vòng lặp đã khởi động, trước sự kiện đầu tiên của app.

`Error::NoAdapter(..)` là đường "máy không có GPU phù hợp" (từ `OffscreenRenderer::new`, từ `headless::run` ở khung đầu tiên có vẽ, hoặc từ lần gọi `Context::create_texture` đầu tiên ở headless). Ứng dụng/test nên xử lý riêng: ví dụ `runtime_headless` in `SKIPPED` và thoát 0 khi không đặt `PAVO_REQUIRE_GPU`, còn khi đặt biến này thì thiếu adapter là lỗi. `Error::Font` là đường "máy không có font hệ thống": `headless::run` và `platform::run` đều tạo `TextSystem::new()?` ngay lúc khởi tạo nên trả lỗi này trước cả khi vẽ.

Biến môi trường của repo (không phải API): `PAVO_REQUIRE_GPU` (thiếu adapter thành lỗi thay vì `SKIPPED`), `PAVO_TEST_TIMEOUT_SECS` (watchdog test), `PAVO_UPDATE_GOLDEN` (ghi đè ảnh golden; chỉ dùng có chủ đích).

Biến môi trường `WGPU_BACKEND` chọn backend đồ hoạ cho cửa sổ, headless và `OffscreenRenderer`. Engine đọc nó mỗi lần tạo bộ vẽ:

- Giá trị là một hoặc nhiều tên cách nhau bằng dấu phẩy, không phân biệt hoa thường: `vulkan` (`vk`), `dx12` (`d3d12`), `metal` (`mtl`), `gl` (`gles`, `opengl`). Thứ tự trong danh sách không có tác dụng: wgpu xét Vulkan, Metal, DX12 rồi GL.
- Không đặt biến: engine để wgpu chọn trong mọi backend.
- Đặt biến thì engine chỉ dùng các backend đã nêu, không tự lùi về backend khác. Tên lạ bị bỏ qua nếu còn tên đúng; chuỗi rỗng hoặc không có tên nào đúng là `Error::NoAdapter` có nêu `WGPU_BACKEND`.
- Backend đúng tên mà máy không có adapter là `Error::NoAdapter`. Riêng cửa sổ, backend không khởi động được trên máy (vd. `metal` trên Windows) là `Error::Surface`, vì bề mặt được tạo trước khi tìm adapter.
- Engine không đọc các biến `WGPU_*` khác của wgpu.

## 9. Giới hạn đã biết

Danh sách ngắn cho người dùng nằm ở [`RELEASE_NOTES.md`](RELEASE_NOTES.md), gồm bộ nhớ, trợ năng, 3D và nền tảng. Mục này ghi chi tiết kỹ thuật và mức đã kiểm.

- Ảnh: chỉ vẽ được texture của chính bộ vẽ đó (mục 5). Vẽ ảnh bằng texture tạo từ `Context` (cửa sổ, headless) đi cùng đường vẽ với `OffscreenRenderer`; ví dụ `image_window` đã kiểm tay trên Windows (2026-12-23), chưa có test tự động riêng. `graphics::image` giải mã PNG và JPEG (JPEG: **Experimental**, mục 3, "Ảnh JPEG"). Gradient tô được nền hình chữ nhật (mục 4, "Gradient") và path (mục 4, "Path"), chưa tô được chữ hay viền. Path tô gradient chưa kiểm ở 4 mẫu (`Msaa::X4`, `Msaa::Auto`; mục 4, "Path").
- Nét path kiểu `Round` (lyon 1.0.23): lưới nét không trùng hoàn toàn với hình học lý tưởng (mọi điểm cách đường tâm ≤ nửa bề rộng `h`). Chỗ uốn gấp bên trong đường cong nay được nối tròn thật khi nối kiểu miter của lyon thò ra quá 0,25 px, nên phần thừa ở đó không quá 0,25 px (trước đây tới 0,414 × `h`, đo được 4,46 px với nét rộng 48 px); path mà các chỗ nối thêm làm vượt trần công thì giữ lưới cũ. Còn lại: ở chỗ nối gắt có cạnh kề ngắn, lưới phủ thừa tới khoảng 1,5 px hoặc phủ thiếu tới 0,65 px trên các ca đo (cũng có ở nối `Bevel` và `Miter`). Độ lệch tỉ lệ theo bề rộng nét.
- Mức đã kiểm (xem [`research/core-acceptance-status.md`](research/core-acceptance-status.md), [`research/e3-runtime.md`](research/e3-runtime.md), [`research/stress-long-run.md`](research/stress-long-run.md)): cửa sổ thật mới kiểm trên một máy Windows 11 (RTX 5060); kiểm tay ngày 2026-12-23 và 2026-12-24 đạt đóng, đổi cỡ (kể cả kéo mép), thu nhỏ, tỷ lệ 100/125/150/200 %. Chưa gây được mất surface hay device thật. Các lượt này đều chạy trên bản phát triển, chưa làm lại trên 1.0.0. Linux: CI (lavapipe, đường headless/offscreen) và một lượt cửa sổ 90 giây trên màn hình ảo (Xvfb), chưa mở cửa sổ trên màn hình thật. macOS chưa kiểm. GPU Intel/AMD chưa kiểm trên Windows; trên Linux, bộ test đạt trên một card AMD RX 580 (không cửa sổ).
- Cửa sổ thật không chạy được trên CI: `runtime_window`, `runtime_animation`, `clipboard_probe`, `desktop_check`, `texture_window`, `image_window` chỉ được biên dịch ở đó; kiểm tay trên máy có màn hình.
- `OffscreenRenderer` tuần tự hoá mọi thao tác GPU (tạo, `render`, huỷ) bằng một khoá toàn cục trong tiến trình, vì tạo/dùng nhiều device đồng thời từng gây treo hoặc crash trên lavapipe/Windows (xem [`research/gpu-concurrency.md`](research/gpu-concurrency.md)). Hệ quả: các `OffscreenRenderer` trong cùng tiến trình không chạy song song với nhau; đừng chạy nhiều tiến trình test GPU cùng lúc.
- Kết quả dàn chữ với `TextSystem::new()` phụ thuộc font của máy; ảnh golden dùng font nạp tường minh.
- Windows, màn cảm ứng và bút: ngón chạm đầu tiên (hoặc đầu bút) đóng vai con trỏ và nút chính của chuột; các ngón khác bị bỏ qua, trừ khi bật chụm hai ngón (`WindowConfig::with_pinch`). Vuốt không cuộn, không có lực bút hay sự kiện chạm riêng; với khung tự vẽ (`WindowFrame::Custom`), chạm không kéo hay đổi cỡ được cửa sổ. **Chưa thử trên máy có màn cảm ứng hay bút**: mới kiểm bằng test đơn vị và đọc mã winit.
- Lưới tô của path hiếm khi vẫn phủ hai lần một mẫu, trong hai ngoại lệ nêu ở mục 4, "Path", "Cạnh".
- Mất GPU: cửa sổ và headless tự tạo lại GPU, nhưng ứng dụng phải tạo lại texture của mình; `OffscreenRenderer` không tự phục hồi (mục 8).
- Web (`wasm32-unknown-unknown`): CI chỉ kiểm biên dịch (`cargo check -p pavo-engine --target wasm32-unknown-unknown`). **Experimental:** `platform::run_on_canvas(canvas_id, config, app)` (chỉ có trên `wasm32`) chạy `App` trên một `<canvas>` có sẵn bằng WebGPU; hàm trả về ngay, GPU được xin bất đồng bộ, trạng thái nằm ở thuộc tính `data-pavo-state` của canvas. Một bản đã chạy trong Chrome trên Windows (khởi tạo và cảnh đầu; chuột, chạm, mất GPU chưa thử); chưa có font hệ thống, IME, clipboard (chạm đóng vai con trỏ, chưa thử trên màn cảm ứng; GPU không trả lời trong 30 s hoặc ứng dụng panic thì trạng thái là `failed`; canvas được đặt `touch-action: none` trừ khi `style` của nó đã khai), và lỗi GPU của một khung được báo muộn: trình duyệt trả lời sau khi khung đã hiện, rồi `Frame` của khung đó mới tới, theo đúng thứ tự các khung. Trong lúc chờ, `FrameStats::outcome` của khung là `Presented`, và đổi thành `PresentedWithError` nếu khung hỏng mà chưa có lần thử nào sau nó. Khi hai khung còn chờ, `RedrawRequested` kế tiếp đợi. Mất GPU thì engine tự xin lại bất đồng bộ, với cùng sự kiện như ở cửa sổ (mục "Mất GPU ở cửa sổ"). Ví dụ: `web_canvas`, `web_map`. Trang gửi dữ liệu vào ứng dụng đang chạy bằng một hàm `wasm-bindgen` của ứng dụng: để dữ liệu vào chỗ chung rồi gọi `Proxy::wake` (lấy từ `Context::proxy`), ứng dụng đọc khi nhận `Woken`. Chiều ngược lại ứng dụng gọi thẳng hàm JS. **Gỡ khỏi trang** (**Experimental**, đã thử trong Edge chạy ẩn trên RTX 5060, chưa thử Chrome hay cửa sổ Edge thường): `platform::stop_on_canvas(canvas_id)` trả về ngay; `App` nhận `CloseRequested` là sự kiện cuối rồi bị thả, thiết bị GPU bị huỷ, và canvas mang `data-pavo-state="stopped"`. Đợi giá trị đó (hoặc `failed`) rồi mới gọi lại `run_on_canvas`; mỗi module wasm chạy một canvas tại một thời điểm. **Font trên web:** không có font hệ thống, nên trang tải một tệp TTF hoặc OTF (không nhận WOFF), đưa byte vào ứng dụng, ứng dụng gọi `Context::load_font`; font đầu tiên tự thành họ mặc định. Mỗi lần chạy phải nạp lại. Chữ phóng theo bản đồ nên đổi cỡ theo bậc, vì mỗi cỡ là một bộ glyph trong bộ nhớ glyph có hạn. Ví dụ `web_map` làm tất cả các việc này, cùng kéo, phóng và bấm trúng (`crates/pavo-engine/examples/web_map/README.md`; phần gỡ và mở lại đã chạy trong Edge ẩn, phần font chưa thử). Trên `wasm32`, `platform::run` trả `Error::EventLoop` ngay, `OffscreenRenderer::new` trả `Error::NoAdapter`, `HeadlessRunner` ở `TimeMode::Real` trả `Error::EventLoop` (cả ba vì chúng chặn luồng: chờ GPU hoặc chờ `Condvar`); clipboard hệ thống chưa được hỗ trợ (xem "Clipboard": headless dùng bộ nhớ). Headless `TimeMode::Virtual` không vẽ chạy trên CPU và nhảy thời gian tới hẹn kế tiếp thay vì ngủ, NHƯNG còn một chỗ chờ `Condvar`: khi app chưa `exit`, `HeadlessConfig::duration` là `None` và không còn việc nào có mốc (hẹn, khung xin vẽ, sự kiện kịch bản), runner chờ `wake` từ luồng khác bằng `Condvar`; trên `wasm32` chỗ đó có thể panic hoặc chặn luồng. Trên web hãy đặt `duration` hoặc bảo đảm app gọi `exit`; bỏ hẳn chỗ chờ này là việc của scheduler web (scheduler hợp tác). Đường này chưa được chạy thử trên trình duyệt.

### Cần kiểm tay

Việc dưới đây cần người ngồi trước máy có màn hình; test tự động (CPU) không thay được. Chưa làm nghĩa là chưa kiểm, không phải đã đạt.

- **Cảnh 3D trên GPU thật**, qua `cargo run --release -p pavo-engine --example model_viewer`. Chưa kiểm mục nào. Ghi tên card, driver và backend; làm lại bước 1 đến 5 với `WGPU_BACKEND=dx12` trên Windows.
  1. Cửa sổ hiện một bệ xám, một vòng cam nghiêng và một khối xanh trong vòng. Mỗi vật che đúng vật ở sau, cạnh mịn, dòng hướng dẫn nằm trên cảnh.
  2. Kéo nút trái: mô hình quay theo tay, không lật ở hai cực. Kéo nút phải: mô hình đi theo con trỏ. Con lăn đẩy ra xa: lại gần. `R`: về góc nhìn đầu.
  3. Bấm (không kéo) vào từng vật: vật đó đổi sang vàng, console in số thứ tự vật. Bấm vào nền: bỏ chọn.
  4. Đổi cỡ cửa sổ, phóng to, thu nhỏ rồi mở lại, kéo sang màn hình khác tỷ lệ: mô hình không méo, bấm chọn vẫn trúng.
  5. Để yên 10 giây: mức GPU của tiến trình trong Task Manager về 0 %.
  6. Chạy với `-- --msaa off`: cạnh vật có răng cưa, mọi thứ khác như trên.
  7. Mở một tệp thật: `-- đường/dẫn/mô_hình.glb`. Màu và hướng khớp với một trình xem glTF khác (ví dụ đọc màu và ảnh màu PNG nằm trong tệp; ảnh JPEG thì vật hiện màu và console có một dòng báo). Mô hình có ảnh: ảnh đúng chiều, không lấp lánh khi xoay chậm. Tệp hỏng: in lý do rồi thoát, không panic.

- **Profiler trên cửa sổ thật**, Windows 11 + RTX 5060: `cargo run --release -p pavo-engine --example frame_report -- window --seconds 10 --level gpu`. Đã chạy một lượt mỗi kiểu (cửa sổ ở trên cùng; thu nhỏ 3 s giữa chừng), kết quả ở `docs/research/r0-profile.md` mục 5.1: có mẫu GPU, `không ghép được 0`, `id thiếu 0`, thu nhỏ cho một `SkippedHidden` mà id không nhảy cóc. Còn chưa kiểm: lỗi surface `Lost`/`Outdated` thật, nguyên nhân mất 23–25 % mẫu GPU, nhịp khung khác nhau giữa hai lượt, phạm vi mà timestamp GPU bao trùm, nhiều màn hình và tần số quét khác. Kiểm tay ngày 2026-12-24: lượt 30 s có che và thu nhỏ đạt, 2666 lần thử đều `Presented`, 2665 mẫu GPU, không ghép được 0.

- **Vùng an toàn, điện thoại Android**: dựng ứng dụng gọi `platform::android::run`, in `size`, `scale_factor` và `safe_area_insets()` (vd. bằng `eprintln!`, xem `adb logcat`) ở `Resized` và `SafeAreaChanged`, và vẽ một khung viền sát trong các lề. Ghi kiểu máy, bản Android và `targetSdk`. Chưa làm.
  - Mở ở chiều dọc: viền không nằm dưới thanh trạng thái hay thanh điều hướng; lề nhân `scale_factor` bằng chiều cao các thanh (pixel).
  - Xoay ngang, rồi xoay 180°: lề đổi cạnh theo máy; mỗi lần đổi có đúng một `SafeAreaChanged`, để yên thì không có thêm.
  - Về màn hình chính rồi quay lại: lề giữ đúng, không có `SafeAreaChanged` nếu giá trị không đổi.
  - Mở bàn phím ảo (nếu mở được): ghi lề dưới có đổi không.
  - Lặp lại trên Android 15 trở lên, `targetSdk` 34 rồi 35: ghi lề có thành 0 không.

- **`Context::set_ime_allowed`, Windows 11 + bộ gõ Telex**, qua một ví dụ cửa sổ có ô nhập:
  - `set_ime_allowed(false)`, gõ `aa`: phải ra `Key` rồi `TextInput("a")` hai lần, không có `ImePreedit`.
  - `set_ime_allowed(true)`, gõ `aa`: phải ra `ImePreedit` rồi đúng một `TextInput("â")`.
  - Tắt IME GIỮA lúc đang soạn (đã có preedit, chưa commit): ghi lại hành vi thật (có `ImeDisabled` không, có commit dở không, có commit trùng không). Hiện chưa kiểm; phải không có `TextInput` trùng.
  - Cửa sổ ở scale 1,5: cửa sổ gợi ý IME nằm cạnh caret khi dùng `caret_rect` từ `Context::layout_text` cho `set_ime_cursor_area`.
  - Mặc định (không gọi gì): IME vẫn bật như trước (gõ `aa` ra preedit).
- **Clipboard, Windows 11**, qua `cargo run -p pavo-engine --example clipboard_probe` (thủ tục và kết quả: [`research/clipboard-windows.md`](research/clipboard-windows.md)): chép chuỗi Việt tổ hợp (NFD) sang Notepad và ngược lại, byte giữ nguyên (probe so khớp từng byte với chuỗi đã chép); dán 10 MiB không treo UI quá 1 s; đọc từ hẹn giờ ra `NotAllowed`; ghi từ hẹn giờ (phím `W`, 8 s) mà chuyển focus đi trước khi đến hạn thì lệnh ghi bị bỏ, clipboard không đổi. Chưa kiểm: Linux X11/XWayland, macOS. Test tự động trong CI chỉ dùng clipboard trong bộ nhớ (headless) và logic thuần. Phần Windows nay do engine tự viết và chưa thử với clipboard thật (các bước: [`CHECK-CLIPBOARD.md`](CHECK-CLIPBOARD.md)); các kết quả sau là của `arboard`, bản dùng trước đó. Nó đã có một lượt chạy TỰ ĐỘNG trên Windows 11 (2026-12-13; script Python gửi phím vào probe và đóng vai ứng dụng khác qua clipboard thật, 10/12 bước; Python thay Notepad, `WM_NULL` thay kéo cửa sổ). Kiểm tay ngày 2026-12-24 (qua ví dụ `form` của pavo-ui, không phải probe): copy, cắt, dán, dán từ Notepad và chép chữ có dấu sang Notepad đạt. Chưa kiểm tay các bước của probe (so byte NFD, kéo cửa sổ khi đọc 10 MiB, nhả chuột giữa, chuyển focus bằng tay, ảnh Win+Shift+S thật).
- **Phím vật lý `PlatformEvent::Key::physical`, cửa sổ thật** (Windows 11; Linux/macOS nếu có máy), qua `cargo run -p pavo-engine --example input` (in mọi sự kiện ra console):
  - Nhấn Shift (trái), nhấn 1, THẢ Shift trước, rồi nhả 1: lần nhấn 1 có `key: Character("!")`, lần nhả có `key: Character("1")`, CẢ HAI có `physical: Digit1`; Shift có `physical: ShiftLeft` ở cả nhấn và nhả.
  - Shift phải, Ctrl/Alt trái và phải, AltGr (bố cục có AltGr): `physical` phân biệt trái/phải.
  - Đổi bố cục (vd. AZERTY hoặc bộ gõ tiếng Việt): phím ở vị trí Q của US vẫn ra `physical: KeyQ`; bàn số với NumLock bật và tắt vẫn ra `Numpad*`.
  - Một phím media: ra `Unnamed(thứ tự)` khác 0; một phím lạ không có tên: ra `Unidentified(mã)` với mã khác 0. Cùng giá trị ở nhấn và nhả.
  - Đã đạt ngày 2026-12-24 (Windows 11, ví dụ `input`): ca Shift+1 thả Shift trước (lần nhả có khoá logic "1", phím vật lý vẫn `Digit1`, đủ sự kiện, không kẹt). Lượt đầu có một lần Shift không có sự kiện nhả khi UniKey đang chạy, lượt sau không tái hiện. Chưa kiểm: các điều còn lại. Test tự động chỉ phủ bảng ánh xạ winit → `PhysicalKey` và kịch bản headless; giá trị winit thật của từng hệ điều hành chỉ kiểm tay.
- **Nguồn của `TextInput` `PlatformEvent::Key::text`, Windows 11 + IME thật** (bộ gõ tiếng Việt Telex của Windows; IME Nhật nếu có), qua `cargo run -p pavo-engine --example input`:
  - Gõ `a` không IME: `Key { .. text: Some("a") }` rồi `TextInput("a")`; lần nhả có `text: None`.
  - Gõ `aas` rồi phím chốt chữ (Space hoặc phím kế) với IME bật: ghi lại THỨ TỰ thật giữa `TextInput("ấ")` (commit) và `Key` của phím chốt chữ, và `key`/`text` của `Key` đó (dự kiến `Key::Unidentified`, `text: None` nếu IME xử lý phím). Dù thứ tự nào, mỗi lần gõ chỉ ra MỘT `TextInput`, và `TextInput` của commit không đi ngay sau một `Key` có `text` bằng nó.
  - Chưa kiểm: mọi điều trên. Test tự động phủ mọi thứ tự qua đúng hàm của nhánh `KeyboardInput`/`Ime::Commit` (dữ liệu giả, không IME thật) và kịch bản headless; thứ tự thật của Windows chỉ kiểm tay (`docs/research/e-textsrc.md`).
- **`Context::set_title`, cửa sổ thật** (Windows 11; Linux/macOS nếu có máy), qua `cargo run -p pavo-engine --example runtime_window`: nhấn phím thì thanh tiêu đề đổi thành "Pavo runtime_window — đã nhấn phím N lần (Tiếng Việt: ệ ữ ơ)" và hiển thị đúng dấu tiếng Việt (đạt ngày 2026-12-24, Windows 11). Chưa kiểm: tiêu đề dài 1024 ký tự và chuỗi có `\x1b`/ký tự hai chiều trên cửa sổ thật (đã có test tự động cho phần lọc, cắt, chặn chi phí duyệt và quyết định "đổi thì áp" qua bộ ghi lời gọi; lời gọi `Window::set_title` thật trong `Runner::dispatch` và phần hiển thị của hệ điều hành chỉ kiểm tay).
- **Màn cảm ứng và bút, Windows 11** (cần máy có màn cảm ứng; bút nếu có). Chưa kiểm mục nào.
- **Tuỳ chọn cửa sổ, Windows 11** (Linux X11, Wayland, macOS nếu có máy), qua `cargo run -p pavo-engine --example custom_frame` (cỡ nhỏ nhất 480 x 240 dp, biểu tượng hình tròn cam; in `Resized` và theme ra console). Chưa kiểm mục nào. Làm mỗi bước hai lần: khung tự vẽ, rồi thêm `-- --system`:
  1. Cỡ nhỏ nhất: kéo vào từ cả tám hướng tới khi cửa sổ dừng: `Resized` cuối là 480 x 240 (lệch dưới 1 dp do làm tròn), mép đối diện không bị đẩy đi. Lặp lại ở tỷ lệ 150 %, và sau khi kéo cửa sổ sang màn hình khác tỷ lệ.
  2. Thu nhỏ xuống thanh tác vụ rồi mở lại: cỡ như cũ.
  3. `-- --fixed`: con trỏ ở mép không thành hình đổi cỡ, kéo mép không đổi cỡ. Với khung tự vẽ, nhấn trái ở mép thì console in `Primary Pressed` và `Primary Released`.
  4. `-- --fixed`: nhấp đúp thanh tiêu đề, nút phóng to, Win+mũi tên lên, kéo lên mép trên màn hình: cửa sổ không phóng to, console không có `MaximizedChanged`. Menu hệ thống (Alt+Space) có mục Size và Maximize bị mờ.
  5. `-- --fixed`: kéo sang màn hình khác tỷ lệ: nội dung vẫn đủ, cỡ dp giữ nguyên.
  6. Biểu tượng: hình tròn cam, góc trong suốt, ở thanh tác vụ và Alt+Tab; với `--system` thì cả ở góc trái thanh tiêu đề. Nét ở tỷ lệ 100 % và 150 %.
  7. Theme: console in `Theme lúc mở` đúng với Settings > Personalization > Colors > "Choose your default app mode". Đổi chế độ khi ví dụ đang chạy: đúng một `SystemThemeChanged` mỗi lần đổi, kể cả khi cửa sổ đang thu nhỏ. Màu của ví dụ không đổi.
  8. Trên Linux: console in `None`; ghi tên trình quản lý cửa sổ cùng kết quả bước 1 đến 6.
- **Icon khay** (Windows, KDE Plasma, GNOME), qua `cargo run -p pavo-engine --features tray --example tray`: các bước, và phần chưa kiểm, ở [`CHECK-TRAY.md`](CHECK-TRAY.md).
- **Thông báo của hệ thống** (Windows, KDE Plasma, GNOME), qua `cargo run -p pavo-engine --features notifications --example notify`: các bước ở [`CHECK-NOTIFICATIONS.md`](CHECK-NOTIFICATIONS.md). Chưa kiểm mục nào.
- **Vật liệu nền cửa sổ, Windows 11 22H2 trở lên**, qua `cargo run -p pavo-engine --example window_material`: từng bước ở [`CHECK-MATERIAL.md`](CHECK-MATERIAL.md), làm chế độ tối trước tiên. Chưa kiểm mục nào. Test tự động chỉ chứng minh cửa sổ mở, present và phục hồi GPU được ở cả ba cách mở; không test nào thấy được vật liệu.
- **Mở lại cửa sổ thu nhỏ (`WindowCommand::Raise`), Windows 11** (Linux X11, macOS nếu có máy). Đã đạt trên một máy Windows 11, ở một bản phát triển trước, qua ví dụ `form` của SDK ([`CHECK-RAISE.md`](../../sdk/docs/CHECK-RAISE.md), bước 1 đến 3): thu nhỏ rồi đóng bằng nút X của ảnh xem trước ở thanh tác vụ thì cửa sổ mở lại ở trước và nhận bàn phím. Từ lần đó `Raise` đổi: mở lại xong thì xin thêm focus, nên phải làm lại cả các bước ấy. Chưa kiểm các bước dưới đây. Bước 1 đến 3 cần một ứng dụng gửi `Raise` khi nhận `CloseRequested` thay vì thoát:
  1. Thu nhỏ, rồi đóng từ thanh tác vụ (nhấp phải > Close window): cửa sổ mở lại ở trước, cỡ như cũ. Ghi lại nếu Windows mở cửa sổ trước khi ứng dụng nhận `CloseRequested`, hoặc chỉ nhấp nháy nút ở thanh tác vụ.
  2. Phóng to, thu nhỏ, rồi đóng như bước 1: cửa sổ mở lại ở cỡ phóng to, không có `MaximizedChanged` thừa. Rồi bỏ phóng to (nút trên thanh tiêu đề, và `Restore` hoặc `ToggleMaximize`): cửa sổ về cỡ trước khi phóng to.
  3. Để ứng dụng khác che cửa sổ (không thu nhỏ), rồi đóng từ thanh tác vụ: cửa sổ lên trước và nhận bàn phím.
  4. `cargo run -p pavo-engine --features tray --example tray`: thu nhỏ cửa sổ, bấm vào một ứng dụng khác và gõ vài chữ, rồi mở cửa sổ từ icon khay. Cửa sổ phải ở trước ứng dụng kia và nhận bàn phím ngay (gõ phím, không bấm chuột vào cửa sổ). Ghi lại nếu nút ở thanh tác vụ chỉ nhấp nháy, hoặc nếu menu của ứng dụng kia sáng lên (dấu hiệu của phím Alt giả).
- **Xin chú ý (`WindowCommand::RequestAttention`)** (Windows 11, Linux X11 và Wayland, macOS). Chưa kiểm mục nào, chưa có ví dụ riêng: gọi nó từ một hẹn giờ 5 giây rồi chuyển sang ứng dụng khác. Nút ở thanh tác vụ được đánh dấu, ứng dụng kia vẫn giữ bàn phím; bấm vào cửa sổ thì dấu hết. Lặp lại khi cửa sổ đang thu nhỏ, và khi nó đang có focus (không có gì xảy ra).
- **Thư mục gợi ý viết với `/`, Windows 11**: `with_directory("C:/Users")` mở hộp thoại ở đúng thư mục đó. Chưa kiểm.
- **Kéo thả tệp, mã ứng dụng, tệp từ clipboard** (Windows 11, Linux X11 và Wayland, macOS), qua `cargo run -p pavo-engine --example clipboard_probe`. Chưa kiểm mục nào.
- **Thanh tiêu đề tự vẽ (`WindowFrame::Custom`), Windows 11**, qua `cargo run -p pavo-engine --example custom_frame` (in sự kiện chuột ra console; `-- --system` để so với khung gốc). Đã đạt ngày 2026-12-24 ([`research/core-acceptance-status.md`](research/core-acceptance-status.md)): không chớp trắng lúc mở; kéo, nhấp đúp, menu chuột phải; đổi cỡ bằng mép và góc; ba nút; Alt+Space > Close. Các bước 1-4 dưới đây đạt, bước 5-6 chưa kết luận. Các điểm chi tiết khác dưới đây chưa có kết quả ghi lại:
  - Bóng, góc bo, vạch 1 px ở mép trên; hàng pixel cuối.
  - Kéo thanh rồi thả: console có đúng một `Primary Released` cho mỗi `Primary Pressed`, hover không kẹt, nút thu nhỏ/đóng không nháy, bấm lại ngay không thành phóng to. Lúc bắt đầu kéo, con trỏ không nháy sang hình đổi cỡ.
  - Kéo lên mép trên, mép trái, mép phải để dính cửa sổ; Win+mũi tên; Win+Z. Kéo cửa sổ đang phóng to.
  - Đổi cỡ từ tám hướng, ở tỉ lệ 100 % và 150 %; con trỏ trở lại đúng hình khi rời mép; đổi cỡ xong nhấn lại ngay tại chỗ.
  - Kéo thanh cuộn giả ở mép phải khi chưa phóng to.
  - Nhấp đúp; phóng to, thu nhỏ rồi mở lại: biểu tượng đúng, console không có `MaximizedChanged` thừa.
  - Nhấp phải và Alt+Space: mỗi cách mở đúng MỘT menu, đúng chỗ; đóng menu xong phím và nút không kẹt; mức CPU khi menu đang mở. Với menu do ứng dụng mở: hẹn giờ và hoạt ảnh của ứng dụng vẫn chạy trong lúc menu hiện; chọn từng mục vẫn có tác dụng.
  - Phím E và M của ví dụ đặt một hẹn 5 giây, hết hẹn thì ứng dụng gọi `exit` (E) hoặc `show_menu` (M). Console đếm đều từng giây, kể cả khi menu đang mở hoặc đang giữ chuột kéo.
  - Trước mỗi lần nhấn: tắt bộ gõ tiếng Việt, bấm vào cửa sổ ví dụ; nhấn xong phải thấy console in `Exit sau 5 giây` hoặc `Menu sau 5 giây` rồi mới làm tiếp.
  - "Thanh tiêu đề" là thanh do ví dụ tự vẽ ở đầu cửa sổ; nhấp phải hoặc kéo ở thân cửa sổ thì không có tác dụng.
  1. Nhấn E, nhấp phải thanh tiêu đề: giây thứ năm menu đóng và ứng dụng thoát.
  2. Chạy lại, nhấn E, nhấn Alt+Space: giây thứ năm menu đóng và ứng dụng thoát.
  3. Chạy lại, nhấn E, giữ chuột kéo thanh tiêu đề: giây thứ năm ngừng kéo và ứng dụng thoát.
  4. Chạy lại, nhấn M, nhấn Alt+Space, đợi quá năm giây rồi đóng menu: không có menu thứ hai bật ra.
  5. Nhấn M, giữ chuột kéo thanh tiêu đề quá năm giây rồi thả: không có menu nào bật ra.
  6. Đối chứng: nhấn M rồi không làm gì: giây thứ năm menu mở giữa cửa sổ.
  - Hai màn hình khác tỉ lệ; thanh tác vụ tự ẩn khi phóng to.

## 10. Ví dụ chạy được

| Ví dụ | Lệnh | Ghi chú |
|---|---|---|
| `runtime_headless` | `cargo run -p pavo-engine --example runtime_headless -- --software --check` | Ô vuông dịch bằng thời gian ảo; 62 khung; `--check` so với ảnh dựng trực tiếp; `--out <thư mục>` ghi PNG. Chạy trên CI (lavapipe). |
| `scene3d_headless` | `cargo run -p pavo-engine --example scene3d_headless -- --software --check --out <thư mục>` | Ô 3D với mô hình tự dựng, ghi `scene3d.png`; `--check` so với ảnh dựng trực tiếp và kiểm không vật nào bị bỏ. Không cần cửa sổ. |
| `model_viewer` | `cargo run --release -p pavo-engine --example model_viewer -- [tệp.glb]` | Xem mô hình 3D, kể cả ảnh màu PNG nằm trong tệp: xoay, dời, phóng, bấm chọn; không có tệp thì xem mô hình tự dựng. Bước kiểm tay ở mục 9. `-- --check --software` chạy cùng ứng dụng bằng kịch bản chuột, không cần màn hình. |
| `runtime_window` | `cargo run -p pavo-engine --example runtime_window` | Cửa sổ, luồng nền `wake` mỗi 500 ms, hẹn khung; nhấn phím đổi tiêu đề (`set_title`, chữ Việt). Cần màn hình; CI chỉ biên dịch. |
| `custom_frame` | `cargo run -p pavo-engine --example custom_frame` | Cửa sổ không khung: thanh tiêu đề và ba nút tự vẽ, kéo, nhấp đúp, menu, đổi cỡ ở mép; `-- --system` để so với khung gốc, `-- --fixed` để kiểm cửa sổ không đổi cỡ. Cần màn hình; CI chỉ biên dịch. |
| `window_material` | `cargo run -p pavo-engine --example window_material` | Nền Mica của Windows 11, chữ và hình bán trong suốt trên đó; `-- --acrylic`, `--none` để so với cửa sổ thường, `--custom` để tự vẽ thanh tiêu đề, `--seconds N` để tự đóng; `S` bật/tắt nền đặc. Cần màn hình; CI chỉ biên dịch. |
| `runtime_animation` | `cargo run -p pavo-engine --example runtime_animation` | Animation `OnDemand` 3 giây rồi dừng hẹn khung. Cần màn hình; CI chỉ biên dịch. |
| `desktop_check` | `cargo run -p pavo-engine --features file-dialog --example desktop_check` | Kiểm tay hộp thoại chọn tệp và dán ảnh; tự đóng sau 120 giây. Các bước: [`CHECK-DESKTOP.md`](CHECK-DESKTOP.md). |
| `open_file` | `cargo run -p pavo-engine --features open-file --example open_file -- "film.mp4"` | Kiểm tay việc mở tệp bằng ứng dụng mặc định: mở **mọi** tệp được nêu (chương trình sẽ chạy), in câu trả lời rồi tự đóng; `--stay` để giữ cửa sổ. Các bước: [`CHECK-OPEN-FILE.md`](CHECK-OPEN-FILE.md). |
| `clipboard_probe` | `cargo run -p pavo-engine --example clipboard_probe` | Kiểm tay clipboard: `C` chép chuỗi Việt NFD, `L` chép 10 MiB, `V`/nhả chuột giữa dán (in độ dài, thời gian, kết quả so khớp; KHÔNG in nội dung, trừ khi chạy với `--hex` hoặc `PAVO_PROBE_HEX=1` thì in thêm hex 64 byte đầu, tức nội dung clipboard), `T` đọc từ hẹn giờ (phải `NotAllowed`), `W` ghi từ hẹn giờ 8 s (chuyển focus trước khi đến hạn: clipboard không đổi). Cần màn hình; CI chỉ biên dịch. |
| `tray` | `cargo run -p pavo-engine --features tray --example tray` | Kiểm tay icon khay, tiến trình không cửa sổ: tooltip đổi mỗi giây, menu có dấu chọn, `Open` chạy `runtime_window` (chỉ một cửa sổ); `-- --window` để chạy cùng một cửa sổ. Cần khay thật; CI chỉ biên dịch. |
| `notify` | `cargo run -p pavo-engine --features notifications --example notify` | Kiểm tay thông báo, tiến trình không cửa sổ: gửi ba cái, in kết quả và cú bấm. Cần desktop thật; CI chỉ biên dịch. |
| `accessibility_window` | `cargo run -p pavo-engine --example accessibility_window` | Nhãn, nút và ô chữ mà trình đọc màn hình đọc và điều khiển được (Windows). `-- --stress` đổi cây 60 lần mỗi giây, `-- --close-after=10` tự đóng. Cần màn hình; CI chỉ biên dịch. |
| `texture_window` | `cargo run -p pavo-engine --example texture_window` | Kiểm tay texture của ứng dụng: mỗi phím một thao tác (tạo, cập nhật, huỷ, bản blocking, ảnh từ luồng nền); in sự kiện `TextureStatus` và `gpu_bytes_held`. Bảng kỳ vọng ở đầu tệp. Cần màn hình; CI chỉ biên dịch. |
| `image_window` | `cargo run -p pavo-engine --example image_window` | Kiểm tay `Primitive::Image` ở cửa sổ: một texture vẽ bốn cách (`Linear`, `Nearest`, vùng nguồn, opacity); `U` cập nhật, `D` huỷ, `C` tạo lại. Bảng kỳ vọng ở đầu tệp. Cần màn hình; CI chỉ biên dịch. |
| `map_quads` | `cargo run --release -p pavo-engine --example map_quads` | Bản đồ 100.000 lô bằng nhóm tứ giác: kéo để dịch, lăn chuột để phóng, nhấn phải để xoay, nhấn trái một lô để tô. Cùng mã chạy trên web (`index.html` cạnh tệp). Cần màn hình; CI chỉ biên dịch. |
| `web_map_3d` | `cargo run --release -p pavo-engine --example web_map_3d -- [--lots 2000]` | Bản đồ mà mỗi lô là một ngôi nhà 3D: kéo để dịch, lăn chuột để phóng, giữ chuột phải để xoay, bấm để chọn, nhãn 2D đè lên cảnh. Cùng mã chạy trên web, nhận JSON của trang như `web_map`. `-- --check --software` chạy bằng kịch bản chuột, không cần màn hình. |
| `screenshot` | `cargo run -p pavo-engine --example screenshot -- ra.png --software` | Cảnh mẫu ra PNG, không cần cửa sổ. |
| `text_align` | `cargo run -p pavo-engine --example text_align -- ra.png --software` | Năm giá trị canh lề, có dòng xuống dòng và con trỏ ở dòng trống, ra PNG; `--scale 1.5` đổi tỷ lệ. Không cần cửa sổ. |
| `viewport` | `cargo run -p pavo-engine --example viewport` | Viewport nhúng có animation riêng; `-- --png ra.png` ghi một khung. |
| `frame_report` | `cargo run --release -p pavo-engine --example frame_report -- [overhead\|copy\|window\|gradient\|shadow\|viewports\|path\|path-gpu\|path-large] [--msaa off\|x4\|auto]` | Profiler khung: chi phí từng `ProfileLevel` trên lưới terminal 12.000 ô (offscreen), chi phí chép cả khung (1080p, 4K), `FrameReport` của cửa sổ thật (`window`, cần màn hình; CI chỉ biên dịch), thời gian GPU và CPU của cảnh gradient (`gradient`) và bóng (`shadow`), thời gian mỗi khung của cảnh UI có 0, 4, 15 viewport (`viewports`), hoặc số đo path của path (`path`: cache trúng, trượt cache, nhiều path mới cùng khung), hoặc thời gian GPU (`GpuTimings`) của các cảnh path trên GPU thật. `--msaa` (chỉ `path`, `path-gpu`; mặc định `off`) chọn số mẫu. Số đo: `docs/research/r0-profile.md`. |

Còn có `window`, `rects`, `input`, `frames` và các ví dụ đo đạc (`benchmark`, `soak`, `startup`, `tail_spikes`, `text_bench`, ...): xem phần `//!` đầu mỗi tệp trong `crates/pavo-engine/examples/`.
