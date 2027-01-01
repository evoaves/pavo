//! **Experimental.** Notifications of the system, sent with [`UiCx::notify`](crate::app::UiCx::notify). Needs the Cargo feature
//! `notifications`, which is off by default.
//!
//! The application gives each notification a key. What becomes of it comes back to
//! [`Ui::on_notification`](crate::runtime::Ui::on_notification) with that key, which turns it into a message:
//!
//! ```
//! use pavo_ui::app::UiCx;
//! use pavo_ui::components::Element;
//! use pavo_ui::engine::geometry::Size;
//! use pavo_ui::engine::platform::WindowCommand;
//! use pavo_ui::notifications::{Notification, NotificationEvent};
//! use pavo_ui::runtime::Ui;
//! use pavo_ui::testing::Harness;
//!
//! #[derive(Default)]
//! struct Backup {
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
//! impl Ui for Backup {
//!     type Msg = Msg;
//!
//!     fn update(&mut self, _: Msg) {} // handled in `on_message`
//!
//!     fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
//!         match msg {
//!             Msg::Finished => {
//!                 let done = Notification::new("Backup finished", "1204 files").with_app_name("Backup");
//!                 cx.notify("done", done.with_click(true));
//!             }
//!             Msg::Open => cx.window_command(WindowCommand::Raise),
//!             Msg::NotShown(why) => self.status = why,
//!         }
//!     }
//!
//!     fn on_notification(&self, key: &str, event: &NotificationEvent) -> Option<Msg> {
//!         match event {
//!             NotificationEvent::Clicked { .. } if key == "done" => Some(Msg::Open),
//!             NotificationEvent::Failed { error, .. } => Some(Msg::NotShown(error.to_string())),
//!             _ => None,
//!         }
//!     }
//!
//!     fn view(&self) -> Element<Msg> {
//!         Element::label(self.status.clone())
//!     }
//! }
//!
//! // A test has a system of its own, which takes every notification and says nothing until the test does:
//! let mut ui = Harness::new(Backup::default(), Size::new(320.0, 200.0));
//! ui.post([Msg::Finished]);
//! assert_eq!(ui.host().notifications()[0].title, "Backup finished");
//! ui.send_notification_event(0, NotificationEvent::clicked());
//! ```
//!
//! | System | Notification | A click comes back |
//! |---|---|---|
//! | Windows | yes, while the application runs | yes, for a minute |
//! | Linux | if the desktop has a notification server | if the server can do it |
//! | macOS, web, Android, iOS, headless | no: [`NotificationError::Unsupported`] | no |
//!
//! How the text is shown, and what "sent" does not promise, is at
//! [`engine::platform::notification`](crate::engine::platform::notification).
//!
//! Real notifications were not part of the tests of this module.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crate::engine::scheduler::Proxy;
use crate::host::UiHost;

#[doc(inline)]
pub use crate::engine::platform::notification::{
    Notification, NotificationError, NotificationEvent,
};
#[doc(inline)]
pub use crate::host::NotifierHandle;

type Inbox = Mutex<VecDeque<(String, NotificationEvent)>>;

fn lock(inbox: &Inbox) -> MutexGuard<'_, VecDeque<(String, NotificationEvent)>> {
    inbox.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Đầu gửi của một thông báo, sống trên luồng thông báo. `UiApp` không còn thì không đánh thức ai.
#[derive(Clone)]
struct Sender {
    inbox: Weak<Inbox>,
    proxy: Option<Proxy>,
    key: String,
}

impl Sender {
    fn send(&self, event: NotificationEvent) {
        let Some(inbox) = self.inbox.upgrade() else {
            return;
        };
        lock(&inbox).push_back((self.key.clone(), event));
        if let Some(proxy) = &self.proxy {
            // Lỗi: vòng lặp đã đóng, app đang thoát.
            let _ = proxy.wake();
        }
    }
}

/// Thông báo của một `UiApp`.
#[derive(Default)]
pub(crate) struct NotificationState {
    /// Mở ở thông báo đầu tiên.
    handle: Option<Box<dyn NotifierHandle>>,
    inbox: Arc<Inbox>,
}

impl NotificationState {
    /// Gửi, hoặc để lại `Failed`: mỗi lần gọi có đúng một trong hai câu trả lời.
    pub(crate) fn send(&mut self, key: String, notification: Notification, host: &mut dyn UiHost) {
        let sender = Sender {
            inbox: Arc::downgrade(&self.inbox),
            proxy: host.proxy(),
            key,
        };
        let handle = match &self.handle {
            Some(handle) => handle,
            None => match host.open_notifier() {
                Ok(handle) => self.handle.insert(handle),
                Err(error) => return sender.send(NotificationEvent::failed(error)),
            },
        };
        let for_events = sender.clone();
        let sent = handle.send(notification, Box::new(move |event| for_events.send(event)));
        if let Err(error) = sent {
            if error == NotificationError::Closed {
                // Thông báo kế tiếp mở cái mới.
                self.handle = None;
            }
            sender.send(NotificationEvent::failed(error));
        }
    }

    /// Những gì đã tới, cũ nhất trước. Lấy một lượt: cái tới trong lúc app xử lý chờ lần sau, nên app gửi lại mãi cũng không giữ luồng.
    pub(crate) fn take(&mut self) -> VecDeque<(String, NotificationEvent)> {
        std::mem::take(&mut *lock(&self.inbox))
    }

    pub(crate) fn has_events(&self) -> bool {
        !lock(&self.inbox).is_empty()
    }
}
