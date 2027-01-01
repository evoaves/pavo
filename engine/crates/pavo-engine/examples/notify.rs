//! Sends three notifications and prints what becomes of them, without a window.
//!
//! `cargo run -p pavo-engine --features notifications --example notify`. What to look at: `docs/CHECK-NOTIFICATIONS.md`.

use std::error::Error;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use pavo_engine::platform::notification::{Notification, NotificationEvent, Notifier};

/// How long a click is waited for.
const PATIENCE: Duration = Duration::from_secs(70);

fn main() -> Result<(), Box<dyn Error>> {
    let notifier = Notifier::new()?;
    let (sender, events) = channel();
    let long = "A long text ends in three dots. ".repeat(20);
    let all = [
        Notification::new("Click me", "The example prints the click.").with_click(true),
        Notification::new("Markup", "<b>not bold</b> & <a href=\"x\">no link</a>"),
        Notification::new("Long", long),
    ];
    for notification in all {
        let title = notification.title.clone();
        let sender = sender.clone();
        let notification = notification.with_app_name("Pavo notify");
        notifier.send(notification, move |event| {
            let _ = sender.send((title.clone(), event));
        })?;
    }
    println!("waiting for a click for {} seconds", PATIENCE.as_secs());
    loop {
        match events.recv_timeout(PATIENCE) {
            Ok((title, event)) => {
                println!("{title}: {event:?}");
                if matches!(event, NotificationEvent::Clicked { .. }) {
                    return Ok(());
                }
            }
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return Ok(()),
        }
    }
}
