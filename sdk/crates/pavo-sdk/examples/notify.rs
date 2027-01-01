//! A reminder that comes as a notification of the system, also while another window is in front.
//!
//! Run: `cargo run -p pavo-sdk --example notify --features notifications`. Press the button and go to another window. A click on the
//! notification brings this one back, where the system tells the application about it. The window says what became of the notification.

use std::time::Duration;

use pavo::app::{EventFlow, PlatformEvent, UiCx, WindowCommand};
use pavo::notifications::{Notification, NotificationEvent};
use pavo::prelude::*;

/// How long the reminder takes.
pub const DELAY: Duration = Duration::from_secs(5);

/// The messages of the window and of the notification.
#[derive(Debug, Clone)]
pub enum Msg {
    /// Remind me later.
    Start,
    /// The notification was handed to the system. `true`: a click on it comes back.
    Sent(bool),
    /// The system showed nothing, and why.
    NotSent(String),
    /// The user clicked the notification.
    Open,
}

/// The state of the application.
pub struct Reminder {
    /// What the window says.
    pub status: String,
}

impl Ui for Reminder {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {} // `on_message` needs the context

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        self.status = match msg {
            Msg::Start => match cx.set_timer_after(DELAY) {
                Ok(_) => "Go to another window now.".to_owned(),
                Err(error) => error.to_string(),
            },
            Msg::Sent(true) => "Sent. Click the notification to come back.".to_owned(),
            Msg::Sent(false) => "Sent.".to_owned(),
            Msg::NotSent(why) => format!("No notification: {why}"),
            Msg::Open => {
                cx.window_command(WindowCommand::Raise);
                "Welcome back.".to_owned()
            }
        };
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if let PlatformEvent::Timer(_) = event {
            let reminder = Notification::new("Tea is ready", "It has been five seconds.");
            cx.notify("tea", reminder.with_app_name("Reminder").with_click(true));
        }
        EventFlow::Continue
    }

    fn on_notification(&self, _key: &str, event: &NotificationEvent) -> Option<Msg> {
        match event {
            NotificationEvent::Sent { click, .. } => Some(Msg::Sent(*click)),
            NotificationEvent::Failed { error, .. } => Some(Msg::NotSent(error.to_string())),
            NotificationEvent::Clicked { .. } => Some(Msg::Open),
            _ => None,
        }
    }

    fn view(&self) -> Element<Msg> {
        column([
            button("Remind me in five seconds", Msg::Start).with_key("start"),
            label(self.status.clone()),
        ])
        .fill()
        .padding(Insets::all(16.0))
        .gap(8.0)
    }
}

/// The application with everything around its state.
pub fn application() -> Application<Reminder> {
    let status = String::new();
    Application::new("Reminder", Reminder { status }).size(420.0, 160.0)
}

fn main() -> Result<(), pavo::Error> {
    application().run()
}
