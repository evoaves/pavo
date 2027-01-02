//! The window and the event loop. Event-driven: it draws only when there is a `RedrawRequested`.

mod accessibility;
mod alarm;
#[cfg(target_os = "android")]
pub mod android;
mod background;
// D-Bus của khay, hộp thoại chọn tệp cũng dùng.
#[cfg(all(target_os = "linux", any(feature = "tray", feature = "file-dialog")))]
#[cfg_attr(not(feature = "tray"), allow(dead_code))] // Không có khay thì hộp thoại chỉ dùng một phần.
#[path = "tray/linux/bus.rs"]
mod bus;
mod clipboard;
#[cfg(any(windows, target_os = "macos", test))]
mod clipboard_image;
#[cfg(target_os = "linux")]
mod clipboard_linux;
#[cfg(any(windows, test))]
mod clipboard_windows;
#[cfg(any(windows, target_os = "macos", test))]
mod dib;
mod dispatch;
mod events;
#[cfg(feature = "file-dialog")]
mod file_dialog;
mod file_drop;
mod gpu_slot;
mod host;
mod input;
#[cfg(feature = "single-instance")]
pub mod instance;
mod maintenance;
mod material;
mod menu;
#[cfg(feature = "notifications")]
pub mod notification;
#[cfg(feature = "open-file")]
mod open_file;
mod opening;
#[cfg(any(test, target_arch = "wasm32"))]
mod page;
mod pinch;
mod release;
mod runner;
mod safe_area;
mod suspend;
mod teardown;
mod theme;
mod touch;
#[cfg(feature = "tray")]
pub mod tray;
#[cfg(target_arch = "wasm32")]
mod web;
mod window_frame;
#[cfg(test)]
#[cfg(any(windows, target_os = "linux"))]
mod window_loss_tests;
mod window_options;
#[cfg(test)]
#[cfg(any(windows, target_os = "linux"))]
mod window_redraw_tests;
#[cfg(all(target_os = "linux", any(feature = "tray", feature = "file-dialog")))]
#[cfg_attr(not(feature = "tray"), allow(dead_code))] // Không có khay thì hộp thoại chỉ dùng một phần.
#[path = "tray/linux/wire.rs"]
mod wire;

use std::sync::{Arc, Mutex};

use winit::dpi::PhysicalSize;
use winit::event_loop::{ControlFlow, EventLoop, EventLoopBuilder, EventLoopProxy};
use winit::window::Window;

use crate::error::Error;
use crate::geometry::Size;
use crate::runtime::scheduler::Waker;
use crate::text::TextSystem;

use self::menu::MenuQueue;
use self::runner::Runner;

#[cfg(target_arch = "wasm32")]
pub use self::web::{run_on_canvas, stop_on_canvas};
pub use crate::runtime::context::Context;
pub use crate::runtime::event::{App, PlatformEvent, RedrawMode, WindowConfig};
pub use crate::runtime::window::{SystemTheme, WindowCommand, WindowFrame, WindowMaterial};

/// IME khi mở cửa sổ: bật (giữ hành vi từ trước `Context::set_ime_allowed`).
const DEFAULT_IME_ALLOWED: bool = true;

/// Hệ điều hành di động: cửa sổ phủ màn hình.
const MOBILE: bool = cfg!(any(target_os = "android", target_os = "ios"));

/// Android huỷ cửa sổ gốc ngay sau `suspended`, nên mọi bề mặt phải được thả trước khi callback đó trả về (hợp đồng của
/// winit). iOS giữ nguyên cửa sổ: chỉ ngừng vẽ.
const SUSPEND_DROPS_SURFACE: bool = cfg!(target_os = "android");

/// Focus khi chưa nhận `WindowEvent::Focused` nào: coi là có (ADR 0016 QĐ-8), dùng cho cổng clipboard.
const DEFAULT_FOCUSED: bool = true;

/// Áp lệnh `set_ime_allowed`: trả `Some(giá trị mới)` chỉ khi khác giá trị hiện tại (và ghi nhận nó),
/// `None` nếu không có lệnh hoặc không đổi, để không gọi winit thừa.
fn ime_change(current: &mut bool, requested: Option<bool>) -> Option<bool> {
    let allowed = requested.filter(|allowed| allowed != current)?;
    *current = allowed;
    Some(allowed)
}

/// Đổi kích thước vật lý sang dp.
fn physical_to_logical(physical: PhysicalSize<u32>, scale_factor: f64) -> Size {
    Size::new(
        (f64::from(physical.width) / scale_factor) as f32,
        (f64::from(physical.height) / scale_factor) as f32,
    )
}

/// Thông điệp của `run` trên Android.
const ANDROID_NEEDS_APP: &str =
    "platform::run cannot start on Android: call platform::android::run with the AndroidApp";

/// Vì sao `run` không mở được cửa sổ trên đích này, nếu không mở được. Nhận `bool` để test được trên máy host.
fn run_refusal(web: bool, android: bool) -> Option<&'static str> {
    if web {
        Some(crate::error::WEB_UNSUPPORTED)
    } else {
        android.then_some(ANDROID_NEEDS_APP)
    }
}

/// Opens a window and runs the loop until the `App` calls `exit` or the window closes.
///
/// On `wasm32` it returns `Error::EventLoop` at once: the browser does not allow blocking the thread (ADR 0018,
/// decision 12). A web page uses `run_on_canvas` (only on `wasm32`). On Android it also returns `Error::EventLoop` at
/// once: the loop there needs an `AndroidApp`, use `platform::android::run`.
///
/// Returns `Error::Unsupported` if `config.msaa` is `Msaa::X4` and the adapter cannot draw 4 samples in the format of
/// the window surface (see [`WindowConfig::with_msaa`]). A GPU error while the renderer is created: `Error::Budget` if
/// GPU memory runs out, `Error::DeviceLost` if the device is lost, otherwise `Error::Device`.
///
/// Returns `Error::InvalidSize` at once if `config.size` or `config.min_size` has a side that is negative or not
/// finite, or if `config.icon` is not square or has a side outside the range 16 to 256 pixels. Returns `Error::Window`
/// at once if `config.app_id` breaks the rules (see [`WindowConfig::with_app_id`]).
pub fn run(config: WindowConfig, app: impl App) -> Result<(), Error> {
    // `cfg!` (không phải `#[cfg]`): phần dưới vẫn được biên dịch trên wasm32 và Android nên không sinh cảnh báo mã
    // chết. Trên Android, `EventLoop::new()` của winit panic khi thiếu `AndroidApp`.
    if let Some(why) = run_refusal(cfg!(target_arch = "wasm32"), cfg!(target_os = "android")) {
        return Err(Error::EventLoop(why.into()));
    }
    run_on(EventLoop::builder(), config, app)
}

/// Phần chung của `run` và `android::run`: dựng vòng lặp winit từ `builder` rồi chạy `app` trên đó.
fn run_on(
    #[cfg_attr(not(windows), allow(unused_mut))] mut builder: EventLoopBuilder<()>,
    config: WindowConfig,
    app: impl App,
) -> Result<(), Error> {
    config.check()?;
    let menu = MenuQueue::default();
    // Menu hệ thống của Windows phải mở ngoài handler sự kiện, nếu không hẹn giờ đứng.
    #[cfg(windows)]
    menu.hook(&mut builder);
    let event_loop = builder
        .build()
        .map_err(|e| Error::EventLoop(e.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let text = TextSystem::new()?;
    let mut runner = Runner::new(&event_loop, Window::default_attributes(), config, app, text)?;
    // Hàng chờ đã gắn móc ở trên thay cho hàng chờ chưa nối của `Runner::new`.
    if cfg!(windows) {
        menu.connect(Box::new(WinitWaker(Mutex::new(event_loop.create_proxy()))));
    }
    runner.menu = menu;
    let result = event_loop
        .run_app(&mut runner)
        .map_err(|e| Error::EventLoop(e.to_string()));
    runner.proxy.close();
    result?;
    runner.error.map_or(Ok(()), Err)
}

/// Đánh thức vòng lặp winit. Bọc `Mutex` để `Send + Sync` không phụ thuộc nền tảng.
struct WinitWaker(Mutex<EventLoopProxy<()>>);

impl Waker for WinitWaker {
    fn wake(&self) -> bool {
        self.0
            .lock()
            .map(|proxy| proxy.send_event(()).is_ok())
            .unwrap_or(false)
    }
}

/// Cho `Opening`: việc bất đồng bộ có tiến triển thì vòng lặp nhận một `user_event`. Vòng lặp đã đóng thì bỏ qua.
impl std::task::Wake for WinitWaker {
    fn wake(self: Arc<Self>) {
        Waker::wake(&*self);
    }
}

#[cfg(test)]
mod tests;
