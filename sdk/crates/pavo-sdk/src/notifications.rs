//! **Experimental.** Notifications of the system. Needs the Cargo feature `notifications`, which is off by default.
//!
//! [`UiCx::notify`](crate::app::UiCx::notify) sends one under a key. What becomes of it comes to
//! [`Ui::on_notification`](crate::app::Ui::on_notification) with that key:
//!
//! ```
//! use pavo::app::{UiCx, WindowCommand};
//! use pavo::notifications::{Notification, NotificationEvent};
//! use pavo::prelude::*;
//! use pavo::testing::Harness;
//!
//! struct Export {
//!     status: String,
//! }
//!
//! #[derive(Clone)]
//! enum Msg {
//!     Finished,
//!     Open,
//!     NotShown(String),
//! }
//!
//! impl Ui for Export {
//!     type Msg = Msg;
//!
//!     fn update(&mut self, _: Msg) {} // handled in `on_message`
//!
//!     fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
//!         match msg {
//!             Msg::Finished => {
//!                 let done = Notification::new("Export finished", "holiday.mp4");
//!                 cx.notify("export", done.with_app_name("Export").with_click(true));
//!             }
//!             Msg::Open => cx.window_command(WindowCommand::Raise),
//!             Msg::NotShown(why) => self.status = why,
//!         }
//!     }
//!
//!     fn on_notification(&self, _key: &str, event: &NotificationEvent) -> Option<Msg> {
//!         match event {
//!             NotificationEvent::Clicked { .. } => Some(Msg::Open),
//!             NotificationEvent::Failed { error, .. } => Some(Msg::NotShown(error.to_string())),
//!             _ => None,
//!         }
//!     }
//!
//!     fn view(&self) -> Element<Msg> {
//!         label(self.status.clone())
//!     }
//! }
//!
//! // A test shows nothing on the desktop. It sees what was sent, and says what became of it:
//! let export = Export { status: String::new() };
//! let mut ui = Harness::new(export, Size::new(320.0, 200.0));
//! ui.post([Msg::Finished]);
//! assert_eq!(ui.host().notifications()[0].title, "Export finished");
//! ui.send_notification_event(0, NotificationEvent::clicked());
//! ```
//!
//! # What to expect
//!
//! | System | Notification | A click comes back |
//! |---|---|---|
//! | Windows | yes, until the application ends | yes, for a minute |
//! | Linux | if the desktop has a notification server | if that server can do it |
//! | macOS | no, [`NotificationError::Unsupported`] | no |
//!
//! - **Each `notify` is answered once**, with [`Sent`](NotificationEvent::Sent) or [`Failed`](NotificationEvent::Failed). Sent means that
//!   the system took it, not that the user saw it: no system tells when it holds notifications back, for example in a focus mode.
//! - **The text is plain.** Markup in it is shown as it is, and a long text is cut: 63 UTF-16 units for the title and 255 for the body.
//! - Nothing waits for the system in the window: one that hangs gives [`NotificationError::TimedOut`] later.
//! - On Windows the notification comes from an icon that is in the system tray as long as it is shown. At most four are there at once.
//!
//! Tested without real notifications only. The example `notify` shows all of it.

/// **Experimental.** A title, a text, and whether a click is wanted: the argument of [`UiCx::notify`](crate::app::UiCx::notify).
#[doc(inline)]
pub use pavo_ui::notifications::Notification;

/// **Experimental.** What became of a notification: the argument of [`Ui::on_notification`](crate::app::Ui::on_notification). It is
/// `non_exhaustive`, so a `match` needs an arm for other events.
#[doc(inline)]
pub use pavo_ui::notifications::NotificationEvent;

/// **Experimental.** Why a notification was not sent: what [`NotificationEvent::Failed`] holds. It is `non_exhaustive`, so a `match`
/// needs an arm for other reasons.
#[doc(inline)]
pub use pavo_ui::notifications::NotificationError;
