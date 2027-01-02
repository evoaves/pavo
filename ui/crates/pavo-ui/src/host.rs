//! Cổng ra môi trường chạy: [`UiHost`] (đo chữ, hẹn giờ, vẽ, con trỏ, IME, clipboard) cùng hai trait đo chữ nó cần
//! ([`TextMeasure`], [`CaretMetrics`]), và cài đặt cho `Context`, `TextSystem` của engine. Module lá: chỉ phụ thuộc engine.
//!
//! Đường dẫn công khai giữ ở nơi re-export: `pavo_ui::app::UiHost`, `pavo_ui::layouts::TextMeasure`,
//! `pavo_ui::widgets::text_input::CaretMetrics`.

use std::time::Duration;

use crate::engine::accessibility::AccessTree;
use crate::engine::clipboard::ClipboardError;
use crate::engine::display_list::DisplayList;
#[cfg(feature = "file-dialog")]
use crate::engine::file_dialog::FileDialog;
use crate::engine::geometry::{Color, Rect, Size};
use crate::engine::graphics::image::{DecodeLimits, DecodedImage};
use crate::engine::graphics::texture::TextureHandle;
use crate::engine::graphics::{MeshData, MeshHandle, MeshStatus};
use crate::engine::input::CursorIcon;
#[cfg(feature = "open-file")]
use crate::engine::open_file::{OpenFileError, OpenLinkError};
#[cfg(feature = "notifications")]
use crate::engine::platform::notification::{
    Notification, NotificationError, NotificationEvent, Notifier,
};
#[cfg(feature = "tray")]
use crate::engine::platform::tray::{Tray, TrayConfig, TrayError, TrayEvent, TrayMenu};
use crate::engine::platform::{Context, RedrawMode, SystemTheme, WindowCommand, WindowMaterial};
use crate::engine::scheduler::{Proxy, TimerId};
use crate::engine::text::{FontFamily, FontFamilyInfo, FontId, TextStyle, TextSystem};
use crate::engine::{Diagnostics, Error};

/// Experimental: Measures text size (dp). Layout depends only on this trait so it can be tested without fonts: the
/// real implementation wraps the engine's `TextSystem::measure`/`Context::measure_text`, the test one uses
/// [`FixedAdvanceMeasure`](crate::layouts::FixedAdvanceMeasure).
pub trait TextMeasure {
    /// The size of `text` when laid out with `style` (honoring `style.max_width` if set).
    fn measure(&mut self, text: &str, style: &TextStyle) -> Size;
}

/// Experimental: Caret geometry on one line of text, in **local** coordinates (origin at the line start, `x` increasing
/// in reading order).
///
/// In text that reads from left to right, `x` is the place on the screen. In text that reads from right to left, and in
/// text with both directions, `x` is still the **sum of the widths** of the characters before the byte, and never gets
/// smaller. `UiApp` puts the characters in visual order itself, so an implementation needs no bidirectional rules.
///
/// One method: the x coordinate at **every** grapheme boundary of a string, computed once for the whole string
/// (implementations should build **one** text layout and read caret positions from it). `UiApp` calls it when a field's
/// painted text changes (not every frame, not on hit-test) and keeps the result as a table; mouse hit-test, caret
/// position, selection and preedit underline all look up that table.
pub trait CaretMetrics {
    /// Experimental: The x coordinate of the caret before each byte in `stops`, in the same order. `stops` is **every**
    /// grapheme boundary of `text`, ascending, including 0 and `text.len()` (the caller builds it). Results should be
    /// non-decreasing, also in right-to-left text (see [`CaretMetrics`]); the caller sanitizes them: missing
    /// elements take the last value, non-finite values take the previous value (0 at the start), values smaller than
    /// the previous one (including negative at the start) are raised to it. Implementations should not panic on wrong
    /// `stops` (direct calls); [`MeasureCaret`](crate::widgets::text_input::MeasureCaret) then returns an empty `Vec`.
    fn caret_positions(&mut self, text: &str, style: &TextStyle, stops: &[usize]) -> Vec<f32>;
}

/// Experimental: The environment the UI runs in. The engine's `Context` implements this trait (each function a one-line
/// delegation); [`FakeHost`](crate::testing::FakeHost) is the fake for tests.
///
/// This trait is **not sealed** (outside crates may implement it), so methods added later must have default
/// implementations, or they break every existing `impl`.
pub trait UiHost {
    /// The size (dp) of `text` when laid out with `style`.
    fn measure_text(&mut self, text: &str, style: &TextStyle) -> Size;
    /// Requests one more `RedrawRequested` frame.
    fn request_redraw(&mut self);
    /// Schedules a `RedrawRequested` frame after `delay`. `Error::Budget` if the deadline overflows or there are too
    /// many timers.
    fn request_redraw_after(&mut self, delay: Duration) -> Result<TimerId, Error>;
    /// Schedules a `PlatformEvent::Timer(id)` after `delay` (once).
    fn set_timer_after(&mut self, delay: Duration) -> Result<TimerId, Error>;
    /// Cancels a timer that has not fired; `false` if the id is unknown, already fired or cancelled.
    ///
    /// The contract `UiApp` relies on (as in the pinned engine `Context`): `TimerId` is not reused within a host, and
    /// for a **reporting** timer issued by this host and never cancelled, `false` means the timer has fired and its
    /// `PlatformEvent::Timer(id)` **will** be delivered exactly once (unless the loop ends first). The engine takes the
    /// whole batch of due timers off the queue before delivering each `Timer`, so cancelling a timer of the same batch
    /// while handling an event before it returns `false`. `UiApp` remembers an internal timer it cancelled without
    /// confirmation until that event arrives, so as to consume it (not reaching the app).
    fn cancel_timer(&mut self, id: TimerId) -> bool;
    /// Changes the redraw mode.
    fn set_redraw_mode(&mut self, mode: RedrawMode);
    /// Sets the display list for the current frame.
    fn draw(&mut self, list: DisplayList);
    /// Sets the mouse cursor shape.
    fn set_cursor(&mut self, icon: CursorIcon);
    /// Reports the area (dp) of the input caret for the IME candidate window. Error if the area is not finite or the
    /// size is negative.
    fn set_ime_cursor_area(&mut self, area: Rect) -> Result<(), Error>;
    /// A handle for background threads to wake the loop. `Context`: `Some`; `FakeHost`: `None`.
    fn proxy(&self) -> Option<Proxy>;
    /// Exits the loop.
    fn exit(&mut self);
    /// The host's text generation (the engine's `Context::text_generation`): an **opaque** value, only for equality
    /// comparison with the previous read from the same host; a change means fonts or generic families changed. `UiApp`
    /// reads it once per event ([`UiApp::handle`](crate::app::UiApp::handle)) and puts it into the canvas key (K6,
    /// [`PaintInput::text_generation`](crate::paint::PaintInput::text_generation)). Default 0 (a host that cannot
    /// change fonts). A host whose text or caret measurement results ([`UiHost::measure_text`],
    /// [`UiHost::caret_metrics`]) can change for the same string and text style **must** change this value then:
    /// `UiApp` only re-measures based on it (a field's caret position table is reused while text, text style and text
    /// generation are unchanged). `FakeHost` increments it each time the measurer is changed.
    fn text_generation(&self) -> u64 {
        0
    }
    /// Measures the caret positions of a text input field ([`TextInput`](crate::widgets::text_input::TextInput)) using
    /// the host's own text layout (one layout per string, reading caret positions at every grapheme boundary). Default
    /// `None`: `UiApp` measures by segment like [`MeasureCaret`](crate::widgets::text_input::MeasureCaret) over
    /// [`UiHost::measure_text`], remembering measured segment widths. The pinned engine `Context` uses the default
    /// (`Context` has no text layout API yet). The result is reused across frames while text, text style and
    /// [`UiHost::text_generation`] are unchanged: changing the measurer means changing the text generation too.
    fn caret_metrics(&mut self) -> Option<&mut dyn CaretMetrics> {
        None
    }
    /// Writes `text` to the clipboard (the engine's `Context::set_clipboard_text`). Default
    /// `Err(ClipboardError::Unavailable)`: the host has no clipboard, so a field's `Ctrl+X` deletes nothing.
    ///
    /// `Ok` only means the host **accepted** the command. The pinned engine `Context` applies the command after the
    /// event, drops it while still returning `Ok` when the window is not focused, and does not report operating system
    /// write errors. So `Ctrl+X` does not delete the selection on `Ok`: `UiApp` requests a read back
    /// ([`UiHost::request_clipboard_text`]) **in the same event** and only deletes when the answer matches the written
    /// string byte for byte. A custom host must implement **both** methods like `Context`: the write is applied before
    /// the read of the same event. The read back confirms the clipboard content **at read time**, not the write itself:
    /// a match means the clipboard holds exactly the written string (due to this write, or because it already held it
    /// when the write was dropped), so deleting loses no text. A host that can write but never answers the read makes
    /// cut never delete (only copy). `Context`'s only synchronous error: `TooLarge` (over `MAX_CLIPBOARD_TEXT_BYTES`).
    /// Implementations must not log `text`.
    fn set_clipboard_text(&mut self, text: String) -> Result<(), ClipboardError> {
        let _ = text;
        Err(ClipboardError::Unavailable)
    }
    /// Requests a clipboard read (the engine's `Context::request_clipboard_text`): the answer arrives as
    /// `PlatformEvent::ClipboardText` right after the current event. Does nothing by default (no answer): input fields
    /// cannot paste, and cut never deletes.
    ///
    /// The contract `UiApp` relies on (the answer carries no request id), as in `Context`: each event that requested
    /// gets **exactly one** answer however many times it requested, and it arrives **right after** that event, before
    /// any following input, timer, focus change or IME event; a request made while handling `ClipboardText` is dropped,
    /// with no answer. One event is one `UiApp::handle` call together with the `UiApp::post`s with the `EventScope`
    /// that `handle` returned: with `Context` it is one `App::event` (a custom `App` around `UiApp` calls `handle` then
    /// `post` within the same `App::event`; the engine merges its requests). A request in a `post` with a stale scope
    /// still reaches the host but `UiApp` does not wait for its answer. The answer is computed after all commands of
    /// the event (the writes of `handle` and of `post` apply before the read). An answer arriving **after** another
    /// event is late: `UiApp` drops it (no paste, cut does not delete, nothing reaches the app); `UiApp` does not
    /// support a host that answers late. `UiApp` treats outstanding late answers (of expired requests with no answer
    /// yet) as arriving first, in request order; if a host **skips** one request (never answers it) but still answers
    /// later ones, all later answers are considered late and dropped, until the host changes (safe: no text is lost).
    fn request_clipboard_text(&mut self) {}
    /// Experimental: Asks for the files copied in a file manager, like the engine's
    /// `Context::request_clipboard_files`: the answer is `PlatformEvent::ClipboardFiles`, right after the current event.
    /// A request made while handling an answer of the clipboard is dropped. Does nothing by default (no answer).
    fn request_clipboard_files(&mut self) {}
    /// Experimental: Asks for the image on the clipboard, like the engine's `Context::request_clipboard_image`: the
    /// answer is `PlatformEvent::ClipboardImage`, and an image can arrive after other events. A request made while
    /// handling an answer of the clipboard is dropped, and so, with the engine, is one made while the image of an earlier
    /// request is still to come: neither gets an answer. Does nothing by default (no answer).
    fn request_clipboard_image(&mut self, limits: DecodeLimits) {
        let _ = limits;
    }
    /// Experimental: Opens a file dialog of the system after the current event, like the engine's
    /// `Context::open_file_dialog`. `true`: exactly one `PlatformEvent::FileDialogClosed` follows when it closes. `false`
    /// (the default): nothing opens and no event follows. A host that wraps another one must forward this method. Needs the
    /// Cargo feature `file-dialog`.
    #[cfg(feature = "file-dialog")]
    fn open_file_dialog(&mut self, dialog: FileDialog) -> bool {
        let _ = dialog;
        false
    }
    /// Experimental: Opens the file at `path` in the application that the system uses for it, after the current event, like the
    /// engine's `Context::open_with_default_app`. **That runs a program** if the file is one: the caller decides what may be opened.
    /// `Ok`: exactly one `PlatformEvent::FileOpened` with this path follows. A host that wraps another one must forward this method.
    /// Needs the Cargo feature `open-file`.
    ///
    /// # Errors
    ///
    /// Nothing is opened and no event follows. Default: `Err(OpenFileError::Unsupported)`.
    #[cfg(feature = "open-file")]
    fn open_with_default_app(&mut self, path: std::path::PathBuf) -> Result<(), OpenFileError> {
        let _ = path;
        Err(OpenFileError::Unsupported)
    }
    /// Experimental: Opens `url` in the browser after the current event, like the engine's `Context::open_in_browser`. Only links that
    /// [`check_link`](crate::engine::open_file::check_link) accepts may be opened: a host that does not pass the call on to another one
    /// calls that function. `Ok`: exactly one `PlatformEvent::LinkOpened` with this link follows. A host that wraps another one must
    /// forward this method. Needs the Cargo feature `open-file`.
    ///
    /// # Errors
    ///
    /// Nothing is opened and no event follows. Default: `Err(OpenLinkError::Unsupported)`.
    #[cfg(feature = "open-file")]
    fn open_in_browser(&mut self, url: String) -> Result<(), OpenLinkError> {
        let _ = url;
        Err(OpenLinkError::Unsupported)
    }
    /// Turns IME on or off for the window (the engine's `Context::set_ime_allowed`). `UiApp` turns it off when a
    /// field's composing session is interrupted (focus change, mouse click, field removed) so the operating system
    /// drops that session, then turns it back on at the **next** event: the engine merges one event's commands (the
    /// last call wins), so off then on within the same event has no effect. Does nothing by default: the operating
    /// system's composing session may carry on in the new field. `UiApp` also keeps IME off while a masked field
    /// (`TextInput::masked`) has focus.
    fn set_ime_allowed(&mut self, allowed: bool) {
        let _ = allowed;
    }
    /// Experimental: Sends a window command (drag, minimize, maximize, open menu) like the engine's
    /// `Context::window_command`: applied after the current event, the last call within an event wins. Does nothing by
    /// default (a host with no window).
    fn window_command(&mut self, command: WindowCommand) {
        let _ = command;
    }
    /// Experimental: Whether `WindowCommand::Hide` works, like the engine's `Context::can_hide_window`. Default `false`. A host that
    /// wraps another one must forward this method.
    fn can_hide_window(&self) -> bool {
        false
    }
    /// Experimental: Shows an icon in the system tray, like the engine's `Tray::new`; dropping the handle removes it. `on_event` can run
    /// on another thread. [`UiApp`](crate::app::UiApp) reads what it received at the next `PlatformEvent::Woken`: a host without a
    /// [`proxy`](Self::proxy) sends that event itself. Default: `Err(TrayError::Unsupported)`. A host that wraps another one must
    /// forward this method. Needs the Cargo feature `tray`.
    ///
    /// # Errors
    /// Those of `Tray::new`; `TrayError::Unsupported` also without a window (headless).
    #[cfg(feature = "tray")]
    fn open_tray(
        &mut self,
        config: TrayConfig,
        on_event: Box<dyn FnMut(TrayEvent) + Send>,
    ) -> Result<Box<dyn TrayHandle>, TrayError> {
        let _ = (config, on_event);
        Err(TrayError::Unsupported)
    }
    /// Experimental: What sends notifications, like the engine's `Notifier::new`. [`UiApp`](crate::app::UiApp) asks at the first
    /// notification and keeps the answer. Default: `Err(NotificationError::Unsupported)`. A host that wraps another one must forward this
    /// method. Needs the Cargo feature `notifications`.
    ///
    /// # Errors
    /// Those of `Notifier::new`; `NotificationError::Unsupported` also without a window (headless).
    #[cfg(feature = "notifications")]
    fn open_notifier(&mut self) -> Result<Box<dyn NotifierHandle>, NotificationError> {
        Err(NotificationError::Unsupported)
    }
    /// Experimental: The operating system's light or dark mode, like the engine's `Context::system_theme`; `None` means
    /// unknown. Default `None`.
    fn system_theme(&self) -> Option<SystemTheme> {
        None
    }
    /// Experimental: The material that shows through the transparent parts of the window, like the engine's
    /// `Context::window_material`. While it is `Some` and [`UiHost::system_theme`] does not contradict the mode of the theme,
    /// `UiApp` does not paint the background of the theme and calls [`UiHost::clear`] before [`UiHost::draw`]. Default `None`: an opaque background. A host that wraps another one must
    /// forward both this method and `clear`.
    fn window_material(&self) -> Option<WindowMaterial> {
        None
    }
    /// Experimental: Clears the frame with `color` before the list of [`UiHost::draw`] is drawn, like the engine's
    /// `Context::clear`. `UiApp` only calls it in a frame that shows the material of [`UiHost::window_material`]. Does nothing by default.
    fn clear(&mut self, color: Color) {
        let _ = color;
    }
    /// Experimental: Loads a font file (TTF, OTF, TTC) from memory like the engine's `Context::load_font`: takes effect
    /// immediately, and [`UiHost::text_generation`] changes. The id is that of the first face of a TTC. Default `Err(Error::Font(..))`: the host loads no fonts.
    fn load_font(&mut self, font_data: Vec<u8>) -> Result<FontId, Error> {
        let _ = font_data;
        Err(no_fonts())
    }
    /// Experimental: The font of the operating system with exactly this family name (the engine's
    /// `Context::system_font`). Default `None`.
    fn system_font(&mut self, family_name: &str) -> Option<FontId> {
        let _ = family_name;
        None
    }
    /// Experimental: The font families that text can use now (the engine's `Context::font_families`). Default: none. A host
    /// that wraps another one must forward this method and [`UiHost::find_font`].
    fn font_families(&self) -> Vec<FontFamilyInfo> {
        Vec::new()
    }
    /// Experimental: The font of the family `name` of [`UiHost::font_families`] (the engine's `Context::find_font`). Default
    /// `None`.
    fn find_font(&mut self, name: &str) -> Option<FontId> {
        let _ = name;
        None
    }
    /// Experimental: Makes `font` the generic family `family` (the engine's `Context::set_generic`);
    /// [`UiHost::text_generation`] changes. Default `Err(Error::Font(..))`.
    fn set_generic(&mut self, family: FontFamily, font: FontId) -> Result<(), Error> {
        let _ = (family, font);
        Err(no_fonts())
    }
    /// Experimental: Creates a texture from `image` like the engine's `Context::create_texture`: takes effect
    /// immediately, the GPU result arrives later as `PlatformEvent::TextureStatus`. Default `Err(Error::Device(..))`:
    /// the host has no renderer.
    fn create_texture(&mut self, image: &DecodedImage) -> Result<TextureHandle, Error> {
        let _ = image;
        Err(no_renderer())
    }
    /// Experimental: Replaces the region of size `image` at `origin` (pixels) of `texture` (the engine's
    /// `Context::update_texture`). Default `Err(Error::Device(..))`.
    fn update_texture(
        &mut self,
        texture: TextureHandle,
        origin: (u32, u32),
        image: &DecodedImage,
    ) -> Result<(), Error> {
        let _ = (texture, origin, image);
        Err(no_renderer())
    }
    /// Experimental: Destroys `texture` (the engine's `Context::destroy_texture`). Default `Err(Error::Device(..))`.
    fn destroy_texture(&mut self, texture: TextureHandle) -> Result<(), Error> {
        let _ = texture;
        Err(no_renderer())
    }
    /// Experimental: The largest side (pixels) of a texture; `None` when there is no renderer yet (default).
    fn max_texture_dimension(&self) -> Option<u32> {
        None
    }
    /// Experimental: Creates a mesh from `mesh` like the engine's `Context::create_mesh`: takes effect immediately, and no
    /// event reports the GPU result ([`UiHost::mesh_status`] does). Default `Err(Error::Device(..))`: the host has no
    /// renderer. A host that wraps another one must forward this method, [`UiHost::destroy_mesh`] and `mesh_status`.
    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshHandle, Error> {
        let _ = mesh;
        Err(no_renderer())
    }
    /// Experimental: Destroys `mesh` (the engine's `Context::destroy_mesh`). Default `Err(Error::Device(..))`.
    fn destroy_mesh(&mut self, mesh: MeshHandle) -> Result<(), Error> {
        let _ = mesh;
        Err(no_renderer())
    }
    /// Experimental: What the GPU said about `mesh` (the engine's `Context::mesh_status`). Default
    /// `Err(Error::Device(..))`.
    fn mesh_status(&self, mesh: MeshHandle) -> Result<MeshStatus, Error> {
        let _ = mesh;
        Err(no_renderer())
    }
    /// Experimental: The renderer's counters of what was left out or drawn at lower quality (the `diagnostics` of the
    /// engine's `Context::resource_stats`), as they were when the current event began. Default: all zero (a host with
    /// no renderer). A host that wraps another one must forward this method, or the app sees only zeros.
    fn diagnostics(&self) -> Diagnostics {
        Diagnostics::default()
    }
    /// Experimental: Whether a screen reader (or another assistive technology) reads the window, like the engine's
    /// `Context::accessibility_active`. While it is `false`, `UiApp` builds no tree. Default `false`. A host that wraps
    /// another one must forward this method and [`UiHost::set_accessibility_tree`].
    fn accessibility_active(&self) -> bool {
        false
    }
    /// Experimental: Replaces the tree that the screen reader sees, like the engine's
    /// `Context::set_accessibility_tree`. Default: drops it.
    ///
    /// # Errors
    /// If the tree breaks a rule of [`AccessTree`]; the previous tree stays.
    fn set_accessibility_tree(&mut self, tree: AccessTree) -> Result<(), Error> {
        let _ = tree;
        Ok(())
    }
}

/// Experimental: An icon in the system tray that [`UiHost::open_tray`] opened. Dropping it removes the icon.
///
/// `Send` and `Sync`, so that the feature `tray` does not take them from [`UiApp`](crate::app::UiApp).
#[cfg(feature = "tray")]
pub trait TrayHandle: Send + Sync {
    /// Changes the tooltip.
    ///
    /// # Errors
    /// `TrayError::Closed` if the tray has stopped.
    fn set_tooltip(&self, text: String) -> Result<(), TrayError>;
    /// Changes the icon.
    ///
    /// # Errors
    /// `TrayError::InvalidConfig` if it breaks a rule (the old one stays), `TrayError::Closed` if the tray has stopped.
    fn set_icon(&self, icon: DecodedImage) -> Result<(), TrayError>;
    /// Replaces the menu.
    ///
    /// # Errors
    /// `TrayError::InvalidConfig` if it breaks a rule (the old one stays), `TrayError::Closed` if the tray has stopped.
    fn set_menu(&self, menu: TrayMenu) -> Result<(), TrayError>;
}

#[cfg(feature = "tray")]
impl TrayHandle for Tray {
    fn set_tooltip(&self, text: String) -> Result<(), TrayError> {
        Tray::set_tooltip(self, text)
    }
    fn set_icon(&self, icon: DecodedImage) -> Result<(), TrayError> {
        Tray::set_icon(self, icon)
    }
    fn set_menu(&self, menu: TrayMenu) -> Result<(), TrayError> {
        Tray::set_menu(self, menu)
    }
}

/// Experimental: Sends notifications, from [`UiHost::open_notifier`].
///
/// `Send` and `Sync`, so that the feature `notifications` does not take them from [`UiApp`](crate::app::UiApp).
#[cfg(feature = "notifications")]
pub trait NotifierHandle: Send + Sync {
    /// Hands over a notification without waiting for the system. `on_event` can run on another thread; `UiApp` reads what it received at
    /// the next event: a host without a [`proxy`](UiHost::proxy) sends one itself, for example `PlatformEvent::Woken`.
    ///
    /// # Errors
    /// Those of the engine's `Notifier::send`. Then `on_event` is never called.
    fn send(
        &self,
        notification: Notification,
        on_event: Box<dyn FnMut(NotificationEvent) + Send>,
    ) -> Result<(), NotificationError>;
}

#[cfg(feature = "notifications")]
impl NotifierHandle for Notifier {
    fn send(
        &self,
        notification: Notification,
        on_event: Box<dyn FnMut(NotificationEvent) + Send>,
    ) -> Result<(), NotificationError> {
        Notifier::send(self, notification, on_event)
    }
}

/// Lỗi của các hàm texture và lưới mặc định của [`UiHost`].
pub(crate) fn no_renderer() -> Error {
    Error::Device("this UI host has no GPU renderer".into())
}

/// Lỗi của các hàm phông mặc định của [`UiHost`].
fn no_fonts() -> Error {
    Error::Font("this UI host cannot load fonts".into())
}

// Thiếu một method ở đây thì app chạy thật nhận giá trị mặc định thay vì của engine.
#[warn(clippy::missing_trait_methods)]
impl UiHost for Context<'_> {
    fn caret_metrics(&mut self) -> Option<&mut dyn CaretMetrics> {
        // `Context` chưa có API layout chữ: `UiApp` tự đo.
        None
    }
    fn measure_text(&mut self, text: &str, style: &TextStyle) -> Size {
        Context::measure_text(self, text, style)
    }
    fn request_redraw(&mut self) {
        Context::request_redraw(self);
    }
    fn request_redraw_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
        Context::request_redraw_after(self, delay)
    }
    fn set_timer_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
        Context::set_timer_after(self, delay)
    }
    fn cancel_timer(&mut self, id: TimerId) -> bool {
        Context::cancel_timer(self, id)
    }
    fn set_redraw_mode(&mut self, mode: RedrawMode) {
        Context::set_redraw_mode(self, mode);
    }
    fn draw(&mut self, list: DisplayList) {
        Context::draw(self, list);
    }
    fn set_cursor(&mut self, icon: CursorIcon) {
        Context::set_cursor(self, icon);
    }
    fn set_ime_cursor_area(&mut self, area: Rect) -> Result<(), Error> {
        Context::set_ime_cursor_area(self, area)
    }
    fn proxy(&self) -> Option<Proxy> {
        Some(Context::proxy(self))
    }
    fn exit(&mut self) {
        Context::exit(self);
    }
    fn text_generation(&self) -> u64 {
        Context::text_generation(self)
    }
    fn set_clipboard_text(&mut self, text: String) -> Result<(), ClipboardError> {
        Context::set_clipboard_text(self, text)
    }
    fn request_clipboard_text(&mut self) {
        Context::request_clipboard_text(self);
    }
    fn request_clipboard_files(&mut self) {
        Context::request_clipboard_files(self);
    }
    fn request_clipboard_image(&mut self, limits: DecodeLimits) {
        Context::request_clipboard_image(self, limits);
    }
    #[cfg(feature = "file-dialog")]
    fn open_file_dialog(&mut self, dialog: FileDialog) -> bool {
        Context::open_file_dialog(self, dialog)
    }
    #[cfg(feature = "open-file")]
    fn open_with_default_app(&mut self, path: std::path::PathBuf) -> Result<(), OpenFileError> {
        Context::open_with_default_app(self, path)
    }
    #[cfg(feature = "open-file")]
    fn open_in_browser(&mut self, url: String) -> Result<(), OpenLinkError> {
        Context::open_in_browser(self, url)
    }
    fn set_ime_allowed(&mut self, allowed: bool) {
        Context::set_ime_allowed(self, allowed);
    }
    fn window_command(&mut self, command: WindowCommand) {
        Context::window_command(self, command);
    }
    fn can_hide_window(&self) -> bool {
        Context::can_hide_window(self)
    }
    #[cfg(feature = "tray")]
    fn open_tray(
        &mut self,
        config: TrayConfig,
        on_event: Box<dyn FnMut(TrayEvent) + Send>,
    ) -> Result<Box<dyn TrayHandle>, TrayError> {
        // Chạy headless không để lại icon trên màn hình của người dùng.
        if !Context::has_window(self) {
            return Err(TrayError::Unsupported);
        }
        Ok(Box::new(Tray::new(config, on_event)?))
    }
    #[cfg(feature = "notifications")]
    fn open_notifier(&mut self) -> Result<Box<dyn NotifierHandle>, NotificationError> {
        // Chạy headless không hiện gì trên màn hình của người dùng.
        if !Context::has_window(self) {
            return Err(NotificationError::Unsupported);
        }
        Ok(Box::new(Notifier::new()?))
    }
    fn system_theme(&self) -> Option<SystemTheme> {
        Context::system_theme(self)
    }
    fn window_material(&self) -> Option<WindowMaterial> {
        Context::window_material(self)
    }
    fn clear(&mut self, color: Color) {
        Context::clear(self, color);
    }
    fn load_font(&mut self, font_data: Vec<u8>) -> Result<FontId, Error> {
        Context::load_font(self, font_data)
    }
    fn system_font(&mut self, family_name: &str) -> Option<FontId> {
        Context::system_font(self, family_name)
    }
    fn font_families(&self) -> Vec<FontFamilyInfo> {
        Context::font_families(self)
    }
    fn find_font(&mut self, name: &str) -> Option<FontId> {
        Context::find_font(self, name)
    }
    fn set_generic(&mut self, family: FontFamily, font: FontId) -> Result<(), Error> {
        Context::set_generic(self, family, font)
    }
    fn create_texture(&mut self, image: &DecodedImage) -> Result<TextureHandle, Error> {
        Context::create_texture(self, image)
    }
    fn update_texture(
        &mut self,
        texture: TextureHandle,
        origin: (u32, u32),
        image: &DecodedImage,
    ) -> Result<(), Error> {
        Context::update_texture(self, texture, origin, image)
    }
    fn destroy_texture(&mut self, texture: TextureHandle) -> Result<(), Error> {
        Context::destroy_texture(self, texture)
    }
    fn max_texture_dimension(&self) -> Option<u32> {
        Context::max_texture_dimension(self)
    }
    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshHandle, Error> {
        Context::create_mesh(self, mesh)
    }
    fn destroy_mesh(&mut self, mesh: MeshHandle) -> Result<(), Error> {
        Context::destroy_mesh(self, mesh)
    }
    fn mesh_status(&self, mesh: MeshHandle) -> Result<MeshStatus, Error> {
        Context::mesh_status(self, mesh)
    }
    fn diagnostics(&self) -> Diagnostics {
        Context::resource_stats(self).diagnostics
    }
    fn accessibility_active(&self) -> bool {
        Context::accessibility_active(self)
    }
    fn set_accessibility_tree(&mut self, tree: AccessTree) -> Result<(), Error> {
        Context::set_accessibility_tree(self, tree)
    }
}

impl TextMeasure for Context<'_> {
    fn measure(&mut self, text: &str, style: &TextStyle) -> Size {
        self.measure_text(text, style)
    }
}

/// Lets `&mut dyn UiHost` be passed straight to [`layout`](crate::layouts::layout), without knowing whether the host is
/// real or fake.
impl TextMeasure for dyn UiHost + '_ {
    fn measure(&mut self, text: &str, style: &TextStyle) -> Size {
        self.measure_text(text, style)
    }
}

impl TextMeasure for TextSystem {
    fn measure(&mut self, text: &str, style: &TextStyle) -> Size {
        TextSystem::measure(self, text, style)
    }
}
