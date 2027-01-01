//! Notifications of the system: they come back through `Application`, and the example.

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::input::{Key, NamedKey};
use pavo_ui::engine::platform::{PlatformEvent, WindowCommand};
use pavo_ui::notifications::{Notification, NotificationError, NotificationEvent};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::FiredTimer;

use super::notify_example;
use super::support::{Driver, Stage, reporting};
use crate::app::Application;
use crate::app::application::Runner;

impl<D: Driver> Stage<D> {
    /// Sends an event of a notification, and the `Woken` that the engine sends for it.
    fn notification(&mut self, number: usize, event: NotificationEvent) -> &mut Self {
        let sent = self.window.host.send_notification_event(number, event);
        assert!(sent, "no such notification");
        self.send(PlatformEvent::Woken)
    }
}

/// An application that sends a notification when it starts, and counts what comes back.
#[derive(Default)]
struct Sending {
    heard: Vec<(String, NotificationEvent)>,
}

impl Ui for Sending {
    type Msg = Option<(String, NotificationEvent)>;

    fn update(&mut self, _: Self::Msg) {}

    fn on_message(&mut self, msg: Self::Msg, cx: &mut UiCx<'_>) {
        match msg {
            Some(heard) => self.heard.push(heard),
            None => cx.notify("started", Notification::new("Started", "")),
        }
    }

    fn on_notification(&self, key: &str, event: &NotificationEvent) -> Option<Self::Msg> {
        Some(Some((key.to_owned(), event.clone())))
    }

    fn view(&self) -> Element<Self::Msg> {
        Element::label("sending")
    }
}

#[test]
fn what_becomes_of_a_notification_reaches_the_application() {
    let mut stage = Stage::of(Application::new("Sending", Sending::default()).on_start(None));
    stage.open();
    let sent = NotificationEvent::sent(false);
    stage.notification(0, sent.clone());
    assert_eq!(stage.state().heard, [("started".to_owned(), sent)]);
}

/// The application hears it, so it is not an error of `Application::on_error` too.
#[test]
fn a_system_without_notifications_is_told_to_the_application_only() {
    let application = Application::new("Sending", Sending::default()).on_start(None);
    let (mut stage, reports) = reporting(application);
    let unsupported = NotificationError::Unsupported;
    stage
        .window
        .host
        .refuse_notifications(Some(unsupported.clone()));
    stage.open().send(PlatformEvent::Woken);
    let failed = NotificationEvent::failed(unsupported);
    assert_eq!(stage.state().heard, [("started".to_owned(), failed)]);
    assert_eq!(*reports.borrow(), []);
}

/// The example, after the time that its button starts is over.
fn reminded() -> Stage<Runner<notify_example::Reminder>> {
    let mut stage = Stage::of(notify_example::application());
    stage.open().key(Key::Named(NamedKey::Tab));
    stage.key(Key::Named(NamedKey::Enter));
    assert!(stage.window.host.notifications().is_empty());
    for timer in stage.window.host.advance(notify_example::DELAY) {
        if let FiredTimer::Notify(id) = timer {
            stage.send(PlatformEvent::Timer(id));
        }
    }
    stage
}

#[test]
fn the_notify_example_opens_its_window_at_a_click() {
    let mut stage = reminded();
    let sent = stage.window.host.notifications();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].click && !sent[0].body.is_empty());

    stage.notification(0, NotificationEvent::sent(true));
    assert!(stage.state().status.contains("Click"));
    assert_eq!(stage.window.host.commands, []);
    stage.notification(0, NotificationEvent::clicked());
    assert_eq!(stage.window.host.commands, [WindowCommand::Raise]);
}

#[test]
fn the_notify_example_says_why_nothing_appeared() {
    let mut stage = reminded();
    let busy = NotificationError::Busy;
    stage.notification(0, NotificationEvent::failed(busy.clone()));
    assert!(stage.state().status.contains(&busy.to_string()));
}
