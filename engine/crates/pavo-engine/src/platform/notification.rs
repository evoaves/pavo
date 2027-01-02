//! **Experimental.** Notifications of the system: a title and a text that appear on the desktop, also while the application has no window
//! in front. Needs the Cargo feature `notifications`, which turns on `tray` too.
//!
//! [`Notifier`] works with or without a window: it has a thread of its own, and that thread does all the talking to the system. A
//! notification server that hangs never holds up the caller.
//!
//! | System | Shown by | A click comes back |
//! |---|---|---|
//! | Windows 10 version 1607 or later | Explorer, through an icon in the notification area that is there as long as the notification | yes |
//! | Linux | the server of the desktop (`org.freedesktop.Notifications` over D-Bus) | if the server has the capability `actions` |
//! | macOS, web, Android, iOS | nothing: [`NotificationError::Unsupported`] | no |
//!
//! Only run against a simulated server on Linux, and only compiled for Windows: `docs/CHECK-NOTIFICATIONS.md` lists what to try by hand.
//!
//! ```no_run
//! use pavo_engine::platform::notification::{Notification, NotificationEvent, Notifier};
//!
//! let notifier = Notifier::new()?;
//! let (send, events) = std::sync::mpsc::channel();
//! let done = Notification::new("Backup finished", "1204 files").with_app_name("Backup").with_click(true);
//! notifier.send(done, move |event| {
//!     let _ = send.send(event);
//! })?;
//! for event in events {
//!     match event {
//!         NotificationEvent::Sent { .. } => println!("the system took it"),
//!         NotificationEvent::Failed { error, .. } => println!("not shown: {error}"),
//!         NotificationEvent::Clicked { .. } => println!("open the window"),
//!         _ => {}
//!     }
//! }
//! # Ok::<(), pavo_engine::platform::notification::NotificationError>(())
//! ```
//!
//! # The text
//!
//! The title and the text are shown as they are: markup of the system in them (`<b>`, `<a href=..>`) appears as characters. Control characters
//! are removed, line breaks stay in the text and become spaces in the title, and what is too long is cut and ends in `…`:
//! [`TITLE_LIMIT`] and [`BODY_LIMIT`].
//!
//! # Notes
//!
//! - **"Sent" means that the system took the notification,** not that somebody saw it. Neither Windows nor Linux says when the user turned
//!   notifications off or asked not to be disturbed.
//! - **A click can get lost.** Do not make it the only way to something: the user can dismiss the notification, and a click long after it
//!   appeared may reach nobody.
//! - On Windows the notification has the name of the executable and a plain icon, it can be clicked for at most a minute, and it goes away
//!   with the [`Notifier`]. At most four are there at a time; the fifth takes the place of the oldest.
//! - On Linux the notification stays when the `Notifier` is dropped, but its click reaches nobody.
//! - A process that ends right after [`Notifier::send`] may end before the system got the notification. Wait for
//!   [`NotificationEvent::Sent`].

mod rules;
#[cfg(test)]
mod tests;

use std::fmt;
use std::sync::Arc;

use super::tray::NotificationLink as Link;
#[cfg(windows)]
pub(super) use rules::{Balloon, BalloonShell, Balloons, refuse_all};
#[cfg(target_os = "linux")]
pub(super) use rules::{clean, linux_text, server_can};

/// **Experimental.** The longest title, in UTF-16 units. Windows has room for no more; the same limit holds on every system.
pub const TITLE_LIMIT: usize = 63;
/// **Experimental.** The longest text, in UTF-16 units. Windows has room for no more; the same limit holds on every system.
pub const BODY_LIMIT: usize = 255;

/// Số thông báo chờ gửi tối đa của một [`Notifier`]. Máy chủ treo thì hàng chờ không lớn mãi.
const MAX_WAITING: usize = 16;

/// **Experimental.** What to show. See the [module](self) for what happens to the text.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Notification {
    /// The first line.
    pub title: String,
    /// The text below the title. May be empty.
    pub body: String,
    /// Who sends it, for the desktop to show or to sort by. Empty: the name of the executable. Windows always shows the name of the
    /// executable and uses this one as the tooltip of the icon.
    pub app_name: String,
    /// Whether a click on the notification should come back as [`NotificationEvent::Clicked`].
    pub click: bool,
}

impl Notification {
    /// A notification that does not report clicks.
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            app_name: String::new(),
            click: false,
        }
    }

    /// Sets [`app_name`](Self::app_name).
    #[must_use]
    pub fn with_app_name(mut self, name: impl Into<String>) -> Self {
        self.app_name = name.into();
        self
    }

    /// Sets [`click`](Self::click).
    #[must_use]
    pub fn with_click(mut self, click: bool) -> Self {
        self.click = click;
        self
    }
}

/// **Experimental.** What became of a notification. First comes exactly one of `Sent` and `Failed`, and after `Sent` at most one `Clicked`.
/// If a callback panics, the notifications that are still waiting get no answer.
///
/// After the [`Notifier`] is dropped, those that were sent before may still be answered. Until then a click may still come, and none after
/// that.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotificationEvent {
    /// The system took the notification.
    #[non_exhaustive]
    Sent {
        /// Whether a click can come back: the notification asked for it, and this system can do it.
        click: bool,
    },
    /// The system did not take the notification.
    #[non_exhaustive]
    Failed {
        /// Why not.
        error: NotificationError,
    },
    /// The user clicked the notification. Only if [`Notification::click`] was set.
    #[non_exhaustive]
    Clicked {
        /// Lets a process bring its window to the front (Wayland); like
        /// [`TrayEvent::Activated`](super::tray::TrayEvent::Activated). Only ever set on Linux.
        activation_token: Option<String>,
    },
}

impl NotificationEvent {
    /// `Sent`, for tests of an application.
    pub fn sent(click: bool) -> Self {
        Self::Sent { click }
    }

    /// `Failed`, for tests of an application.
    pub fn failed(error: NotificationError) -> Self {
        Self::Failed { error }
    }

    /// `Clicked` without a token, for tests of an application.
    pub fn clicked() -> Self {
        Self::Clicked {
            activation_token: None,
        }
    }
}

/// **Experimental.** Why a notification was not sent.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum NotificationError {
    /// Neither the title nor the text has a character to show.
    Empty,
    /// The engine has no notifications for this system.
    Unsupported,
    /// Sixteen notifications are waiting already, because the system answers slowly or the application sends too many.
    Busy,
    /// The system has nobody to show notifications, or refused this one. The reason is one line of at most [`BODY_LIMIT`] UTF-16 units.
    Unavailable(String),
    /// The notification server did not answer within five seconds. The notification may still appear.
    TimedOut,
    /// The [`Notifier`] has stopped, because a callback panicked. Create a new one.
    Closed,
}

impl fmt::Display for NotificationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("the notification has no text"),
            Self::Unsupported => f.write_str("notifications are not supported on this system"),
            Self::Busy => f.write_str("too many notifications are waiting"),
            Self::Unavailable(reason) => write!(f, "the system did not take it: {reason}"),
            Self::TimedOut => f.write_str("the notification server did not answer"),
            Self::Closed => f.write_str("the notifier has stopped"),
        }
    }
}

impl std::error::Error for NotificationError {}

/// Hàm của ứng dụng cho một thông báo.
pub(super) type Handler = Box<dyn FnMut(NotificationEvent) + Send>;

/// Một thông báo đã sạch, trên đường tới luồng thông báo.
#[cfg_attr(not(any(windows, target_os = "linux")), allow(dead_code))] // Hệ khác không hiện thông báo.
pub(super) struct Job {
    pub(super) title: String,
    pub(super) body: String,
    pub(super) app_name: String,
    pub(super) click: bool,
    pub(super) on_event: Handler,
    /// Một chỗ trong hàng chờ của [`Notifier`]; thả ra là trả chỗ.
    _slot: Arc<()>,
}

/// **Experimental.** Sends notifications. Keep it as long as clicks should come back: see the notes of the [module](self).
pub struct Notifier {
    link: Link,
    slots: Arc<()>,
}

impl fmt::Debug for Notifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Notifier").finish_non_exhaustive()
    }
}

impl Notifier {
    /// Starts the thread. It contacts the system at the first notification, so a desktop without notifications shows up there, as
    /// [`NotificationEvent::Failed`].
    ///
    /// # Errors
    /// [`NotificationError::Unsupported`] on systems without notifications; [`NotificationError::Unavailable`] if the thread does not start.
    pub fn new() -> Result<Self, NotificationError> {
        Ok(Self {
            link: Link::open()?,
            slots: Arc::new(()),
        })
    }

    /// Hands `notification` to the thread and returns at once, whatever the system does.
    ///
    /// `on_event` gets what becomes of it, on the thread of the notifier. It should return quickly: nothing else is sent or reported in the
    /// meantime. Sending into a channel and [`Proxy::wake`](crate::scheduler::Proxy::wake) is enough. It may send more notifications and
    /// drop the `Notifier`. If it panics, the notifier stops.
    ///
    /// # Errors
    /// [`NotificationError::Empty`], [`NotificationError::Busy`] or [`NotificationError::Closed`]. Then `on_event` is never called.
    pub fn send(
        &self,
        notification: Notification,
        on_event: impl FnMut(NotificationEvent) + Send + 'static,
    ) -> Result<(), NotificationError> {
        let Notification {
            title,
            body,
            app_name,
            click,
        } = notification;
        let title = rules::clean(&title, TITLE_LIMIT, false);
        let body = rules::clean(&body, BODY_LIMIT, true);
        if title.is_empty() && body.is_empty() {
            return Err(NotificationError::Empty);
        }
        let slot = self.slots.clone();
        // Một của `self`, một của thông báo này, còn lại là của các thông báo đang chờ.
        if Arc::strong_count(&slot) - 2 >= MAX_WAITING {
            return Err(NotificationError::Busy);
        }
        let mut app_name = rules::clean(&app_name, TITLE_LIMIT, false);
        if app_name.is_empty() {
            app_name = rules::clean(&executable(), TITLE_LIMIT, false);
        }
        self.link.send(Job {
            title,
            body,
            app_name,
            click,
            on_event: Box::new(on_event),
            _slot: slot,
        })
    }
}

/// Tên tệp chạy, không có đuôi.
fn executable() -> String {
    let path = std::env::current_exe().unwrap_or_default();
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
