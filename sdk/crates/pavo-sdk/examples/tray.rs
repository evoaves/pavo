//! A timer that goes on in the system tray after its window is closed.
//!
//! Run: `cargo run -p pavo-sdk --example tray --features tray`. Close the window: it hides, and a click on the icon or "Open" in its
//! menu brings it back. Where the desktop shows no icon (macOS, GNOME without an extension) or cannot hide a window (Wayland), closing
//! the window ends the application.

use std::time::Duration;

use pavo::app::{DecodedImage, EventFlow, PlatformEvent, UiCx, WindowCommand};
use pavo::prelude::*;
use pavo::tray::{TrayIcon, TrayMenu, TrayStatus};

/// The sides of the icon, in pixels.
const ICON: u32 = 32;

/// The messages of the window and of the icon.
#[derive(Debug, Clone)]
pub enum Msg {
    /// Start counting.
    Start,
    /// Stop counting, or go on.
    Pause,
    /// The user closes the window.
    Close,
    /// Bring the window back.
    Open,
    /// End the application.
    Quit,
    /// The desktop shows the icon, or no longer does.
    Tray(TrayStatus),
}

/// The state of the application.
pub struct Clock {
    /// How long the timer ran.
    pub seconds: u32,
    /// Whether it stands still.
    pub paused: bool,
    /// What the window says about closing it.
    pub hint: &'static str,
    icon: DecodedImage,
}

impl Clock {
    /// A clock that stands at zero.
    pub fn new() -> Result<Self, pavo::Error> {
        let pixels = [47, 111, 237, 255].repeat((ICON * ICON) as usize);
        let icon = DecodedImage::from_rgba8(ICON, ICON, pixels).map_err(pavo::Error::Platform)?;
        Ok(Self {
            seconds: 0,
            paused: false,
            hint: "Closing this window ends the timer.",
            icon,
        })
    }

    fn time(&self) -> String {
        format!("{}:{:02}", self.seconds / 60, self.seconds % 60)
    }
}

/// One timer event later. Without a timer the clock stands still, which the user sees.
fn tick(cx: &mut UiCx<'_>) {
    let _ = cx.set_timer_after(Duration::from_secs(1));
}

impl Ui for Clock {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {} // `on_message` needs the context

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Start => tick(cx),
            Msg::Pause => self.paused = !self.paused,
            Msg::Close => {
                // `false`: there is no icon to come back with, so the window did not hide.
                if !cx.hide_to_tray() {
                    cx.exit();
                }
            }
            Msg::Open => cx.window_command(WindowCommand::Raise),
            Msg::Quit => cx.exit(),
            Msg::Tray(TrayStatus::Shown) => self.hint = "Closing this window keeps the icon.",
            Msg::Tray(_) => self.hint = "Closing this window ends the timer.",
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        // The timer also comes while the window is hidden.
        if let PlatformEvent::Timer(_) = event {
            self.seconds += u32::from(!self.paused);
            cx.request_redraw();
            tick(cx);
        }
        EventFlow::Continue
    }

    fn tray(&self) -> Option<TrayIcon<Msg>> {
        let menu = TrayMenu::new()
            .disabled_item(self.time())
            .separator()
            // Some Linux desktops open the menu on every click, so it needs a way to the window.
            .item("open", "Open", Msg::Open)
            .check_item("pause", "Paused", self.paused, Msg::Pause)
            .item("quit", "Quit", Msg::Quit);
        let icon = TrayIcon::new("org.example.PavoClock", self.icon.clone())
            .tooltip(format!("Timer: {}", self.time()))
            .menu(menu)
            .on_status(Msg::Tray);
        Some(icon)
    }

    fn view(&self) -> Element<Msg> {
        let action = if self.paused { "Go on" } else { "Pause" };
        column([
            label(self.time()).headline(),
            label(self.hint),
            button(action, Msg::Pause).with_key("pause"),
        ])
        .fill()
        .padding(Insets::all(16.0))
        .gap(8.0)
    }
}

/// The application with everything around its state.
pub fn application() -> Result<Application<Clock>, pavo::Error> {
    let application = Application::new("Timer", Clock::new()?)
        .size(360.0, 200.0)
        .on_start(Msg::Start)
        .on_close(Msg::Close);
    Ok(application)
}

fn main() -> Result<(), pavo::Error> {
    application()?.run()
}
