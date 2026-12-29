//! Cửa sổ và vòng lặp sự kiện. Event-driven: chỉ vẽ khi có `RedrawRequested`.

mod accessibility;
mod alarm;
#[cfg(target_os = "android")]
pub mod android;
mod background;
mod clipboard;
#[cfg(any(windows, test))]
mod clipboard_image;
#[cfg(any(windows, test))]
mod dib;
mod dispatch;
mod events;
#[cfg(feature = "file-dialog")]
mod file_dialog;
mod file_drop;
mod gpu_slot;
mod host;
mod input;
mod maintenance;
mod material;
mod menu;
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

/// Mở cửa sổ và chạy vòng lặp tới khi `App` gọi `exit` hoặc cửa sổ đóng.
///
/// Trên `wasm32` trả `Error::EventLoop` ngay: trình duyệt không cho chặn luồng (ADR 0018 QĐ-12). Trang web dùng
/// `run_on_canvas` (chỉ có trên `wasm32`). Trên Android cũng trả `Error::EventLoop` ngay: vòng lặp ở đó cần
/// `AndroidApp`, dùng `platform::android::run`.
///
/// Trả `Error::Unsupported` nếu `config.msaa` là `Msaa::X4` mà adapter không vẽ được 4 mẫu ở định dạng của bề mặt cửa sổ
/// (xem [`WindowConfig::with_msaa`]). GPU lỗi lúc tạo bộ vẽ: `Error::Budget` nếu hết bộ nhớ GPU, `Error::DeviceLost` nếu
/// mất thiết bị, còn lại `Error::Device`.
///
/// Trả `Error::InvalidSize` ngay nếu `config.size` hoặc `config.min_size` có cạnh âm hoặc không hữu hạn, hoặc `config.icon` không
/// vuông hay có cạnh ngoài khoảng 16 đến 256 pixel. Trả `Error::Window` ngay nếu `config.app_id` sai quy tắc (xem [`WindowConfig::with_app_id`]).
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
