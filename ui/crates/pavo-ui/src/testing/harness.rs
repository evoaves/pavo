//! [`Harness`]: chạy một [`UiApp`] trên [`FakeHost`] với thời gian ảo, thuần CPU (không font, không GPU).

use std::path::PathBuf;
use std::time::Duration;

use crate::app::{EventScope, UiApp, UiHost};
use crate::engine::accessibility::{
    AccessAction, AccessNode, AccessNodeId, AccessRole, AccessTree,
};
use crate::engine::display_list::DisplayList;
use crate::engine::geometry::{Point, Rect, Size};
use crate::engine::graphics::image::DecodedImage;
use crate::engine::input::{ButtonState, Key, Modifiers, NamedKey, PointerButton, ScrollDelta};
#[cfg(feature = "notifications")]
use crate::engine::platform::notification::{NotificationError, NotificationEvent};
#[cfg(feature = "tray")]
use crate::engine::platform::tray::{TrayError, TrayEvent};
use crate::engine::platform::{PlatformEvent, WindowMaterial};
use crate::engine::time::Instant;
use crate::engine::{Error, FrameOutcome};
use crate::id::WidgetId;
use crate::layouts::{LayoutTree, TextMeasure};
use crate::runtime::Ui;
use crate::shortcuts::{ChordKey, KeyChord};
use crate::testing::{FakeClipboardWrite, FakeHost, FiredTimer};

/// Số khung tối đa phát liên tiếp sau một sự kiện: chặn app tự xin khung mãi trong lúc test.
const MAX_CASCADE: usize = 64;

/// Experimental: A test runner for UI. Like the real engine in these ways:
/// - after each event in which the host has a paint request (`request_redraw`), `Harness` emits `RedrawRequested`
///   (requests merge into one); `draw` is only presented within `RedrawRequested` (see
///   [`FakeHost::end_event`]);
/// - timers due in [`Harness::advance`] fire in order; `request_redraw_after` timers due at the same time merge into
///   **one** `RedrawRequested`;
/// - [`FakeHost`]'s in-memory clipboard: before each event `Harness` calls [`FakeHost::begin_event`] (the gesture
///   gate), and for an event that requests a clipboard read, `PlatformEvent::ClipboardText` arrives right after it,
///   before the next `RedrawRequested`. `ClipboardFiles` and `ClipboardImage` follow it in this order; the engine
///   delivers an image later, after other events.
///
/// `Harness::new` (or [`HarnessBuilder::start`]) sends the first `Resized` **once** and builds the first frame; the
/// counters ([`Harness::redraw_count`], [`Harness::view_count`], [`Harness::draw_count`]) count from after that frame.
pub struct Harness<A: Ui>
where
    A::Msg: Clone + 'static,
{
    app: UiApp<A>,
    host: FakeHost,
    /// Scope của lần `handle` gần nhất (`None` trước `Resized` đầu): `Harness::post` thuộc sự kiện đó.
    scope: Option<EventScope>,
    viewport: Size,
    scale: f32,
    presented: Option<DisplayList>,
    redraws: usize,
    draws: usize,
    redraws_base: usize,
    draws_base: usize,
    views_base: usize,
}

impl<A: Ui> Harness<A>
where
    A::Msg: Clone + 'static,
{
    /// Experimental: Starts `app` with `viewport` (dp), scale 1 and
    /// [`FixedAdvanceMeasure`](crate::layouts::FixedAdvanceMeasure) 0.5 em. For another scale or measurer use
    /// [`Harness::builder`] (configure first, then send `Resized` **once**).
    pub fn new(app: A, viewport: Size) -> Self {
        Self::builder(app, viewport).start()
    }

    /// Experimental: Builds a [`HarnessBuilder`] to choose the scale and text measurer **before** the first `Resized`;
    /// the app's startup hook runs exactly once, at [`HarnessBuilder::start`].
    pub fn builder(app: A, viewport: Size) -> HarnessBuilder<A> {
        HarnessBuilder {
            app,
            viewport,
            scale: 1.0,
            host: FakeHost::new(),
        }
    }

    /// Gửi `Resized` và đặt lại bộ đếm: coi khung này là "khung đầu".
    fn start(&mut self) {
        self.send_resized();
        self.redraws_base = self.redraws;
        self.draws_base = self.draws;
        self.views_base = self.app.view_count();
    }

    fn send_resized(&mut self) {
        let event = PlatformEvent::resized(self.viewport, self.scale);
        self.send(event);
    }

    /// Experimental: Changes the focus-escape key combination of the inner `UiApp` (see [`UiApp::with_focus_escape`]).
    #[must_use]
    pub fn with_focus_escape(self, chord: Option<KeyChord>) -> Self {
        Self {
            app: self.app.with_focus_escape(chord),
            ..self
        }
    }

    /// Experimental: Feeds one event into the app; if the app requests a frame, then emits `RedrawRequested`. After the
    /// app has asked to exit ([`Harness::exited`]) all events are ignored, like the engine's headless loop.
    pub fn send(&mut self, event: PlatformEvent) -> &mut Self {
        self.dispatch(event);
        self.drain_redraws();
        self
    }

    /// Experimental: Feeds one event into the app **without** emitting `RedrawRequested` afterwards: simulates an event
    /// arriving before the frame requested by the previous event (the engine delivers pending events before painting).
    /// The paint request stays pending until the next [`Harness::send`] (or a helper built on it) or
    /// [`Harness::render`].
    pub fn send_before_redraw(&mut self, event: PlatformEvent) -> &mut Self {
        self.dispatch(event);
        self
    }

    /// Experimental: Feeds widget messages into the app as if widgets had just emitted them in **one** event
    /// (simulated).
    ///
    /// Clipboard: `post` runs **after** the latest event has ended at the host ([`FakeHost::end_event`]), with the
    /// scope of the latest `handle`. For the host, its read request (`UiCx::request_clipboard_text`) is gated as a
    /// separate turn outside every event: not a gesture, so the answer is `Err(NotAllowed)` even right after a key or
    /// mouse button (the engine allows the read when that key's `App::event` calls `handle` then `post`), and that
    /// answer arrives separately, not merged with the one the previous event got. After a `ClipboardText`, `UiApp`
    /// drops the `post` request (as the engine drops requests in the answer's `App::event`) so that answer reaches
    /// nobody. To read within the same event like the engine: use [`UiApp`] with [`FakeHost`] directly
    /// ([`FakeHost::begin_event`], [`UiApp::handle`], [`UiApp::post`] with the scope it returns,
    /// [`FakeHost::end_event`], then [`FakeHost::take_clipboard_answer`] and `handle(ClipboardText)`).
    pub fn post(&mut self, messages: impl IntoIterator<Item = A::Msg>) -> &mut Self {
        if !self.host.exited()
            && let Some(scope) = self.scope
        {
            self.app.post(scope, messages, &mut self.host);
            // `post` cũng có thể xin đọc clipboard (`UiCx`); câu trả lời tới ngay sau. Host đã đóng sự kiện gần nhất nên lần xin
            // ở ngoài cử chỉ (`Err(NotAllowed)`); `UiApp` ghi nhận nó vào sự kiện của scope (lần `handle` gần nhất), trừ khi sự
            // kiện đó là `ClipboardText`.
            self.deliver_clipboard_answers();
            self.drain_redraws();
        }
        self
    }

    /// Experimental: Primary-button click at the middle of the visible part of widget `id`: move, press, release. The
    /// visible part is the region hit-test uses (box intersected with the input index clip, that clip already cut to
    /// the window), so the click point is always inside the window and inside the accepted hit-test region. The click
    /// is by coordinates so another widget covering it receives it instead (just as for a user).
    ///
    /// # Panics
    /// If `id` is not in the latest frame's tree, or the visible part is empty (entirely cut off, outside the window,
    /// or width or height 0): the message names the id and its region. To click an arbitrary point use
    /// [`Harness::click_at`].
    pub fn click(&mut self, id: &WidgetId) -> &mut Self {
        let region = self
            .app
            .effective_hit_rect(id)
            .unwrap_or_else(|| panic!("click: widget {id} is not in the tree of the latest frame"));
        let (x1, y1) = (region.origin.x, region.origin.y);
        let (x2, y2) = (x1 + region.size.width, y1 + region.size.height);
        // `!(rộng > 0 && cao > 0)`: NaN cũng là rỗng.
        assert!(
            region.size.width > 0.0 && region.size.height > 0.0,
            "click: no part of widget {id} is visible in the window (box ∩ clip ∩ window = {region:?})"
        );
        self.click_at(Point::new((x1 + x2) / 2.0, (y1 + y2) / 2.0))
    }

    /// Experimental: Primary-button click at `p` (dp): move, press, release.
    pub fn click_at(&mut self, p: Point) -> &mut Self {
        self.hover(p);
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.send(PlatformEvent::pointer_button(
                PointerButton::Primary,
                state,
                p,
            ));
        }
        self
    }

    /// Experimental: Presses and releases a key combination such as `"Ctrl+Shift+P"` or `"Tab"` (syntax of
    /// [`KeyChord::parse`]). Only sends key events, NOT `TextInput` (use [`Harness::type_text`]). A character key with
    /// Shift is sent uppercase, like a real keyboard.
    ///
    /// # Panics
    /// If `chord` cannot be parsed.
    // Không dựng `Modifiers` bằng literal (struct có thể mở rộng ở engine).
    #[allow(clippy::field_reassign_with_default)]
    pub fn press(&mut self, chord: &str) -> &mut Self {
        let chord = KeyChord::parse(chord)
            .unwrap_or_else(|e| panic!("press: invalid key combination `{chord}`: {e}"));
        let key = match chord.key() {
            ChordKey::Named(named) => Key::Named(*named),
            ChordKey::Char(c) if chord.shift() => Key::Character(c.to_uppercase()),
            ChordKey::Char(c) => Key::Character(c.clone()),
        };
        let mut modifiers = Modifiers::default();
        modifiers.ctrl = chord.ctrl();
        modifiers.shift = chord.shift();
        modifiers.alt = chord.alt();
        modifiers.logo = chord.logo();
        self.key_event(key, modifiers)
    }

    /// Experimental: Presses and releases a named key, with no modifiers.
    pub fn key(&mut self, k: NamedKey) -> &mut Self {
        self.key_event(Key::Named(k), Modifiers::default())
    }

    /// Nhấn rồi nhả: phím vật lý do engine đoán theo bố cục US (`PlatformEvent::key`), cùng giá trị ở hai lần.
    fn key_event(&mut self, key: Key, modifiers: Modifiers) -> &mut Self {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.send(PlatformEvent::key(key.clone(), state, false, modifiers));
        }
        self
    }

    /// Experimental: Types text (one `TextInput`), like a keyboard or an IME that committed text.
    pub fn type_text(&mut self, s: &str) -> &mut Self {
        self.send(PlatformEvent::TextInput(s.to_owned()))
    }

    /// Experimental: Sends an `ImePreedit` (IME text being composed, with a cursor range if any).
    pub fn ime_preedit(&mut self, text: &str, cursor: Option<(usize, usize)>) -> &mut Self {
        self.send(PlatformEvent::ime_preedit(text.to_owned(), cursor))
    }

    /// Experimental: Moves the pointer to `p` (dp).
    pub fn hover(&mut self, p: Point) -> &mut Self {
        self.send(PlatformEvent::pointer_moved(p))
    }

    /// Experimental: Scrolls `lines` lines vertically at `p`. Sign per engine/winit: positive moves content down
    /// (view toward the start), negative views toward the end; to scroll to the end pass a negative number.
    pub fn scroll_at(&mut self, p: Point, lines: f32) -> &mut Self {
        self.send(PlatformEvent::scroll(
            ScrollDelta::Lines { x: 0.0, y: lines },
            p,
        ))
    }

    /// Experimental: Sets the fake host's clipboard content ([`FakeHost::put_clipboard`]).
    pub fn put_clipboard(&mut self, text: &str) -> &mut Self {
        self.host.put_clipboard(text);
        self
    }

    /// Experimental: Sets the files on the fake host's clipboard ([`FakeHost::put_clipboard_files`]).
    pub fn put_clipboard_files(
        &mut self,
        files: impl IntoIterator<Item = impl Into<PathBuf>>,
    ) -> &mut Self {
        self.host.put_clipboard_files(files);
        self
    }

    /// Experimental: Sets the image on the fake host's clipboard ([`FakeHost::put_clipboard_image`]).
    pub fn put_clipboard_image(&mut self, image: DecodedImage) -> &mut Self {
        self.host.put_clipboard_image(image);
        self
    }

    /// Experimental: The window loses its GPU: every texture and mesh of the app is gone, creating new ones is
    /// `Error::DeviceLost`, and the app gets `PlatformEvent::Frame` with `FrameOutcome::GpuError`. Needs
    /// [`HarnessBuilder::simulated_gpu`]; without it only the event arrives. Like in a window, no frame comes until
    /// [`Harness::restore_gpu`], and the requests for one become one frame there. Only [`Harness::render`] still forces one.
    pub fn lose_gpu(&mut self) -> &mut Self {
        self.host.lose_gpu();
        let lost = Error::DeviceLost("the simulated GPU is lost".into());
        self.send(PlatformEvent::Frame(FrameOutcome::GpuError(lost)))
    }

    /// Experimental: The window has a GPU again, without the old textures and meshes: the app gets
    /// `PlatformEvent::GpuRestored`, where it creates them again, and then a frame, like in a window. Call it after
    /// [`Harness::lose_gpu`]: the event arrives in any case, but a GPU that was not lost keeps what is on it.
    pub fn restore_gpu(&mut self) -> &mut Self {
        self.host.restore_gpu();
        self.dispatch(PlatformEvent::GpuRestored);
        self.host.request_redraw();
        self.drain_redraws();
        self
    }

    /// Experimental: Changes the material behind the view ([`FakeHost::set_window_material`]) from the next frame on. For
    /// a window that has one from the start, use [`HarnessBuilder::window_material`].
    pub fn set_window_material(&mut self, material: Option<WindowMaterial>) -> &mut Self {
        self.host.set_window_material(material);
        self
    }

    /// Experimental: Turns the fake host's clipboard on/off ([`FakeHost::set_clipboard_available`]).
    pub fn set_clipboard_available(&mut self, available: bool) -> &mut Self {
        self.host.set_clipboard_available(available);
        self
    }

    /// Experimental: How the fake host applies clipboard writes ([`FakeHost::set_clipboard_write`]).
    pub fn set_clipboard_write(&mut self, mode: FakeClipboardWrite) -> &mut Self {
        self.host.set_clipboard_write(mode);
        self
    }

    /// Experimental: The tree a screen reader sees. Needs [`HarnessBuilder::accessibility`].
    ///
    /// # Panics
    /// If the UI has sent no tree.
    pub fn accessibility_tree(&self) -> &AccessTree {
        self.host
            .accessibility_tree()
            .expect("the UI has not sent an accessibility tree yet")
    }

    /// Experimental: The innermost node whose name contains `text`, the first one in reading order: a paragraph, a heading, a
    /// link or a code block of [`Element::markdown`](crate::widgets::markdown), a label, a button. Click it with
    /// [`Harness::click_at`] and its [`bounds`](AccessNode::bounds).
    pub fn accessible_text(&self, text: &str) -> Option<(AccessNodeId, &AccessNode)> {
        let tree = self.accessibility_tree();
        let mut stack = vec![tree.root()];
        let mut found = None;
        while let Some(id) = stack.pop() {
            let Some(node) = tree.node(id) else { continue };
            if node.name().is_some_and(|name| name.contains(text)) {
                found = Some((id, node));
                // Chỉ còn tìm bên trong nó.
                stack.clear();
            }
            stack.extend(node.children().iter().rev());
        }
        found
    }

    /// Experimental: The first node with `role` and `name` in reading order.
    pub fn accessible(&self, role: AccessRole, name: &str) -> Option<(AccessNodeId, &AccessNode)> {
        let tree = self.accessibility_tree();
        let mut stack = vec![tree.root()];
        while let Some(id) = stack.pop() {
            let node = tree.node(id)?;
            if node.role() == role && node.name() == Some(name) {
                return Some((id, node));
            }
            stack.extend(node.children().iter().rev());
        }
        None
    }

    /// Experimental: Asks for `action` on `target`, as a screen reader does.
    pub fn accessibility_action(
        &mut self,
        target: AccessNodeId,
        action: AccessAction,
    ) -> &mut Self {
        self.send(PlatformEvent::accessibility_action(target, action))
    }

    /// Experimental: The window gains or loses focus.
    pub fn window_focus(&mut self, yes: bool) -> &mut Self {
        self.send(PlatformEvent::FocusChanged(yes))
    }

    /// Experimental: The widget holding keyboard focus.
    pub fn focused(&self) -> Option<WidgetId> {
        self.app.runtime().focused().cloned()
    }

    /// Experimental: The consecutive click count of the latest press (virtual 500 ms timer).
    pub fn click_count(&self) -> u32 {
        self.app.click_count()
    }

    /// Experimental: Widgets the user can reach in the latest frame (see
    /// [`UiApp::interactive_ids`](crate::app::UiApp::interactive_ids): with a modal it only includes the topmost
    /// modal's subtree), to feed into [`audit_targets`](crate::testing::audit_targets).
    pub fn interactive_ids(&self) -> Vec<WidgetId> {
        self.app.interactive_ids()
    }

    /// Experimental: Advances virtual time by `by`, stepping to **each deadline** one at a time: sets the virtual clock
    /// exactly to the next deadline (if `<=` the target), fires the timers due then in order (app timers become
    /// `Timer(id)`; redraw timers merge into one `RedrawRequested`), emits the resulting frames and then continues. So
    /// timers set in a hook count from the deadline just fired and repeating timer chains (caret blink, double click)
    /// fire the full number of times.
    ///
    /// Once the app has asked to exit ([`Harness::exited`]) it stops at once, firing no further timers or frames.
    ///
    /// # Panics
    /// If `now + by` overflows `Instant` (cannot advance the full `by`; avoids a test silently continuing with a
    /// frozen clock), if the app keeps setting timers due at the current instant (more than 64 times in a row without
    /// time advancing), or requests frames itself forever (see [`Harness::send`]).
    pub fn advance(&mut self, by: Duration) -> &mut Self {
        let now = self.host.now();
        let target = now.checked_add(by).unwrap_or_else(|| {
            panic!("Harness::advance({by:?}) overflows Instant: virtual time cannot move that far")
        });
        let mut stalled = 0;
        while let Some(deadline) = self.host.next_deadline().filter(|d| *d <= target) {
            if self.host.exited() {
                // Như vòng lặp headless của engine: app đã xin thoát thì không phát gì nữa, kể cả hẹn đã đến hạn.
                return self;
            }
            if deadline <= self.host.now() {
                stalled += 1;
                assert!(
                    stalled <= MAX_CASCADE,
                    "the app keeps setting timers that are due at once: more than {MAX_CASCADE} timers without time moving forward"
                );
            } else {
                stalled = 0;
            }
            self.fire_due(deadline);
        }
        if self.host.exited() {
            return self;
        }
        // Không còn hẹn nào `<= target`: chỉ còn đặt đồng hồ tới đích.
        let rest = self.host.advance_to(target);
        debug_assert!(rest.is_empty(), "due timers have not fired: {rest:?}");
        self
    }

    /// Đặt đồng hồ ảo tới `deadline`, bắn mọi hẹn đến hạn rồi phát các khung hệ quả.
    fn fire_due(&mut self, deadline: Instant) {
        let mut redraw_due = false;
        for timer in self.host.advance_to(deadline) {
            match timer {
                FiredTimer::Notify(id) => self.dispatch(PlatformEvent::Timer(id)),
                FiredTimer::Redraw(_) => redraw_due = true,
            }
        }
        if redraw_due {
            self.dispatch(PlatformEvent::RedrawRequested);
        }
        self.drain_redraws();
    }

    /// Experimental: The system says `event` about the notification at `index` of [`FakeHost::notifications`]. Needs the Cargo feature
    /// `notifications`.
    ///
    /// # Panics
    /// If the application did not send that many.
    #[cfg(feature = "notifications")]
    pub fn send_notification_event(&mut self, index: usize, event: NotificationEvent) -> &mut Self {
        assert!(
            self.host.send_notification_event(index, event),
            "the application sent no notification {index}"
        );
        if self.app.has_notification_events() {
            self.dispatch(PlatformEvent::Woken);
        }
        self.drain_redraws();
        self
    }

    /// Experimental: [`FakeHost::refuse_notifications`]. Needs the Cargo feature `notifications`.
    #[cfg(feature = "notifications")]
    pub fn refuse_notifications(&mut self, error: Option<NotificationError>) -> &mut Self {
        self.host.refuse_notifications(error);
        self
    }

    /// Experimental: [`FakeHost::refuse_open_file`]. Needs the Cargo feature `open-file`.
    #[cfg(feature = "open-file")]
    pub fn refuse_open_file(
        &mut self,
        error: Option<crate::engine::open_file::OpenFileError>,
    ) -> &mut Self {
        self.host.refuse_open_file(error);
        self
    }

    /// Experimental: [`FakeHost::refuse_open_link`]. Needs the Cargo feature `open-file`.
    #[cfg(feature = "open-file")]
    pub fn refuse_open_link(
        &mut self,
        error: Option<crate::engine::open_file::OpenLinkError>,
    ) -> &mut Self {
        self.host.refuse_open_link(error);
        self
    }

    /// Experimental: Clicks the icon in the fake tray. Needs the Cargo feature `tray`.
    ///
    /// # Panics
    /// If there is no icon ([`FakeHost::tray`]); the same goes for the next three functions.
    #[cfg(feature = "tray")]
    pub fn activate_tray(&mut self) -> &mut Self {
        self.send_tray_event(TrayEvent::activated())
    }

    /// Experimental: Chooses the item `key` in the menu of the icon. An unknown key does nothing, like a click that arrives
    /// after the item is gone. Needs the Cargo feature `tray`.
    #[cfg(feature = "tray")]
    pub fn choose_tray(&mut self, key: &str) -> &mut Self {
        self.send_tray_event(TrayEvent::menu_item(key))
    }

    /// Experimental: The desktop shows the icon, or no longer does. A test says this itself: a new icon is
    /// [`TrayStatus::Waiting`](crate::tray::TrayStatus::Waiting). Needs the Cargo feature `tray`.
    #[cfg(feature = "tray")]
    pub fn set_tray_shown(&mut self, shown: bool) -> &mut Self {
        self.send_tray_event(TrayEvent::icon_changed(shown))
    }

    /// Experimental: The tray stops for good, with `error`. Needs the Cargo feature `tray`.
    #[cfg(feature = "tray")]
    pub fn stop_tray(&mut self, error: TrayError) -> &mut Self {
        self.send_tray_event(TrayEvent::stopped(error))
    }

    #[cfg(feature = "tray")]
    fn send_tray_event(&mut self, event: TrayEvent) -> &mut Self {
        assert!(
            self.host.send_tray_event(event),
            "there is no icon in the tray"
        );
        self.deliver_tray_events();
        self.drain_redraws();
        self
    }

    /// Experimental: Forces one frame (as when the operating system asks for a repaint) and returns the list just
    /// presented. Use after modifying the app with [`Harness::app_mut`]. This frame is also counted in
    /// [`Harness::redraw_count`].
    ///
    /// # Panics
    /// If the frame presents nothing (no `draw`, including when the app has exited): avoids returning the previous
    /// frame's old list as if new.
    pub fn render(&mut self) -> &DisplayList {
        let before = self.draws;
        self.dispatch(PlatformEvent::RedrawRequested);
        self.drain_redraws();
        assert!(
            self.draws > before,
            "RedrawRequested did not present a display list"
        );
        self.presented
            .as_ref()
            .expect("a present leaves a display list")
    }

    /// Experimental: The list of the latest present (including the first frame).
    pub fn presented(&self) -> Option<&DisplayList> {
        self.presented.as_ref()
    }

    /// Experimental: Whether the app has asked to exit (`cx.exit()`). From then on Harness emits no further events,
    /// timers or frames.
    pub fn exited(&self) -> bool {
        self.host.exited()
    }

    /// Number of `RedrawRequested` emitted to the app since the first frame.
    pub fn redraw_count(&self) -> usize {
        self.redraws - self.redraws_base
    }

    /// Number of times `Ui::view` has run since the first frame.
    pub fn view_count(&self) -> usize {
        self.app.view_count() - self.views_base
    }

    /// Number of lists presented (with `draw`) since the first frame.
    pub fn draw_count(&self) -> usize {
        self.draws - self.draws_base
    }

    /// The inner application.
    pub fn app(&self) -> &A {
        self.app.app()
    }

    /// The inner application, mutable (marks `view` for rebuild at the next frame; call
    /// [`Harness::render`] to see it at once).
    pub fn app_mut(&mut self) -> &mut A {
        self.app.app_mut()
    }

    /// The inner `UiApp`.
    pub fn ui_app(&self) -> &UiApp<A> {
        &self.app
    }

    /// Chỉ lượt đo hàng danh sách của một khung vẽ lại (`UiApp::measure_list_rows`, đúng hàm mà `redraw` gọi), không vẽ:
    /// để đo hiệu năng của riêng lượt đó (test trong crate).
    #[cfg(test)]
    pub(crate) fn measure_list_rows(&mut self) {
        self.app.measure_list_rows(&mut self.host);
    }

    /// Test: một `App::event` của engine gọi `handle(event)` rồi `post(messages)` với scope nó trả: host mở sự kiện
    /// (`FakeHost::begin_event`), `handle`, `post`, host đóng sự kiện (`FakeHost::end_event`), rồi câu trả lời clipboard
    /// của cả sự kiện (nếu có), rồi các khung như [`send`](Self::send). Khác [`post`](Self::post) gọi riêng: lần xin đọc của
    /// `post` ở đây nằm trong sự kiện của host (cử chỉ nếu `event` là phím hay nút chuột) và gộp với lần xin của `handle`.
    #[cfg(test)]
    pub(crate) fn send_with_post(
        &mut self,
        event: PlatformEvent,
        messages: impl IntoIterator<Item = A::Msg>,
    ) -> &mut Self {
        self.dispatch_with(event, Some(messages.into_iter().collect()));
        self.drain_redraws();
        self
    }

    /// The layout of the most recently built frame.
    pub fn layout(&self) -> &LayoutTree {
        self.app.layout()
    }

    /// A widget's rect (dp) in the latest layout.
    pub fn rect_of(&self, id: &WidgetId) -> Option<Rect> {
        self.app.layout().get(id).map(|node| node.rect)
    }

    /// The fake host (virtual time, pointer, IME area, exit flag...).
    pub fn host(&self) -> &FakeHost {
        &self.host
    }

    /// Đưa đúng một sự kiện vào app rồi mô phỏng ranh giới sự kiện của engine.
    fn dispatch(&mut self, event: PlatformEvent) {
        self.dispatch_with(event, None);
    }

    /// Như [`dispatch`](Self::dispatch); `messages` có thì `post` chúng với scope của `handle`, **trước** khi host đóng sự
    /// kiện (cùng một `App::event`).
    fn dispatch_with(&mut self, event: PlatformEvent, messages: Option<Vec<A::Msg>>) {
        if self.host.exited() {
            return;
        }
        let is_redraw = event == PlatformEvent::RedrawRequested;
        if is_redraw {
            // Như `pump` của engine: xử lý `RedrawRequested` là phục vụ mọi yêu cầu vẽ đang chờ (gộp thành
            // một); yêu cầu phát sinh trong chính khung này mới tạo khung kế tiếp.
            self.host.take_redraw_request();
        }
        self.host.begin_event(&event);
        let scope = self.app.handle(event.clone(), &mut self.host);
        self.scope = Some(scope);
        if let Some(messages) = messages {
            self.app.post(scope, messages, &mut self.host);
        }
        if is_redraw {
            self.redraws += 1;
        }
        if let Some(list) = self.host.end_event(&event) {
            self.draws += 1;
            self.presented = Some(list);
        }
        self.deliver_clipboard_answers();
        self.deliver_tray_events();
        #[cfg(feature = "notifications")]
        if self.app.has_notification_events() {
            self.dispatch(PlatformEvent::Woken);
        }
    }

    /// Như engine: sự kiện của khay đánh thức vòng lặp.
    fn deliver_tray_events(&mut self) {
        #[cfg(feature = "tray")]
        if self.host.take_tray_wake() {
            self.dispatch(PlatformEvent::Woken);
        }
    }

    /// Như engine: câu trả lời clipboard tới ngay sau sự kiện đã xin, trước khung kế. Xin trong lúc xử lý chính câu trả
    /// lời thì bị bỏ (`FakeHost`), nên không lặp. Thứ tự của engine: văn bản, tệp, ảnh; lấy đủ cả ba trước khi giao vì mỗi lần
    /// giao lại đi qua đây.
    fn deliver_clipboard_answers(&mut self) {
        let text = self.host.take_clipboard_answer();
        let files = self.host.take_clipboard_files_answer();
        let image = self.host.take_clipboard_image_answer();
        let answers = [
            text.map(PlatformEvent::ClipboardText),
            files.map(PlatformEvent::ClipboardFiles),
            image.map(PlatformEvent::ClipboardImage),
        ];
        for answer in answers.into_iter().flatten() {
            self.dispatch(answer);
        }
    }

    /// Phát `RedrawRequested` chừng nào host còn yêu cầu vẽ (gộp thành một mỗi vòng).
    fn drain_redraws(&mut self) {
        for _ in 0..MAX_CASCADE {
            // Cửa sổ ẩn hay mất GPU không có khung; yêu cầu vẽ chờ tới khi nó hiện lại, hay có GPU lại.
            let waits = self.host.window_hidden() || self.host.gpu_lost();
            if self.host.exited() || waits || !self.host.take_redraw_request() {
                return;
            }
            self.dispatch(PlatformEvent::RedrawRequested);
        }
        panic!("the app keeps asking for frames: more than {MAX_CASCADE} frames after one event");
    }
}

/// Experimental: Configures a [`Harness`] before running. Only [`HarnessBuilder::start`] sends the first `Resized`
/// to the app, so the app's startup hook runs exactly once even though a scale or text measurer was chosen.
pub struct HarnessBuilder<A: Ui>
where
    A::Msg: Clone + 'static,
{
    app: A,
    viewport: Size,
    scale: f32,
    host: FakeHost,
}

impl<A: Ui> HarnessBuilder<A>
where
    A::Msg: Clone + 'static,
{
    /// Experimental: Sets the scale factor of the first `Resized` (default 1).
    #[must_use]
    pub fn scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Experimental: Sets the host's text measurer (default
    /// [`FixedAdvanceMeasure`](crate::layouts::FixedAdvanceMeasure) 0.5 em).
    #[must_use]
    pub fn measure(mut self, measure: impl TextMeasure + 'static) -> Self {
        self.host.set_measure(measure);
        self
    }

    /// Experimental: Sets the host's caret measurer for text input fields ([`FakeHost::set_caret_metrics`]).
    #[must_use]
    pub fn caret_metrics(
        mut self,
        metrics: impl crate::widgets::text_input::CaretMetrics + 'static,
    ) -> Self {
        self.host.set_caret_metrics(metrics);
        self
    }

    /// Experimental: Runs as if a screen reader were on (default off): the UI sends its tree with every frame that
    /// changes it. Read it with [`Harness::accessibility_tree`].
    #[must_use]
    pub fn accessibility(mut self, on: bool) -> Self {
        self.host.set_accessibility_active(on);
        self
    }

    /// Experimental: A GPU from the first event on that gives out handles of textures and meshes and draws nothing (default
    /// off: both are refused; see [`FakeHost::set_simulated_gpu`]). [`Harness::lose_gpu`] and [`Harness::restore_gpu`] play
    /// the loss of a real one, and `harness.host().live_meshes()` counts what the app holds.
    #[must_use]
    pub fn simulated_gpu(mut self, on: bool) -> Self {
        self.host.set_simulated_gpu(on);
        self
    }

    /// Experimental: A window with this material behind the view from the first event on, as if this computer could show it
    /// (default `None`, like the engine without a window; see [`FakeHost::set_window_material`]).
    #[must_use]
    pub fn window_material(mut self, material: Option<WindowMaterial>) -> Self {
        self.host.set_window_material(material);
        self
    }

    /// Experimental: Sends the first `Resized`, builds the first frame and returns the [`Harness`] (counters count from
    /// after that frame).
    pub fn start(self) -> Harness<A> {
        let mut harness = Harness {
            app: UiApp::new(self.app),
            host: self.host,
            scope: None,
            viewport: self.viewport,
            scale: self.scale,
            presented: None,
            redraws: 0,
            draws: 0,
            redraws_base: 0,
            draws_base: 0,
            views_base: 0,
        };
        harness.start();
        harness
    }
}

impl<A: Ui> std::fmt::Debug for Harness<A>
where
    A::Msg: Clone + 'static,
{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Harness")
            .field("viewport", &self.viewport)
            .field("scale", &self.scale)
            .field("redraw_count", &self.redraw_count())
            .field("view_count", &self.view_count())
            .field("draw_count", &self.draw_count())
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::UiCx;
    use crate::components::Element;
    use crate::engine::clipboard::ClipboardError;
    use crate::runtime::EventFlow;
    use crate::widgets::text_input::TextInput;

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Edit(String),
        Ask,
    }

    /// Một ô nhập; `Msg::Ask` xin đọc clipboard qua `UiCx`; ghi lại mọi câu trả lời tới app.
    #[derive(Default)]
    struct Asker {
        text: String,
        answers: Vec<Result<String, ClipboardError>>,
    }

    impl Ui for Asker {
        type Msg = Msg;

        fn update(&mut self, msg: Msg) {
            if let Msg::Edit(text) = msg {
                self.text = text;
            }
        }

        fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
            match msg {
                Msg::Ask => cx.request_clipboard_text(),
                other => self.update(other),
            }
        }

        fn on_platform_event(&mut self, event: &PlatformEvent, _cx: &mut UiCx<'_>) -> EventFlow {
            if let PlatformEvent::ClipboardText(answer) = event {
                self.answers.push(answer.clone());
            }
            EventFlow::Continue
        }

        fn view(&self) -> Element<Msg> {
            Element::text_input(TextInput::new(self.text.clone(), Msg::Edit)).with_key("field")
        }
    }

    /// Ô `ab` có focus, clipboard `XY`.
    fn started() -> Harness<Asker> {
        let app = Asker {
            text: "ab".to_owned(),
            ..Asker::default()
        };
        let mut h = Harness::new(app, Size::new(300.0, 200.0));
        h.put_clipboard("XY");
        h.key(NamedKey::Tab);
        assert!(h.focused().is_some(), "ô có focus");
        h
    }

    /// Lần nhấn và lần nhả của `key`, kèm Ctrl khi `ctrl`.
    // Không dựng `Modifiers` bằng literal (struct có thể mở rộng ở engine).
    #[allow(clippy::field_reassign_with_default)]
    fn key_events(key: Key, ctrl: bool) -> [PlatformEvent; 2] {
        let mut m = Modifiers::default();
        m.ctrl = ctrl;
        [ButtonState::Pressed, ButtonState::Released]
            .map(|state| PlatformEvent::key(key.clone(), state, false, m))
    }

    /// Nên sửa: `send_with_post` là một `App::event` gọi `handle` rồi `post`: host mở sự
    /// kiện, `handle`, `post`, host đóng sự kiện, rồi câu trả lời. (a) Ctrl+V và `post([xin đọc])`: lần xin của `post` trong
    /// cử chỉ được đọc, và **một** câu trả lời tới cả ô (dán) lẫn app. (b) Phím không xin gì (End) và `post([xin đọc])`: app
    /// nhận câu đọc được.
    #[test]
    fn send_with_post_reads_the_clipboard_in_the_same_event() {
        let cases = [
            ("a", Key::Character("v".into()), true, "abXY"),
            ("b", Key::Named(NamedKey::End), false, "ab"),
        ];
        for (name, key, ctrl, text) in cases {
            let mut h = started();
            let [pressed, released] = key_events(key, ctrl);
            h.send_with_post(pressed, [Msg::Ask]);
            h.send(released);
            assert_eq!(h.app().text, text, "({name}) chữ của ô");
            assert_eq!(
                h.app().answers,
                [Ok("XY".to_owned())],
                "({name}) câu app nhận"
            );
        }
    }

    /// `Harness::post` gọi riêng chạy **sau** khi sự kiện của host đã đóng: với host nó ở ngoài cử chỉ, nên lần xin đọc của
    /// nó bị từ chối (`Err(NotAllowed)`) dù ngay sau một phím, và câu của nó tới riêng, sau câu mà phím đã xin.
    #[test]
    fn a_standalone_post_reads_outside_the_gesture() {
        let mut h = started();
        let [pressed, released] = key_events(Key::Character("v".into()), true);
        h.send(pressed);
        h.post([Msg::Ask]);
        h.send(released);
        assert_eq!(h.app().text, "abXY");
        assert_eq!(h.app().answers, [Err(ClipboardError::NotAllowed)]);
    }
}
