//! **Experimental.** An icon in the system tray, and a window that hides while the application goes on. Needs the Cargo feature
//! `tray`, which is off by default.
//!
//! [`Ui::tray`](crate::app::Ui::tray) describes the icon from the state, like [`Ui::view`](crate::app::Ui::view) describes the
//! window. [`UiCx::hide_to_tray`](crate::app::UiCx::hide_to_tray) hides the window, usually in answer to
//! [`Application::on_close`](crate::app::Application::on_close):
//!
//! ```
//! use pavo::app::{DecodedImage, UiCx, WindowCommand};
//! use pavo::prelude::*;
//! use pavo::testing::Harness;
//! use pavo::tray::{TrayIcon, TrayMenu};
//!
//! struct Player {
//!     icon: DecodedImage,
//!     muted: bool,
//! }
//!
//! #[derive(Clone)]
//! enum Msg {
//!     Open,
//!     Mute,
//!     Close,
//!     Quit,
//! }
//!
//! impl Ui for Player {
//!     type Msg = Msg;
//!
//!     fn update(&mut self, _: Msg) {} // handled in `on_message`
//!
//!     fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
//!         match msg {
//!             Msg::Open => cx.window_command(WindowCommand::Raise),
//!             Msg::Mute => self.muted = !self.muted,
//!             // Without an icon the window cannot come back, so nothing was hidden: close as usual.
//!             Msg::Close => {
//!                 if !cx.hide_to_tray() {
//!                     cx.exit();
//!                 }
//!             }
//!             Msg::Quit => cx.exit(),
//!         }
//!     }
//!
//!     fn tray(&self) -> Option<TrayIcon<Msg>> {
//!         let menu = TrayMenu::new()
//!             .item("open", "Open", Msg::Open)
//!             .check_item("mute", "Mute", self.muted, Msg::Mute)
//!             .separator()
//!             .item("quit", "Quit", Msg::Quit);
//!         let icon = TrayIcon::new("org.example.Player", self.icon.clone());
//!         Some(icon.tooltip("Player").menu(menu))
//!     }
//!
//!     fn view(&self) -> Element<Msg> {
//!         label("Player")
//!     }
//! }
//!
//! // `Application::new("Player", player).on_close(Msg::Close).run()` opens the window.
//! // A test has a tray of its own. It says when the desktop shows the icon:
//! let icon = DecodedImage::from_rgba8(32, 32, vec![255; 32 * 32 * 4])?;
//! let mut ui = Harness::new(Player { icon, muted: false }, Size::new(320.0, 200.0));
//! ui.set_tray_shown(true).post([Msg::Close]);
//! assert!(ui.host().window_hidden());
//! ui.choose_tray("mute").activate_tray();
//! assert!(ui.app().muted && !ui.host().window_hidden());
//! # Ok::<(), pavo::app::EngineError>(())
//! ```
//!
//! # The window always has a way back
//!
//! The window hides only while the desktop shows the icon ([`TrayStatus::Shown`]), and opens by itself when the icon goes away. When
//! it cannot hide, `hide_to_tray` returns `false` and changes nothing: minimize the window, or close it.
//!
//! | System | Icon | `hide_to_tray` |
//! |---|---|---|
//! | Windows | yes | yes |
//! | Linux with X11 | if the desktop has a tray; GNOME needs an extension | yes, while the icon is shown |
//! | Linux with Wayland | the same | always `false`: the protocol cannot hide a window |
//! | macOS | no, [`TrayError::Unsupported`] | always `false` |
//!
//! One gap is left: when Explorer ends on Windows and nothing changes the icon, the system tells nobody. A hidden window then stays
//! hidden until Explorer runs again.
//!
//! An icon that cannot be shown is reported once to [`Application::on_error`](crate::app::Application::on_error), as
//! [`Error::Tray`](crate::app::Error::Tray). A desktop without a tray is no error: the status is [`TrayStatus::Missing`].
//!
//! Tested without a real tray and a real window only. The example `tray` shows all of it.

/// **Experimental.** The icon that [`Ui::tray`](crate::app::Ui::tray) returns.
// Without the name an application cannot implement `Ui::tray`.
#[doc(inline)]
pub use pavo_ui::tray::TrayIcon;

/// **Experimental.** The menu of a [`TrayIcon`].
#[doc(inline)]
pub use pavo_ui::tray::TrayMenu;

/// **Experimental.** Whether the user can see the icon: what [`TrayIcon::on_status`] and
/// [`UiCx::tray_status`](crate::app::UiCx::tray_status) give. It is `non_exhaustive`, so a `match` needs an arm for other states.
#[doc(inline)]
pub use pavo_ui::tray::TrayStatus;

/// **Experimental.** Why there is no icon: what [`TrayStatus::Failed`] and [`Error::Tray`](crate::app::Error::Tray) hold. It is
/// `non_exhaustive`, so a `match` needs an arm for other reasons.
#[doc(inline)]
pub use pavo_ui::tray::TrayError;
