//! Khay trên Linux (`platform/tray/linux.rs`) với một desktop giả trên D-Bus riêng (`dbus-run-session`), không chạm desktop của máy.
//!
//! Desktop gọi khay và nghe tín hiệu bằng phần mềm của người khác (`tray_support`). Chỉ phần phải là server, `StatusNotifierWatcher`,
//! dùng mã D-Bus của chính khay; việc đăng ký với nó phải được `busctl monitor` nhìn thấy.
//!
//! Máy thiếu công cụ thì test ĐỎ, không bỏ qua.
#![cfg(all(feature = "tray", target_os = "linux"))]

mod common;
mod tray_support;

#[allow(dead_code)]
#[path = "../src/platform/tray/linux/bus.rs"]
mod bus;
#[allow(dead_code)]
#[path = "../src/platform/tray/linux/wire.rs"]
mod wire;

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use bus::{Connection, Input};
use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::platform::tray::{Tray, TrayConfig, TrayError, TrayEvent, TrayMenu};
use serde_json::{Value, json};
use tray_support::{
    Body, ITEM, LIMIT, Listener, MENU, Monitor, PROPERTIES, Place, call, dbus_send,
    expect_available, gdbus, next, owner, payload, property, run_child, run_session, wait,
};
use wire::{Incoming, Kind, Message, Outgoing, Writer};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

#[test]
fn the_tray_talks_to_a_desktop_over_dbus() {
    let _watchdog = common::watchdog!();
    run_session("desktop_session");
}

#[test]
fn a_watcher_without_a_host_does_not_show_the_icon() {
    let _watchdog = common::watchdog!();
    run_session("host_session");
}

#[test]
fn a_changed_menu_is_announced_and_old_clicks_are_dropped() {
    let _watchdog = common::watchdog!();
    run_session("menu_session");
}

#[test]
fn activation_tokens_belong_to_the_next_click() {
    let _watchdog = common::watchdog!();
    run_session("token_session");
}

#[test]
fn icon_events_follow_the_watcher_and_the_host() {
    let _watchdog = common::watchdog!();
    run_session("icon_session");
}

/// Bus riêng mà test tắt được; `dbus-run-session` thì không.
#[test]
fn a_lost_bus_stops_the_tray_once() {
    let _watchdog = common::watchdog!();
    let mut bus = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("không chạy được dbus-daemon");
    let mut address = String::new();
    BufReader::new(bus.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let pid = bus.id().to_string();
    // Test đỏ thì vẫn phải tắt bus.
    let result = std::panic::catch_unwind(|| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .env("DBUS_SESSION_BUS_ADDRESS", address.trim())
            .env("PAVO_TEST_BUS_PID", &pid);
        run_child(&mut command, "lost_bus");
    });
    let _ = bus.kill();
    bus.wait().unwrap();
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn no_session_bus_is_an_error() {
    let _watchdog = common::watchdog!();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/bus");
    run_child(&mut command, "without_a_bus");
}

#[test]
#[ignore = "chạy trong tiến trình con của no_session_bus_is_an_error"]
fn without_a_bus() {
    let result = Tray::new(config(), |_| {}).map(|_| ());
    assert!(
        matches!(result, Err(TrayError::Unavailable(_))),
        "{result:?}"
    );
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

/// Khay của desktop: ghi lại tên D-Bus của icon đăng ký, và có nơi hiển thị hay không.
struct Watcher {
    connection: Arc<Connection>,
    input: Input,
    items: Arc<Mutex<Vec<String>>>,
    host: Arc<AtomicBool>,
}

impl Watcher {
    /// Chạy tới khi mất kết nối.
    fn run(mut self) {
        while let Ok(incoming) = Message::read(&mut self.input) {
            let Incoming::Message(call) = incoming else {
                continue;
            };
            if call.kind != Kind::Call {
                continue;
            }
            let member = call.member.as_deref().unwrap();
            let reply = match (call.interface.as_deref(), member) {
                (Some(WATCHER), "RegisterStatusNotifierItem") => {
                    let name = call.arguments("s", |body| body.str()).unwrap();
                    self.items.lock().unwrap().push(name.to_owned());
                    Outgoing::reply(&call)
                }
                (Some(PROPERTIES), "Get") => {
                    let asked = call.arguments("ss", |body| Ok((body.str()?, body.str()?)));
                    assert_eq!(asked, Ok((WATCHER, "IsStatusNotifierHostRegistered")));
                    let host = self.host.load(Ordering::SeqCst);
                    Outgoing::reply(&call).with("v", |body| {
                        body.signature("b");
                        body.bool(host);
                    })
                }
                _ => Outgoing::error(
                    &call,
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    "không có",
                ),
            };
            if self.connection.send(&reply).is_err() {
                return;
            }
        }
    }
}

struct Desktop {
    connection: Arc<Connection>,
    /// Tên riêng của watcher trên bus.
    unique: String,
    items: Arc<Mutex<Vec<String>>>,
    host: Arc<AtomicBool>,
    watcher: JoinHandle<()>,
    monitor: Monitor,
}

/// Các tín hiệu của menu từ lúc bắt đầu nghe, theo thứ tự.
struct Signals {
    member: &'static str,
    sender: String,
    at: usize,
}

impl Desktop {
    fn start() -> Self {
        Self::with_host(true)
    }

    fn with_host(host: bool) -> Self {
        // Nghe trước khi có watcher, để thấy cả lần đăng ký đầu tiên.
        let monitor = Monitor::start();
        let (connection, mut input) = Connection::session().unwrap();
        let connection = Arc::new(connection);
        let hello = ask(&connection, &mut input, "Hello", "", |_| {});
        let unique = hello.arguments("s", |body| body.str()).unwrap().to_owned();
        connection.wait_for_messages().unwrap();
        // Watcher vừa đóng có thể còn giữ tên thêm chốc lát.
        wait("tên của watcher", || {
            let reply = ask(&connection, &mut input, "RequestName", "su", |body| {
                body.str(WATCHER);
                body.u32(4);
            });
            (reply.arguments("u", |body| body.u32()) == Ok(1)).then_some(())
        });
        let items = Arc::<Mutex<Vec<String>>>::default();
        let host = Arc::new(AtomicBool::new(host));
        let watcher = Watcher {
            connection: connection.clone(),
            input,
            items: items.clone(),
            host: host.clone(),
        };
        Self {
            connection,
            unique,
            items,
            host,
            watcher: std::thread::spawn(move || watcher.run()),
            monitor,
        }
    }

    /// Nơi hiển thị xuất hiện hoặc biến mất; watcher vẫn còn.
    fn set_host(&self, host: bool) {
        self.host.store(host, Ordering::SeqCst);
        let signal = if host {
            "StatusNotifierHostRegistered"
        } else {
            "StatusNotifierHostUnregistered"
        };
        let signal = Outgoing::signal(WATCHER_PATH, WATCHER, signal);
        self.connection.send(&signal).unwrap().unwrap();
    }

    /// Tên của icon đăng ký gần nhất. `busctl` cũng phải thấy đúng lần đăng ký đó.
    fn item(&self) -> String {
        let name = wait("icon đăng ký", || {
            self.items.lock().unwrap().last().cloned()
        });
        let registration = |message: &Value| {
            message["type"] == "method_call"
                && message["member"] == "RegisterStatusNotifierItem"
                && message["path"] == WATCHER_PATH
                && message["interface"] == WATCHER
                && message["destination"] == WATCHER
                && message["sender"] != *self.unique
                && message["payload"] == json!({"type": "s", "data": [name]})
        };
        self.monitor.next("lần đăng ký", &mut 0, registration);
        name
    }

    fn call(
        &self,
        place: Place,
        member: &str,
        types: &str,
        arguments: &[&str],
    ) -> Result<Body, String> {
        call(&self.item(), place, member, types, arguments)
    }

    fn property(&self, place: Place, name: &str) -> Value {
        property(&self.item(), place, name).unwrap()
    }

    fn tooltip(&self) -> (String, String) {
        let tip = self.property(ITEM, "ToolTip");
        assert_eq!(tip["type"], "(sa(iiay)ss)");
        let text = |at: usize| tip["data"][at].as_str().unwrap().to_owned();
        (text(2), text(3))
    }

    fn rows(&self) -> Vec<Row> {
        let layout = self.call(MENU, "GetLayout", "iias", &["0", "-1", "0"]);
        let layout = layout.unwrap();
        assert_eq!(layout.types, "u(ia{sv}av)");
        let row = |value: &Value| {
            assert_eq!(value["type"], "(ia{sv}av)");
            let (id, properties) = (&value["data"][0], &value["data"][1]);
            // Có mà sai kiểu thì khác hẳn với không có.
            let get = |key: &str, kind: &str| {
                let value = properties.get(key)?;
                assert_eq!(value["type"], kind, "{key}");
                Some(value["data"].clone())
            };
            let text = |key: &str| Some(get(key, "s")?.as_str().unwrap().to_owned());
            Row {
                id: id.as_i64().unwrap() as i32,
                label: text("label").unwrap_or_default(),
                separator: text("type").as_deref() == Some("separator"),
                enabled: get("enabled", "b").is_none_or(|value| value == true),
                checked: get("toggle-state", "i").is_some_and(|value| value == 1),
            }
        };
        let rows = layout.data[1][2].as_array().unwrap();
        rows.iter().map(row).collect()
    }

    fn give_token(&self, token: &str) {
        let answer = gdbus(&self.item(), ITEM, "ProvideXdgActivationToken", &[token]);
        assert_eq!(answer.unwrap(), "()");
    }

    fn activate(&self) {
        dbus_send(&self.item(), ITEM, "Activate", &["int32:0", "int32:0"]).unwrap();
    }

    fn number(&self, label: &str) -> i32 {
        let rows = self.rows();
        rows.iter().find(|row| row.label == label).unwrap().id
    }

    fn click(&self, label: &str) {
        self.click_number(self.number(label)).unwrap();
    }

    fn click_number(&self, number: i32) -> Result<(), String> {
        let number = number.to_string();
        let answer = self.call(MENU, "Event", "isvu", &[&number, "clicked", "i", "0", "0"])?;
        assert_eq!(answer.types, "");
        Ok(())
    }

    /// Bấm nhiều mục trong một lời gọi; trả các số không có trong menu.
    fn click_group(&self, numbers: &[i32]) -> Result<Value, String> {
        let mut arguments = vec![numbers.len().to_string()];
        for number in numbers {
            arguments.push(number.to_string());
            arguments.extend(["clicked", "i", "0", "0"].map(Into::into));
        }
        let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
        let answer = self.call(MENU, "EventGroup", "a(isvu)", &arguments)?;
        assert_eq!(answer.types, "ai");
        Ok(answer.data[0].clone())
    }

    fn signals(&self, member: &'static str) -> Signals {
        Signals {
            member,
            sender: owner(&self.item()),
            at: self.monitor.seen(),
        }
    }

    fn next_signal(&self, signals: &mut Signals) -> Body {
        let Signals { member, sender, at } = signals;
        let message = self.monitor.next(member, at, |message| {
            message["type"] == "signal"
                && message["member"] == *member
                && message["sender"] == **sender
                && message["path"] == MENU.0
                && message["interface"] == MENU.1
        });
        payload(&message)
    }

    fn stop(self) {
        self.connection.close();
        self.watcher.join().unwrap();
    }
}

#[derive(Debug)]
struct Row {
    id: i32,
    label: String,
    separator: bool,
    enabled: bool,
    checked: bool,
}

fn config() -> TrayConfig {
    let icon = DecodedImage::from_rgba8(16, 16, [1, 2, 3, 4].repeat(256)).unwrap();
    let menu = TrayMenu::new()
        .item("open", "Mở _tệp")
        .check_item("mute", "Tắt tiếng", true)
        .separator()
        .disabled_item("Đang chạy");
    TrayConfig::new("org.example.App", icon)
        .with_tooltip("<b>đậm</b>")
        .with_menu(menu)
}

fn expect_choice(events: &Receiver<TrayEvent>, expected: &str) {
    let event = next(events);
    assert!(
        matches!(&event, TrayEvent::MenuItem { id, activation_token: None, .. } if id == expected),
        "chờ {expected}, có {event:?}"
    );
}

fn expect_activated(events: &Receiver<TrayEvent>, expected: Option<&str>) {
    let event = next(events);
    assert!(
        matches!(&event, TrayEvent::Activated { activation_token, .. } if activation_token.as_deref() == expected),
        "chờ {expected:?}, có {event:?}"
    );
}

fn tray() -> (Tray, Receiver<TrayEvent>) {
    let (send, events) = channel();
    let tray = Tray::new(config(), move |event| send.send(event).unwrap()).unwrap();
    (tray, events)
}

#[test]
#[ignore = "chạy trong dbus-run-session của a_watcher_without_a_host_does_not_show_the_icon"]
fn host_session() {
    let desktop = Desktop::with_host(false);
    let (tray, events) = tray();
    desktop.item();
    expect_available(&events, false);
    desktop.set_host(true);
    expect_available(&events, true);
    desktop.set_host(false);
    expect_available(&events, false);

    // Watcher mới vẫn không có nơi hiển thị: không báo `true`.
    desktop.stop();
    let desktop = Desktop::with_host(false);
    desktop.item();
    desktop.activate();
    expect_activated(&events, None);
    desktop.set_host(true);
    expect_available(&events, true);
    drop(tray);

    // Đủ cả hai từ đầu: không có tin nào về khay.
    let (_tray, events) = self::tray();
    wait("icon thứ hai", || {
        (desktop.items.lock().unwrap().len() == 2).then_some(())
    });
    desktop.activate();
    expect_activated(&events, None);
}

#[test]
#[ignore = "chạy trong dbus-run-session của a_changed_menu_is_announced_and_old_clicks_are_dropped"]
fn menu_session() {
    let desktop = Desktop::start();
    let (tray, events) = tray();
    let mut properties = desktop.signals("ItemsPropertiesUpdated");
    let mut layout = desktop.signals("LayoutUpdated");

    // Desktop có thể đã tự đảo dấu khi bấm: engine gửi lại dấu của ứng dụng.
    let mute = desktop.number("Tắt tiếng");
    desktop.click("Tắt tiếng");
    expect_choice(&events, "mute");
    let updated = desktop.next_signal(&mut properties);
    assert_eq!(updated.types, "a(ia{sv})a(ias)");
    let state = |row: &Value| {
        let state = row[1].get("toggle-state")?;
        Some((row[0].clone(), state.clone()))
    };
    let states: Vec<_> = updated.data[0].as_array().unwrap().iter().collect();
    assert_eq!(
        states.into_iter().filter_map(state).collect::<Vec<_>>(),
        [(json!(mute), json!({"type": "i", "data": 1}))]
    );
    assert_eq!(updated.data[1], json!([]));

    // Cùng các mục, chỉ đổi chữ và dấu: giữ mã số.
    let old = desktop.rows();
    let renamed = TrayMenu::new()
        .item("open", "Mở lại")
        .check_item("mute", "Tắt tiếng", false)
        .separator()
        .disabled_item("Đã dừng");
    tray.set_menu(renamed).unwrap();
    desktop.next_signal(&mut properties);
    let rows = desktop.rows();
    let numbers = |rows: &[Row]| rows.iter().map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(numbers(&rows), numbers(&old));
    assert_eq!((rows[0].label.as_str(), rows[1].checked), ("Mở lại", false));

    // Mục khác ở đúng chỗ cũ: mã số mới, và cú bấm vào menu cũ bị bỏ.
    let other = TrayMenu::new()
        .item("delete", "Xoá hết")
        .check_item("mute", "Tắt tiếng", false)
        .separator()
        .disabled_item("Đã dừng");
    tray.set_menu(other).unwrap();
    let changed = desktop.next_signal(&mut layout);
    assert_eq!(
        (changed.types.as_str(), &changed.data[1]),
        ("ui", &json!(0))
    );
    let new = numbers(&desktop.rows());
    assert!(
        new.iter().all(|number| !numbers(&old).contains(number)),
        "{new:?}"
    );
    for row in &old {
        assert!(desktop.click_number(row.id).is_err(), "{row:?}");
    }
    // Mục mờ và đường kẻ có trong menu nhưng không chọn được.
    desktop.click_number(new[2]).unwrap();
    desktop.click_number(new[3]).unwrap();
    assert_eq!(
        desktop.click_group(&[old[0].id, new[0]]).unwrap(),
        Value::from(vec![old[0].id])
    );
    assert!(desktop.click_group(&[old[0].id]).is_err());
    expect_choice(&events, "delete");

    // Các lời gọi còn lại mà desktop dùng để đọc menu.
    let (first, second, gone) = (
        new[0].to_string(),
        new[1].to_string(),
        old[0].id.to_string(),
    );
    let label = desktop.call(MENU, "GetProperty", "is", &[&first, "label"]);
    assert_eq!(
        label.unwrap().data,
        [json!({"type": "s", "data": "Xoá hết"})]
    );
    let query = ["1", &second, "1", "label"];
    let group = desktop.call(MENU, "GetGroupProperties", "aias", &query);
    let group = group.unwrap();
    assert_eq!(group.types, "a(ia{sv})");
    let label = json!({"label": {"type": "s", "data": "Tắt tiếng"}});
    assert_eq!(group.data, [json!([[new[1], label]])]);
    let show = desktop.call(MENU, "AboutToShow", "i", &["0"]).unwrap();
    assert_eq!((show.types.as_str(), show.data), ("b", vec![json!(false)]));
    let shown = desktop.call(MENU, "AboutToShowGroup", "ai", &["2", "0", &gone]);
    let shown = shown.unwrap();
    assert_eq!(shown.types, "aiai");
    assert_eq!(shown.data, [json!([]), Value::from(vec![old[0].id])]);
    assert!(events.try_recv().is_err());
}

#[test]
#[ignore = "chạy trong dbus-run-session của activation_tokens_belong_to_the_next_click"]
fn token_session() {
    let desktop = Desktop::start();
    let (_tray, events) = tray();
    let choice = |expected_id: &str, expected: Option<&str>| {
        let event = next(&events);
        assert!(
            matches!(&event, TrayEvent::MenuItem { id, activation_token, .. }
                if id == expected_id && activation_token.as_deref() == expected),
            "chờ {expected_id} {expected:?}, có {event:?}"
        );
    };
    let (open, mute) = (desktop.number("Mở __tệp"), desktop.number("Tắt tiếng"));

    desktop.give_token("menu");
    desktop.click_number(open).unwrap();
    choice("open", Some("menu"));
    for token in ["a", "b"] {
        desktop.give_token(token);
    }
    desktop.click_group(&[open, mute]).unwrap();
    choice("open", Some("a"));
    choice("mute", Some("b"));

    // Token của cú bấm không tới được thì không rơi sang cú bấm sau.
    desktop.give_token("mồ côi");
    assert!(desktop.click_number(9999).is_err());
    desktop.activate();
    expect_activated(&events, None);
    desktop.give_token("quá cũ");
    std::thread::sleep(Duration::from_millis(1100));
    desktop.activate();
    expect_activated(&events, None);
}

#[test]
#[ignore = "chạy trong dbus-run-session của icon_events_follow_the_watcher_and_the_host"]
fn icon_session() {
    let (send, events) = channel();
    let config = config().with_icon_events(true);
    let _tray = Tray::new(config, move |event| send.send(event).unwrap()).unwrap();
    let expect = |expected: bool| {
        let event = next(&events);
        let same = matches!(event, TrayEvent::IconChanged { shown, .. } if shown == expected);
        assert!(same, "chờ {expected}, nhận {event:?}");
    };
    expect(false);
    let desktop = Desktop::start();
    expect(true);
    desktop.set_host(false);
    expect(false);
    desktop.set_host(true);
    expect(true);
    desktop.stop();
    expect(false);
}

#[test]
#[ignore = "chạy trong bus riêng của a_lost_bus_stops_the_tray_once"]
fn lost_bus() {
    let (tray, events) = tray();
    expect_available(&events, false);
    let bus = std::env::var("PAVO_TEST_BUS_PID").unwrap();
    let kill = Command::new("sh")
        .args(["-c", "kill \"$0\"", &bus])
        .status();
    assert!(kill.unwrap().success());
    let lost = std::time::Instant::now();
    let event = next(&events);
    println!("Stopped sau {:?}", lost.elapsed());
    assert!(
        matches!(
            &event,
            TrayEvent::Stopped {
                error: TrayError::Unavailable(_),
                ..
            }
        ),
        "{event:?}"
    );
    assert_eq!(tray.set_tooltip("x"), Err(TrayError::Closed));
    // Tin cuối cùng: hàm của ứng dụng bị thả, kênh đóng.
    assert_eq!(
        events.recv_timeout(LIMIT),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
#[ignore = "chạy trong dbus-run-session của the_tray_talks_to_a_desktop_over_dbus"]
fn desktop_session() {
    let (send, events) = channel();
    let tray = Tray::new(config(), move |event| send.send(event).unwrap()).unwrap();

    // Desktop chưa có khay: không phải lỗi, và icon hiện khi khay tới.
    expect_available(&events, false);
    let desktop = Desktop::start();
    expect_available(&events, true);

    let id = desktop.property(ITEM, "Id");
    assert_eq!(id, json!({"type": "s", "data": "org.example.App"}));
    let icons = desktop.property(ITEM, "IconPixmap");
    assert_eq!(icons["type"], "a(iiay)");
    assert_eq!(icons["data"], json!([[16, 16, ([4, 1, 2, 3].repeat(256))]]));
    // Chữ thuần: không nằm ở phần mô tả, nơi desktop đọc thẻ HTML.
    assert_eq!(desktop.tooltip(), ("<b>đậm</b>".into(), String::new()));

    let rows = desktop.rows();
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(rows[0].label, "Mở __tệp");
    assert!(rows[0].enabled && !rows[0].checked);
    assert_eq!(rows[1].label, "Tắt tiếng");
    assert!(rows[1].checked);
    assert!(rows[2].separator);
    assert_eq!(rows[3].label, "Đang chạy");
    assert!(!rows[3].enabled);

    // GLib và libdbus đọc cùng câu trả lời như sd-bus.
    let name = desktop.item();
    let id = gdbus(&name, (ITEM.0, PROPERTIES), "Get", &[ITEM.1, "Id"]);
    assert_eq!(id.unwrap(), "(<'org.example.App'>,)");
    let layout = gdbus(&name, MENU, "GetLayout", &["0", "-1", "[]"]).unwrap();
    assert!(layout.contains("'label': <'Mở __tệp'>"), "{layout}");
    let query = ["int32:0", "int32:-1", "array:string:"];
    let layout = dbus_send(&name, MENU, "GetLayout", &query).unwrap();
    assert!(layout.contains("string \"Mở __tệp\""), "{layout}");
    let monitor = Listener::dbus_monitor();

    desktop.activate();
    let event = next(&events);
    assert!(
        matches!(
            event,
            TrayEvent::Activated {
                activation_token: None,
                ..
            }
        ),
        "{event:?}"
    );
    desktop.give_token("token-1");
    desktop.activate();
    let event = next(&events);
    assert!(
        matches!(&event, TrayEvent::Activated { activation_token: Some(token), .. } if token == "token-1"),
        "{event:?}"
    );
    desktop.click("Mở __tệp");
    expect_choice(&events, "open");
    desktop.click("Tắt tiếng");
    expect_choice(&events, "mute");
    assert!(desktop.rows()[1].checked, "dấu là của ứng dụng");

    tray.set_tooltip("mới").unwrap();
    monitor.wait_for(&["signal", "path=/StatusNotifierItem", "member=NewToolTip"]);
    wait("tooltip mới", || {
        (desktop.tooltip().0 == "mới").then_some(())
    });
    tray.set_menu(TrayMenu::new().item("quit", "Thoát"))
        .unwrap();
    monitor.wait_for(&["signal", "path=/MenuBar", "member=LayoutUpdated"]);
    wait("menu mới", || (desktop.rows().len() == 1).then_some(()));
    desktop.click("Thoát");
    expect_choice(&events, "quit");

    // Khay khởi động lại: icon tự đăng ký lại, với trạng thái mới nhất.
    desktop.stop();
    expect_available(&events, false);
    tray.set_tooltip("đổi lúc vắng").unwrap();
    let desktop = Desktop::start();
    expect_available(&events, true);
    wait("tooltip sau khi trở lại", || {
        (desktop.tooltip().0 == "đổi lúc vắng").then_some(())
    });

    monitor.wait_for(&["method call", "member=RegisterStatusNotifierItem"]);

    let name = desktop.item();
    property(&name, ITEM, "Id").unwrap();
    drop(tray);
    let gone = property(&name, ITEM, "Id");
    assert!(gone.is_err(), "icon còn trên D-Bus sau khi thả: {gone:?}");
    assert!(events.try_recv().is_err());
}
