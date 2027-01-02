//! [`FakeHost`]: môi trường giả cho [`UiHost`], dùng thời gian ảo.

use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(feature = "tray")]
use std::sync::MutexGuard;
#[cfg(any(feature = "tray", feature = "notifications"))]
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::app::UiHost;
use crate::engine::accessibility::AccessTree;
use crate::engine::clipboard::{ClipboardError, MAX_CLIPBOARD_TEXT_BYTES};
use crate::engine::display_list::{DisplayList, Primitive};
#[cfg(feature = "file-dialog")]
use crate::engine::file_dialog::FileDialog;
use crate::engine::geometry::{Color, Rect, Size};
use crate::engine::graphics::image::{DecodeLimits, DecodedImage};
use crate::engine::graphics::texture::TextureHandle;
use crate::engine::graphics::{MeshData, MeshHandle, MeshStatus};
use crate::engine::input::CursorIcon;
#[cfg(feature = "open-file")]
use crate::engine::open_file::{OpenFileError, OpenLinkError, check_link};
#[cfg(feature = "notifications")]
use crate::engine::platform::notification::{Notification, NotificationError, NotificationEvent};
#[cfg(feature = "tray")]
use crate::engine::platform::tray::{TrayConfig, TrayError, TrayEvent, TrayMenu};
use crate::engine::platform::{
    PlatformEvent, RedrawMode, SystemTheme, WindowCommand, WindowMaterial,
};
use crate::engine::scheduler::{Proxy, TimerId};
use crate::engine::text::{FontFamily, FontFamilyInfo, FontId, TextStyle, TextSystem};
use crate::engine::time::Instant;
use crate::engine::{Diagnostics, Error};
#[cfg(feature = "notifications")]
use crate::host::NotifierHandle;
#[cfg(feature = "tray")]
use crate::host::TrayHandle;
use crate::host::no_renderer;
use crate::layouts::{FixedAdvanceMeasure, TextMeasure};
use crate::widgets::text_input::CaretMetrics;
use pavo_engine::graphics::SimulatedGpu;
use pavo_engine::scheduler::Scheduler;

/// Experimental: How [`FakeHost`]'s fake clipboard applies an accepted (`Ok`) write, so tests can simulate the
/// operating system ([`FakeHost::set_clipboard_write`]). The engine does not report OS write errors, so all three
/// return `Ok`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum FakeClipboardWrite {
    /// Writes every byte exactly (default).
    #[default]
    Store,
    /// The operating system refuses without saying: old content is kept, a read back sees the old content. If the old
    /// content equals the written string, the read back still matches (cut still deletes, the text is still in the
    /// clipboard): read back confirms the content at read time.
    Ignore,
    /// The operating system normalizes line breaks: each `\n` is stored as `\r\n`.
    CrLf,
}

/// Experimental: A timer that came due when [`FakeHost::advance`] ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FiredTimer {
    /// A timer created with `set_timer_after`: the app receives `PlatformEvent::Timer(id)`.
    Notify(TimerId),
    /// A timer created with `request_redraw_after`: the app receives `PlatformEvent::RedrawRequested`.
    Redraw(TimerId),
}

/// Experimental: A fake UI environment. Measures text with a [`TextMeasure`] (default
/// [`FixedAdvanceMeasure`]), virtual time only advances when [`FakeHost::advance`] is called, records the commands the
/// UI sent (draw, cursor, IME area, redraw requests, exit, redraw mode).
///
/// An in-memory clipboard (starting empty) following the pinned `Context` rules, so input field rules can be tested
/// without touching the system clipboard:
/// - write ([`UiHost::set_clipboard_text`]): `Err(TooLarge)` over `MAX_CLIPBOARD_TEXT_BYTES`; when the window is not
///   focused the command is dropped yet still `Ok`, like the engine. Unlike the engine: a write takes effect
///   immediately (the engine applies it after the event; the last write wins in both), and
///   [`FakeHost::set_clipboard_available`]`(false)` gives `Err(Unavailable)` (a host with no clipboard).
///   [`FakeHost::set_clipboard_write`] simulates the OS dropping a write without saying, or normalizing line breaks;
/// - read ([`UiHost::request_clipboard_text`]): only allowed when the request is sent while handling a `Key` or
///   `PointerButton` that [`FakeHost::begin_event`] announced, and the window has focus (per the last `FocusChanged`
///   `begin_event` saw); otherwise
///   `Err(NotAllowed)`. Empty: `Err(NotText)`; off: `Err(Unavailable)`. Priority when several errors apply:
///   `NotAllowed` (judged at request time), then `Unavailable`, `TooLarge`, `NotText` (judged when the answer is
///   taken): a request outside a gesture or with an unfocused window is `Err(NotAllowed)` even when the clipboard is
///   off. Several requests in one event: one answer; a request
///   while handling `ClipboardText`: dropped. The answer is taken with [`FakeHost::take_clipboard_answer`];
///   [`Harness`](crate::testing::Harness) delivers it right after the requesting event, like the engine;
/// - files and an image ([`UiHost::request_clipboard_files`], [`UiHost::request_clipboard_image`]): the same gate, and each
///   kind has its own content and answer. Nothing there: `Err(NoFiles)`, `Err(NoImage)`; an image over the limits of the
///   request: `Err(Image(Error::Budget(..)))`. A request while handling an answer of any kind is dropped. Unlike the
///   engine, the three contents do not replace each other, and an image is ready at once.
///
/// `Debug` prints only the clipboard's length, not its content.
///
/// Fonts ([`UiHost::load_font`], [`UiHost::set_generic`]) go to a real engine `TextSystem` without the fonts of the
/// machine: a broken file is an error, a good one gives a real `FontId` and changes the text generation. The text
/// measurer above does not use them, and [`UiHost::system_font`] always finds nothing. [`UiHost::font_families`] and
/// [`UiHost::find_font`] know the loaded fonts only.
///
/// Textures and meshes are refused with `Error::Device`, like by a host without a renderer, until
/// [`FakeHost::set_simulated_gpu`] turns on a GPU that gives out handles and draws nothing.
///
/// All `TimerId`s are issued by the same real engine `Scheduler` so they are unique within a `FakeHost`. `proxy()`
/// is always `None` (the engine does not allow building a `Proxy` from outside).
pub struct FakeHost {
    measure: Box<dyn TextMeasure>,
    caret: Option<Box<dyn CaretMetrics>>,
    /// Thế hệ chữ trả ở [`UiHost::text_generation`]: tăng mỗi lần bản đo chữ hay bản đo con trỏ đổi.
    text_generation: u64,
    /// Phông app đã nạp; dựng ở lần nạp đầu.
    fonts: Option<TextSystem>,
    now: Instant,
    scheduler: Scheduler,
    kinds: HashMap<TimerId, bool>,
    pending_draw: Option<DisplayList>,
    cursor: CursorIcon,
    ime_area: Option<Rect>,
    /// Mọi lần gọi `set_ime_allowed`, theo thứ tự.
    ime_allowed: Vec<bool>,
    redraw_requested: bool,
    exited: bool,
    system_theme: Option<SystemTheme>,
    window_material: Option<WindowMaterial>,
    /// `clear` của sự kiện đang chạy; thành `cleared` cùng khung được present.
    pending_clear: Option<Color>,
    cleared: Option<Color>,
    mode: RedrawMode,
    clipboard: FakeClipboard,
    accessibility: FakeAccessibility,
    /// `None`: host không có bộ vẽ.
    gpu: Option<SimulatedGpu>,
    /// Vật 3D bị bỏ vì tay cầm chết, cộng dồn qua các khung đã present.
    mesh_draws_skipped: u64,
    /// Hộp chọn tệp đang mở.
    #[cfg(feature = "file-dialog")]
    file_dialog: Option<FileDialog>,
    /// Mọi tệp đã nhận mở, và lý do từ chối những tệp sau.
    #[cfg(feature = "open-file")]
    opened_files: Vec<PathBuf>,
    #[cfg(feature = "open-file")]
    refuses_open_file: Option<OpenFileError>,
    /// Như hai trường trên, cho liên kết.
    #[cfg(feature = "open-file")]
    opened_links: Vec<String>,
    #[cfg(feature = "open-file")]
    refuses_open_link: Option<OpenLinkError>,
    can_hide_window: bool,
    window_hidden: bool,
    #[cfg(feature = "tray")]
    tray: FakeTray,
    #[cfg(feature = "notifications")]
    notifications: FakeNotifications,
}

/// Thông báo đã nhận và hàm nhận tin của nó.
#[cfg(feature = "notifications")]
type Received = (Notification, Box<dyn FnMut(NotificationEvent) + Send>);

/// Nơi hiện thông báo giả của [`FakeHost`].
#[cfg(feature = "notifications")]
#[derive(Default)]
struct FakeNotifications {
    received: Arc<Mutex<Vec<Received>>>,
    refuses: Option<NotificationError>,
}

#[cfg(feature = "notifications")]
struct FakeNotifier(Arc<Mutex<Vec<Received>>>);

#[cfg(feature = "notifications")]
impl NotifierHandle for FakeNotifier {
    fn send(
        &self,
        notification: Notification,
        on_event: Box<dyn FnMut(NotificationEvent) + Send>,
    ) -> Result<(), NotificationError> {
        let mut received = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        received.push((notification, on_event));
        Ok(())
    }
}

/// Khay giả của [`FakeHost`].
#[cfg(feature = "tray")]
#[derive(Default)]
struct FakeTray {
    /// Icon đang có; tay cầm của `UiApp` sửa và xoá nó.
    icon: Arc<Mutex<Option<TrayConfig>>>,
    on_event: Option<Box<dyn FnMut(TrayEvent) + Send>>,
    refuses: Option<TrayError>,
    opened: usize,
    /// Có sự kiện vừa gửi mà `UiApp` chưa nhận `Woken`.
    woken: bool,
}

/// Tay cầm của icon giả, theo luật của `Tray` trong engine.
#[cfg(feature = "tray")]
struct FakeTrayHandle(Arc<Mutex<Option<TrayConfig>>>);

#[cfg(feature = "tray")]
fn locked(icon: &Mutex<Option<TrayConfig>>) -> MutexGuard<'_, Option<TrayConfig>> {
    icon.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(feature = "tray")]
impl FakeTrayHandle {
    fn change(&self, change: impl FnOnce(&mut TrayConfig)) -> Result<(), TrayError> {
        let mut icon = locked(&self.0);
        let shown = icon.as_mut().ok_or(TrayError::Closed)?;
        let mut next = shown.clone();
        change(&mut next);
        next.validate()?;
        *shown = next;
        Ok(())
    }
}

#[cfg(feature = "tray")]
impl TrayHandle for FakeTrayHandle {
    fn set_tooltip(&self, text: String) -> Result<(), TrayError> {
        self.change(|icon| icon.tooltip = text)
    }

    fn set_icon(&self, image: DecodedImage) -> Result<(), TrayError> {
        self.change(|icon| icon.icon = image)
    }

    fn set_menu(&self, menu: TrayMenu) -> Result<(), TrayError> {
        self.change(|icon| icon.menu = menu)
    }
}

#[cfg(feature = "tray")]
impl Drop for FakeTrayHandle {
    fn drop(&mut self) {
        locked(&self.0).take();
    }
}

/// Trình đọc màn hình giả của [`FakeHost`].
#[derive(Default)]
struct FakeAccessibility {
    active: bool,
    tree: Option<AccessTree>,
    sent: usize,
}

/// Clipboard trong bộ nhớ của [`FakeHost`] và cổng cử chỉ, focus của engine (luật ở tài liệu của `FakeHost`).
#[derive(Default)]
struct FakeClipboard {
    text: Option<String>,
    /// [`FakeHost::set_clipboard_available`]`(false)`.
    unavailable: bool,
    /// [`FakeHost::set_clipboard_write`].
    write: FakeClipboardWrite,
    /// Sự kiện đang xử lý là `Key` hay `PointerButton` (đặt ở `begin_event`, xoá ở `end_event`).
    gesture: bool,
    /// Sự kiện đang xử lý là một câu trả lời clipboard: lần xin đọc bị bỏ.
    answering: bool,
    /// `FocusChanged(false)` là lần đổi focus cuối mà `begin_event` thấy.
    unfocused: bool,
    /// Đã xin đọc trong sự kiện này; giá trị: lần xin có được phép không (cử chỉ và cửa sổ có focus).
    read: Option<bool>,
    files: Vec<PathBuf>,
    /// Như `read`, cho tệp.
    read_files: Option<bool>,
    image: Option<DecodedImage>,
    /// Như `read`, cho ảnh, kèm giới hạn của lần xin cuối.
    read_image: Option<(bool, DecodeLimits)>,
}

impl FakeClipboard {
    /// Lần xin đọc gửi lúc này: `None` thì bị bỏ, còn lại là có được phép không.
    fn gate(&self) -> Option<bool> {
        (!self.answering).then_some(self.gesture && !self.unfocused)
    }

    /// Lỗi chung của mọi loại nội dung.
    fn check(&self, allowed: bool) -> Result<(), ClipboardError> {
        if !allowed {
            Err(ClipboardError::NotAllowed)
        } else if self.unavailable {
            Err(ClipboardError::Unavailable)
        } else {
            Ok(())
        }
    }
}

impl FakeHost {
    /// Experimental: A fake host with the default text measurer ([`FixedAdvanceMeasure::default`]).
    pub fn new() -> Self {
        Self::with_measure(FixedAdvanceMeasure::default())
    }

    /// Experimental: A fake host with a chosen text measurer.
    pub fn with_measure(m: impl TextMeasure + 'static) -> Self {
        Self {
            measure: Box::new(m),
            caret: None,
            text_generation: 0,
            fonts: None,
            now: Instant::now(),
            scheduler: Scheduler::new(),
            kinds: HashMap::new(),
            pending_draw: None,
            cursor: CursorIcon::Default,
            ime_area: None,
            ime_allowed: Vec::new(),
            redraw_requested: false,
            exited: false,
            system_theme: None,
            window_material: None,
            pending_clear: None,
            cleared: None,
            mode: RedrawMode::OnDemand,
            clipboard: FakeClipboard::default(),
            accessibility: FakeAccessibility::default(),
            gpu: None,
            mesh_draws_skipped: 0,
            #[cfg(feature = "file-dialog")]
            file_dialog: None,
            #[cfg(feature = "open-file")]
            opened_files: Vec::new(),
            #[cfg(feature = "open-file")]
            refuses_open_file: None,
            #[cfg(feature = "open-file")]
            opened_links: Vec::new(),
            #[cfg(feature = "open-file")]
            refuses_open_link: None,
            can_hide_window: true,
            window_hidden: false,
            #[cfg(feature = "tray")]
            tray: FakeTray::default(),
            #[cfg(feature = "notifications")]
            notifications: FakeNotifications::default(),
        }
    }

    /// Đổi bản đo chữ, giữ nguyên mọi trạng thái khác (hẹn giờ, vùng IME, con trỏ...). Thế hệ chữ tăng (kết quả đo
    /// có thể khác cho cùng chuỗi), như [`FakeHost::set_caret_metrics`].
    pub(crate) fn set_measure(&mut self, m: impl TextMeasure + 'static) {
        self.measure = Box::new(m);
        self.bump_text_generation();
    }

    /// Experimental: Sets the caret measurer the host returns from [`UiHost::caret_metrics`] (none by default: `UiApp`
    /// measures with [`MeasureCaret`](crate::widgets::text_input::MeasureCaret) over the host's text measurer). Can be
    /// set at any time: the host's text generation ([`UiHost::text_generation`]) increases, so `UiApp` does not reuse a
    /// caret position table measured with the old measurer and re-measures at the next frame.
    pub fn set_caret_metrics(&mut self, metrics: impl CaretMetrics + 'static) {
        self.caret = Some(Box::new(metrics));
        self.bump_text_generation();
    }

    /// Bản đo (chữ hay con trỏ) vừa đổi: mọi kết quả đo đã nhớ theo thế hệ chữ cũ hết hiệu lực.
    fn bump_text_generation(&mut self) {
        self.text_generation = self.text_generation.wrapping_add(1);
    }

    /// Experimental: The current virtual instant.
    pub fn now(&self) -> Instant {
        self.now
    }

    /// Experimental: Advances virtual time by `by` and returns the timers that came due, by deadline then creation
    /// order (removed from the queue). If `now + by` overflows `Instant`, virtual time is unchanged.
    pub fn advance(&mut self, by: Duration) -> Vec<FiredTimer> {
        let to = self.now.checked_add(by).unwrap_or(self.now);
        self.advance_to(to)
    }

    /// Experimental: The deadline of the earliest still-active timer (`None` if no timers remain).
    pub fn next_deadline(&mut self) -> Option<Instant> {
        self.scheduler.next_deadline()
    }

    /// Experimental: Moves virtual time to `to` (never backwards: if `to` is older than `now`, keeps `now`) and returns
    /// the timers that came due, like [`FakeHost::advance`]. [`Harness::advance`](crate::testing::Harness::advance)
    /// uses it to step to each deadline one at a time.
    pub fn advance_to(&mut self, to: Instant) -> Vec<FiredTimer> {
        self.now = self.now.max(to);
        self.scheduler
            .take_due(self.now)
            .into_iter()
            .map(|id| {
                if self.kinds.remove(&id).unwrap_or(false) {
                    FiredTimer::Redraw(id)
                } else {
                    FiredTimer::Notify(id)
                }
            })
            .collect()
    }

    /// Experimental: Whether there was a `request_redraw` since the last take; taking clears the flag.
    pub fn take_redraw_request(&mut self) -> bool {
        std::mem::take(&mut self.redraw_requested)
    }

    /// Experimental: The `DisplayList` to be applied: the latest `draw` not yet taken. Like the engine's
    /// `Context::draw`, each `draw` replaces the previous one (the last call wins), so of several `draw`s in the same
    /// event only the last command remains. The fake keeps no history of replaced `draw`s. This list is not yet
    /// presented: see [`FakeHost::end_event`].
    pub fn pending_draw(&self) -> Option<&DisplayList> {
        self.pending_draw.as_ref()
    }

    /// Experimental: Takes the pending `DisplayList` (see [`FakeHost::pending_draw`]) and clears it, regardless of the
    /// event kind. This is only raw access: the real engine does not present on every event, so to simulate presenting
    /// use [`FakeHost::end_event`].
    pub fn take_draw(&mut self) -> Option<DisplayList> {
        self.pending_draw.take()
    }

    /// Experimental: Simulates the engine's end-of-event boundary (the engine's `settle()`): call after
    /// feeding `event` into the UI. A `draw` command is only presented within `RedrawRequested`: there it returns
    /// the presented `DisplayList` (the last `draw`). In other events, the engine does not present but schedules a
    /// `RedrawRequested`: the list is discarded, the [`FakeHost::take_redraw_request`] flag is set and `None` returned.
    /// With no `draw` in the event it returns `None` (the engine keeps the previous frame). The
    /// [`UiHost::clear`] of a presented frame is kept in [`FakeHost::cleared`].
    pub fn end_event(&mut self, event: &PlatformEvent) -> Option<DisplayList> {
        self.clipboard.gesture = false;
        self.clipboard.answering = false;
        let clear = self.pending_clear.take();
        let list = self.pending_draw.take()?;
        if matches!(event, PlatformEvent::RedrawRequested) {
            self.cleared = clear;
            // Cửa sổ mất GPU thì không vẽ, nên không đếm gì; khung ở đây chỉ có khi test ép.
            if let Some(gpu) = self.gpu.as_ref().filter(|_| !self.gpu_lost()) {
                self.mesh_draws_skipped += skipped_objects(&list, gpu);
            }
            Some(list)
        } else {
            self.redraw_requested = true;
            None
        }
    }

    /// Experimental: Every call to [`UiHost::set_ime_allowed`], in order. The fake host only records them: it does not
    /// emit any IME event itself when IME is turned off.
    pub fn ime_allowed_calls(&self) -> &[bool] {
        &self.ime_allowed
    }

    /// Experimental: The most recently set IME area.
    pub fn ime_area(&self) -> Option<Rect> {
        self.ime_area
    }

    /// Experimental: The current cursor shape (default `CursorIcon::Default`).
    pub fn cursor(&self) -> CursorIcon {
        self.cursor
    }

    /// Experimental: Whether the UI has called `exit`.
    pub fn exited(&self) -> bool {
        self.exited
    }

    /// Experimental: Sets the value of [`UiHost::system_theme`] (default `None`). Emits no event.
    pub fn set_system_theme(&mut self, theme: Option<SystemTheme>) {
        self.system_theme = theme;
    }

    /// Experimental: Turns on a GPU that draws nothing but gives out handles of textures and meshes by the rules of the engine
    /// ([`SimulatedGpu`]), so that an app that creates them runs in a test. Default off: the host has no renderer and refuses
    /// both. Every call starts with a GPU that holds nothing. No `PlatformEvent::TextureStatus` follows a texture: a test
    /// that needs the answer sends the event itself.
    pub fn set_simulated_gpu(&mut self, on: bool) {
        self.gpu = on.then(SimulatedGpu::new);
    }

    /// Experimental: Loses the simulated GPU with everything on it: creating is `Error::DeviceLost` until
    /// [`FakeHost::restore_gpu`]. Emits no event ([`Harness::lose_gpu`](crate::testing::Harness::lose_gpu) does). Does nothing
    /// without a simulated GPU.
    pub fn lose_gpu(&mut self) {
        if let Some(gpu) = &mut self.gpu {
            gpu.lose();
        }
    }

    /// Experimental: A new simulated GPU in the place of a lost one. Every earlier handle is `Error::InvalidHandle`. Emits no
    /// event ([`Harness::restore_gpu`](crate::testing::Harness::restore_gpu) does). Does nothing when none was lost.
    pub fn restore_gpu(&mut self) {
        if let Some(gpu) = &mut self.gpu {
            gpu.restore();
        }
    }

    /// GPU giả lập đang mất: cửa sổ thật không có khung nào tới khi có lại.
    pub(crate) fn gpu_lost(&self) -> bool {
        let gpu = self.gpu.as_ref();
        gpu.is_some_and(|gpu| gpu.max_texture_dimension().is_none())
    }

    /// Experimental: How many meshes the app holds on the simulated GPU. It grows when the app forgets to destroy the old ones.
    pub fn live_meshes(&self) -> usize {
        self.gpu.as_ref().map_or(0, SimulatedGpu::live_meshes)
    }

    /// Experimental: Like [`FakeHost::live_meshes`], for textures.
    pub fn live_textures(&self) -> usize {
        self.gpu.as_ref().map_or(0, SimulatedGpu::live_textures)
    }

    /// Experimental: How many 3D objects the presented frames left out, because the mesh or the texture of the object is dead,
    /// the mesh has no texture coordinates for its texture, or the transform cannot be used. Counted in every frame, also
    /// for a scene that did not change, and added up since the start; a frame while the GPU is lost counts nothing. It is
    /// also in [`UiHost::diagnostics`], whose other counters stay 0. Always 0 without a simulated GPU.
    pub fn mesh_draws_skipped(&self) -> u64 {
        self.mesh_draws_skipped
    }

    /// Experimental: Sets the value of [`UiHost::window_material`] (default `None`). Emits no event and requests no frame.
    pub fn set_window_material(&mut self, material: Option<WindowMaterial>) {
        self.window_material = material;
    }

    /// Experimental: The colour that [`UiHost::clear`] gave to the last presented frame ([`FakeHost::end_event`]); `None` if
    /// that frame was not cleared, so it has an opaque background.
    pub fn cleared(&self) -> Option<Color> {
        self.cleared
    }

    /// Experimental: The current redraw mode (default `RedrawMode::OnDemand`).
    pub fn redraw_mode(&self) -> RedrawMode {
        self.mode
    }

    /// Experimental: The value of [`UiHost::accessibility_active`] (default `false`). Emits no event: the engine sends
    /// `PlatformEvent::AccessibilityRequested` when a screen reader first asks, see
    /// [`HarnessBuilder::accessibility`](crate::testing::HarnessBuilder::accessibility).
    pub fn set_accessibility_active(&mut self, active: bool) {
        self.accessibility.active = active;
    }

    /// Experimental: The tree the UI sent last.
    pub fn accessibility_tree(&self) -> Option<&AccessTree> {
        self.accessibility.tree.as_ref()
    }

    /// Experimental: How many trees the UI has sent.
    pub fn accessibility_trees_sent(&self) -> usize {
        self.accessibility.sent
    }

    /// Experimental: The file dialog that is open: the one that [`UiHost::open_file_dialog`] accepted, until
    /// [`FakeHost::begin_event`] sees `PlatformEvent::FileDialogClosed`. A test answers it by sending that event, for
    /// example with [`Harness::send`](crate::testing::Harness::send). `None` after `exit`, which cancels it, like the
    /// engine. Needs the Cargo feature `file-dialog`.
    #[cfg(feature = "file-dialog")]
    pub fn file_dialog(&self) -> Option<&FileDialog> {
        self.file_dialog.as_ref().filter(|_| !self.exited)
    }

    /// Experimental: Every file that [`UiHost::open_with_default_app`] accepted, the oldest first. Nothing is opened, and the fake does
    /// not look whether the file exists. A test answers by sending `PlatformEvent::FileOpened`, for example with
    /// [`Harness::send`](crate::testing::Harness::send). Unlike the engine, a request stays in the list when `exit` follows in the same
    /// event. Needs the Cargo feature `open-file`.
    #[cfg(feature = "open-file")]
    pub fn opened_files(&self) -> &[PathBuf] {
        &self.opened_files
    }

    /// Experimental: Makes [`UiHost::open_with_default_app`] fail with `error`, like a system that cannot do it
    /// (`OpenFileError::Unsupported`); `None` (the default) lets it work. Needs the Cargo feature `open-file`.
    #[cfg(feature = "open-file")]
    pub fn refuse_open_file(&mut self, error: Option<OpenFileError>) {
        self.refuses_open_file = error;
    }

    /// Experimental: Every link that [`UiHost::open_in_browser`] accepted, the oldest first. Nothing is opened. Links are checked as in a
    /// window, so one that breaks the rules is refused here too. A test answers with `PlatformEvent::link_opened`, for example through
    /// [`Harness::send`](crate::testing::Harness::send). As in [`opened_files`](Self::opened_files), a later `exit` removes nothing.
    /// Needs the Cargo feature `open-file`.
    #[cfg(feature = "open-file")]
    pub fn opened_links(&self) -> &[String] {
        &self.opened_links
    }

    /// Experimental: Makes [`UiHost::open_in_browser`] fail with `error` for links that keep the rules, like a system that cannot do it
    /// (`OpenLinkError::Unsupported`); `None` (the default) lets it work. Needs the Cargo feature `open-file`.
    #[cfg(feature = "open-file")]
    pub fn refuse_open_link(&mut self, error: Option<OpenLinkError>) {
        self.refuses_open_link = error;
    }

    /// Experimental: Sets the value of [`UiHost::can_hide_window`] (default `true`); `false` is a desktop with Wayland.
    pub fn set_can_hide_window(&mut self, can_hide: bool) {
        self.can_hide_window = can_hide;
    }

    /// Experimental: Whether the window is hidden: `WindowCommand::Hide` came after the last `WindowCommand::Raise`.
    /// [`Harness`](crate::testing::Harness) gives a hidden window no frames, like the engine, and one frame when it opens.
    pub fn window_hidden(&self) -> bool {
        self.window_hidden
    }

    /// Experimental: The icon in the fake tray, as the application described it last; `None` without an icon. The fake tray
    /// checks the id, the icon and the menu like the engine does. Needs the Cargo feature `tray`.
    #[cfg(feature = "tray")]
    pub fn tray(&self) -> Option<TrayConfig> {
        locked(&self.tray.icon).clone()
    }

    /// Experimental: How many icons were opened so far. Needs the Cargo feature `tray`.
    #[cfg(feature = "tray")]
    pub fn trays_opened(&self) -> usize {
        self.tray.opened
    }

    /// Experimental: Makes [`UiHost::open_tray`] fail with `error`, like a system without a tray (`TrayError::Unsupported`);
    /// `None` (the default) lets it work. Needs the Cargo feature `tray`.
    #[cfg(feature = "tray")]
    pub fn refuse_tray(&mut self, error: Option<TrayError>) {
        self.tray.refuses = error;
    }

    /// Experimental: Sends `event` from the fake tray; `false` if there is no icon. `UiApp` handles it at the next
    /// `PlatformEvent::Woken`, which [`Harness`](crate::testing::Harness) sends by itself. `TrayEvent::Stopped` is the last event of
    /// an icon, like in the engine. Needs the Cargo feature `tray`.
    #[cfg(feature = "tray")]
    pub fn send_tray_event(&mut self, event: TrayEvent) -> bool {
        let stops = matches!(event, TrayEvent::Stopped { .. });
        if locked(&self.tray.icon).is_none() {
            return false;
        }
        let Some(on_event) = &mut self.tray.on_event else {
            return false;
        };
        on_event(event);
        self.tray.woken = true;
        if stops {
            self.tray.on_event = None;
            locked(&self.tray.icon).take();
        }
        true
    }

    /// Experimental: Every notification that the application sent, the oldest first. Needs the Cargo feature `notifications`.
    #[cfg(feature = "notifications")]
    pub fn notifications(&self) -> Vec<Notification> {
        let received = self.notifications.received.lock();
        let received = received.unwrap_or_else(PoisonError::into_inner);
        received.iter().map(|(one, _)| one.clone()).collect()
    }

    /// Experimental: Makes [`UiHost::open_notifier`] fail with `error`, like a system without notifications
    /// (`NotificationError::Unsupported`); `None` (the default) lets it work. An application that already sent one keeps what it has.
    /// Needs the Cargo feature `notifications`.
    #[cfg(feature = "notifications")]
    pub fn refuse_notifications(&mut self, error: Option<NotificationError>) {
        self.notifications.refuses = error;
    }

    /// Experimental: Says `event` about the notification at `index` of [`FakeHost::notifications`]; `false` if there is none. `UiApp`
    /// handles it at the next event; [`Harness`](crate::testing::Harness) sends one by itself. Needs the Cargo feature `notifications`.
    #[cfg(feature = "notifications")]
    pub fn send_notification_event(&mut self, index: usize, event: NotificationEvent) -> bool {
        let received = self.notifications.received.lock();
        let mut received = received.unwrap_or_else(PoisonError::into_inner);
        let Some((_, on_event)) = received.get_mut(index) else {
            return false;
        };
        on_event(event);
        true
    }

    /// Khay vừa gửi sự kiện: engine giao `Woken`. Lấy thì xoá.
    #[cfg(feature = "tray")]
    pub(crate) fn take_tray_wake(&mut self) -> bool {
        std::mem::take(&mut self.tray.woken)
    }

    /// Experimental: The number of pending timers.
    pub fn pending_timers(&self) -> usize {
        self.scheduler.len()
    }

    /// Experimental: Simulates the start of an engine event: call **before** feeding `event` into the UI (pairs with
    /// [`FakeHost::end_event`]). Clipboard part: `Key` and `PointerButton` are gestures (reads allowed until
    /// `end_event`), for an answer of the clipboard a read request is dropped, `FocusChanged` sets the window focus. Without the
    /// call every read is `Err(NotAllowed)`, like the engine outside a gesture. Outside clipboard: `SystemThemeChanged`
    /// sets the value of [`UiHost::system_theme`], like the engine. [`Harness`](crate::testing::Harness) calls it
    /// before every event. With the Cargo feature `file-dialog`, `FileDialogClosed` closes the dialog of
    /// `FakeHost::file_dialog`.
    pub fn begin_event(&mut self, event: &PlatformEvent) {
        #[cfg(feature = "file-dialog")]
        if matches!(event, PlatformEvent::FileDialogClosed(_)) {
            self.file_dialog = None;
        }
        let clipboard = &mut self.clipboard;
        clipboard.gesture = matches!(
            event,
            PlatformEvent::Key { .. } | PlatformEvent::PointerButton { .. }
        );
        clipboard.answering = matches!(
            event,
            PlatformEvent::ClipboardText(_)
                | PlatformEvent::ClipboardFiles(_)
                | PlatformEvent::ClipboardImage(_)
        );
        if let PlatformEvent::FocusChanged(focused) = event {
            clipboard.unfocused = !*focused;
        }
        if let PlatformEvent::SystemThemeChanged { theme, .. } = event {
            self.system_theme = Some(*theme);
        }
    }

    /// Experimental: The answer to the pending clipboard read request (taking it clears it), computed from the
    /// clipboard **now**; `None` if there is no request. The engine delivers it as `PlatformEvent::ClipboardText` right
    /// after the requesting event. Errors in priority order: `Err(NotAllowed)` if the request was outside a gesture or
    /// with an unfocused window (the gate judged at request time), then `Err(Unavailable)` if the clipboard is off
    /// ([`set_clipboard_available`](Self::set_clipboard_available)), then `Err(TooLarge)` over
    /// `MAX_CLIPBOARD_TEXT_BYTES`, then `Err(NotText)` when empty.
    pub fn take_clipboard_answer(&mut self) -> Option<Result<String, ClipboardError>> {
        let clipboard = &mut self.clipboard;
        let allowed = clipboard.read.take()?;
        Some(
            clipboard
                .check(allowed)
                .and_then(|()| match &clipboard.text {
                    Some(text) if text.len() > MAX_CLIPBOARD_TEXT_BYTES => {
                        Err(ClipboardError::TooLarge { len: text.len() })
                    }
                    Some(text) if !text.is_empty() => Ok(text.clone()),
                    _ => Err(ClipboardError::NotText),
                }),
        )
    }

    /// Experimental: The answer to the pending request for files, like
    /// [`take_clipboard_answer`](Self::take_clipboard_answer): `None` if there is no request. The engine delivers it as
    /// `PlatformEvent::ClipboardFiles`. Errors in priority order: `NotAllowed`, `Unavailable`, `NoFiles`.
    pub fn take_clipboard_files_answer(&mut self) -> Option<Result<Vec<PathBuf>, ClipboardError>> {
        let clipboard = &mut self.clipboard;
        let allowed = clipboard.read_files.take()?;
        Some(clipboard.check(allowed).and_then(|()| {
            if clipboard.files.is_empty() {
                Err(ClipboardError::NoFiles)
            } else {
                Ok(clipboard.files.clone())
            }
        }))
    }

    /// Experimental: The answer to the pending request for an image, like
    /// [`take_clipboard_answer`](Self::take_clipboard_answer): `None` if there is no request. The engine delivers it as
    /// `PlatformEvent::ClipboardImage`, an image later than this fake. Errors in priority order: `NotAllowed`,
    /// `Unavailable`, `NoImage`, then `Image(Error::Budget(..))` for an image over the limits of the request.
    pub fn take_clipboard_image_answer(&mut self) -> Option<Result<DecodedImage, ClipboardError>> {
        let clipboard = &mut self.clipboard;
        let (allowed, limits) = clipboard.read_image.take()?;
        Some(clipboard.check(allowed).and_then(|()| {
            let image = clipboard.image.as_ref().ok_or(ClipboardError::NoImage)?;
            let (width, height) = (image.width(), image.height());
            let bytes = u64::from(width) * u64::from(height) * 4;
            if width.max(height) > limits.max_dimension || bytes > limits.max_decoded_bytes {
                return Err(ClipboardError::Image(Error::Budget(format!(
                    "an image of {width}x{height} pixels is over the limits of the request"
                ))));
            }
            Ok(image.clone())
        }))
    }

    /// Experimental: The in-memory clipboard content (`None` when nothing yet).
    pub fn clipboard(&self) -> Option<&str> {
        self.clipboard.text.as_deref()
    }

    /// Experimental: Sets the clipboard content as if another program had just copied (passing no gate).
    pub fn put_clipboard(&mut self, text: impl Into<String>) {
        self.clipboard.text = Some(text.into());
    }

    /// Experimental: Sets the files on the clipboard as if a file manager had just copied them; an empty list removes
    /// them. The text and the image stay.
    pub fn put_clipboard_files(&mut self, files: impl IntoIterator<Item = impl Into<PathBuf>>) {
        self.clipboard.files = files.into_iter().map(Into::into).collect();
    }

    /// Experimental: Sets the image on the clipboard as if another program had just copied it. The text and the files
    /// stay.
    pub fn put_clipboard_image(&mut self, image: DecodedImage) {
        self.clipboard.image = Some(image);
    }

    /// Experimental: `false`: the host behaves as having no clipboard (content kept): writes `Err(Unavailable)`; reads
    /// `Err(Unavailable)` when the request passes the gesture and focus gate, while a request outside a gesture or with
    /// an unfocused window is still `Err(NotAllowed)` (order in
    /// [`take_clipboard_answer`](Self::take_clipboard_answer)). `true` (default): normal.
    pub fn set_clipboard_available(&mut self, available: bool) {
        self.clipboard.unavailable = !available;
    }

    /// Experimental: How writes accepted from now on are applied ([`FakeClipboardWrite`]; default `Store`). Does not
    /// change the synchronous errors (`Unavailable`, `TooLarge`) or the focus rule of writes.
    pub fn set_clipboard_write(&mut self, mode: FakeClipboardWrite) {
        self.clipboard.write = mode;
    }

    /// GPU giả lập, hoặc lỗi của host không có bộ vẽ.
    fn gpu(&mut self) -> Result<&mut SimulatedGpu, Error> {
        self.gpu.as_mut().ok_or_else(no_renderer)
    }

    fn after(&mut self, delay: Duration, redraw: bool) -> Result<TimerId, Error> {
        let id = self.scheduler.after(self.now, delay)?;
        self.kinds.insert(id, redraw);
        Ok(id)
    }
}

/// Số vật trong các ô 3D của `list` mà bộ vẽ sẽ bỏ, kể cả trong vùng cắt và viewport.
fn skipped_objects(list: &DisplayList, gpu: &SimulatedGpu) -> u64 {
    let skipped = |primitive: &Primitive| match primitive {
        Primitive::Scene3d(scene) => scene.objects.iter().filter(|o| !gpu.draws(o)).count() as u64,
        Primitive::Clip(group) => skipped_objects(group.content(), gpu),
        Primitive::Viewport(viewport) => skipped_objects(&viewport.content, gpu),
        _ => 0,
    };
    list.iter_flat().map(skipped).sum()
}

impl Default for FakeHost {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for FakeHost {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeHost")
            .field("pending_timers", &self.scheduler.len())
            .field("pending_draw", &self.pending_draw.is_some())
            .field("cursor", &self.cursor)
            .field("caret_metrics", &self.caret.is_some())
            .field("ime_area", &self.ime_area)
            .field("redraw_requested", &self.redraw_requested)
            .field("exited", &self.exited)
            .field("mode", &self.mode)
            .field(
                "clipboard_bytes",
                &self.clipboard.text.as_ref().map(String::len),
            )
            .finish_non_exhaustive()
    }
}

impl TextMeasure for FakeHost {
    fn measure(&mut self, text: &str, style: &TextStyle) -> Size {
        self.measure.measure(text, style)
    }
}

impl UiHost for FakeHost {
    fn measure_text(&mut self, text: &str, style: &TextStyle) -> Size {
        self.measure.measure(text, style)
    }

    fn request_redraw(&mut self) {
        self.redraw_requested = true;
    }

    fn request_redraw_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
        self.after(delay, true)
    }

    fn set_timer_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
        self.after(delay, false)
    }

    fn cancel_timer(&mut self, id: TimerId) -> bool {
        let removed = self.scheduler.cancel(id);
        if removed {
            self.kinds.remove(&id);
        }
        removed
    }

    fn set_redraw_mode(&mut self, mode: RedrawMode) {
        self.mode = mode;
    }

    fn draw(&mut self, list: DisplayList) {
        // Engine: `commands.list = Some(list)` — lần gọi sau ghi đè lần trước.
        self.pending_draw = Some(list);
    }

    fn set_cursor(&mut self, icon: CursorIcon) {
        self.cursor = icon;
    }

    fn set_ime_allowed(&mut self, allowed: bool) {
        self.ime_allowed.push(allowed);
    }

    fn set_ime_cursor_area(&mut self, area: Rect) -> Result<(), Error> {
        let finite = [
            area.origin.x,
            area.origin.y,
            area.size.width,
            area.size.height,
        ]
        .iter()
        .all(|v| v.is_finite());
        if !finite || area.size.width < 0.0 || area.size.height < 0.0 {
            return Err(Error::InvalidSize(format!(
                "IME cursor area must be finite with non-negative size: {area:?}"
            )));
        }
        self.ime_area = Some(area);
        Ok(())
    }

    fn proxy(&self) -> Option<Proxy> {
        None
    }

    fn exit(&mut self) {
        self.exited = true;
    }

    fn window_command(&mut self, command: WindowCommand) {
        match command {
            WindowCommand::Hide if self.can_hide_window => self.window_hidden = true,
            WindowCommand::Raise if self.window_hidden => {
                self.window_hidden = false;
                self.redraw_requested = true;
            }
            _ => {}
        }
    }

    fn can_hide_window(&self) -> bool {
        self.can_hide_window
    }

    #[cfg(feature = "tray")]
    fn open_tray(
        &mut self,
        config: TrayConfig,
        on_event: Box<dyn FnMut(TrayEvent) + Send>,
    ) -> Result<Box<dyn TrayHandle>, TrayError> {
        config.validate()?;
        if let Some(error) = &self.tray.refuses {
            return Err(error.clone());
        }
        self.tray.opened += 1;
        // Ô mới cho mỗi icon: tay cầm của icon trước không xoá nhầm icon này.
        self.tray.icon = Arc::new(Mutex::new(Some(config)));
        self.tray.on_event = Some(on_event);
        Ok(Box::new(FakeTrayHandle(self.tray.icon.clone())))
    }

    #[cfg(feature = "notifications")]
    fn open_notifier(&mut self) -> Result<Box<dyn NotifierHandle>, NotificationError> {
        if let Some(error) = &self.notifications.refuses {
            return Err(error.clone());
        }
        let received = self.notifications.received.clone();
        Ok(Box::new(FakeNotifier(received)))
    }

    fn system_theme(&self) -> Option<SystemTheme> {
        self.system_theme
    }

    fn window_material(&self) -> Option<WindowMaterial> {
        self.window_material
    }

    fn clear(&mut self, color: Color) {
        self.pending_clear = Some(color);
    }

    fn text_generation(&self) -> u64 {
        self.text_generation
    }

    fn accessibility_active(&self) -> bool {
        self.accessibility.active
    }

    /// # Panics
    /// If the tree breaks a rule of [`AccessTree`]: the engine would refuse it.
    fn set_accessibility_tree(&mut self, tree: AccessTree) -> Result<(), Error> {
        if let Err(error) = tree.check() {
            panic!("the UI sent an invalid accessibility tree: {error}");
        }
        self.accessibility.tree = Some(tree);
        self.accessibility.sent += 1;
        Ok(())
    }

    fn load_font(&mut self, font_data: Vec<u8>) -> Result<FontId, Error> {
        let fonts = self.fonts.get_or_insert_with(TextSystem::deterministic);
        let font = fonts.load_font(font_data)?;
        self.bump_text_generation();
        Ok(font)
    }

    fn set_generic(&mut self, family: FontFamily, font: FontId) -> Result<(), Error> {
        let fonts = self.fonts.get_or_insert_with(TextSystem::deterministic);
        fonts.set_generic(family, font)?;
        self.bump_text_generation();
        Ok(())
    }

    fn font_families(&self) -> Vec<FontFamilyInfo> {
        let fonts = self.fonts.as_ref();
        fonts.map_or_else(Vec::new, TextSystem::font_families)
    }

    fn find_font(&mut self, name: &str) -> Option<FontId> {
        self.fonts.as_mut()?.find_font(name)
    }

    fn create_texture(&mut self, image: &DecodedImage) -> Result<TextureHandle, Error> {
        self.gpu()?.create_texture(image)
    }

    fn update_texture(
        &mut self,
        texture: TextureHandle,
        origin: (u32, u32),
        image: &DecodedImage,
    ) -> Result<(), Error> {
        self.gpu()?.update_texture(texture, origin, image)
    }

    fn destroy_texture(&mut self, texture: TextureHandle) -> Result<(), Error> {
        self.gpu()?.destroy_texture(texture)
    }

    fn max_texture_dimension(&self) -> Option<u32> {
        self.gpu.as_ref()?.max_texture_dimension()
    }

    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshHandle, Error> {
        self.gpu()?.create_mesh(mesh)
    }

    fn destroy_mesh(&mut self, mesh: MeshHandle) -> Result<(), Error> {
        self.gpu()?.destroy_mesh(mesh)
    }

    fn mesh_status(&self, mesh: MeshHandle) -> Result<MeshStatus, Error> {
        let gpu = self.gpu.as_ref().ok_or_else(no_renderer)?;
        gpu.mesh_status(mesh)
    }

    fn diagnostics(&self) -> Diagnostics {
        let mut diagnostics = Diagnostics::default();
        diagnostics.mesh_draws_skipped = self.mesh_draws_skipped;
        diagnostics
    }

    fn caret_metrics(&mut self) -> Option<&mut dyn CaretMetrics> {
        match &mut self.caret {
            Some(metrics) => Some(metrics.as_mut() as &mut dyn CaretMetrics),
            None => None,
        }
    }

    fn set_clipboard_text(&mut self, text: String) -> Result<(), ClipboardError> {
        let clipboard = &mut self.clipboard;
        if clipboard.unavailable {
            return Err(ClipboardError::Unavailable);
        }
        if text.len() > MAX_CLIPBOARD_TEXT_BYTES {
            return Err(ClipboardError::TooLarge { len: text.len() });
        }
        // Engine: lệnh ghi bị bỏ khi cửa sổ không focus, và lời gọi vẫn `Ok`.
        if !clipboard.unfocused {
            match clipboard.write {
                FakeClipboardWrite::Store => clipboard.text = Some(text),
                FakeClipboardWrite::Ignore => {}
                FakeClipboardWrite::CrLf => clipboard.text = Some(text.replace('\n', "\r\n")),
            }
        }
        Ok(())
    }

    fn request_clipboard_text(&mut self) {
        if let Some(allowed) = self.clipboard.gate() {
            self.clipboard.read = Some(allowed);
        }
    }

    fn request_clipboard_files(&mut self) {
        if let Some(allowed) = self.clipboard.gate() {
            self.clipboard.read_files = Some(allowed);
        }
    }

    fn request_clipboard_image(&mut self, limits: DecodeLimits) {
        if let Some(allowed) = self.clipboard.gate() {
            self.clipboard.read_image = Some((allowed, limits));
        }
    }

    #[cfg(feature = "file-dialog")]
    fn open_file_dialog(&mut self, dialog: FileDialog) -> bool {
        let free = self.file_dialog.is_none();
        if free {
            self.file_dialog = Some(dialog);
        }
        free
    }

    #[cfg(feature = "open-file")]
    fn open_with_default_app(&mut self, path: PathBuf) -> Result<(), OpenFileError> {
        match &self.refuses_open_file {
            Some(error) => Err(error.clone()),
            None => {
                self.opened_files.push(path);
                Ok(())
            }
        }
    }

    #[cfg(feature = "open-file")]
    fn open_in_browser(&mut self, url: String) -> Result<(), OpenLinkError> {
        check_link(&url)?;
        match &self.refuses_open_link {
            Some(error) => Err(error.clone()),
            None => {
                self.opened_links.push(url);
                Ok(())
            }
        }
    }
}
