//! The window frame, the window commands sent by the application (self-drawn title bar) and the system theme. Knows
//! nothing about `winit`.

use crate::geometry::Point;

/// Who draws the frame (title bar, border) of the window. **Experimental.**
///
/// `#[non_exhaustive]`: outside the crate, a `match` needs a `_` arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum WindowFrame {
    /// The operating system draws the title bar and the border.
    #[default]
    System,
    /// The application draws the title bar in the client area and controls the window with
    /// [`Context::window_command`](crate::platform::Context::window_command).
    ///
    /// - Windows: no title bar, the shadow and rounded corners stay; the operating system draws a 1 px line at the top
    ///   edge.
    /// - Linux: no title bar, no shadow, no rounded corners.
    /// - macOS: the operating system still draws the close, minimize and maximize buttons at the top left, over the
    ///   content; the application does not draw its own buttons and leaves room for these. Not checked on a real
    ///   machine.
    /// - Web: no effect.
    ///
    /// On Windows and Linux, the engine handles resizing: a 4 dp band along the edges (except while maximized or while
    /// the application holds a mouse button) does not give the mouse to the application. When the pointer enters the
    /// band, the application gets `PointerLeft`. Do not put things to click in the band; a scrollbar at the edge has to
    /// leave a 4 dp margin. A window that cannot be resized
    /// ([`WindowConfig::with_resizable`](crate::platform::WindowConfig::with_resizable)) has no such band.
    Custom,
}

/// Material that Windows 11 draws behind the window, asked for with
/// [`WindowConfig::with_material`](crate::platform::WindowConfig::with_material). **Experimental.**
///
/// `#[non_exhaustive]`: outside this crate a `match` needs a `_` arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum WindowMaterial {
    /// A faint tint of the desktop wallpaper, for the background of a main window.
    Mica,
    /// Frosted glass that shows what is behind the window, for windows that stay open for a short time. Text on it is harder to
    /// read than on [`Mica`](WindowMaterial::Mica).
    Acrylic,
}

/// The light or dark mode the user set for the operating system, read with
/// [`Context::system_theme`](crate::platform::Context::system_theme). **Experimental.**
///
/// `#[non_exhaustive]`: outside the crate, a `match` needs a `_` arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum SystemTheme {
    /// Light background, dark text.
    Light,
    /// Dark background, light text.
    Dark,
}

/// A command for the window, sent with [`Context::window_command`](crate::platform::Context::window_command).
/// **Experimental.**
///
/// It only holds actions that happen once; lasting properties of the window are not here. While the window is
/// minimized, every command except [`Minimize`](WindowCommand::Minimize), [`Raise`](WindowCommand::Raise) and
/// [`RequestAttention`](WindowCommand::RequestAttention) is ignored, and [`Hide`](WindowCommand::Hide) works too. While the window is
/// hidden, only [`Raise`](WindowCommand::Raise) does something. A command that the platform does not support does nothing.
///
/// `#[non_exhaustive]`: outside the crate, a `match` needs a `_` arm.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum WindowCommand {
    /// Starts dragging the window with the mouse. Ignored if the primary (left) button is not held.
    ///
    /// Send it when the pointer has moved a short distance (for example 4 dp) since the press, not at the press itself:
    /// sending it at once would break double clicks. When the drag starts, the engine immediately sends the application
    /// a `PointerButton` release of the primary button (the operating system holds the mouse during the drag), and
    /// drops the real release that follows: each press has exactly one release.
    ///
    /// Only the mouse can drag: a command sent while a finger or a pen is touching is ignored, and the touch goes on as
    /// usual.
    Drag,
    /// Minimizes the window.
    Minimize,
    /// Maximizes the window. Ignored if the window cannot be resized
    /// ([`WindowConfig::with_resizable`](crate::platform::WindowConfig::with_resizable)).
    Maximize,
    /// Leaves the maximized state. It does not bring back a minimized window; that is the job of
    /// [`Raise`](WindowCommand::Raise).
    Restore,
    /// Maximizes if not maximized (ignored in the same cases as [`Maximize`](WindowCommand::Maximize)), otherwise
    /// leaves the maximized state.
    ToggleMaximize,
    /// Opens a window again if it is minimized or hidden, brings it to the front and asks for the focus.
    ///
    /// For an application that has to ask something, e.g. about unsaved work when
    /// [`CloseRequested`](crate::platform::PlatformEvent::CloseRequested) arrives while its window is minimized. It takes the
    /// focus from the application in use, so send it only in answer to the user.
    ///
    /// The system may refuse to put the window in front (Windows, X11 window managers). Where a minimized window needs time
    /// to open (macOS), the engine asks for the focus once it is open, if that takes no more than
    /// a few seconds. Wayland, Android and iOS do
    /// nothing; on the web the canvas gets the focus. The engine does not report a refusal; to ask for attention without
    /// taking the focus, send [`RequestAttention`](WindowCommand::RequestAttention). On Windows, bringing a window to the front simulates a press of Alt, unless
    /// it is already in front.
    Raise,
    /// Asks the user to look at the window, without taking the focus: for something that ended or arrived while another
    /// application is in use.
    ///
    /// Ignored while the window has the focus. The engine ends the request by itself when the window gets the focus, so
    /// there is no command to end it. It also works while the window is minimized.
    ///
    /// - Windows: the button in the task bar flashes, then stays highlighted.
    /// - Linux: with X11 the window is marked urgent, with Wayland the compositor is asked to activate it (`xdg_activation_v1`);
    ///   how that looks, or whether it shows at all, is up to the desktop.
    /// - macOS: the icon in the Dock bounces once.
    /// - Web, Android and iOS: nothing happens.
    ///
    /// Checked with a fake window only, not on a real desktop.
    RequestAttention,
    /// Hides the window: it leaves the screen, the task bar and the list of Alt+Tab, and the application goes on. Send
    /// [`Raise`](WindowCommand::Raise) to show it again, with its size, its place and its maximized state.
    ///
    /// **The user has no way back on their own.** Hide a window only while something else can send `Raise`, such as an icon in the
    /// system tray that is shown right now (`platform::tray`, feature `tray`). `pavo-ui` looks after this by itself.
    ///
    /// Ignored where [`Context::can_hide_window`](crate::platform::Context::can_hide_window) is `false`. A hidden window gets no
    /// [`RedrawRequested`](crate::platform::PlatformEvent::RedrawRequested), but timers, [`Woken`](crate::platform::PlatformEvent::Woken)
    /// and everything else go on. It gets one frame when it is shown again, and
    /// [`MemoryPressure`](crate::platform::PlatformEvent::MemoryPressure) after a while, like a minimized window. Sent before the
    /// first frame, it waits until the window has shown that frame.
    ///
    /// Checked with a fake window only, not on a real desktop.
    Hide,
    /// Opens the system menu of the window (Windows, Wayland; elsewhere nothing happens). Build it with
    /// [`WindowCommand::show_menu`]. Ignored if the coordinates are not finite.
    ///
    /// Send it on the RELEASE of the secondary (right) button, not on the press: the menu holds the mouse, so the
    /// application would lose the release. On Windows the application receives no events until the menu closes.
    ///
    /// ```compile_fail,E0639
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::platform::WindowCommand;
    ///
    /// let _ = WindowCommand::ShowMenu { position: Point::new(0.0, 0.0) };
    /// ```
    #[non_exhaustive]
    ShowMenu {
        /// The corner of the menu (dp, origin at the top left corner of the client area).
        position: Point,
    },
}

impl WindowCommand {
    /// A command that opens the system menu at `position` (dp, origin at the top left corner of the client area).
    ///
    /// ```
    /// use pavo_engine::geometry::Point;
    /// use pavo_engine::platform::WindowCommand;
    ///
    /// let command = WindowCommand::show_menu(Point::new(12.0, 8.0));
    /// assert!(matches!(command, WindowCommand::ShowMenu { position, .. } if position.x == 12.0));
    /// ```
    #[must_use]
    pub const fn show_menu(position: Point) -> Self {
        Self::ShowMenu { position }
    }
}
