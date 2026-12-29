//! Test của cửa sổ và vòng lặp sự kiện: phần dùng chung và các lệnh của `Context`. Vòng lặp mô phỏng nằm ở các tệp con.

mod clipboard;
mod frame_ids;
mod frames;
mod text_input;
mod timers;

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use super::dispatch::{
    Reveal, deliver_to_app, dispatch_follow_ups, dispatch_in_order, dispatch_start, drag_release,
    finish_turn, reveal_after,
};
use super::events::{control_flow, ime_commit_event, ime_event, map_ime, window_resized};
use super::host::{MessageHost, serve_message};
use super::safe_area::SafeArea;
use super::teardown::{Opened, StopHost, opened, serve_stop};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use super::touch::TOUCH_IS_POINTER;
use super::window_frame::tests::{FakeWindow, ICONIC, windows_custom};
use super::window_frame::{FrameState, has_area};
use super::*;
use crate::display_list::DisplayList;
use crate::geometry::{Color, EdgeInsets, Point};
use crate::memory::{MemoryLedger, MemoryPressure};
use crate::profile::FrameAttemptOutcome;
use crate::resource::{ResourceBudget, ResourceStats};
use crate::runtime::clipboard::ClipboardBackend;
use crate::runtime::frame::FrameOutcome;
use crate::runtime::input::{
    ButtonState, Key, Modifiers, NamedKey, PhysicalKey, PointerButton, TextDedup,
};
use crate::runtime::loop_state::{Commands, HiddenSync, LoopState, Outcome, fire_due, settle};
use crate::runtime::resources::tests::CpuTextures;
use crate::runtime::resources::texture_turn;
use crate::runtime::scheduler::{Proxy, TimerId, TimerKind, Timers};
use crate::time::{Clock, Instant};
use winit::event::Ime;

/// `run` từ chối web (chưa hỗ trợ) và Android (vòng lặp cần `AndroidApp`, đi qua `platform::android::run`).
#[test]
fn run_refuses_the_targets_it_cannot_start_on() {
    assert_eq!(run_refusal(false, false), None);
    assert_eq!(
        run_refusal(true, false),
        Some(crate::error::WEB_UNSUPPORTED)
    );
    assert_eq!(run_refusal(false, true), Some(ANDROID_NEEDS_APP));
}

/// Khoá lời hứa "desktop không đổi": công tắc của đường di động phải tắt ngoài Android và iOS. Riêng chạm thành con trỏ
/// cũng bật trên Windows.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[test]
fn the_desktop_keeps_the_mobile_switches_off() {
    // So cả mảng để thông báo lỗi chỉ ra công tắc nào bật (và tránh lint `assertions_on_constants`).
    assert_eq!(
        [TOUCH_IS_POINTER, MOBILE, SUSPEND_DROPS_SURFACE],
        [cfg!(windows), false, false]
    );
}

struct NoWaker;
impl Waker for NoWaker {
    fn wake(&self) -> bool {
        true
    }
}

fn noisy_input(count: usize) -> Vec<PlatformEvent> {
    (0..count)
        .map(|i| match i % 5 {
            0 => PlatformEvent::PointerMoved {
                position: Point::new(i as f32, 1.0),
            },
            1 => PlatformEvent::PointerButton {
                button: PointerButton::Primary,
                state: ButtonState::Pressed,
                position: Point::default(),
            },
            2 => PlatformEvent::key(
                Key::Named(NamedKey::Tab),
                ButtonState::Pressed,
                false,
                Modifiers::default(),
            ),
            3 => PlatformEvent::TextInput("ữ".into()),
            _ => PlatformEvent::FocusChanged(i % 2 == 0),
        })
        .collect()
}

/// Ứng dụng không bao giờ yêu cầu vẽ.
struct Idle;
impl App for Idle {
    fn event(&mut self, _event: PlatformEvent, _ctx: &mut Context) {}
}

struct NoWake;
impl Waker for NoWake {
    fn wake(&self) -> bool {
        true
    }
}

#[test]
fn set_ime_cursor_area_validates_and_records_the_last_call() {
    use crate::geometry::Rect;
    let mut text = TextSystem::deterministic();
    let mut memory = MemoryLedger::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWake);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    let ok = Rect::new(Point::new(5.0, 6.0), Size::new(0.0, 18.0)); // caret rộng 0
    assert!(ctx.set_ime_cursor_area(ok).is_ok());
    for bad in [
        Rect::new(Point::new(f32::NAN, 0.0), Size::new(1.0, 1.0)),
        Rect::new(Point::new(0.0, f32::INFINITY), Size::new(1.0, 1.0)),
        Rect::new(Point::new(0.0, 0.0), Size::new(-1.0, 1.0)),
        Rect::new(Point::new(0.0, 0.0), Size::new(1.0, f32::NAN)),
    ] {
        assert!(
            matches!(ctx.set_ime_cursor_area(bad), Err(Error::InvalidSize(_))),
            "{bad:?}"
        );
    }
    // Lỗi không xoá vùng hợp lệ đã đặt.
    assert_eq!(ctx.into_commands().ime_area, Some(ok));
}

#[test]
fn set_title_last_call_wins_and_is_sanitized() {
    let mut text = TextSystem::deterministic();
    let mut memory = MemoryLedger::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWake);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    ctx.set_title("đầu tiên");
    ctx.set_title(String::from("cuối\x1b[0m\ncùng"));
    assert_eq!(
        ctx.into_commands().title.as_deref(),
        Some("cuối[0mcùng"),
        "lần gọi cuối thắng và đã được lọc"
    );
    // Không gọi thì không có lệnh.
    let ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    assert_eq!(ctx.into_commands().title, None);
}

#[test]
fn window_command_records_the_last_call_and_is_absent_by_default() {
    let mut text = TextSystem::deterministic();
    let mut memory = MemoryLedger::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWake);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    assert_eq!(ctx.commands.window, None, "không gọi: không có lệnh");
    ctx.window_command(WindowCommand::Minimize);
    ctx.window_command(WindowCommand::show_menu(Point::new(3.0, 4.0)));
    assert_eq!(
        ctx.into_commands().window,
        Some(WindowCommand::ShowMenu {
            position: Point::new(3.0, 4.0)
        }),
        "lần cuối thắng"
    );
}

#[test]
fn set_title_commands_apply_only_on_change() {
    use crate::runtime::title::apply_title;
    let mut text = TextSystem::deterministic();
    let mut memory = MemoryLedger::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWake);
    let mut last = Some("Pavo".to_string());
    let mut applied = Vec::new();
    for title in ["Pavo", "Tiếng Việt", "Tiếng Việt", "Pavo"] {
        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
        ctx.set_title(title);
        let mut commands = ctx.into_commands();
        apply_title(&mut last, commands.title.take(), |t| {
            applied.push(t.to_string());
        });
    }
    assert_eq!(applied, ["Tiếng Việt", "Pavo"]);
}

#[test]
fn set_ime_allowed_records_the_last_call_and_is_absent_by_default() {
    let mut text = TextSystem::deterministic();
    let mut memory = MemoryLedger::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWake);
    let ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    assert_eq!(
        ctx.into_commands().ime_allowed,
        None,
        "không gọi: không có lệnh"
    );

    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    ctx.set_ime_allowed(false);
    assert_eq!(ctx.commands.ime_allowed, Some(false));
    ctx.set_ime_allowed(true);
    ctx.set_ime_allowed(false);
    ctx.set_ime_allowed(true);
    assert_eq!(
        ctx.into_commands().ime_allowed,
        Some(true),
        "lần cuối thắng"
    );
}

#[test]
fn ime_allowed_is_applied_only_when_the_value_changes() {
    const { assert!(DEFAULT_IME_ALLOWED, "mặc định giữ IME bật") };
    let mut current = DEFAULT_IME_ALLOWED;
    assert_eq!(ime_change(&mut current, None), None, "không gọi: không đổi");
    assert_eq!(ime_change(&mut current, Some(true)), None, "trùng mặc định");
    assert_eq!(ime_change(&mut current, Some(false)), Some(false));
    assert!(!current);
    assert_eq!(ime_change(&mut current, Some(false)), None, "đã tắt rồi");
    assert_eq!(ime_change(&mut current, None), None);
    assert_eq!(ime_change(&mut current, Some(true)), Some(true));
    assert!(current);
}

#[test]
fn physical_to_logical_divides_by_scale() {
    let size = physical_to_logical(PhysicalSize::new(1500, 750), 1.5);
    assert_eq!(size, Size::new(1000.0, 500.0));
}

#[test]
fn minimized_is_zero_logical() {
    let size = physical_to_logical(PhysicalSize::new(0, 0), 2.0);
    assert_eq!(size, Size::new(0.0, 0.0));
}

#[test]
fn set_budget_is_recorded_as_a_command_and_stats_are_readable() {
    let mut text = match TextSystem::new() {
        Ok(text) => text,
        Err(_) => return,
    };
    let mut memory = MemoryLedger::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWaker);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    assert_eq!(ctx.resource_stats(), ResourceStats::default());
    let budget = ResourceBudget {
        max_gpu_bytes: 123,
        max_cpu_bytes: 456,
    };
    ctx.set_budget(ResourceBudget::default());
    ctx.set_budget(budget);
    assert_eq!(
        ctx.into_commands().budget,
        Some(budget),
        "lần gọi cuối thắng"
    );
}
