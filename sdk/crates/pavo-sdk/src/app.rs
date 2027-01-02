//! The application contract and the ways to run it.
//!
//! The contract is the one of `pavo-ui`, unchanged: an application is a [`Ui`] with a message type, an `update` that
//! changes the state and a `view` that describes the interface. [`Application`] opens its window, keeps the title up to
//! date, turns shortcuts, the start and the close request into messages, and reports failures. [`run`] opens a window
//! and does nothing else.
//!
//! The other names are for an application that handles keys and events itself, in [`Ui::on_key`] and
//! [`Ui::on_platform_event`]. [`Key`] is a key of the keyboard, not the key of an element. [`WidgetId`] is the path to
//! a widget, for an application that moves the focus with [`UiCx::focus`].
//!
//! Work outside the view needs a [`UiCx`], which [`Ui::on_message`] and [`Ui::on_platform_event`] get.
//! [`UiCx::set_timer_after`] sends one [`PlatformEvent::Timer`]. A thread wakes the application with the [`Proxy`] of
//! [`UiCx::proxy`], which arrives as [`PlatformEvent::Woken`]. [`UiCx::request_clipboard_text`] is answered with
//! [`PlatformEvent::ClipboardText`]; [`UiCx::request_clipboard_files`] and [`UiCx::request_clipboard_image`], both
//! experimental, with [`PlatformEvent::ClipboardFiles`] and [`PlatformEvent::ClipboardImage`]. With the Cargo feature
//! `file-dialog`, `UiCx::open_file_dialog` is answered with `PlatformEvent::FileDialogClosed`. With `open-file`,
//! `UiCx::open_with_default_app` is answered with `PlatformEvent::FileOpened`, and `UiCx::open_in_browser` with
//! `PlatformEvent::LinkOpened`. None of these events draws a frame: call [`UiCx::request_redraw`] when the state
//! changed. The example `todo` does all of it.
//!
//! An application that draws its own title bar opens its window with [`Application::frame`].
//! [`Element::window_drag`](crate::widgets::Element::window_drag) makes the bar move the window, and
//! [`Element::window_buttons`](crate::widgets::Element::window_buttons) adds the three buttons; the close button sends the
//! message of [`Application::on_close`]. A button of your own sends that message too, because [`UiCx::exit`] does not ask,
//! and uses [`UiCx::window_command`] for the rest. The example `header` shows a complete title bar.
//!
//! [`WindowCommand::RequestAttention`], experimental, marks the button in the task bar when something is ready while the user
//! is in another application.
//!
//! With the Cargo feature `single-instance`, experimental, `Application::single_instance` keeps the application to one running
//! copy: a second start sends its arguments to the first one as a message. `InstanceClaim` asks that before the
//! application does slow work.
//!
//! An application that asks before it closes sends [`WindowCommand::Raise`] with the question, because a minimized window
//! draws nothing: see [`Application::on_close`].
//!
//! An application that follows the light or dark mode of the system keeps what [`UiCx::system_theme`] returns in its state,
//! and [`Ui::theme`] answers with it. Read it in [`Ui::on_platform_event`] at [`PlatformEvent::Resized`], which comes before
//! the first view, and at [`PlatformEvent::SystemThemeChanged`], and then call [`UiCx::request_redraw`]. The message of
//! [`Application::on_start`] can read it too. `None` means that the system does not say, as always on Linux: choose a
//! theme then. The example `window` does this, with an icon and a smallest size for its window. Checked in a real
//! window on Windows 11 only.
//!
//! An application that shows pictures creates a texture from a [`DecodedImage`] with [`UiCx::create_texture`], keeps its
//! [`TextureHandle`] and shows it with [`Image`](crate::widgets::Image). It destroys the texture itself. A texture call
//! that fails returns an [`EngineError`]. The example `settings` shows a complete one.
//!
//! A window that loses its GPU device creates a new one by itself, and draws nothing until it has it.
//! [`Ui::on_platform_event`] then gets [`PlatformEvent::GpuRestored`]: **every texture created before is gone**, and a
//! call with its handle fails with [`EngineError::InvalidHandle`]. Create the textures again there, from data that the
//! application still has, and keep the new handles; a frame follows by itself. [`PlatformEvent::GpuUnavailable`] means
//! that no more attempts follow on their own: the window still gets events but draws nothing, so save the work and tell
//! the user by other means. [`Application::on_error`] hears of the loss of the device, and of this event as
//! [`Error::GpuUnavailable`]. It is not the last word: a window that is focused or shown again gets one more attempt,
//! and [`PlatformEvent::GpuRestored`] can still arrive, for `on_platform_event` only. Only windows recover; the engine
//! tested this with a simulated loss only. The meshes of 3D models are lost and created again in the same way, see
//! [`drawing`](crate::drawing#3d-scenes).

mod application;
mod error;
#[cfg(test)]
mod tests;

// The facade, its claim of the one running copy, and the one error type of the SDK. Defined here, not upstream.
pub use application::Application;
#[cfg(feature = "single-instance")]
pub use application::InstanceClaim;
pub use error::Error;

// The contract every application implements.
#[doc(inline)]
pub use pavo_ui::runtime::Ui;

// The argument of `Ui::on_message`: an override (timers, waking from a thread, exit) must be able to name it.
#[doc(inline)]
pub use pavo_ui::app::UiCx;

// The argument of `UiCx::focus`, `UiCx::scroll_into_view` and `UiCx::scroll_to_row`.
#[doc(inline)]
pub use pavo_ui::id::WidgetId;

// What `Ui::on_key` takes and, with `Ui::on_platform_event`, returns.
#[doc(inline)]
pub use pavo_ui::runtime::EventFlow;
#[doc(inline)]
pub use pavo_ui::runtime::KeyPress;

// What an `on_key` finds in its argument, and compares it with. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::input::Key;
#[doc(inline)]
pub use pavo_ui::engine::input::Modifiers;
#[doc(inline)]
pub use pavo_ui::engine::input::NamedKey;
/// **Experimental.** A key by its place on the keyboard, whatever the layout: what [`PlatformEvent::Key`] holds in `physical`.
/// It is `non_exhaustive`, so a `match` needs an arm for other keys.
///
/// [`Ui::on_platform_event`] gets a key only while an element with [`focusable(true)`](crate::widgets::Element::focusable)
/// that does nothing with keys has the focus. [`Ui::on_key`] and
/// [`CanvasEvent::Key`](crate::widgets::CanvasEvent::Key) do not say the place.
// Without the name an application cannot compare the place. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::input::PhysicalKey;

// The argument of `Ui::on_platform_event`, and the id that `UiCx::set_timer_after` returns and a timer event carries.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::platform::PlatformEvent;
#[doc(inline)]
pub use pavo_ui::engine::scheduler::TimerId;

/// **Experimental.** Whether the application should use less memory: what [`PlatformEvent::MemoryPressure`] holds. The caches
/// of Pavo follow it by themselves; an application with a large cache of its own can empty it. It is `non_exhaustive`, so a
/// `match` needs an arm for other levels.
// Without the name an application cannot compare the level. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::memory::MemoryPressure;

// What `UiCx::proxy` returns. An application that starts a thread later keeps it in its state, so it has to name the type.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::scheduler::Proxy;

// What `UiCx::set_clipboard_text` returns and the answers of the clipboard hold (text, files, image): an application tells
// "there is no text" from "not allowed" by it. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::clipboard::ClipboardError;

/// **Experimental.** A dialog of the system to choose files or a folder: what [`UiCx::open_file_dialog`] takes. Needs the
/// Cargo feature `file-dialog`.
///
/// ```
/// use std::path::PathBuf;
///
/// use pavo::app::{EventFlow, FileDialog, FileDialogError, PlatformEvent, UiCx, WidgetId};
/// use pavo::prelude::*;
/// use pavo::testing::Harness;
///
/// #[derive(Clone)]
/// struct Open;
///
/// #[derive(Default)]
/// struct Editor {
///     file: Option<PathBuf>,
///     status: String,
/// }
///
/// fn choose_text() -> FileDialog {
///     FileDialog::open_file().with_filter("Text", &["txt", "md"])
/// }
///
/// impl Ui for Editor {
///     type Msg = Open;
///
///     fn update(&mut self, _: Open) {} // handled in `on_message`
///
///     fn on_message(&mut self, _: Open, cx: &mut UiCx<'_>) {
///         if !cx.open_file_dialog(choose_text()) {
///             self.status = "No dialog can open now".to_owned();
///         }
///     }
///
///     fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
///         let PlatformEvent::FileDialogClosed(answer) = event else {
///             return EventFlow::Continue;
///         };
///         match answer {
///             Ok(paths) => self.file = paths.first().cloned(),
///             Err(FileDialogError::Cancelled) => {}
///             Err(error) => self.status = format!("Cannot choose a file: {error}"),
///         }
///         cx.request_redraw();
///         EventFlow::Handled
///     }
///
///     fn view(&self) -> Element<Open> {
///         column([label(&self.status), button("Open", Open).with_key("open")])
///     }
/// }
///
/// // In a test no dialog opens. Look at the one that was asked for, and answer it:
/// let mut ui = Harness::new(Editor::default(), Size::new(320.0, 200.0));
/// ui.click(&WidgetId::from_keys(["open"]));
/// assert_eq!(ui.host().file_dialog(), Some(&choose_text()));
/// ui.send(PlatformEvent::FileDialogClosed(Ok(vec!["notes.txt".into()])));
/// assert_eq!(ui.app().file, Some("notes.txt".into()));
/// ```
// An application cannot open a dialog without the name. Defined by the engine, reached through pavo-ui.
#[cfg(feature = "file-dialog")]
#[doc(inline)]
pub use pavo_ui::engine::file_dialog::FileDialog;
/// **Experimental.** Why a file dialog gave no path: what [`PlatformEvent::FileDialogClosed`] holds. It is
/// `non_exhaustive`, so a `match` needs an arm for other reasons. Needs the Cargo feature `file-dialog`.
// An application tells "the user cancelled" from "the dialog did not open" by it. Defined by the engine, reached through
// pavo-ui.
#[cfg(feature = "file-dialog")]
#[doc(inline)]
pub use pavo_ui::engine::file_dialog::FileDialogError;

/// **Experimental.** Why a file was not opened in another application: what [`UiCx::open_with_default_app`] returns and
/// [`PlatformEvent::FileOpened`] holds. It is `non_exhaustive`, so a `match` needs an arm for other reasons. Needs the Cargo
/// feature `open-file`.
///
/// **Opening a program runs it**, and Pavo does not look at the kind of the file. See [`UiCx::open_with_default_app`] for what your
/// application must check first, and the example `open`.
// An application tells "no application for this kind" from "the file is gone" by it. Defined by the engine, reached through
// pavo-ui.
#[cfg(feature = "open-file")]
#[doc(inline)]
pub use pavo_ui::engine::open_file::OpenFileError;
/// **Experimental.** Why a link was not opened in the browser: what [`UiCx::open_in_browser`] returns and
/// [`PlatformEvent::LinkOpened`] holds. It is `non_exhaustive`, so a `match` needs an arm for other reasons. Needs the Cargo
/// feature `open-file`.
///
/// Only `http://` and `https://` are opened. The example `markdown` opens the links of an answer.
// An application tells "this is no web address" from "there is no browser" by it. Defined by the engine, reached through pavo-ui.
#[cfg(feature = "open-file")]
#[doc(inline)]
pub use pavo_ui::engine::open_file::OpenLinkError;

/// **Experimental.** Why the application could not be kept to one copy: what [`Error::SingleInstance`] holds. It is
/// `non_exhaustive`, so a `match` needs an arm for other reasons. Needs the Cargo feature `single-instance`.
// An application tells "the other copy hangs" from a mistake in the id by it. Defined by the engine, reached through pavo-ui.
#[cfg(feature = "single-instance")]
#[doc(inline)]
pub use pavo_ui::engine::platform::instance::InstanceError;
/// **Experimental.** How the user started the application again: what the closure of [`Application::single_instance`] takes.
/// It has the arguments and the directory they are relative to. Needs the Cargo feature `single-instance`.
///
/// A test makes one itself:
///
/// ```
/// use pavo::app::Launch;
///
/// let launch = Launch::new(["notes.txt"], "/home/ada");
/// assert_eq!(launch.arguments(), ["notes.txt"]);
/// assert!(launch.directory().join("notes.txt").ends_with("ada/notes.txt"));
/// ```
// The message of the application holds it. Defined by the engine, reached through pavo-ui.
#[cfg(feature = "single-instance")]
#[doc(inline)]
pub use pavo_ui::engine::platform::instance::Launch;

// A table of shortcuts for an `on_key` that does more than `Application::shortcut`; and what is wrong with a chord, in
// `Error::Shortcut`.
#[doc(inline)]
pub use pavo_ui::shortcuts::ChordParseError;
#[doc(inline)]
pub use pavo_ui::shortcuts::KeyChord;
#[doc(inline)]
pub use pavo_ui::shortcuts::Shortcuts;

// The first argument of `run`. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::platform::WindowConfig;

// The arguments of `Application::frame` and `UiCx::window_command`, for a title bar that the application draws. `Raise` is
// also for a question in a minimized window, `RequestAttention` for news while another application has the focus.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::platform::WindowCommand;
#[doc(inline)]
pub use pavo_ui::engine::platform::WindowFrame;

/// **Experimental.** The samples for each pixel of a window: what [`Application::msaa`] and [`WindowConfig::with_msaa`]
/// take. `Auto` makes the edges of paths smooth and costs memory only in frames that draw a path. It is
/// `non_exhaustive`, so a `match` needs an arm for other values.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::graphics::msaa::Msaa;

/// **Experimental.** The material that Windows 11 draws behind a window: what [`Application::material`] and
/// [`WindowConfig::with_material`] take, and [`UiCx::window_material`] returns. It is `non_exhaustive`, so a `match` needs an
/// arm for other materials.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::platform::WindowMaterial;

/// **Experimental.** The light or dark mode of the system: what [`UiCx::system_theme`] returns and
/// [`PlatformEvent::SystemThemeChanged`] holds. It is `non_exhaustive`, so a `match` needs an arm for other modes. Not to
/// be confused with [`ThemeMode`](crate::theme::ThemeMode), the mode of a [`Theme`](crate::theme::Theme).
///
/// On Windows with a high contrast theme on, the system mode is always reported as [`SystemTheme::Light`].
// An application compares it and keeps it in its state. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::platform::SystemTheme;

// What such a title bar finds in `CanvasEvent::PointerButton`, and has to compare: `WindowCommand::Drag` works only while
// the primary button is held. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::input::ButtonState;
#[doc(inline)]
pub use pavo_ui::engine::input::PointerButton;

/// **Experimental.** The distance and the direction of a scroll: what
/// [`CanvasEvent::Scroll`](crate::widgets::CanvasEvent::Scroll) and [`PlatformEvent::Scroll`] hold. A mouse wheel counts
/// `Lines`, and a touchpad `Points`, which are logical pixels, so an application that zooms or moves its picture chooses how
/// far one line goes. `y` is positive when the wheel turns away from the user, towards the start of the content.
// Without the name an application cannot `match` on it, so it cannot read `x` and `y`. Defined by the engine, reached
// through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::input::ScrollDelta;

// The textures of the application: what `UiCx::create_texture` and `UiCx::update_texture` take, and what the first
// returns. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::graphics::image::DecodedImage;
#[doc(inline)]
pub use pavo_ui::engine::graphics::texture::TextureHandle;

// A `DecodedImage` from the bytes of a PNG file, and the limits that this and `UiCx::request_clipboard_image` take. Without
// them an application would need a decoder of its own for its first picture. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::graphics::image::DecodeLimits;
#[doc(inline)]
pub use pavo_ui::engine::graphics::image::decode_png;
// The same from a JPEG file, for a photo or the picture of a model. Experimental. The second one also turns the picture as
// its EXIF orientation says.
#[doc(inline)]
pub use pavo_ui::engine::graphics::image::decode_jpeg;
#[doc(inline)]
pub use pavo_ui::engine::graphics::image::decode_jpeg_upright;

// What `PlatformEvent::TextureStatus` holds: the answer of the GPU, and why it failed. Defined by the engine, reached
// through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::graphics::texture::TextureFailure;
#[doc(inline)]
pub use pavo_ui::engine::graphics::texture::TextureStatus;

/// **Experimental.** The error of the engine. [`UiCx::create_texture`], [`UiCx::update_texture`],
/// [`UiCx::destroy_texture`], [`UiCx::load_font`], [`UiCx::set_generic`] and [`decode_png`] return it, and
/// [`Error::Platform`] holds it. It is `non_exhaustive`, so a `match` needs an arm for the other variants.
#[doc(inline)]
pub use pavo_ui::engine::Error as EngineError;

// What `Error::View` holds, and what its variants hold for the failures that an application can cause: two children with
// one key, a window size that is not valid, and a virtual list whose keys do not match or that is in a row of another one.
// Without the names an application could tell them apart only by their texts, which are not API. `PaintError`, of
// `UiError::Paint`, has no name here: the text is enough for a failure that is not a mistake in the keys or the rows of a
// view.
/// **Experimental.** Why pavo-ui rejected a view or could not show it: what [`Error::View`] holds. It is `non_exhaustive`,
/// so a `match` needs an arm for the other variants. Two children with the same key arrive as `Reconcile`, or as `Layout`
/// with a [`LayoutError::Reconcile`] inside: match both.
#[doc(inline)]
pub use pavo_ui::app::UiError;
/// **Experimental.** What [`UiError::Layout`] holds, for example the size of a window that is not valid. It is
/// `non_exhaustive`, so a `match` needs an arm for the other variants.
#[doc(inline)]
pub use pavo_ui::layouts::LayoutError;
/// **Experimental.** What [`UiError::Reconcile`] and [`LayoutError::Reconcile`] hold: the key that two children of one
/// element have, and the path to that element. It is `non_exhaustive`, so a `match` needs an arm for other variants.
#[doc(inline)]
pub use pavo_ui::runtime::ReconcileError;
/// **Experimental.** What [`UiError::VirtualList`] holds. `KeyMismatch` has the index of the row whose key is not the one
/// that the list gave for it. `Nested` has the id of a virtual list, or of the rows of a `Table`, inside a row of another
/// virtual list: the frame is shown, with that inner list empty. It is `non_exhaustive`, so a `match` needs an arm for other
/// variants.
#[doc(inline)]
pub use pavo_ui::widgets::virtual_list::VirtualListError;

/// Opens a window and runs `app` until it exits.
///
/// It has none of the additions of [`Application`]. In particular, nothing is reported when a view is rejected, for
/// example because two children have the same key: the window keeps the last good frame.
///
/// # Errors
///
/// [`Error::Platform`] when the application cannot start, for example without a window, a GPU adapter or a font, or with
/// a size, a minimum size, an icon or an `msaa` in `config` that cannot be used.
pub fn run<A: Ui + 'static>(config: WindowConfig, app: A) -> Result<(), Error>
where
    A::Msg: Clone + 'static,
{
    pavo_ui::app::run(config, app).map_err(Error::Platform)
}
