//! **Experimental.** An icon in the system tray, with a tooltip and a small menu. Needs the `tray` feature.
//!
//! [`Tray`] works with or without a window: it has a thread of its own and does not use [`run`](super::run). It creates no event
//! loop, no GPU device and loads no fonts, so it suits a background process.
//!
//! | System | Tray |
//! |---|---|
//! | Windows 10 version 1607 or later | The notification area |
//! | Linux | StatusNotifierItem over D-Bus. KDE Plasma has it; GNOME needs the AppIndicator extension |
//! | macOS, web, Android, iOS | [`TrayError::Unsupported`] |
//!
//! Tried by hand on Windows only, and not in every situation: `docs/CHECK-TRAY.md` lists what is left. On Linux it has only run
//! against a simulated desktop.
//!
//! # A background process
//!
//! ```no_run
//! use pavo_engine::graphics::image::DecodedImage;
//! use pavo_engine::platform::tray::{Tray, TrayConfig, TrayEvent, TrayMenu};
//!
//! # fn open_window() {}
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let icon = DecodedImage::from_rgba8(32, 32, [0x2f, 0x6f, 0xed, 0xff].repeat(32 * 32))?;
//!     let menu = TrayMenu::new().item("open", "Open").separator().item("quit", "Quit");
//!     let config = TrayConfig::new("org.example.App", icon).with_tooltip("Running").with_menu(menu);
//!     let (send, events) = std::sync::mpsc::channel();
//!     let tray = Tray::new(config, move |event| {
//!         let _ = send.send(event);
//!     })?;
//!     for event in events {
//!         match event {
//!             TrayEvent::Activated { .. } => open_window(),
//!             TrayEvent::MenuItem { id, .. } if id == "open" => open_window(),
//!             TrayEvent::MenuItem { id, .. } if id == "quit" => break,
//!             _ => {}
//!         }
//!     }
//!     drop(tray);
//!     Ok(())
//! }
//! ```
//!
//! # Together with a window
//!
//! Send the event into a channel, call [`Proxy::wake`](crate::scheduler::Proxy::wake), and read the channel on
//! [`PlatformEvent::Woken`](super::PlatformEvent::Woken).
//!
//! To keep running without a window on the screen, send [`WindowCommand::Hide`](super::WindowCommand::Hide) and, when the user clicks
//! the icon, [`WindowCommand::Raise`](super::WindowCommand::Raise). **Hide the window only while the icon is there**, or the user has
//! no way back: ask for [`TrayEvent::IconChanged`] with [`TrayConfig::with_icon_events`], and raise the window when the icon goes away
//! or the tray stops. `pavo-ui` does all of this. Where the window cannot be hidden
//! ([`Context::can_hide_window`](super::Context::can_hide_window), Wayland for one), minimize it.
//!
//! A process can open its window only once: [`run`](super::run) returns when the application exits and cannot be called again. To
//! keep an icon after that, let a background process hold the icon and start the user interface as another process.
//!
//! # Notes
//!
//! - **Always put an "Open" item in the menu.** Some Linux desktops open the menu on a left click instead of sending
//!   [`TrayEvent::Activated`].
//! - **The tray may be missing on Linux.** Do not make it the only way back into the application: see
//!   [`TrayEvent::AvailabilityChanged`].
//! - If the D-Bus session bus goes away on Linux, the tray connects again once. If it cannot, or if it loses the connection again within
//!   ten seconds, it sends [`TrayEvent::Stopped`]. A bus that hangs without closing the connection is not noticed.
//! - A process that is killed can leave its icon behind on Windows until the pointer moves over it.
//! - On Windows the thread of the tray is per-monitor DPI aware, so the menu is sharp at every display scale even if the process says
//!   nothing about DPI. The callback of [`Tray::new`] runs in that mode too. The rest of the process is not changed.
//! - On Windows the icon waits when Explorer is not running, and comes back by itself when Explorer does. If Explorer is too busy to
//!   take the icon or a change to it, the engine tries again by itself after 1, 2, 4... seconds, at most 30 seconds apart, until it
//!   succeeds. Only [`TrayEvent::IconChanged`] tells the application.

#[cfg(target_os = "linux")]
mod linux;
mod rules;
#[cfg(test)]
mod tests;
#[cfg(not(any(windows, target_os = "linux")))]
mod unsupported;
#[cfg(windows)]
mod windows;
mod worker;

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

#[cfg(target_os = "linux")]
use self::linux::SystemBackend;
#[cfg(all(feature = "notifications", target_os = "linux"))]
pub(super) use self::linux::notification::Link as NotificationLink;
#[cfg(all(feature = "notifications", not(any(windows, target_os = "linux"))))]
pub(super) use self::unsupported::NotificationLink;
#[cfg(not(any(windows, target_os = "linux")))]
use self::unsupported::SystemBackend;
#[cfg(windows)]
use self::windows::SystemBackend;
#[cfg(all(feature = "notifications", windows))]
pub(super) use self::windows::notification::Link as NotificationLink;
use self::worker::{Backend, Desired, Shared, Sink};
use crate::graphics::image::DecodedImage;
use crate::runtime::event::{app_id_problem, icon_problem};

/// **Experimental.** What to show in the tray.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TrayConfig {
    /// Names the application, by the rules of [`WindowConfig::with_app_id`](super::WindowConfig::with_app_id).
    pub id: String,
    /// The icon, by the rules of [`WindowConfig::with_icon`](super::WindowConfig::with_icon). Give it 32 pixels or more: the system
    /// scales it down, and a smaller one looks blurred on a display with a high scale.
    pub icon: DecodedImage,
    /// Text shown when the pointer rests on the icon. Empty by default.
    pub tooltip: String,
    /// The menu of the icon. Empty by default.
    pub menu: TrayMenu,
    /// Send [`TrayEvent::IconChanged`] instead of [`TrayEvent::AvailabilityChanged`]. `false` by default.
    pub icon_events: bool,
}

impl TrayConfig {
    /// A tray icon without a tooltip or a menu.
    pub fn new(id: impl Into<String>, icon: DecodedImage) -> Self {
        Self {
            id: id.into(),
            icon,
            tooltip: String::new(),
            menu: TrayMenu::new(),
            icon_events: false,
        }
    }

    /// Sets the tooltip. See [`Tray::set_tooltip`].
    #[must_use]
    pub fn with_tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = text.into();
        self
    }

    /// Sets the menu.
    #[must_use]
    pub fn with_menu(mut self, menu: TrayMenu) -> Self {
        self.menu = menu;
        self
    }

    /// Asks for [`TrayEvent::IconChanged`], on every system, instead of [`TrayEvent::AvailabilityChanged`]: for an application that
    /// has to know for certain that the icon is there, for example before it hides its window.
    #[must_use]
    pub fn with_icon_events(mut self, on: bool) -> Self {
        self.icon_events = on;
        self
    }

    /// Checks the id, the icon and the menu by the rules of [`Tray::new`], without showing anything.
    ///
    /// # Errors
    ///
    /// [`TrayError::InvalidConfig`] if one of them breaks a rule.
    pub fn validate(&self) -> Result<(), TrayError> {
        if let Some(problem) = app_id_problem(&self.id) {
            return Err(TrayError::InvalidConfig(problem));
        }
        check_icon(&self.icon)?;
        self.menu.check()
    }
}

fn check_icon(icon: &DecodedImage) -> Result<(), TrayError> {
    icon_problem(icon).map_or(Ok(()), |problem| {
        Err(TrayError::InvalidConfig(format!("tray {problem}")))
    })
}

/// Một dòng của [`TrayMenu`].
#[derive(Debug, Clone, PartialEq, Eq)]
enum Item {
    Action {
        id: String,
        label: String,
    },
    Check {
        id: String,
        label: String,
        checked: bool,
    },
    Disabled {
        label: String,
    },
    Separator,
}

/// **Experimental.** The menu of a tray icon: a list of items, without submenus.
///
/// Labels are plain text: `&` and `_` are shown as they are, and a control character becomes a space. Each id must be unique in the
/// menu and not empty; [`Tray::new`] and [`Tray::set_menu`] return [`TrayError::InvalidConfig`] otherwise.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayMenu {
    items: Vec<Item>,
}

impl TrayMenu {
    /// An empty menu.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds an item.
    #[must_use]
    pub fn item(mut self, id: impl Into<String>, label: impl Into<String>) -> Self {
        self.items.push(Item::Action {
            id: id.into(),
            label: label.into(),
        });
        self
    }

    /// Adds an item with a check mark. The mark belongs to the application: choosing the item only sends
    /// [`TrayEvent::MenuItem`]. To change the mark, call [`Tray::set_menu`] with the new menu.
    #[must_use]
    pub fn check_item(
        mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        checked: bool,
    ) -> Self {
        self.items.push(Item::Check {
            id: id.into(),
            label: label.into(),
            checked,
        });
        self
    }

    /// Adds an item that is shown but cannot be chosen, e.g. a status line.
    #[must_use]
    pub fn disabled_item(mut self, label: impl Into<String>) -> Self {
        self.items.push(Item::Disabled {
            label: label.into(),
        });
        self
    }

    /// Adds a line between two groups of items.
    #[must_use]
    pub fn separator(mut self) -> Self {
        self.items.push(Item::Separator);
        self
    }

    fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    fn has_check_item(&self, wanted: &str) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, Item::Check { id, .. } if id == wanted))
    }

    fn check(&self) -> Result<(), TrayError> {
        let mut seen = BTreeSet::new();
        for item in &self.items {
            let (Item::Action { id, .. } | Item::Check { id, .. }) = item else {
                continue;
            };
            if id.is_empty() {
                let problem = "a tray menu item has an empty id".into();
                return Err(TrayError::InvalidConfig(problem));
            }
            if !seen.insert(id) {
                let problem = format!("two tray menu items have the id {id:?}");
                return Err(TrayError::InvalidConfig(problem));
            }
        }
        Ok(())
    }
}

/// **Experimental.** What the user or the desktop did.
///
/// `activation_token` is only ever set on Linux. Wayland needs it to bring a window to the front: put it into the environment
/// variable `XDG_ACTIVATION_TOKEN` of the process that opens the window. The windows of this engine do not read that variable yet.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrayEvent {
    /// The user asked to open the application: a left click on Windows (a double click counts once), the primary action of the
    /// desktop on Linux.
    #[non_exhaustive]
    Activated {
        /// Lets another process bring its window to the front (Wayland).
        activation_token: Option<String>,
    },
    /// The user chose an item of the menu.
    #[non_exhaustive]
    MenuItem {
        /// The id given to [`TrayMenu::item`] or [`TrayMenu::check_item`].
        id: String,
        /// Lets another process bring its window to the front (Wayland).
        activation_token: Option<String>,
    },
    /// Whether the desktop can show the icon. Linux only, sent when it changes; until then assume that it can.
    ///
    /// `false` can come right after [`Tray::new`] (a desktop without a tray) and later (the tray restarts). The icon comes back by
    /// itself when the tray does.
    #[non_exhaustive]
    AvailabilityChanged {
        /// `true` if the desktop shows the icon.
        available: bool,
    },
    /// Whether the desktop shows the icon right now. Only sent with [`TrayConfig::with_icon_events`], on every system: once as soon as
    /// it is known, then when it changes. Until the first one the icon may be missing.
    ///
    /// `false` means that the user cannot find the icon: the desktop has no tray (Linux), the tray went away, the D-Bus connection was
    /// lost and is being made again, or Explorer has refused the icon for about three seconds (Windows). It comes back by itself when
    /// it can, with `true`. When Explorer ends and nothing changes the icon in the meantime, no event comes.
    #[non_exhaustive]
    IconChanged {
        /// `true` if the desktop shows the icon.
        shown: bool,
    },
    /// The tray has stopped by itself: the system refused an update and then a new icon, the hidden window of the tray was destroyed
    /// (Windows), or the D-Bus connection was lost (Linux). This is the last event; the `set_*` methods return [`TrayError::Closed`]
    /// from here on. To try again, drop this tray and create a new one.
    ///
    /// Not every loss is noticed: see the notes of the [module](self).
    #[non_exhaustive]
    Stopped {
        /// Why there could be no new icon.
        error: TrayError,
    },
}

/// The variants cannot be built outside this crate. These functions build them for a test, or for a stand-in of the tray.
impl TrayEvent {
    /// Builds an [`Activated`](Self::Activated) without a token.
    pub fn activated() -> Self {
        Self::Activated {
            activation_token: None,
        }
    }

    /// Builds a [`MenuItem`](Self::MenuItem) without a token.
    pub fn menu_item(id: impl Into<String>) -> Self {
        Self::MenuItem {
            id: id.into(),
            activation_token: None,
        }
    }

    /// Builds an [`IconChanged`](Self::IconChanged).
    pub fn icon_changed(shown: bool) -> Self {
        Self::IconChanged { shown }
    }

    /// Builds a [`Stopped`](Self::Stopped).
    pub fn stopped(error: TrayError) -> Self {
        Self::Stopped { error }
    }
}

/// **Experimental.** Why a tray call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum TrayError {
    /// The id, the icon or the menu breaks a rule.
    InvalidConfig(String),
    /// The engine has no tray for this system.
    Unsupported,
    /// The system refused, e.g. Linux without a D-Bus session. A desktop that merely lacks a tray is not an error: see
    /// [`TrayEvent::AvailabilityChanged`].
    Unavailable(String),
    /// The tray has stopped: its thread or its callback panicked, or it sent [`TrayEvent::Stopped`].
    Closed,
}

impl fmt::Display for TrayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(problem) => f.write_str(problem),
            Self::Unsupported => f.write_str("the system tray is not supported on this system"),
            Self::Unavailable(reason) => write!(f, "the system tray is unavailable: {reason}"),
            Self::Closed => f.write_str("the tray icon has stopped"),
        }
    }
}

impl std::error::Error for TrayError {}

/// **Experimental.** An icon in the system tray. See the [module documentation](self).
///
/// Dropping it removes the icon and waits for its thread, for at most one second: a menu that is open on Windows keeps the icon until
/// it closes. The `set_*` methods return at once and the thread applies the change; when several changes come close together, only
/// the last one is shown.
pub struct Tray {
    shared: Arc<Shared>,
}

impl Tray {
    /// Shows an icon and calls `on_event` for each [`TrayEvent`].
    ///
    /// `on_event` runs on the thread of the tray, one event at a time. Return from it quickly: send the event into a channel and
    /// leave the work to another thread. It may call the methods of this tray and drop it. If it panics, the icon is removed and the
    /// rest of the process goes on; in an application built with `panic = "abort"` the whole process ends.
    ///
    /// # Errors
    ///
    /// [`TrayError::InvalidConfig`] on every system if the config breaks a rule, [`TrayError::Unsupported`] or
    /// [`TrayError::Unavailable`] if there can be no icon. On Windows it is not an error if Explorer is not running or is busy: the
    /// engine tries again until the icon appears.
    pub fn new(
        config: TrayConfig,
        on_event: impl FnMut(TrayEvent) + Send + 'static,
    ) -> Result<Self, TrayError> {
        if cfg!(not(any(windows, target_os = "linux"))) {
            config.validate()?;
            return Err(TrayError::Unsupported);
        }
        Self::with_backend(config, on_event, SystemBackend::create)
    }

    fn with_backend<B: Backend + 'static>(
        config: TrayConfig,
        on_event: impl FnMut(TrayEvent) + Send + 'static,
        create: impl Fn(&Desired, Sink) -> Result<B, TrayError> + Send + 'static,
    ) -> Result<Self, TrayError> {
        config.validate()?;
        let desired = Desired {
            id: config.id,
            icon: config.icon,
            tooltip: rules::without_nul(config.tooltip),
            menu: config.menu,
        };
        worker::spawn(desired, config.icon_events, on_event, create).map(|shared| Self { shared })
    }

    /// Changes the tooltip. Plain text; Windows shows at most 127 UTF-16 units of it.
    ///
    /// # Errors
    ///
    /// [`TrayError::Closed`] if the tray has stopped.
    pub fn set_tooltip(&self, text: impl Into<String>) -> Result<(), TrayError> {
        let text = rules::without_nul(text.into());
        self.shared.update(|desired, changes| {
            desired.tooltip = text;
            changes.tooltip = true;
        })
    }

    /// Changes the icon, by the rules of [`TrayConfig::icon`].
    ///
    /// # Errors
    ///
    /// [`TrayError::InvalidConfig`] if the icon breaks a rule, [`TrayError::Closed`] if the tray has stopped.
    pub fn set_icon(&self, icon: DecodedImage) -> Result<(), TrayError> {
        check_icon(&icon)?;
        self.shared.update(|desired, changes| {
            desired.icon = icon;
            changes.icon = true;
        })
    }

    /// Replaces the menu. On Windows a menu that is open stays as it is until it closes.
    ///
    /// # Errors
    ///
    /// [`TrayError::InvalidConfig`] if the menu breaks a rule, [`TrayError::Closed`] if the tray has stopped.
    pub fn set_menu(&self, menu: TrayMenu) -> Result<(), TrayError> {
        menu.check()?;
        self.shared.update(|desired, changes| {
            desired.menu = menu;
            changes.menu = true;
        })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.shared.close();
    }
}
