//! Thông báo trên Linux (`platform/tray/linux/notification.rs`) với một máy chủ thông báo giả trên D-Bus riêng (`dbus-run-session`), không
//! chạm desktop của máy.
//!
//! Máy chủ giả dùng mã D-Bus của chính khay, nên lời gọi của engine phải được `busctl monitor` đọc ra đúng như vậy.
//!
//! Máy thiếu công cụ thì test ĐỎ, không bỏ qua.
#![cfg(all(feature = "notifications", target_os = "linux"))]

mod common;
mod tray_support;

#[allow(dead_code)]
#[path = "../src/platform/tray/linux/bus.rs"]
mod bus;
#[allow(dead_code)]
#[path = "../src/platform/tray/linux/wire.rs"]
mod wire;

use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bus::{Connection, Input};
use pavo_engine::platform::notification::{
    BODY_LIMIT, Notification, NotificationError, NotificationEvent, Notifier,
};
use serde_json::json;
use tray_support::{LIMIT, Monitor, run_child, run_session, wait};
use wire::{Incoming, Kind, Message, Outgoing, Writer};

const SERVER: &str = "org.freedesktop.Notifications";
const PATH: &str = "/org/freedesktop/Notifications";
const ALL: &[&str] = &["body", "body-markup", "actions"];

#[test]
fn a_notification_reaches_the_server_and_its_click_comes_back() {
    let _watchdog = common::watchdog!();
    run_session("click_session");
}

#[test]
fn a_server_without_actions_gets_none() {
    let _watchdog = common::watchdog!();
    run_session("plain_session");
}

#[test]
fn a_hanging_server_holds_nobody_up() {
    let _watchdog = common::watchdog!();
    run_session("hanging_session");
}

#[test]
fn a_refusal_or_a_missing_server_is_reported() {
    let _watchdog = common::watchdog!();
    run_session("missing_session");
}

#[test]
fn a_server_that_talks_nonsense_does_no_harm() {
    let _watchdog = common::watchdog!();
    run_session("nonsense_session");
}

#[test]
fn a_new_server_gets_the_next_notification() {
    let _watchdog = common::watchdog!();
    run_session("restart_session");
}

#[test]
fn a_missing_bus_is_reported() {
    let _watchdog = common::watchdog!();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/bus");
    run_child(&mut command, "without_a_bus");
}

/// Gọi bus và chờ nó trả lời.
fn ask(
    connection: &Connection,
    input: &mut Input,
    member: &str,
    signature: &'static str,
    body: impl FnOnce(&mut Writer),
) -> Message {
    let call = Outgoing::call(bus::BUS, bus::BUS_PATH, bus::BUS, member).with(signature, body);
    let serial = connection.send(&call).unwrap();
    loop {
        if let Incoming::Message(message) = Message::read(input).unwrap()
            && message.kind != Kind::Signal
            && message.reply_to == serial
        {
            assert_eq!(message.kind, Kind::Return, "{}", message.problem());
            return message;
        }
    }
}

/// Cách máy chủ giả trả lời `Notify`.
#[derive(Clone, Copy, PartialEq)]
enum Mood {
    Takes,
    Refuses,
    Hangs,
    /// Trả lời sai kiểu.
    Lies,
    /// Từ chối bằng một lời rất dài, nhiều dòng.
    Shouts,
    /// Luôn trả cùng một số.
    Repeats,
}

/// Máy chủ thông báo giả.
struct Server {
    connection: Arc<Connection>,
    /// Tên riêng của bên gửi, theo từng thông báo đã nhận.
    callers: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start(capabilities: &'static [&'static str], mood: Mood) -> Self {
        static IDS: AtomicU32 = AtomicU32::new(1);
        let (connection, mut input) = Connection::session().unwrap();
        ask(&connection, &mut input, "Hello", "", |_| {});
        connection.wait_for_messages().unwrap();
        wait("tên của máy chủ", || {
            let reply = ask(&connection, &mut input, "RequestName", "su", |body| {
                body.str(SERVER);
                body.u32(4);
            });
            (reply.arguments("u", |body| body.u32()) == Ok(1)).then_some(())
        });
        let connection = Arc::new(connection);
        let callers = Arc::<Mutex<Vec<String>>>::default();
        let (replies, seen) = (connection.clone(), callers.clone());
        std::thread::spawn(move || {
            while let Ok(incoming) = Message::read(&mut input) {
                let Incoming::Message(call) = incoming else {
                    continue;
                };
                if call.kind != Kind::Call {
                    continue;
                }
                assert_eq!(call.path.as_deref(), Some(PATH));
                assert_eq!(call.interface.as_deref(), Some(SERVER));
                let noise = "ồn ào\n".repeat(50_000);
                let reply = match call.member.as_deref() {
                    Some("GetCapabilities") => {
                        Outgoing::reply(&call).with("as", |body| body.strings(capabilities))
                    }
                    Some("Notify") => {
                        seen.lock().unwrap().push(call.sender.clone().unwrap());
                        match mood {
                            Mood::Hangs => continue,
                            Mood::Refuses => {
                                Outgoing::error(&call, "org.example.Error.Full", "hết chỗ")
                            }
                            Mood::Lies => Outgoing::reply(&call).with("s", |body| body.str("một")),
                            Mood::Shouts => {
                                Outgoing::error(&call, "org.example.Error.Noise", &noise)
                            }
                            Mood::Repeats => Outgoing::reply(&call).with("u", |body| body.u32(7)),
                            Mood::Takes => {
                                let id = IDS.fetch_add(1, Ordering::SeqCst);
                                Outgoing::reply(&call).with("u", |body| body.u32(id))
                            }
                        }
                    }
                    other => panic!("lời gọi lạ: {other:?}"),
                };
                if replies.send(&reply).is_err() {
                    return;
                }
            }
        });
        Self {
            connection,
            callers,
        }
    }

    fn signal(
        &self,
        member: &'static str,
        signature: &'static str,
        body: impl FnOnce(&mut Writer),
    ) {
        let signal = Outgoing::signal(PATH, SERVER, member).with(signature, body);
        self.connection.send(&signal).unwrap().unwrap();
    }

    fn click(&self, id: u32, token: Option<&str>) {
        if let Some(token) = token {
            self.signal("ActivationToken", "us", |body| {
                body.u32(id);
                body.str(token);
            });
        }
        self.act(id, "default");
    }

    fn act(&self, id: u32, action: &str) {
        self.signal("ActionInvoked", "us", |body| {
            body.u32(id);
            body.str(action);
        });
    }

    fn close_notification(&self, id: u32) {
        self.signal("NotificationClosed", "uu", |body| {
            body.u32(id);
            body.u32(2);
        });
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.connection.close();
    }
}

fn send(notifier: &Notifier, notification: Notification) -> Receiver<NotificationEvent> {
    let (sender, events) = channel();
    notifier
        .send(notification, move |event| {
            let _ = sender.send(event);
        })
        .unwrap();
    events
}

fn next(events: &Receiver<NotificationEvent>) -> NotificationEvent {
    events.recv_timeout(LIMIT).expect("thiếu sự kiện")
}

/// Cú bấm có `token` tới `events`, và không có sự kiện nào trước nó.
fn expect_click(events: &Receiver<NotificationEvent>, token: Option<&str>) {
    match next(events) {
        NotificationEvent::Clicked {
            activation_token, ..
        } => assert_eq!(activation_token.as_deref(), token),
        other => panic!("{other:?}"),
    }
}

/// Vì sao hệ thống không nhận.
fn refusal(events: &Receiver<NotificationEvent>) -> String {
    match next(events) {
        NotificationEvent::Failed {
            error: NotificationError::Unavailable(reason),
            ..
        } => reason,
        other => panic!("{other:?}"),
    }
}

fn clickable(title: &str) -> Notification {
    Notification::new(title, "").with_click(true)
}

#[test]
#[ignore = "chạy trong bus riêng của a_notification_reaches_the_server_and_its_click_comes_back"]
fn click_session() {
    let monitor = Monitor::start();
    let server = Server::start(ALL, Mood::Takes);
    let notifier = Notifier::new().unwrap();
    let notification = Notification::new("Một <b>\nhai", "x <b>đậm</b> & y")
        .with_app_name("Ứng dụng")
        .with_click(true);
    let events = send(&notifier, notification);
    assert_eq!(next(&events), NotificationEvent::sent(true));
    // `busctl` đọc được đúng các đối số này.
    let call = monitor.next("Notify", &mut 0, |message| {
        message["type"] == "method_call" && message["member"] == "Notify"
    });
    assert_eq!(call["path"], PATH);
    assert_eq!(call["interface"], SERVER);
    assert_eq!(call["payload"]["type"], "susssasa{sv}i");
    assert_eq!(
        call["payload"]["data"],
        json!([
            "Ứng dụng",
            0,
            "",
            "Một <b> hai",
            "x &lt;b&gt;đậm&lt;/b&gt; &amp; y",
            ["default", "Open"],
            {},
            -1
        ])
    );

    // Tiến trình khác gửi thẳng tới ta: không qua bộ lọc của bus, nhưng không phải máy chủ.
    let caller = server.callers.lock().unwrap()[0].clone();
    let forged = Command::new("dbus-send")
        .args(["--session", "--type=signal", &format!("--dest={caller}")])
        .args([PATH, "org.freedesktop.Notifications.ActionInvoked"])
        .args(["uint32:1", "string:default"])
        .status()
        .unwrap();
    assert!(forged.success());
    server.act(1, "other");
    server.act(99, "default");
    server.click(1, Some("token-1"));
    expect_click(&events, Some("token-1"));
    // Chỉ một lần. Thông báo sau tới nơi thì cú bấm thừa đã được đọc.
    server.click(1, None);
    let second = send(&notifier, clickable("hai"));
    assert_eq!(next(&second), NotificationEvent::sent(true));
    assert!(events.try_recv().is_err());

    // Đã đóng thì không còn bấm được; thông báo khác không bị ảnh hưởng.
    let third = send(&notifier, clickable("ba"));
    assert_eq!(next(&third), NotificationEvent::sent(true));
    server.close_notification(2);
    server.click(2, None);
    server.click(3, None);
    expect_click(&third, None);
    assert!(second.try_recv().is_err());
}

#[test]
#[ignore = "chạy trong bus riêng của a_server_without_actions_gets_none"]
fn plain_session() {
    let monitor = Monitor::start();
    let _server = Server::start(&["body"], Mood::Takes);
    let notifier = Notifier::new().unwrap();
    let events = send(
        &notifier,
        Notification::new("T", "<b>x</b>").with_click(true),
    );
    assert_eq!(next(&events), NotificationEvent::sent(false));
    let call = monitor.next("Notify", &mut 0, |message| {
        message["type"] == "method_call" && message["member"] == "Notify"
    });
    let data = &call["payload"]["data"];
    // Không có tên thì là tên tệp chạy.
    let name = std::env::current_exe().unwrap();
    assert_eq!(data[0], name.file_stem().unwrap().to_str().unwrap());
    assert_eq!(data[4], "<b>x</b>");
    assert_eq!(data[5], json!([]));
}

#[test]
#[ignore = "chạy trong bus riêng của a_hanging_server_holds_nobody_up"]
fn hanging_session() {
    let server = Server::start(ALL, Mood::Hangs);
    let notifier = Notifier::new().unwrap();
    let start = Instant::now();
    let first = send(&notifier, clickable("một"));
    wait("Notify", || {
        (!server.callers.lock().unwrap().is_empty()).then_some(())
    });
    // Một đang hỏi máy chủ, mười lăm chờ sau nó.
    let asked = Instant::now();
    let mut waiting: Vec<_> = (0..15).map(|_| send(&notifier, clickable("sau"))).collect();
    let refused = notifier.send(clickable("thừa"), |_| panic!("không có sự kiện"));
    assert_eq!(refused, Err(NotificationError::Busy));
    assert!(asked.elapsed() < Duration::from_secs(1));
    assert_eq!(
        next(&first),
        NotificationEvent::failed(NotificationError::TimedOut)
    );
    assert!(start.elapsed() >= Duration::from_secs(4));
    // Thả cũng không chờ máy chủ.
    let dropped = Instant::now();
    drop(notifier);
    assert!(dropped.elapsed() < Duration::from_secs(1));
    waiting.clear();
}

#[test]
#[ignore = "chạy trong bus riêng của a_refusal_or_a_missing_server_is_reported"]
fn missing_session() {
    let notifier = Notifier::new().unwrap();
    let failed = |title| refusal(&send(&notifier, clickable(title)));
    assert!(failed("một").contains("org.freedesktop.DBus.Error.ServiceUnknown"));
    let _server = Server::start(ALL, Mood::Refuses);
    assert_eq!(failed("hai"), "org.example.Error.Full: hết chỗ");
}

#[test]
#[ignore = "chạy trong bus riêng của a_server_that_talks_nonsense_does_no_harm"]
fn nonsense_session() {
    let notifier = Notifier::new().unwrap();
    let server = Server::start(ALL, Mood::Lies);
    let wrong = refusal(&send(&notifier, clickable("sai kiểu")));
    assert_eq!(wrong, "the notification server sent a wrong answer");
    drop(server);

    // Mất máy chủ giữa chừng thì biết ngay, không chờ hết hạn.
    let server = Server::start(ALL, Mood::Hangs);
    let events = send(&notifier, clickable("bỏ đi"));
    wait("Notify", || {
        (!server.callers.lock().unwrap().is_empty()).then_some(())
    });
    drop(server);
    refusal(&events);

    // Số dùng lại là của thông báo mới nhất: cái cũ đã bị thay.
    let server = Server::start(ALL, Mood::Repeats);
    let first = send(&notifier, clickable("một"));
    assert_eq!(next(&first), NotificationEvent::sent(true));
    let second = send(&notifier, clickable("hai"));
    assert_eq!(next(&second), NotificationEvent::sent(true));
    server.click(7, None);
    expect_click(&second, None);
    assert!(first.try_recv().is_err());
    drop(server);

    // Ứng dụng có thể hiện lời này ở một nhãn.
    let _server = Server::start(ALL, Mood::Shouts);
    let reason = refusal(&send(&notifier, clickable("ồn")));
    assert!(reason.starts_with("org.example.Error.Noise: ồn ào"));
    assert!(
        reason.encode_utf16().count() <= BODY_LIMIT,
        "{}",
        reason.len()
    );
    assert!(!reason.contains('\n'));
}

#[test]
#[ignore = "chạy trong bus riêng của a_new_server_gets_the_next_notification"]
fn restart_session() {
    let notifier = Notifier::new().unwrap();
    let old = Server::start(ALL, Mood::Takes);
    let first = send(&notifier, clickable("một"));
    assert_eq!(next(&first), NotificationEvent::sent(true));
    drop(old);
    let new = Server::start(ALL, Mood::Takes);
    let second = send(&notifier, clickable("hai"));
    assert_eq!(next(&second), NotificationEvent::sent(true));
    // Số 1 là của máy chủ cũ: máy chủ mới dùng lại nó cho thông báo khác.
    new.click(1, None);
    new.click(2, None);
    expect_click(&second, None);
    assert!(first.try_recv().is_err());
}

#[test]
#[ignore = "chạy trong tiến trình con của a_missing_bus_is_reported"]
fn without_a_bus() {
    let notifier = Notifier::new().unwrap();
    let event = next(&send(&notifier, clickable("một")));
    assert!(
        matches!(
            event,
            NotificationEvent::Failed {
                error: NotificationError::Unavailable(_),
                ..
            }
        ),
        "{event:?}"
    );
}
