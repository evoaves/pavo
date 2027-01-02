//! Clipboard, menu, lệnh cửa sổ và lúc thoát qua vòng lặp mô phỏng: dùng đúng `deliver_to_app` và `dispatch_follow_ups` của cửa sổ.

use super::*;
use crate::graphics::image::DecodeLimits;
use crate::runtime::clipboard::{ClipboardError, ImageJob};

/// Clipboard giả có đếm số lần đọc.
struct CountingClipboard {
    text: String,
    gets: usize,
}

impl ClipboardBackend for CountingClipboard {
    fn get_text(&mut self) -> Result<String, ClipboardError> {
        self.gets += 1;
        Ok(self.text.clone())
    }

    fn set_text(&mut self, text: String) -> Result<(), ClipboardError> {
        self.text = text;
        Ok(())
    }
}

/// Ứng dụng xin đọc clipboard ở các sự kiện thuộc `requests` (so theo tên biến thể); `exit_on` là các
/// sự kiện mà nó gọi `exit`. Ghi lại mọi sự kiện đã nhận.
struct ClipApp {
    requests: &'static [&'static str],
    /// Như `requests`, cho danh sách tệp.
    file_requests: &'static [&'static str],
    exit_on: &'static [&'static str],
    /// Trang gọi `stop_on_canvas` từ trong hàm mà app gọi ra ở các sự kiện này.
    stop_on: &'static [&'static str],
    /// Lệnh cửa sổ gửi ở sự kiện có tên tương ứng.
    window_commands: Vec<(&'static str, WindowCommand)>,
    seen: Vec<PlatformEvent>,
    /// `Context::safe_area_insets` ở từng sự kiện của `seen`.
    insets: Vec<EdgeInsets>,
}

impl ClipApp {
    fn new(requests: &'static [&'static str], exit_on: &'static [&'static str]) -> Self {
        Self {
            requests,
            file_requests: &[],
            exit_on,
            stop_on: &[],
            window_commands: Vec::new(),
            seen: Vec::new(),
            insets: Vec::new(),
        }
    }
}

fn kind(event: &PlatformEvent) -> &'static str {
    match event {
        PlatformEvent::RedrawRequested => "Redraw",
        PlatformEvent::Frame(_) => "Frame",
        PlatformEvent::ClipboardText(_) => "Clipboard",
        PlatformEvent::ClipboardFiles(_) => "Files",
        PlatformEvent::ClipboardImage(_) => "Image",
        PlatformEvent::Key { .. } => "Key",
        PlatformEvent::PointerButton {
            button: PointerButton::Primary,
            state: ButtonState::Released,
            ..
        } => "Release",
        PlatformEvent::PointerButton { .. } => "Button",
        PlatformEvent::MaximizedChanged(_) => "Maximized",
        PlatformEvent::FocusChanged(_) => "Focus",
        PlatformEvent::TextInput(_) => "Text",
        PlatformEvent::Resized { .. } => "Resized",
        PlatformEvent::SafeAreaChanged { .. } => "SafeArea",
        PlatformEvent::Woken => "Woken",
        PlatformEvent::Timer(_) => "Timer",
        PlatformEvent::CloseRequested => "Close",
        _ => "Other",
    }
}

impl App for ClipApp {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        let name = kind(&event);
        if self.requests.contains(&name) {
            ctx.request_clipboard_text();
        }
        if self.file_requests.contains(&name) {
            ctx.request_clipboard_files();
        }
        if self.exit_on.contains(&name) {
            ctx.exit();
        }
        if self.stop_on.contains(&name) {
            ctx.proxy().stop().expect("vòng lặp đang chạy");
        }
        for &(on, command) in &self.window_commands {
            if on == name {
                ctx.window_command(command);
            }
        }
        self.insets.push(ctx.safe_area_insets());
        self.seen.push(event);
    }
}

/// Vòng lặp mô phỏng cửa sổ cho clipboard: cùng `deliver_to_app`/`dispatch_follow_ups` với
/// `Runner::dispatch`, chỉ thay GPU bằng kết quả khung đặt trước.
struct ClipboardSim {
    app: ClipApp,
    text: TextSystem,
    memory: MemoryLedger,
    timers: Timers,
    proxy: Proxy,
    loop_state: LoopState,
    clipboard: CountingClipboard,
    /// Như `Runner::focused`: khởi đầu `DEFAULT_FOCUSED`.
    focused: bool,
    /// Kết quả khung mà "bộ vẽ" báo sau mỗi `RedrawRequested`.
    frame: Option<FrameOutcome>,
    window: Arc<FakeWindow>,
    /// Như `Runner::menu`; `posted` đếm lời đánh thức đang nằm trong hàng thông điệp.
    menu: MenuQueue<FakeWindow>,
    posted: Arc<AtomicU32>,
    /// Mốc chuông đặt lần cuối (`Runner::alarm`).
    alarm: Option<Instant>,
    frame_state: FrameState,
    /// Kết quả lần thử khung mà "bộ vẽ" báo cho mỗi `RedrawRequested`.
    attempt: FrameAttemptOutcome,
    /// Như `Runner::shown`.
    shown: bool,
    /// Các lần `reveal_after` đòi hiện cửa sổ, kèm số sự kiện app đã nhận lúc đó.
    reveals: Vec<(Reveal, usize)>,
    /// Như `Runner::safe_area`.
    safe_area: SafeArea,
    /// Như `Runner::opening` và `Runner::state` có hay không.
    opening: bool,
    running: bool,
    /// Vòng lặp đã được cho thoát.
    ended: bool,
}

impl StopHost for ClipboardSim {
    fn stop_requested(&self) -> bool {
        self.proxy.stop_requested()
    }

    fn opening(&self) -> bool {
        self.opening
    }

    fn running(&self) -> bool {
        self.running
    }

    fn ended(&self) -> bool {
        self.ended || self.loop_state.has_exited()
    }

    /// Như `WindowHost::tell_app`.
    fn tell_app(&mut self) {
        self.loop_state.leave();
        self.dispatch(PlatformEvent::CloseRequested);
    }

    fn leave(&mut self) {
        self.ended = true;
    }
}

struct Post(Arc<AtomicU32>);
impl Waker for Post {
    fn wake(&self) -> bool {
        self.0.fetch_add(1, Ordering::SeqCst);
        true
    }
}

// `FakeWindow` ghi lời gọi bằng `RefCell`; `Arc` chỉ để giống `Arc<Window>` của đường cửa sổ.
#[allow(clippy::arc_with_non_send_sync)]
impl ClipboardSim {
    fn new(app: ClipApp, clipboard_text: &str) -> Self {
        let menu = MenuQueue::default();
        let posted = Arc::new(AtomicU32::new(0));
        menu.connect(Box::new(Post(Arc::clone(&posted))));
        Self {
            menu,
            posted,
            alarm: None,
            app,
            text: TextSystem::deterministic(),
            memory: MemoryLedger::new(),
            timers: Timers::default(),
            proxy: Proxy::new(NoWaker),
            loop_state: LoopState::default(),
            clipboard: CountingClipboard {
                text: clipboard_text.into(),
                gets: 0,
            },
            focused: DEFAULT_FOCUSED,
            frame: None,
            window: Arc::new(FakeWindow::default()),
            frame_state: FrameState::default(),
            attempt: FrameAttemptOutcome::Presented,
            shown: false,
            reveals: Vec::new(),
            safe_area: SafeArea::default(),
            opening: false,
            running: false,
            ended: false,
        }
    }

    /// Như `Runner::dispatch_event`. Trả `true` nếu app đã thoát.
    fn dispatch(&mut self, event: PlatformEvent) -> bool {
        let is_redraw = event == PlatformEvent::RedrawRequested;
        let mut ctx = Context::new(
            &mut self.text,
            &mut self.memory,
            &mut self.timers,
            &self.proxy,
            Instant::now(),
        );
        ctx.safe_area = self.safe_area.current();
        let Some((mut commands, reply, _)) = deliver_to_app(
            &mut self.app,
            event,
            ctx,
            &mut self.clipboard,
            self.focused,
            &self.loop_state,
        ) else {
            return true;
        };
        settle(is_redraw, &mut commands);
        let drawable = has_area(self.frame_state.physical_size(&*self.window));
        let exit = self.loop_state.apply(&commands, drawable, false).exit;
        let reveal = reveal_after(&mut self.shown, is_redraw.then_some(self.attempt), exit);
        if reveal != Reveal::Keep {
            self.reveals.push((reveal, self.app.seen.len()));
            self.window.calls.borrow_mut().push("show".into());
        }
        let Some(dragged) = finish_turn(
            &mut self.frame_state,
            &self.menu,
            &self.window,
            commands.window,
            self.shown,
            exit,
        ) else {
            return true;
        };
        let frame = if is_redraw { self.frame.clone() } else { None };
        let release = dragged.then(|| drag_release(Point::default()));
        // Tách mượn: `dispatch_follow_ups` gọi lại `self.dispatch`.
        dispatch_follow_ups(reply, frame, release, |event| self.dispatch(event))
    }

    /// Chuyển hết lời đánh thức đang chờ như winit trên Windows. `modal`: Windows đang chạy vòng lặp riêng, nên
    /// móc thông điệp không được gọi.
    fn deliver_posted(&mut self, modal: bool) {
        while self.posted.load(Ordering::SeqCst) > 0 {
            self.posted.fetch_sub(1, Ordering::SeqCst);
            if !modal {
                self.menu.show_pending();
            }
            // Đúng hàm của `Runner::user_event`.
            serve_message(self);
        }
    }

    /// Một hẹn của app đến hạn và chuông reo.
    fn ring(&mut self) {
        self.timers
            .after(Instant::now(), Duration::ZERO, TimerKind::Notify)
            .unwrap();
        self.posted.fetch_add(1, Ordering::SeqCst);
    }

    /// Như nhánh `WindowEvent::MouseInput` với nút trái.
    fn left(&mut self, state: ButtonState) {
        let button = PointerButton::Primary;
        let position = Point::default();
        let size = || Size::new(100.0, 100.0);
        let (_, deliver) = self
            .frame_state
            .button(&*self.window, button, state, position, size);
        if deliver {
            self.dispatch(PlatformEvent::PointerButton {
                button,
                state,
                position,
            });
        }
    }

    /// Như nhánh `WindowEvent::Resized`, với cỡ mà cửa sổ giả đang báo.
    fn resized(&mut self) -> bool {
        let (physical, maximized) = window_resized(
            &mut self.frame_state,
            &mut self.loop_state,
            &*self.window,
            self.window.size.get(),
            Instant::now(),
        );
        let resized = PlatformEvent::Resized {
            size: physical_to_logical(physical, 1.0),
            scale_factor: 1.0,
        };
        dispatch_in_order(maximized.into_iter().chain([resized]), |event| {
            self.dispatch(event)
        })
    }

    /// Như nhánh `WindowEvent::KeyboardInput`: `Key` rồi `TextInput` (nếu phím sinh ra văn bản), dùng
    /// cùng `dispatch_in_order`. Trả `true` nếu app đã thoát.
    fn key_with_text(&mut self, key: PlatformEvent, text: &str) -> bool {
        let events = [key, PlatformEvent::TextInput(text.into())];
        dispatch_in_order(events, |event| self.dispatch(event))
    }

    /// Như `Runner::resumed` (sau khi có cửa sổ), bằng cùng `dispatch_start`: `Resized`, `wake` đang chờ, rồi
    /// khung đầu. Trả `true` nếu app đã thoát.
    fn resume(&mut self) -> bool {
        self.running = true;
        let resized = PlatformEvent::Resized {
            size: Size::new(100.0, 100.0),
            scale_factor: 1.0,
        };
        dispatch_start(self, resized, Self::dispatch, |sim| {
            if sim.proxy.take().woken {
                sim.dispatch(PlatformEvent::Woken);
            }
        });
        self.loop_state.has_exited()
    }

    /// Như nhánh `WindowEvent::Focused`: ghi nhận focus TRƯỚC khi phát.
    fn focus(&mut self, focused: bool) {
        self.focused = focused;
        self.dispatch(PlatformEvent::FocusChanged(focused));
    }

    fn kinds(&self) -> Vec<&'static str> {
        self.app.seen.iter().map(kind).collect()
    }

    fn replies(&self) -> Vec<Result<String, ClipboardError>> {
        self.app
            .seen
            .iter()
            .filter_map(|event| match event {
                PlatformEvent::ClipboardText(result) => Some(result.clone()),
                _ => None,
            })
            .collect()
    }
}

impl MessageHost for ClipboardSim {
    type Window = FakeWindow;

    fn menu(&self) -> &MenuQueue<FakeWindow> {
        &self.menu
    }

    fn take_requests(&mut self) {
        if self.proxy.take().woken {
            self.dispatch(PlatformEvent::Woken);
        }
    }

    fn leaving(&self) -> bool {
        self.loop_state.has_exited()
    }

    fn serve_deadlines(&mut self) {
        fire_due(self, |sim| &mut sim.timers, Instant::now(), Self::dispatch);
    }

    fn set_alarm(&mut self) {
        self.alarm = self.timers.next_deadline();
    }
}

fn key_press() -> PlatformEvent {
    PlatformEvent::key(
        Key::Named(NamedKey::Insert),
        ButtonState::Pressed,
        false,
        Modifiers::default(),
    )
}

fn middle_release() -> PlatformEvent {
    PlatformEvent::PointerButton {
        button: PointerButton::Middle,
        state: ButtonState::Released,
        position: Point::default(),
    }
}

#[test]
fn resized_already_sees_the_safe_area_that_is_announced_after_it() {
    let bars = EdgeInsets::new(0.0, 24.0, 0.0, 48.0);
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &[]), "");
    // Như nhánh `WindowEvent::Resized`: đọc trước khi phát.
    sim.safe_area.refresh(true, || Some(bars));
    sim.resized();
    // Như `about_to_wait`, hai lượt liền nhau.
    for _ in 0..2 {
        sim.safe_area.refresh(true, || Some(bars));
        if let Some(event) = sim.safe_area.take_change() {
            sim.dispatch(event);
        }
    }
    assert_eq!(sim.kinds(), ["Resized", "SafeArea"]);
    assert_eq!(sim.app.insets, [bars, bars]);
}

#[test]
fn clipboard_replies_follow_request_order_when_redraw_and_frame_both_ask() {
    // Cả callback `RedrawRequested` lẫn callback `Frame` xin đọc (cả hai là `NotAllowed`, sự kiện không
    // có mã yêu cầu): phản hồi của `RedrawRequested` phải đến TRƯỚC `Frame`, của `Frame` đến sau nó.
    let app = ClipApp::new(&["Redraw", "Frame"], &[]);
    let mut sim = ClipboardSim::new(app, "bí mật");
    sim.frame = Some(FrameOutcome::ResourceExhausted);
    assert!(!sim.dispatch(PlatformEvent::RedrawRequested));
    assert_eq!(sim.kinds(), ["Redraw", "Clipboard", "Frame", "Clipboard"]);
    assert_eq!(
        sim.replies(),
        [
            Err(ClipboardError::NotAllowed),
            Err(ClipboardError::NotAllowed)
        ]
    );
    assert_eq!(
        sim.clipboard.gets, 0,
        "không phải cử chỉ: không đọc clipboard"
    );
}

#[test]
fn text_then_files_answer_one_event_before_the_next() {
    for (exit_on, seen) in [
        (&[][..], &["Key", "Clipboard", "Files", "Text"][..]),
        (&["Clipboard"], &["Key", "Clipboard"]),
        (&["Files"], &["Key", "Clipboard", "Files"]),
    ] {
        let mut app = ClipApp::new(&["Key"], exit_on);
        // Xin lại trong chính phản hồi thì bị bỏ qua, không thành vòng lặp.
        app.file_requests = &["Key", "Clipboard", "Files"];
        let mut sim = ClipboardSim::new(app, "dán");
        sim.key_with_text(key_press(), "v");
        assert_eq!(sim.kinds(), seen, "{exit_on:?}");
    }
}

#[test]
fn clipboard_reply_of_redraw_still_arrives_when_frame_exits() {
    // Callback `Frame` xin đọc rồi thoát: phản hồi của `RedrawRequested` đã đến trước `Frame`; yêu cầu của
    // chính `Frame` không có phản hồi vì app đã thoát.
    let app = ClipApp::new(&["Redraw", "Frame"], &["Frame"]);
    let mut sim = ClipboardSim::new(app, "x");
    sim.frame = Some(FrameOutcome::ResourceExhausted);
    assert!(sim.dispatch(PlatformEvent::RedrawRequested), "app đã thoát");
    assert_eq!(sim.kinds(), ["Redraw", "Clipboard", "Frame"]);
}

#[test]
fn exit_in_the_clipboard_reply_stops_before_frame() {
    let app = ClipApp::new(&["Redraw"], &["Clipboard"]);
    let mut sim = ClipboardSim::new(app, "x");
    sim.frame = Some(FrameOutcome::ResourceExhausted);
    assert!(sim.dispatch(PlatformEvent::RedrawRequested));
    assert_eq!(
        sim.kinds(),
        ["Redraw", "Clipboard"],
        "không phát Frame sau khi thoát"
    );
}

#[test]
fn exit_in_key_skips_the_text_input_and_the_read() {
    // `Key` vừa xin đọc vừa thoát: không phát `TextInput` của cùng phím, và lượt đọc đồng bộ không chạy
    // (phản hồi sẽ bị bỏ nên không chạm backend).
    let app = ClipApp::new(&["Key"], &["Key"]);
    let mut sim = ClipboardSim::new(app, "bí mật");
    assert!(sim.key_with_text(key_press(), "v"), "app đã thoát");
    assert_eq!(sim.kinds(), ["Key"]);
    assert_eq!(sim.clipboard.gets, 0, "đã thoát: không đọc clipboard");
}

#[test]
fn exit_in_the_clipboard_reply_skips_the_text_input() {
    // `Key` xin đọc, phản hồi `ClipboardText` thoát: `TextInput` của cùng phím không được phát.
    let app = ClipApp::new(&["Key"], &["Clipboard"]);
    let mut sim = ClipboardSim::new(app, "dán");
    assert!(sim.key_with_text(key_press(), "v"), "app đã thoát");
    assert_eq!(sim.kinds(), ["Key", "Clipboard"]);
    assert_eq!(sim.clipboard.gets, 1);
}

#[test]
fn key_then_text_input_both_arrive_when_the_app_stays() {
    // Đối chứng: không thoát thì chuỗi phát đủ, phản hồi đến giữa `Key` và `TextInput`.
    let app = ClipApp::new(&["Key"], &[]);
    let mut sim = ClipboardSim::new(app, "dán");
    assert!(!sim.key_with_text(key_press(), "v"));
    assert_eq!(sim.kinds(), ["Key", "Clipboard", "Text"]);
}

#[test]
fn pending_wake_is_delivered_after_resized_when_the_app_stays() {
    // Đối chứng: `wake` đến trước khi có cửa sổ được xử lý ngay sau `Resized`.
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &[]), "x");
    sim.proxy.wake().unwrap();
    assert!(!sim.resume());
    assert_eq!(sim.kinds(), ["Resized", "Woken", "Redraw"]);
}

#[test]
fn first_frame_is_drawn_at_start_without_waiting_for_the_os() {
    // Cửa sổ còn ẩn, mà Windows không gửi `WM_PAINT` (nguồn của `RedrawRequested`) cho cửa sổ ẩn.
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &[]), "x");
    assert!(!sim.resume());
    assert_eq!(sim.kinds(), ["Resized", "Redraw"]);
    assert_eq!(sim.reveals, [(Reveal::Show, 2)], "hiện sau khung đầu");
    assert!(!sim.dispatch(PlatformEvent::RedrawRequested));
    assert_eq!(sim.reveals.len(), 1, "chỉ hiện một lần");
}

#[test]
fn window_is_shown_before_the_first_frame_error_reaches_the_app() {
    // App có thể mở hộp thoại lỗi ngay trong `Frame`: khi đó cửa sổ phải hiện rồi.
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &["Frame"]), "x");
    sim.attempt = FrameAttemptOutcome::Failed;
    sim.frame = Some(FrameOutcome::ResourceExhausted);
    assert!(sim.resume(), "app thoát ở Frame");
    assert_eq!(sim.kinds(), ["Resized", "Redraw", "Frame"]);
    assert_eq!(sim.reveals, [(Reveal::Show, 2)]);
}

#[test]
fn app_that_exits_at_start_never_shows_the_window() {
    for (exit_on, seen) in [
        (&["Resized"][..], &["Resized"][..]),
        (&["Woken"], &["Resized", "Woken"]),
        (&["Redraw"], &["Resized", "Woken", "Redraw"]),
    ] {
        let mut sim = ClipboardSim::new(ClipApp::new(&[], exit_on), "x");
        sim.proxy.wake().unwrap();
        assert!(sim.resume(), "app thoát ở {exit_on:?}");
        assert_eq!(sim.kinds(), seen);
        assert_eq!(sim.reveals, [], "thoát ở {exit_on:?}: không nháy cửa sổ");
    }
}

#[test]
fn every_first_attempt_shows_the_window() {
    use FrameAttemptOutcome as A;
    // Khung không present được vẫn phải hiện: cửa sổ ẩn có thể không bao giờ nhận `RedrawRequested` nữa.
    for (attempt, expected) in [
        (A::Presented, Reveal::Show),
        (A::PresentedNeedsRetry, Reveal::Show),
        (A::PresentedWithError, Reveal::Show),
        (A::NotDrawn, Reveal::Show),
        (A::SkippedHidden, Reveal::ShowAndRedraw),
        (A::SkippedNoDamage, Reveal::Show),
        (A::SurfaceLost, Reveal::Show),
        (A::SurfaceOutdated, Reveal::Show),
        (A::SurfaceTimeout, Reveal::Show),
        (A::Failed, Reveal::Show),
    ] {
        let mut shown = false;
        assert_eq!(reveal_after(&mut shown, None, false), Reveal::Keep);
        assert_eq!(
            reveal_after(&mut shown, Some(attempt), false),
            expected,
            "{attempt:?}"
        );
        assert_eq!(
            reveal_after(&mut shown, Some(attempt), false),
            Reveal::Keep,
            "{attempt:?}: chỉ hiện một lần"
        );
    }
}

#[test]
fn exit_in_resized_drops_the_pending_wake() {
    // `wake` đang chờ + `exit` ở `Resized` của `resumed`: không phát `Woken` (app đã thoát).
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &["Resized"]), "x");
    sim.proxy.wake().unwrap();
    assert!(sim.resume(), "app đã thoát");
    assert_eq!(sim.kinds(), ["Resized"], "không phát Woken sau exit");
}

#[test]
fn events_buffered_by_winit_are_dropped_after_exit() {
    // winit phát nốt hàng đợi sau `exit` (vd. `Focused` sinh lúc tạo cửa sổ): mỗi sự kiện là một callback
    // riêng, nên `dispatch_in_order`/`dispatch_then` không chặn được.
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &["Resized"]), "x");
    assert!(sim.resume(), "app đã thoát");
    sim.focus(true);
    assert!(sim.key_with_text(key_press(), "v"), "vẫn báo đã thoát");
    assert!(sim.dispatch(PlatformEvent::RedrawRequested));
    assert_eq!(sim.kinds(), ["Resized"], "không sự kiện nào sau exit");
}

#[test]
fn a_window_drag_releases_the_button_after_the_other_follow_ups() {
    let mut app = ClipApp::new(&["Button"], &[]);
    app.window_commands = vec![("Button", WindowCommand::Drag)];
    let mut sim = ClipboardSim::new(app, "x");
    sim.shown = true;
    sim.left(ButtonState::Pressed);
    assert_eq!(sim.kinds(), ["Button", "Clipboard", "Release"]);
    sim.left(ButtonState::Released);
    assert_eq!(sim.kinds().len(), 3, "lần nhả thật bị nuốt");
    sim.left(ButtonState::Pressed);
    assert_eq!(sim.kinds()[3..], ["Button", "Clipboard", "Release"]);
    assert_eq!(sim.window.take(), ["drag", "drag"]);
}

#[test]
fn a_refused_window_drag_leaves_the_real_release_to_the_app() {
    let mut app = ClipApp::new(&[], &[]);
    app.window_commands = vec![("Button", WindowCommand::Drag)];
    let mut sim = ClipboardSim::new(app, "x");
    sim.shown = true;
    sim.window.refuses_drag.set(true);
    sim.left(ButtonState::Pressed);
    assert_eq!(sim.kinds(), ["Button"]);
    sim.left(ButtonState::Released);
    assert_eq!(sim.kinds(), ["Button", "Release"]);
}

#[test]
fn window_commands_are_dropped_when_the_app_exits() {
    let mut app = ClipApp::new(&[], &["Focus"]);
    app.window_commands = vec![("Focus", WindowCommand::Minimize)];
    let mut sim = ClipboardSim::new(app, "x");
    sim.shown = true;
    sim.focus(true);
    assert_eq!(sim.window.take(), ["leave modal"]);
}

/// Đóng cửa sổ đang thu nhỏ từ thanh tác vụ: ứng dụng còn việc chưa lưu mở lại cửa sổ để hỏi.
#[test]
fn an_app_can_raise_its_minimized_window_when_asked_to_close() {
    let mut app = ClipApp::new(&[], &[]);
    app.window_commands = vec![("Close", WindowCommand::Raise)];
    let mut sim = ClipboardSim::new(app, "x");
    sim.shown = true;
    sim.window.iconify((0, 0));
    assert!(!sim.dispatch(PlatformEvent::CloseRequested));
    assert_eq!(sim.window.take(), ["unminimize", "focus"]);
}

/// `CloseRequested` là sự kiện cuối. Kể cả phản hồi clipboard mà app xin ngay trong đó cũng không tới.
#[test]
fn a_stop_reaches_the_app_as_its_last_event() {
    let mut sim = ClipboardSim::new(ClipApp::new(&["Close"], &["Close"]), "x");
    sim.resume();
    assert!(!serve_stop(&mut sim), "chưa ai xin dừng");
    sim.proxy.stop().expect("vòng lặp đang chạy");
    assert!(serve_stop(&mut sim));
    assert!(sim.ended);
    assert!(
        sim.dispatch(PlatformEvent::Woken),
        "winit phát nốt hàng đợi"
    );
    assert_eq!(sim.kinds(), ["Resized", "Redraw", "Close"]);
}

#[test]
fn an_app_cannot_refuse_a_stop() {
    let mut sim = ClipboardSim::new(ClipApp::new(&["Close"], &[]), "x");
    sim.resume();
    sim.proxy.stop().expect("vòng lặp đang chạy");
    assert!(serve_stop(&mut sim), "app không gọi `exit`");
    assert!(sim.ended && sim.loop_state.has_exited());
    assert!(sim.dispatch(PlatformEvent::Woken));
    assert_eq!(sim.kinds(), ["Resized", "Redraw", "Close"]);
}

#[test]
fn stopping_twice_is_harmless() {
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &[]), "x");
    sim.resume();
    for _ in 0..2 {
        sim.proxy.stop().expect("vòng lặp đang chạy");
    }
    assert!(serve_stop(&mut sim));
    sim.proxy.stop().expect("đang dừng");
    assert!(!serve_stop(&mut sim));
    assert_eq!(sim.kinds(), ["Resized", "Redraw", "Close"]);
}

/// Ca (a): app chưa nhận gì thì cũng không nhận `CloseRequested`, và vòng lặp đợi GPU trả lời rồi mới thoát.
#[test]
fn a_stop_while_the_gpu_opens_never_reaches_the_app() {
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &[]), "x");
    sim.opening = true;
    sim.proxy.wake().expect("vòng lặp đang chạy");
    sim.proxy.stop().expect("vòng lặp đang chạy");
    assert!(!serve_stop(&mut sim));
    assert!(!sim.ended, "còn đợi GPU");
    assert_eq!(
        opened(sim.proxy.stop_requested(), Ok::<_, Error>("GPU")),
        Opened::Stopped(Some("GPU"))
    );
    sim.opening = false;
    assert!(serve_stop(&mut sim));
    assert!(sim.ended);
    assert_eq!(sim.kinds(), [""; 0]);
}

/// Trang gọi `stop_on_canvas` từ trong hàm mà app đang gọi: callback đó chạy xong rồi `CloseRequested` mới tới.
#[test]
fn a_stop_from_inside_a_callback_waits_for_it() {
    let mut app = ClipApp::new(&[], &[]);
    app.stop_on = &["Key"];
    let mut sim = ClipboardSim::new(app, "x");
    sim.resume();
    assert!(!sim.dispatch(key_press()), "callback chạy trọn");
    assert_eq!(sim.kinds(), ["Resized", "Redraw", "Key"]);
    assert!(serve_stop(&mut sim));
    assert_eq!(sim.kinds(), ["Resized", "Redraw", "Key", "Close"]);
}

/// App tự thoát trong chính callback mà trang xin dừng: không có `CloseRequested` nào sau `exit`.
#[test]
fn an_app_that_exits_in_the_stopping_callback_hears_nothing_more() {
    let mut app = ClipApp::new(&[], &["Key"]);
    app.stop_on = &["Key"];
    let mut sim = ClipboardSim::new(app, "x");
    sim.resume();
    assert!(sim.dispatch(key_press()));
    assert!(!serve_stop(&mut sim));
    assert_eq!(sim.kinds(), ["Resized", "Redraw", "Key"]);
}

/// Ứng dụng xin menu khi nhận `Woken`, `Timer` và khi đổi focus; `exit_on` như ở `ClipApp`.
fn menu_sim(exit_on: &'static [&'static str]) -> ClipboardSim {
    let menu = WindowCommand::show_menu(Point::new(3.0, 4.0));
    let mut app = ClipApp::new(&[], exit_on);
    app.window_commands = vec![("Woken", menu), ("Timer", menu), ("Focus", menu)];
    let mut sim = ClipboardSim::new(app, "x");
    sim.shown = true;
    sim
}

#[test]
fn a_menu_request_opens_from_the_next_message_of_the_main_loop() {
    let mut sim = menu_sim(&[]);
    sim.focus(true);
    assert!(sim.window.take().is_empty(), "menu mở ngay trong handler");
    sim.deliver_posted(false);
    assert_eq!(sim.window.take(), ["menu 3 4"]);
    // Xin từ chính `user_event` ở vòng lặp ngoài cũng vậy.
    sim.dispatch(PlatformEvent::Woken);
    sim.deliver_posted(false);
    assert_eq!(sim.window.take(), ["menu 3 4"]);
}

#[test]
fn a_menu_request_made_inside_a_windows_loop_does_not_pop_up_later() {
    let mut sim = menu_sim(&[]);
    // Alt+Space hoặc kéo cửa sổ đang diễn ra.
    sim.dispatch(PlatformEvent::Woken);
    sim.deliver_posted(true);
    // Vòng lặp riêng kết thúc, vòng lặp ngoài nhận thông điệp kế tiếp.
    sim.menu.show_pending();
    assert!(sim.window.take().is_empty(), "menu bật ra muộn");
    // Lời xin sau đó vẫn mở như thường.
    sim.focus(true);
    sim.deliver_posted(false);
    assert_eq!(sim.window.take(), ["menu 3 4"]);
}

#[test]
fn exit_leaves_the_windows_loop_and_drops_the_waiting_menu() {
    let mut sim = menu_sim(&["Woken"]);
    sim.focus(true);
    assert!(sim.dispatch(PlatformEvent::Woken));
    sim.deliver_posted(false);
    assert_eq!(sim.window.take(), ["leave modal"]);
}

#[test]
fn a_timer_that_exits_inside_a_windows_loop_ends_that_loop() {
    let mut sim = menu_sim(&["Timer"]);
    // Hai hẹn cùng đến hạn: hẹn sau không được phát nữa.
    sim.ring();
    sim.ring();
    sim.deliver_posted(true);
    assert_eq!(sim.kinds(), ["Timer"]);
    assert_eq!(sim.window.take(), ["leave modal"]);
}

#[test]
fn a_timer_asking_for_a_menu_during_a_drag_opens_nothing_later() {
    let mut sim = menu_sim(&[]);
    sim.app
        .window_commands
        .push(("Button", WindowCommand::Drag));
    sim.left(ButtonState::Pressed);
    sim.ring();
    sim.deliver_posted(true);
    assert_eq!(sim.kinds(), ["Button", "Release", "Timer"]);
    // Thả chuột: vòng lặp ngoài chạy lại.
    sim.menu.show_pending();
    assert_eq!(sim.window.take(), ["drag"], "menu bật ra muộn");
    // Cùng hẹn đó ở vòng lặp ngoài thì mở menu.
    sim.ring();
    sim.deliver_posted(false);
    assert_eq!(sim.window.take(), ["menu 3 4"]);
}

#[test]
fn the_alarm_follows_the_next_timer_inside_a_windows_loop() {
    let mut sim = menu_sim(&[]);
    let later = Instant::now() + Duration::from_secs(3600);
    sim.timers.at(later, TimerKind::Notify).unwrap();
    sim.ring();
    sim.deliver_posted(true);
    assert_eq!(sim.kinds(), ["Timer"]);
    assert_eq!(sim.alarm, Some(later));
}

#[test]
fn exit_before_the_window_is_shown_does_not_touch_it() {
    let mut sim = menu_sim(&["Woken"]);
    sim.shown = false;
    assert!(sim.dispatch(PlatformEvent::Woken));
    assert!(sim.window.take().is_empty());
}

/// Chạy lúc khởi động với một `wake` đang chờ; trả các lời gọi tới cửa sổ, kể cả sau sự kiện focus kế tiếp.
fn window_calls_at_start(
    commands: &[(&'static str, WindowCommand)],
    exit_on: &'static [&'static str],
) -> Vec<String> {
    let mut app = ClipApp::new(&[], exit_on);
    app.window_commands = commands.to_vec();
    let mut sim = ClipboardSim::new(app, "x");
    sim.proxy.wake().unwrap();
    sim.resume();
    sim.focus(true);
    sim.window.take()
}

#[test]
fn window_commands_sent_while_hidden_run_once_after_the_window_is_shown() {
    // Chạy lúc còn ẩn thì trên Windows `Maximize` nháy cửa sổ trắng, `Minimize` mất lúc hiện.
    for (command, call) in [
        (WindowCommand::Maximize, "maximized true"),
        (WindowCommand::Minimize, "minimize"),
        (WindowCommand::Raise, "focus"),
    ] {
        for on in ["Resized", "Woken", "Redraw"] {
            assert_eq!(
                window_calls_at_start(&[(on, command)], &[]),
                ["show", call],
                "{command:?} ở {on}"
            );
        }
    }
}

#[test]
fn the_last_window_command_sent_while_hidden_wins() {
    let maximize = ("Resized", WindowCommand::Maximize);
    for on in ["Woken", "Redraw"] {
        assert_eq!(
            window_calls_at_start(&[maximize, (on, WindowCommand::Minimize)], &[]),
            ["show", "minimize"],
            "lệnh sau ở {on}"
        );
    }
}

#[test]
fn window_commands_sent_while_hidden_are_dropped_when_the_app_exits() {
    for exit_on in [&["Resized"][..], &["Woken"], &["Redraw"]] {
        let calls = window_calls_at_start(&[("Resized", WindowCommand::Maximize)], exit_on);
        assert!(calls.is_empty(), "thoát ở {exit_on:?}: {calls:?}");
    }
}

#[test]
fn maximized_changed_comes_right_before_resized() {
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &[]), "x");
    sim.window.maximized.set(true);
    assert!(!sim.resized());
    assert!(!sim.resized());
    assert_eq!(sim.kinds(), ["Maximized", "Resized", "Resized"]);

    let mut sim = ClipboardSim::new(ClipApp::new(&[], &["Maximized"]), "x");
    sim.window.maximized.set(true);
    assert!(sim.resized(), "app đã thoát");
    assert_eq!(sim.kinds(), ["Maximized"], "không phát Resized sau exit");
}

#[test]
fn a_minimized_custom_window_on_windows_counts_as_hidden() {
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &[]), "x");
    sim.frame_state = windows_custom();
    sim.window.maximized.set(true);
    sim.resized();
    sim.window.iconify(ICONIC);
    sim.resized();
    assert_eq!(
        sim.app.seen.last(),
        Some(&PlatformEvent::Resized {
            size: Size::new(0.0, 0.0),
            scale_factor: 1.0
        }),
        "như cửa sổ có khung hệ thống"
    );
    let wakeup = |sim: &ClipboardSim| {
        sim.loop_state
            .hidden_wakeup(crate::memory::MemoryPressure::Normal)
    };
    assert!(wakeup(&sim).is_some(), "đang đếm giờ ẩn lâu");

    sim.window.reopen(true);
    sim.resized();
    assert!(wakeup(&sim).is_none(), "đã hiện lại");
    assert_eq!(
        sim.kinds(),
        ["Maximized", "Resized", "Resized", "Resized"],
        "thu nhỏ rồi mở lại không phát MaximizedChanged"
    );
}

#[test]
fn exit_still_writes_but_does_not_read() {
    // Hợp đồng đã chọn: ghi khi thoát vẫn áp; chỉ lượt đọc bị bỏ qua.
    struct WriteExit;
    impl App for WriteExit {
        fn event(&mut self, _event: PlatformEvent, ctx: &mut Context) {
            ctx.set_clipboard_text("ghi").unwrap();
            ctx.request_clipboard_text();
            ctx.exit();
        }
    }
    let mut text = TextSystem::deterministic();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWaker);
    let mut backend = CountingClipboard {
        text: "cũ".into(),
        gets: 0,
    };
    let mut memory = MemoryLedger::new();
    let ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    let running = LoopState::default();
    let (_, reply, _) = deliver_to_app(
        &mut WriteExit,
        key_press(),
        ctx,
        &mut backend,
        true,
        &running,
    )
    .expect("app chưa thoát");
    assert_eq!(reply, []);
    assert_eq!(backend.gets, 0);
    assert_eq!(backend.text, "ghi");
}

/// Nơi không ẩn được cửa sổ thì lệnh ẩn không được thay lệnh khác của cùng sự kiện.
#[test]
fn hiding_is_ignored_where_the_system_cannot_hide_a_window() {
    let mut text = TextSystem::deterministic();
    let (mut timers, mut memory) = (Timers::default(), MemoryLedger::new());
    let proxy = Proxy::new(NoWaker);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    ctx.window_command(WindowCommand::Minimize);
    assert!(!ctx.can_hide_window());
    ctx.window_command(WindowCommand::Hide);
    assert_eq!(ctx.commands.window, Some(WindowCommand::Minimize));
    ctx.hideable = true;
    assert!(ctx.can_hide_window());
    ctx.window_command(WindowCommand::Hide);
    assert_eq!(ctx.commands.window, Some(WindowCommand::Hide));
}

/// Một sự kiện mở nhiều nhất một hộp thoại, và chỉ khi vòng lặp nói là mở được.
#[cfg(feature = "file-dialog")]
#[test]
fn only_one_file_dialog_is_accepted() {
    use crate::runtime::file_dialog::FileDialog;

    let mut text = TextSystem::deterministic();
    let (mut timers, mut memory) = (Timers::default(), MemoryLedger::new());
    let proxy = Proxy::new(NoWaker);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    assert!(!ctx.open_file_dialog(FileDialog::open_file()));
    assert_eq!(ctx.commands.file_dialog, None);
    ctx.dialog_ready = true;
    assert!(ctx.open_file_dialog(FileDialog::open_files()));
    assert!(!ctx.open_file_dialog(FileDialog::open_folder()));
    assert_eq!(ctx.commands.file_dialog, Some(FileDialog::open_files()));
}

/// Mỗi lời gọi được nhận là một tệp phải mở, theo thứ tự; quá số chỗ, hay nền không mở được, thì báo ngay.
#[cfg(feature = "open-file")]
#[test]
fn files_are_accepted_up_to_the_free_places() {
    use crate::runtime::open_file::OpenFileError;

    let mut text = TextSystem::deterministic();
    let (mut timers, mut memory) = (Timers::default(), MemoryLedger::new());
    let proxy = Proxy::new(NoWaker);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    assert_eq!(
        ctx.open_with_default_app("a"),
        Err(OpenFileError::Unsupported)
    );
    ctx.open_slots = Some(2);
    assert_eq!(ctx.open_with_default_app("a"), Ok(()));
    assert_eq!(ctx.open_with_default_app("b"), Ok(()));
    assert_eq!(ctx.open_with_default_app("c"), Err(OpenFileError::Busy));
    assert_eq!(
        ctx.commands.open_files,
        ["a", "b"].map(std::path::PathBuf::from)
    );
}

/// Liên kết và tệp dùng chung số chỗ. Liên kết sai bị từ chối trước mọi thứ khác, và không thành lệnh.
#[cfg(feature = "open-file")]
#[test]
fn links_are_checked_and_share_the_places_of_files() {
    use crate::runtime::open_file::{OpenFileError, OpenLinkError};

    let mut text = TextSystem::deterministic();
    let (mut timers, mut memory) = (Timers::default(), MemoryLedger::new());
    let proxy = Proxy::new(NoWaker);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    let link = "https://example.com/a";
    assert_eq!(ctx.open_in_browser(link), Err(OpenLinkError::Unsupported));
    for slots in [None, Some(3)] {
        ctx.open_slots = slots;
        for refused in ["file:///a", "a.exe", "https://a\" --x", "https://"] {
            let answer = ctx.open_in_browser(refused);
            assert!(
                !matches!(answer, Ok(()) | Err(OpenLinkError::Unsupported)),
                "{refused}: {answer:?}"
            );
        }
    }
    assert!(ctx.commands.open_links.is_empty());
    assert_eq!(ctx.open_in_browser(link), Ok(()));
    assert_eq!(ctx.open_with_default_app("a"), Ok(()));
    assert_eq!(ctx.open_in_browser("HTTP://b"), Ok(()));
    assert_eq!(ctx.open_in_browser(link), Err(OpenLinkError::Busy));
    assert_eq!(ctx.open_with_default_app("b"), Err(OpenFileError::Busy));
    assert_eq!(ctx.commands.open_links, [link, "HTTP://b"]);
    assert_eq!(ctx.commands.open_files.len(), 1);
}

/// Ảnh có sẵn thì chép ngay nhưng không trả lời ngay; bị từ chối thì trả lời sau văn bản và tệp; đã `exit` thì không đọc.
#[test]
fn an_image_becomes_a_job_and_a_refusal_an_event() {
    struct Picture;
    impl ClipboardBackend for Picture {
        fn get_text(&mut self) -> Result<String, ClipboardError> {
            Ok("chữ".into())
        }
        fn set_text(&mut self, _text: String) -> Result<(), ClipboardError> {
            Ok(())
        }
        fn get_image(&mut self, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
            assert_eq!(limits.max_dimension, 9);
            Ok(Box::new(|| Err(ClipboardError::NoImage)))
        }
    }
    struct Paste {
        exit: bool,
    }
    impl App for Paste {
        fn event(&mut self, _event: PlatformEvent, ctx: &mut Context) {
            ctx.request_clipboard_image(DecodeLimits::new(400, 9));
            ctx.request_clipboard_files();
            ctx.request_clipboard_text();
            if self.exit {
                ctx.exit();
            }
        }
    }
    let paste = |exit, focused, image_pending| {
        let mut text = TextSystem::deterministic();
        let (mut timers, mut memory) = (Timers::default(), MemoryLedger::new());
        let proxy = Proxy::new(NoWaker);
        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
        ctx.image_pending = image_pending;
        let state = LoopState::default();
        let delivered = deliver_to_app(
            &mut Paste { exit },
            key_press(),
            ctx,
            &mut Picture,
            focused,
            &state,
        );
        let (_, replies, job) = delivered.expect("app chưa thoát");
        (replies.iter().map(kind).collect::<Vec<_>>(), job.is_some())
    };
    assert_eq!(
        paste(false, true, false),
        (vec!["Clipboard", "Files"], true)
    );
    assert_eq!(
        paste(false, false, false),
        (vec!["Clipboard", "Files", "Image"], false)
    );
    assert_eq!(paste(true, true, false), (vec![], false));
    // Ảnh trước còn đang giải mã: lời xin mới bị bỏ, không chép thêm.
    assert_eq!(
        paste(false, true, true),
        (vec!["Clipboard", "Files"], false)
    );
}

/// Điều tài liệu của `request_clipboard_image` nói về lần xin lặp: chưa có câu trả lời thì lời xin mới bị bỏ hẳn, kể cả
/// câu từ chối; nhiều lời xin trong một sự kiện là một, với giới hạn của lời cuối.
#[test]
fn a_repeated_image_request_is_dropped_or_merged() {
    let mut text = TextSystem::deterministic();
    let (mut timers, mut memory) = (Timers::default(), MemoryLedger::new());
    let proxy = Proxy::new(NoWaker);
    let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
    ctx.image_pending = true;
    ctx.request_clipboard_image(DecodeLimits::new(400, 9));
    assert_eq!(ctx.commands.clipboard_image, None, "ảnh trước chưa tới");
    ctx.image_pending = false;
    ctx.request_clipboard_image(DecodeLimits::new(400, 9));
    ctx.request_clipboard_image(DecodeLimits::new(800, 7));
    assert_eq!(
        ctx.commands.clipboard_image,
        Some(DecodeLimits::new(800, 7))
    );
}

/// Trên Linux mọi lần đọc được phép đều là một việc nền, cả khi rốt cuộc không có ảnh: nên lời xin nào cũng chặn lời
/// sau tới khi có câu trả lời. Lấy việc, không chạy nó, nên không chạm clipboard.
#[cfg(target_os = "linux")]
#[test]
fn on_linux_an_allowed_image_read_is_always_a_job() {
    let job =
        crate::platform::clipboard::SystemClipboard::default().get_image(DecodeLimits::default());
    assert!(job.is_ok());
}

#[test]
fn clipboard_reply_alone_is_not_followed_by_frame_without_one() {
    // Không phải `RedrawRequested` thì không có `Frame`; chỉ có phản hồi.
    let app = ClipApp::new(&["Key"], &[]);
    let mut sim = ClipboardSim::new(app, "Tiếng Việt");
    sim.frame = Some(FrameOutcome::ResourceExhausted);
    sim.dispatch(key_press());
    assert_eq!(sim.kinds(), ["Key", "Clipboard"]);
    assert_eq!(sim.replies(), [Ok("Tiếng Việt".to_string())]);
}

#[test]
fn window_counts_as_focused_until_the_first_focus_event() {
    // ADR 0016 QĐ-8: chưa nhận `FocusChanged` nào thì coi là có focus (cổng clipboard mở).
    let app = ClipApp::new(&["Key"], &[]);
    let mut sim = ClipboardSim::new(app, "dán");
    sim.dispatch(key_press());
    assert_eq!(sim.replies(), [Ok("dán".to_string())]);
    assert_eq!(sim.clipboard.gets, 1);
}

#[test]
fn lost_focus_blocks_gesture_reads_without_touching_the_clipboard() {
    let app = ClipApp::new(&["Key", "Button"], &[]);
    let mut sim = ClipboardSim::new(app, "bí mật");
    sim.focus(false);
    sim.dispatch(key_press());
    sim.dispatch(middle_release());
    assert_eq!(
        sim.replies(),
        [
            Err(ClipboardError::NotAllowed),
            Err(ClipboardError::NotAllowed)
        ],
        "mất focus: cả phím lẫn chuột đều bị từ chối"
    );
    assert_eq!(sim.clipboard.gets, 0, "backend không được gọi");
    // Có focus lại: cùng cử chỉ đọc được.
    sim.focus(true);
    sim.dispatch(key_press());
    sim.dispatch(middle_release());
    assert_eq!(sim.clipboard.gets, 2);
    assert_eq!(
        &sim.replies()[2..],
        [Ok("bí mật".to_string()), Ok("bí mật".to_string())]
    );
}

/// Số đo P1 (không phải cổng CI): thời gian một sự kiện không đụng texture đi hết đường giao của
/// cửa sổ (`Context::new`, ứng dụng, `LoopState::apply`, sự kiện theo sau, một lượt phát texture không có việc). 401 mẫu, mỗi mẫu 1.000 sự kiện. Chạy:
/// `cargo test --release -p pavo-engine --lib context_event_overhead_timing -- --ignored --nocapture`.
#[test]
#[ignore = "đo, chạy tay (release)"]
fn context_event_overhead_timing() {
    const EVENTS: u32 = 1_000;
    let mut sim = ClipboardSim::new(ClipApp::new(&[], &[]), "");
    let mut textures = CpuTextures::new();
    let mut sample = || {
        sim.app.seen.clear();
        let start = Instant::now();
        for _ in 0..EVENTS {
            std::hint::black_box(sim.dispatch(std::hint::black_box(PlatformEvent::Woken)));
            let idle = std::hint::black_box(&mut textures);
            std::hint::black_box(texture_turn(idle, |t| Some(t), |_, _| true));
        }
        let ns = start.elapsed().as_secs_f64() * 1e9 / f64::from(EVENTS);
        assert_eq!(sim.app.seen.len(), EVENTS as usize);
        ns
    };
    // Khởi động: cấp phát của `seen`.
    for _ in 0..20 {
        sample();
    }
    let mut ns: Vec<f64> = (0..401).map(|_| sample()).collect();
    ns.sort_by(f64::total_cmp);
    println!(
        "context_event_overhead: p50 {:.1} ns p95 {:.1} ns per event ({} samples)",
        ns[200],
        ns[380],
        ns.len()
    );
}
