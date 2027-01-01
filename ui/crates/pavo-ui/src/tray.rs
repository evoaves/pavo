//! **Experimental.** An icon in the system tray, described by [`Ui::tray`](crate::runtime::Ui::tray). Needs the Cargo feature
//! `tray`, which is off by default.
//!
//! The icon follows the state of the application like the view does, and a click is a message like any other. With the icon there,
//! [`UiCx::hide_to_tray`](crate::app::UiCx::hide_to_tray) takes the window off the screen while the application goes on:
//!
//! ```
//! use pavo_ui::app::UiCx;
//! use pavo_ui::components::Element;
//! use pavo_ui::engine::graphics::image::DecodedImage;
//! use pavo_ui::engine::platform::{PlatformEvent, WindowCommand};
//! use pavo_ui::runtime::{EventFlow, Ui};
//! use pavo_ui::tray::{TrayIcon, TrayMenu};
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
//!             Msg::Quit => cx.exit(),
//!         }
//!     }
//!
//!     fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
//!         // Closing hides the window, or closes it where there is no icon to come back with.
//!         if *event == PlatformEvent::CloseRequested && cx.hide_to_tray() {
//!             return EventFlow::Handled;
//!         }
//!         EventFlow::Continue
//!     }
//!
//!     fn tray(&self) -> Option<TrayIcon<Msg>> {
//!         let menu = TrayMenu::new()
//!             .item("open", "Open", Msg::Open)
//!             .check_item("mute", "Mute", self.muted, Msg::Mute)
//!             .separator()
//!             .item("quit", "Quit", Msg::Quit);
//!         Some(TrayIcon::new("org.example.Player", self.icon.clone()).tooltip("Player").menu(menu))
//!     }
//!
//!     fn view(&self) -> Element<Msg> {
//!         Element::label("Player")
//!     }
//! }
//! ```
//!
//! # The window always has a way back
//!
//! The window can only be hidden while the desktop shows the icon ([`TrayStatus::Shown`]), and it opens by itself when the icon goes
//! away or the application no longer describes it.
//!
//! | System | Icon | Hiding the window |
//! |---|---|---|
//! | Windows | yes | yes |
//! | Linux with X11 | if the desktop has a tray (StatusNotifierItem; GNOME needs an extension) | yes, while the icon is shown |
//! | Linux with Wayland | the same | no: the protocol cannot hide a window |
//! | macOS, web, Android, iOS, headless | no: [`TrayError::Unsupported`] | no |
//!
//! One gap is left: when Explorer ends on Windows and nothing changes the icon, the system tells nobody. A hidden window then stays
//! hidden until Explorer runs again and the icon is back.
//!
//! - **Put an "Open" item in the menu.** Some Linux desktops open the menu on a left click instead of sending the click.
//! - An application that sets [`TrayIcon::on_activate`] opens the window itself, with
//!   [`WindowCommand::Raise`](crate::engine::platform::WindowCommand::Raise).
//! - While there is an icon, [`PlatformEvent::Woken`](crate::engine::platform::PlatformEvent::Woken) also comes for the events of the
//!   tray, without a wake of the application.
//!
//! The windows and icons of real desktops were not part of the tests of this module.

use std::collections::VecDeque;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crate::callback::Callback;
use crate::engine::graphics::image::DecodedImage;
use crate::engine::platform::tray::{self as engine_tray, TrayConfig, TrayEvent};
use crate::engine::scheduler::Proxy;
use crate::host::UiHost;

#[doc(inline)]
pub use crate::engine::platform::tray::TrayError;
#[doc(inline)]
pub use crate::host::TrayHandle;

/// Experimental: The icon that [`Ui::tray`](crate::runtime::Ui::tray) describes.
pub struct TrayIcon<Msg> {
    id: String,
    icon: DecodedImage,
    tooltip: String,
    menu: TrayMenu<Msg>,
    on_activate: Option<Msg>,
    on_status: Option<Callback<TrayStatus, Msg>>,
}

impl<Msg> TrayIcon<Msg> {
    /// Experimental: An icon without a tooltip or a menu. A click opens the window.
    ///
    /// `id` names the application, by the rules of
    /// [`WindowConfig::with_app_id`](crate::engine::platform::WindowConfig::with_app_id). Another id is another icon: the old one is
    /// removed. `icon` follows the rules of [`WindowConfig::with_icon`](crate::engine::platform::WindowConfig::with_icon); give it 32
    /// pixels or more. Keep the image in the state and clone it here, which copies no pixels.
    pub fn new(id: impl Into<String>, icon: DecodedImage) -> Self {
        Self {
            id: id.into(),
            icon,
            tooltip: String::new(),
            menu: TrayMenu::new(),
            on_activate: None,
            on_status: None,
        }
    }

    /// Experimental: The text shown when the pointer rests on the icon. Windows shows at most 127 UTF-16 units of it.
    #[must_use]
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = text.into();
        self
    }

    /// Experimental: The menu of the icon.
    #[must_use]
    pub fn menu(mut self, menu: TrayMenu<Msg>) -> Self {
        self.menu = menu;
        self
    }

    /// Experimental: Sends `msg` when the user clicks the icon, **instead of opening the window**.
    #[must_use]
    pub fn on_activate(mut self, msg: Msg) -> Self {
        self.on_activate = Some(msg);
        self
    }

    /// Experimental: Sends the message that `f` makes each time the [`TrayStatus`] changes, except for
    /// [`TrayStatus::Waiting`]. For an application that shows whether it can hide.
    #[must_use]
    pub fn on_status(mut self, f: impl Fn(TrayStatus) -> Msg + Send + Sync + 'static) -> Self {
        self.on_status = Some(Callback::new(f));
        self
    }
}

impl<Msg> fmt::Debug for TrayIcon<Msg> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TrayIcon")
            .field("id", &self.id)
            .field("tooltip", &self.tooltip)
            .field("menu", &self.menu)
            .finish_non_exhaustive()
    }
}

/// Experimental: The menu of a [`TrayIcon`]: a list of items, without submenus.
///
/// Each key must be unique in the menu and not empty. It names the item while the menu changes: a click that is on its way when the
/// menu changes still reaches the item with its key, or nothing if that item is gone.
pub struct TrayMenu<Msg> {
    shown: engine_tray::TrayMenu,
    items: Vec<(String, Msg)>,
}

impl<Msg> TrayMenu<Msg> {
    /// Experimental: An empty menu.
    pub fn new() -> Self {
        Self {
            shown: engine_tray::TrayMenu::new(),
            items: Vec::new(),
        }
    }

    /// Experimental: Adds an item that sends `msg`.
    #[must_use]
    pub fn item(mut self, key: impl Into<String>, label: impl Into<String>, msg: Msg) -> Self {
        let key = key.into();
        self.shown = self.shown.item(key.clone(), label);
        self.items.push((key, msg));
        self
    }

    /// Experimental: Adds an item with a check mark, shown when `checked` is `true`. Choosing it only sends `msg`: the mark changes
    /// when the application describes it so.
    #[must_use]
    pub fn check_item(
        mut self,
        key: impl Into<String>,
        label: impl Into<String>,
        checked: bool,
        msg: Msg,
    ) -> Self {
        let key = key.into();
        self.shown = self.shown.check_item(key.clone(), label, checked);
        self.items.push((key, msg));
        self
    }

    /// Experimental: Adds an item that is shown but cannot be chosen, e.g. a status line.
    #[must_use]
    pub fn disabled_item(mut self, label: impl Into<String>) -> Self {
        self.shown = self.shown.disabled_item(label);
        self
    }

    /// Experimental: Adds a line between two groups of items.
    #[must_use]
    pub fn separator(mut self) -> Self {
        self.shown = self.shown.separator();
        self
    }
}

impl<Msg> Default for TrayMenu<Msg> {
    fn default() -> Self {
        Self::new()
    }
}

impl<Msg> fmt::Debug for TrayMenu<Msg> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.shown.fmt(f)
    }
}

/// Experimental: Whether the user can see the icon.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrayStatus {
    /// The desktop has not answered yet.
    Waiting,
    /// The desktop shows the icon. Windows may keep it behind the arrow of the notification area.
    Shown,
    /// The desktop does not show the icon: it has no tray, or the tray went away. The icon comes back by itself when the tray does.
    Missing,
    /// There is no icon, and no new attempt until [`Ui::tray`](crate::runtime::Ui::tray) returns `None` or another id.
    Failed(TrayError),
}

/// Phần của khay mà `UiCx` đọc và ghi: không phụ thuộc kiểu thông điệp.
#[derive(Debug, Default)]
pub(crate) struct TrayLink {
    /// `None`: app không mô tả icon nào.
    pub(crate) status: Option<TrayStatus>,
    /// Cửa sổ đang ẩn theo lệnh gần nhất đã gửi cho host.
    pub(crate) hidden: bool,
}

impl TrayLink {
    pub(crate) fn is_shown(&self) -> bool {
        self.status == Some(TrayStatus::Shown)
    }
}

/// Khay của một `UiApp`: icon đang mở, và trạng thái của nó cho `UiCx`.
pub(crate) struct TrayState<Msg> {
    pub(crate) link: TrayLink,
    /// Trạng thái app có thể đã đổi từ lần hỏi [`Ui::tray`](crate::runtime::Ui::tray) gần nhất.
    pub(crate) stale: bool,
    opened: Option<Opened<Msg>>,
}

/// Icon mà app mô tả, kể cả khi mở không được: cùng id thì không thử lại.
struct Opened<Msg> {
    /// Đứng trước `handle` để thả trước: tin `Ended` của icon đang gỡ không còn chỗ nhận, nên không đánh thức app.
    inbox: Arc<Mutex<VecDeque<Note>>>,
    /// `None`: không mở được, hoặc khay đã dừng.
    handle: Option<Box<dyn TrayHandle>>,
    /// Mô tả đã gửi gần nhất, kể cả phần bị từ chối: phần sai không gửi lại mỗi sự kiện.
    sent: TrayConfig,
    icon_error: Option<TrayError>,
    menu_error: Option<TrayError>,
    /// Các mục của menu người dùng đang thấy (menu tốt gần nhất).
    items: Vec<(String, Msg)>,
    on_activate: Option<Msg>,
    on_status: Option<Callback<TrayStatus, Msg>>,
}

/// Việc mà luồng của khay để lại cho `UiApp`.
enum Note {
    Event(TrayEvent),
    /// Khay thả hàm nhận sự kiện: không còn sự kiện nào nữa, kể cả khi luồng của nó hỏng mà không báo `Stopped`.
    Ended,
}

/// Đầu gửi, sống trên luồng của khay. Icon đã bị thay thì không còn ai nhận và không đánh thức app.
struct Sender {
    inbox: Weak<Mutex<VecDeque<Note>>>,
    proxy: Option<Proxy>,
}

impl Sender {
    fn send(&self, note: Note) {
        let Some(inbox) = self.inbox.upgrade() else {
            return;
        };
        lock(&inbox).push_back(note);
        if let Some(proxy) = &self.proxy {
            // Lỗi: vòng lặp đã đóng, app đang thoát.
            let _ = proxy.wake();
        }
    }
}

impl Drop for Sender {
    fn drop(&mut self) {
        self.send(Note::Ended);
    }
}

fn lock(inbox: &Mutex<VecDeque<Note>>) -> MutexGuard<'_, VecDeque<Note>> {
    inbox.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Việc `UiApp` phải làm cho một sự kiện của khay.
pub(crate) enum TrayAction<Msg> {
    Send(Msg),
    /// Bấm vào icon mà app không có `on_activate`.
    OpenWindow,
}

impl<Msg> TrayState<Msg> {
    pub(crate) fn new() -> Self {
        Self {
            link: TrayLink::default(),
            stale: true,
            opened: None,
        }
    }

    /// Gỡ icon. `link.hidden` giữ nguyên: `UiApp` mở lại cửa sổ.
    pub(crate) fn close(&mut self) {
        self.opened = None;
        self.link.status = None;
    }

    pub(crate) fn error(&self) -> Option<&TrayError> {
        if let Some(TrayStatus::Failed(error)) = &self.link.status {
            return Some(error);
        }
        let opened = self.opened.as_ref()?;
        opened.icon_error.as_ref().or(opened.menu_error.as_ref())
    }
}

impl<Msg: Clone> TrayState<Msg> {
    /// Đưa icon về đúng mô tả `wanted`; chỉ gửi phần khác. Trả thông điệp `on_status` nếu trạng thái đổi.
    pub(crate) fn apply(
        &mut self,
        wanted: Option<TrayIcon<Msg>>,
        host: &mut dyn UiHost,
    ) -> Option<Msg> {
        let Some(wanted) = wanted else {
            self.close();
            return None;
        };
        match &mut self.opened {
            Some(opened) if opened.sent.id == wanted.id => {
                let closed = opened.update(wanted);
                if closed {
                    let error = opened.stop_reason();
                    return self.set_status(TrayStatus::Failed(error));
                }
                None
            }
            _ => self.open(wanted, host),
        }
    }

    fn open(&mut self, wanted: TrayIcon<Msg>, host: &mut dyn UiHost) -> Option<Msg> {
        // Gỡ icon cũ trước, để không có lúc nào hai icon cùng hiện.
        self.close();
        let inbox = Arc::new(Mutex::new(VecDeque::new()));
        let sender = Sender {
            inbox: Arc::downgrade(&inbox),
            proxy: host.proxy(),
        };
        let sent = TrayConfig::new(wanted.id, wanted.icon)
            .with_tooltip(wanted.tooltip)
            .with_menu(wanted.menu.shown)
            .with_icon_events(true);
        let result = host.open_tray(
            sent.clone(),
            Box::new(move |event| sender.send(Note::Event(event))),
        );
        let (handle, error) = match result {
            Ok(handle) => (Some(handle), None),
            Err(error) => (None, Some(error)),
        };
        self.opened = Some(Opened {
            handle,
            inbox,
            sent,
            icon_error: None,
            menu_error: None,
            items: wanted.menu.items,
            on_activate: wanted.on_activate,
            on_status: wanted.on_status,
        });
        self.link.status = Some(TrayStatus::Waiting);
        error.and_then(|error| self.set_status(TrayStatus::Failed(error)))
    }

    fn set_status(&mut self, status: TrayStatus) -> Option<Msg> {
        if self.link.status.as_ref() == Some(&status) {
            return None;
        }
        self.link.status = Some(status.clone());
        let on_status = self.opened.as_ref()?.on_status.as_ref()?;
        Some(on_status.call(status))
    }

    /// Có việc của khay đang chờ hay không, và việc kế tiếp nếu nó cần `UiApp`. `None`: hết việc.
    pub(crate) fn next_action(&mut self) -> Option<TrayAction<Msg>> {
        loop {
            let opened = self.opened.as_mut()?;
            // Khoá thả ngay ở cuối câu lệnh này.
            let note = lock(&opened.inbox).pop_front()?;
            // Đã dừng: phần còn lại trong hộp (nhất là `Ended`) không nói gì mới.
            opened.handle.as_ref()?;
            let message = match note {
                Note::Event(TrayEvent::Activated { .. }) => {
                    return Some(match &opened.on_activate {
                        Some(msg) => TrayAction::Send(msg.clone()),
                        None => TrayAction::OpenWindow,
                    });
                }
                Note::Event(TrayEvent::MenuItem { id, .. }) => opened
                    .items
                    .iter()
                    .find(|(key, _)| *key == id)
                    .map(|(_, msg)| msg.clone()),
                Note::Event(TrayEvent::IconChanged { shown, .. }) => self.set_status(if shown {
                    TrayStatus::Shown
                } else {
                    TrayStatus::Missing
                }),
                Note::Event(TrayEvent::Stopped { error, .. }) => {
                    opened.handle = None;
                    self.set_status(TrayStatus::Failed(error))
                }
                Note::Ended => {
                    opened.handle = None;
                    self.set_status(TrayStatus::Failed(TrayError::Closed))
                }
                Note::Event(_) => None,
            };
            if let Some(message) = message {
                return Some(TrayAction::Send(message));
            }
        }
    }
}

impl<Msg> Opened<Msg> {
    /// Gửi phần khác với `sent`. `true`: khay đã đóng.
    fn update(&mut self, wanted: TrayIcon<Msg>) -> bool {
        self.on_activate = wanted.on_activate;
        self.on_status = wanted.on_status;
        let Some(handle) = &self.handle else {
            return false;
        };
        if self.sent.tooltip != wanted.tooltip {
            self.sent.tooltip.clone_from(&wanted.tooltip);
            // Chú thích không có luật nào để sai; lỗi duy nhất là khay đã đóng.
            if handle.set_tooltip(wanted.tooltip).is_err() {
                return true;
            }
        }
        if self.sent.icon != wanted.icon {
            self.sent.icon = wanted.icon.clone();
            self.icon_error = handle.set_icon(wanted.icon).err();
        }
        if self.sent.menu != wanted.menu.shown {
            self.sent.menu = wanted.menu.shown.clone();
            self.menu_error = handle.set_menu(wanted.menu.shown).err();
        }
        // Nhãn không đổi thì thông điệp vẫn có thể đổi. Menu bị từ chối thì người dùng còn thấy menu cũ.
        if self.menu_error.is_none() {
            self.items = wanted.menu.items;
        }
        let closed = Some(TrayError::Closed);
        self.icon_error == closed || self.menu_error == closed
    }

    /// Vì sao khay đóng: `Stopped` có thể đang chờ trong hộp.
    fn stop_reason(&mut self) -> TrayError {
        self.handle = None;
        self.icon_error = None;
        self.menu_error = None;
        lock(&self.inbox)
            .drain(..)
            .find_map(|note| match note {
                Note::Event(TrayEvent::Stopped { error, .. }) => Some(error),
                _ => None,
            })
            .unwrap_or(TrayError::Closed)
    }
}
