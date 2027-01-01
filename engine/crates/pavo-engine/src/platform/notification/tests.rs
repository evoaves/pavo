//! Những gì [`Notifier`] từ chối trước khi hỏi hệ điều hành. Nói chuyện với máy chủ thông báo: `tests/notification_dbus.rs`.

use super::*;

#[test]
fn a_notifier_can_be_shared_between_threads() {
    fn shared<T: Send + Sync + 'static>() {}
    shared::<Notifier>();
}

#[test]
#[cfg(any(windows, target_os = "linux"))]
fn a_notification_without_text_is_refused() {
    let notifier = Notifier::new().unwrap();
    for (title, body) in [("", ""), (" \n", "\u{0}\t")] {
        let sent = notifier.send(Notification::new(title, body), |_| {
            panic!("không có sự kiện")
        });
        assert_eq!(sent, Err(NotificationError::Empty));
    }
}

#[test]
#[cfg(not(any(windows, target_os = "linux")))]
fn other_systems_say_that_they_cannot() {
    assert!(matches!(
        Notifier::new(),
        Err(NotificationError::Unsupported)
    ));
}
