//! Callback của winit ([`ApplicationHandler`]) và việc đổi sự kiện của winit, kể cả IME, sang `PlatformEvent`.

use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{Ime, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowId};

use crate::geometry::Size;
use crate::runtime::event::{App, PlatformEvent, sanitize_preedit_cursor};
use crate::runtime::input::TextDedup;
use crate::runtime::loop_state::LoopState;
use crate::runtime::resources::texture_turn;
use crate::time::{Clock, Instant, SystemClock};

use super::dispatch::dispatch_in_order;
use super::host::serve_message;
#[cfg(target_arch = "wasm32")]
use super::page;
use super::runner::Runner;
use super::teardown::serve_turn;
use super::touch::{TOUCH_IS_POINTER, TOUCH_LOST_SILENTLY};
use super::window_frame::{FrameState, FrameWindow, has_area};
use super::{SUSPEND_DROPS_SURFACE, input, physical_to_logical, suspend, theme};

/// Cỡ vùng client của `window` (dp), để dò dải mép dưới con trỏ (không có khi thu nhỏ). Cỡ để vẽ hoặc báo ứng dụng thì
/// dùng `FrameState::physical_size`.
fn client_size(window: &Window) -> Size {
    physical_to_logical(window.inner_size(), window.scale_factor())
}

/// Ghi nhận `WindowEvent::Resized(reported)`: thu nhỏ hay không vào `loop_state`, phóng to hay không vào `frame`. Trả cỡ
/// vật lý phải dùng thay cho `reported`, và `MaximizedChanged` phải phát trước `Resized` (nếu có).
pub(super) fn window_resized(
    frame: &mut FrameState,
    loop_state: &mut LoopState,
    window: &impl FrameWindow,
    reported: PhysicalSize<u32>,
    now: Instant,
) -> (PhysicalSize<u32>, Option<PlatformEvent>) {
    let (physical, maximized) = frame.resized(window, reported);
    loop_state.set_minimized(!has_area(physical), now);
    loop_state.set_window_size((physical.width, physical.height));
    (physical, maximized)
}

/// Mốc sớm hơn trong hai mốc, bỏ qua mốc không có.
pub(super) fn earliest(a: Option<Instant>, b: Option<Instant>) -> Option<Instant> {
    a.into_iter().chain(b).min()
}

/// Điều khiển vòng lặp khi rảnh: ngủ tới hẹn kế tiếp, hoặc ngủ hẳn nếu không có hẹn.
pub(super) fn control_flow(next_deadline: Option<Instant>) -> ControlFlow {
    next_deadline.map_or(ControlFlow::Wait, ControlFlow::WaitUntil)
}

impl<A: App> ApplicationHandler for Runner<A> {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            suspend::resume(&mut self.host(event_loop));
            return;
        }
        // Web: đang chờ bộ vẽ đầu tiên, `user_event` đi tiếp.
        if self.opening.is_some() {
            self.restart_opening(SystemClock.now());
            return;
        }
        if cfg!(target_arch = "wasm32") {
            self.open(event_loop);
        } else {
            let created = self.create(event_loop);
            self.start(event_loop, created);
        }
    }

    /// Chỉ di động (và web) phát sự kiện này; desktop thì không bao giờ.
    fn suspended(&mut self, event_loop: &ActiveEventLoop) {
        suspend::suspend(&mut self.host(event_loop), SUSPEND_DROPS_SURFACE);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, _event: ()) {
        serve_message(&mut self.host(event_loop));
    }

    fn new_events(&mut self, event_loop: &ActiveEventLoop, _cause: StartCause) {
        self.fire_due_timers(event_loop);
        self.maintain(event_loop.exiting());
        // Cửa sổ vừa ẩn đủ `HIDDEN_LONG` (vòng lặp thức dậy ở mốc `hidden_wakeup`): áp `Hidden`.
        self.update_pressure(event_loop, SystemClock.now());
        // Một thông điệp của lượt này có thể mở vòng lặp riêng của Windows.
        self.arm_alarm(event_loop.exiting());
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // Bộ vẽ đầu tiên (web) quá hạn chờ thì không có `user_event` nào: hỏi lại ở lượt thức này.
        self.poll_opening(event_loop);
        #[cfg(target_arch = "wasm32")]
        self.watch_canvas();
        if let Some(event) = self.files.flush() {
            self.dispatch(event_loop, event);
        }
        // Trước lượt phát texture bên dưới: texture ứng dụng tạo khi nhận `GpuRestored` được báo ngay trong lượt này.
        serve_turn(&mut self.host(event_loop));
        // Trước mốc ngủ bên dưới: ứng dụng có thể hẹn giờ khi nhận `SafeAreaChanged`.
        self.announce_safe_area(event_loop);
        // Mốc "ẩn lâu" có thể đã qua GIỮA `new_events` và lúc này (app xử lý lâu): áp `Hidden` ngay
        // trước khi ngủ, không để "quá hạn mà chưa áp" đi kèm "không có lịch thức". Đọc hẹn giờ SAU
        // bước này vì app có thể hẹn giờ khi nhận `MemoryPressure`.
        let hidden = self.update_pressure(event_loop, SystemClock.now());
        // SAU `MemoryPressure`: ứng dụng có thể tạo texture khi nhận nó. Báo cáo sinh trong lượt này chờ lượt sau, nên vòng
        // lặp thức lại ngay thay vì phát tiếp ở đây: sự kiện của hệ điều hành không bị chặn (E4, G-5).
        let again = !event_loop.exiting()
            && texture_turn(
                self,
                |runner| Some(runner.renderer_mut()?.texture_turns()),
                |runner, event| runner.dispatch_event(event_loop, event),
            );
        let next = earliest(self.timers.next_deadline(), hidden);
        let next = earliest(next, self.next_gpu_attempt());
        let next = earliest(next, self.opening_deadline());
        #[cfg(target_arch = "wasm32")]
        let next = earliest(next, self.detach.deadline());
        let next = earliest(next, self.loop_state.held_until());
        let next = earliest(next, self.maintenance_deadline(event_loop.exiting()));
        let next = earliest(next, self.retry_deadline(event_loop.exiting()));
        event_loop.set_control_flow(control_flow(if again {
            Some(SystemClock.now())
        } else {
            next
        }));
        // Cửa sổ mà `Raise` mở lại có thể vừa mở xong trong lượt này (macOS: báo bằng `Occluded`, không tới ứng dụng).
        if let Some(gfx) = &self.state {
            self.frame.finish_raise(&*gfx.window, SystemClock.now());
        }
        // Từ đây winit tự ngủ tới hẹn; `new_events` đặt lại chuông trước khi có thông điệp nào được chuyển.
        self.alarm.set(None);
    }

    /// Web: `run_on_canvas` đã trả về từ lâu, nên `Proxy` được đóng ở đây, trước khi winit thả `self`: huỷ device làm callback
    /// "mất device" chạy, và `App::drop` có thể gọi vào trang. Native đóng nó ở `run_on`.
    #[cfg(target_arch = "wasm32")]
    fn exiting(&mut self, _event_loop: &ActiveEventLoop) {
        self.proxy.close();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        // Trước mọi lối bỏ sự kiện: lần cuộn bị bỏ (vd. GPU chưa sẵn sàng) cũng phải lấy lượt của nó.
        #[cfg(target_arch = "wasm32")]
        let wheel = match (&event, &self.wheel) {
            (WindowEvent::MouseWheel { .. }, Some(wheel)) => wheel.next(),
            _ => page::Wheel::default(),
        };
        let files = self.files.window_event(&event);
        if dispatch_in_order(files, |event| self.dispatch_event(event_loop, event)) {
            return;
        }
        let Some(gfx) = self.state.as_mut() else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => self.dispatch(event_loop, PlatformEvent::CloseRequested),
            WindowEvent::Resized(reported) => {
                let now = SystemClock.now();
                let was_hidden = self.loop_state.is_hidden();
                let (physical, maximized) = window_resized(
                    &mut self.frame,
                    &mut self.loop_state,
                    &*gfx.window,
                    reported,
                    now,
                );
                #[cfg(target_arch = "wasm32")]
                self.detach.resized(has_area(physical), now);
                if let Some(renderer) = gfx.gpu.renderer_mut() {
                    renderer.resize(physical.width, physical.height);
                }
                let scale = gfx.window.scale_factor();
                let size = physical_to_logical(physical, scale);
                let scale_factor = scale as f32;
                if was_hidden && !self.loop_state.is_hidden() {
                    self.nudge_gpu();
                }
                self.read_safe_area(scale);
                self.update_pressure(event_loop, now);
                // `exit` ở `MemoryPressure` vừa phát thì không phát `Resized`; ở `MaximizedChanged` cũng vậy.
                if !event_loop.exiting() {
                    let resized = PlatformEvent::Resized { size, scale_factor };
                    let events = maximized.into_iter().chain([resized]);
                    dispatch_in_order(events, |event| self.dispatch_event(event_loop, event));
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                let physical = self.frame.physical_size(&*gfx.window);
                let size = physical_to_logical(physical, scale_factor);
                self.read_safe_area(scale_factor);
                self.dispatch(
                    event_loop,
                    PlatformEvent::Resized {
                        size,
                        scale_factor: scale_factor as f32,
                    },
                );
            }
            // Không có bề mặt để vẽ, hay ứng dụng đã ẩn cửa sổ; lúc trở lại engine luôn xin một khung.
            WindowEvent::RedrawRequested
                if self.loop_state.is_suspended() || self.loop_state.is_withdrawn() => {}
            WindowEvent::RedrawRequested => {
                // GPU đang mất thì không có khung nào để vẽ. Web: trình duyệt chưa trả lời hai khung trước thì khung này chờ
                // (`serve_gpu` xin lại nó).
                let redraw = gfx.gpu.renderer_mut().and_then(|renderer| {
                    renderer
                        .takes_frame()
                        .then_some(PlatformEvent::RedrawRequested)
                });
                let events = self
                    .frame
                    .before_redraw(&*gfx.window)
                    .into_iter()
                    .chain(redraw);
                dispatch_in_order(events, |event| self.dispatch_event(event_loop, event));
            }
            WindowEvent::Occluded(occluded) => {
                let now = SystemClock.now();
                let was_hidden = self.loop_state.is_hidden();
                let resume = self.loop_state.set_occluded(occluded, now);
                if let Some(renderer) = gfx.gpu.renderer()
                    && (resume || (!occluded && renderer.has_deferred_paths()))
                {
                    gfx.window.request_redraw();
                }
                if was_hidden && !self.loop_state.is_hidden() {
                    self.nudge_gpu();
                }
                self.update_pressure(event_loop, now);
            }
            WindowEvent::CursorMoved { position, .. } => {
                if self.frame.is_drag_echo(position) {
                    return;
                }
                self.pointer = input::physical_to_dp(position, gfx.window.scale_factor());
                let reaction = self
                    .frame
                    .pointer_moved(self.pointer, || client_size(&gfx.window));
                self.react(event_loop, reaction);
            }
            WindowEvent::CursorLeft { .. } => {
                let reaction = self.frame.pointer_left();
                self.react(event_loop, reaction);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (button, state) = (input::map_button(button), input::map_state(state));
                let position = self.pointer;
                let size = || client_size(&gfx.window);
                let (reaction, deliver) =
                    self.frame
                        .button(&*gfx.window, button, state, position, size);
                if !self.react(event_loop, reaction) && deliver {
                    let event = PlatformEvent::PointerButton {
                        button,
                        state,
                        position,
                    };
                    self.dispatch(event_loop, event);
                }
            }
            WindowEvent::Touch(touch) if TOUCH_IS_POINTER => {
                let scale = gfx.window.scale_factor();
                // Không đụng `self.pointer`: đó là chỗ của con trỏ chuột. Trên Windows chuột không nhúc nhích khi chạm, và
                // winit không báo lại vị trí của nó, nên bấm chuột ngay sau khi chạm sẽ rơi vào chỗ vừa chạm.
                let events = self
                    .touch
                    .touched(touch.phase, touch.id, touch.location, scale);
                dispatch_in_order(events, |event| self.dispatch_event(event_loop, event));
            }
            WindowEvent::MouseWheel { .. } if self.frame.is_on_edge() => {}
            WindowEvent::MouseWheel { delta, .. } => {
                let delta = input::map_scroll(delta, gfx.window.scale_factor());
                #[cfg(target_arch = "wasm32")]
                {
                    self.pointer = page::wheel_position(self.pointer, wheel.at);
                    if wheel.ctrl
                        && let Some(events) = self.touch.ctrl_wheel(delta, self.pointer)
                    {
                        dispatch_in_order(events, |event| self.dispatch_event(event_loop, event));
                        return;
                    }
                }
                let event = PlatformEvent::Scroll {
                    delta,
                    position: self.pointer,
                };
                self.dispatch(event_loop, event);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = input::map_modifiers(modifiers.state());
                let modifiers = self.modifiers;
                self.dispatch(event_loop, PlatformEvent::ModifiersChanged(modifiers));
            }
            WindowEvent::Focused(focused) => {
                // Cập nhật trước khi phát: lệnh clipboard trong chính `FocusChanged` thấy trạng thái mới.
                self.focused = focused;
                self.frame.focused(&*gfx.window, focused);
                // Chỉ lúc MẤT focus: trên Windows lần nhấn giả có thể tới trước `Focused(true)`.
                if !focused {
                    self.held_keys.clear();
                } else {
                    self.nudge_gpu();
                }
                let events = self.touch.focus_changed(focused, TOUCH_LOST_SILENTLY);
                dispatch_in_order(events, |event| self.dispatch_event(event_loop, event));
            }
            WindowEvent::ThemeChanged(theme) => {
                if let Some(event) = theme::changed(&mut self.system_theme, theme) {
                    self.dispatch(event_loop, event);
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic,
                ..
            } => {
                let key_input = input::KeyInput {
                    state: event.state,
                    logical_key: &event.logical_key,
                    physical_key: event.physical_key,
                    text: event.text.as_deref(),
                    repeat: event.repeat,
                    is_synthetic,
                };
                // Trước `keyboard_events`: phím bị nuốt vẫn mở menu.
                let cancelled =
                    self.touch
                        .before_key(&key_input, self.modifiers, TOUCH_LOST_SILENTLY);
                if dispatch_in_order(cancelled, |event| self.dispatch_event(event_loop, event)) {
                    return;
                }
                let Some((key_event, text)) = input::keyboard_events(
                    key_input,
                    self.modifiers,
                    &mut self.text_dedup,
                    &mut self.held_keys,
                ) else {
                    return;
                };
                // `exit` ở `Key` (hoặc ở phản hồi `ClipboardText` của nó) thì không phát `TextInput`.
                let events = std::iter::once(key_event).chain(text);
                dispatch_in_order(events, |event| self.dispatch_event(event_loop, event));
            }
            WindowEvent::Ime(ime) => {
                if let Some(event) = ime_event(ime, &mut self.text_dedup, &mut self.held_keys) {
                    self.dispatch(event_loop, event);
                }
            }
            _ => {}
        }
        // Ứng dụng có thể vừa hẹn giờ, và trong vòng lặp riêng của Windows không có `about_to_wait` để thấy hẹn đó.
        self.arm_alarm(event_loop.exiting());
    }
}

/// Một `WindowEvent::Ime` sang sự kiện gửi ứng dụng (commit qua `TextDedup`, còn lại qua `map_ime`). Trong lúc
/// IME soạn chữ, winit trên X11 không báo lần nhả phím, nên soạn hay commit thì quên các phím giữ từ trước:
/// nếu không, lần nhấn kế tiếp của phím đó sẽ bị nuốt.
pub(super) fn ime_event(
    ime: Ime,
    dedup: &mut TextDedup,
    held: &mut input::HeldKeys,
) -> Option<PlatformEvent> {
    if matches!(ime, Ime::Preedit(..) | Ime::Commit(_)) {
        held.clear();
    }
    match ime {
        Ime::Commit(text) => ime_commit_event(dedup, text),
        ime => map_ime(ime),
    }
}

/// `Ime::Commit(text)` sang `TextInput` độc lập (không `Key` nào báo trước nó), qua `TextDedup`:
/// `None` nếu đúng chuỗi đó vừa tới từ `KeyEvent.text` (khi đó nó đã tới dưới dạng chữ của phím).
pub(super) fn ime_commit_event(dedup: &mut TextDedup, text: String) -> Option<PlatformEvent> {
    dedup.accept_ime(text).map(PlatformEvent::TextInput)
}

/// Đổi sự kiện IME của winit sang `PlatformEvent`. `Commit` trả `None`: nó đi qua `TextDedup`
/// để không trùng với `KeyEvent.text` (xem `ime_commit_event`).
pub(super) fn map_ime(ime: Ime) -> Option<PlatformEvent> {
    match ime {
        Ime::Enabled => Some(PlatformEvent::ImeEnabled),
        Ime::Disabled => Some(PlatformEvent::ImeDisabled),
        Ime::Preedit(text, cursor) => {
            let cursor = sanitize_preedit_cursor(&text, cursor);
            Some(PlatformEvent::ImePreedit { text, cursor })
        }
        Ime::Commit(_) => None,
    }
}
