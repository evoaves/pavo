//! Thông báo của app (`UiCx::notify`): tới host giả, câu trả lời về app thành thông điệp. Thông báo thật chỉ kiểm được bằng tay.

#![cfg(feature = "notifications")]

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::Size;
use pavo_ui::notifications::{Notification, NotificationError, NotificationEvent};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Send(&'static str),
    SendAndExit,
    Said(String, NotificationEvent),
}

#[derive(Default)]
struct App {
    said: Vec<(String, NotificationEvent)>,
    /// Gửi lại ngay khi không gửi được, từng này lần.
    retries: usize,
}

impl Ui for App {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Send(key) => cx.notify(key, Notification::new(key, "x").with_click(true)),
            Msg::SendAndExit => {
                cx.notify("last", Notification::new("last", "x"));
                cx.exit();
            }
            Msg::Said(key, event) => {
                let failed = matches!(event, NotificationEvent::Failed { .. });
                if failed && self.retries > 0 {
                    self.retries -= 1;
                    cx.notify("again", Notification::new("again", "x"));
                }
                self.said.push((key, event));
            }
        }
    }

    fn on_notification(&self, key: &str, event: &NotificationEvent) -> Option<Msg> {
        (key != "quiet").then(|| Msg::Said(key.to_owned(), event.clone()))
    }

    fn view(&self) -> Element<Msg> {
        Element::label(format!("{}", self.said.len()))
    }
}

fn harness() -> Harness<App> {
    Harness::new(App::default(), Size::new(400.0, 300.0))
}

fn said(key: &str, event: NotificationEvent) -> (String, NotificationEvent) {
    (key.to_owned(), event)
}

#[test]
fn events_come_back_with_the_key_of_their_notification() {
    let mut h = harness();
    h.post([Msg::Send("a"), Msg::Send("b")]);
    let sent = h.host().notifications();
    assert_eq!(
        sent,
        ["a", "b"].map(|key| Notification::new(key, "x").with_click(true))
    );
    assert!(h.app().said.is_empty());

    let views = h.view_count();
    h.send_notification_event(1, NotificationEvent::sent(true));
    h.send_notification_event(0, NotificationEvent::sent(true));
    h.send_notification_event(1, NotificationEvent::clicked());
    assert_eq!(
        h.app().said,
        [
            said("b", NotificationEvent::sent(true)),
            said("a", NotificationEvent::sent(true)),
            said("b", NotificationEvent::clicked()),
        ]
    );
    assert!(h.view_count() > views, "thông điệp dựng lại view");
}

#[test]
fn an_event_without_a_message_changes_nothing() {
    let mut h = harness();
    h.post([Msg::Send("quiet")]);
    let views = h.view_count();
    h.send_notification_event(0, NotificationEvent::sent(true));
    assert!(h.app().said.is_empty());
    assert_eq!(h.view_count(), views);
}

#[test]
fn a_system_without_notifications_says_so_each_time() {
    let mut h = harness();
    let unsupported = NotificationEvent::failed(NotificationError::Unsupported);
    h.refuse_notifications(Some(NotificationError::Unsupported));
    h.post([Msg::Send("a"), Msg::Send("b")]);
    let both = [said("a", unsupported.clone()), said("b", unsupported)];
    assert_eq!(h.app().said, both);
    assert!(h.host().notifications().is_empty());
    // Mở không được thì lần sau thử lại.
    h.refuse_notifications(None);
    h.post([Msg::Send("c")]);
    assert_eq!(h.host().notifications().len(), 1);
}

#[test]
fn a_notification_sent_in_answer_to_a_failure_is_answered_too() {
    let mut h = Harness::new(
        App {
            retries: 3,
            ..App::default()
        },
        Size::new(400.0, 300.0),
    );
    h.refuse_notifications(Some(NotificationError::Unsupported));
    h.post([Msg::Send("a")]);
    let keys: Vec<_> = h.app().said.iter().map(|(key, _)| key.as_str()).collect();
    assert_eq!(keys, ["a", "again", "again", "again"]);
}

#[test]
fn an_application_that_ends_sends_and_hears_nothing_more() {
    let mut h = harness();
    h.post([Msg::SendAndExit]);
    assert!(h.exited());
    assert_eq!(h.host().notifications()[0].title, "last");
    h.send_notification_event(0, NotificationEvent::sent(false));
    assert!(h.app().said.is_empty());
}
