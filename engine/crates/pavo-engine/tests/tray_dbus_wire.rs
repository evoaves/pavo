//! Phần D-Bus tự viết của khay Linux (`platform/tray/linux/`): những gì `tests/tray_dbus.rs` chưa hỏi tới.
//!
//! Phần đầu hỏi khay qua một bus thật (`dbus-run-session`) bằng phần mềm của người khác (`tray_support`); câu trả lời chờ đợi được ghi lại
//! từ bản khay dùng `zbus`. Phần giữa đòi bộ đọc của khay và `dbus-daemon` cùng phán quyết về cùng các byte. Phần sau gửi byte thô: qua bus
//! thật, và từ một bus giả gửi được cả những gì bus thật không bao giờ chuyển.
//!
//! Máy thiếu công cụ thì test ĐỎ, không bỏ qua.
#![cfg(all(feature = "tray", target_os = "linux"))]

mod common;
mod tray_support;

#[allow(dead_code)]
#[path = "../src/platform/tray/linux/sample.rs"]
mod sample;
#[allow(dead_code)]
#[path = "../src/platform/tray/linux/wire.rs"]
mod wire;

use std::io::{ErrorKind, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::process::Command;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::time::{Duration, Instant};

use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::platform::tray::{Tray, TrayConfig, TrayError, TrayEvent, TrayMenu};
use sample::{Order, Sample, Values, values};
use serde_json::{Value, json};
use tray_support::{
    BUS, ITEM, LIMIT, MENU, Monitor, PROPERTIES, call, expect_available, next, run_child,
    run_session,
};
use wire::{Incoming, Kind, Message, Outgoing};

const INTROSPECTABLE: &str = "org.freedesktop.DBus.Introspectable";
const PEER: &str = "org.freedesktop.DBus.Peer";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

fn tray() -> (Tray, Receiver<TrayEvent>) {
    let (send, events) = channel();
    let icon = DecodedImage::from_rgba8(16, 16, [1, 2, 3, 4].repeat(256)).unwrap();
    let menu = TrayMenu::new()
        .item("open", "Mở")
        .check_item("mute", "Tắt tiếng", true);
    let config = TrayConfig::new("org.example.App", icon)
        .with_tooltip("chữ")
        .with_menu(menu);
    let tray = Tray::new(config, move |event| {
        let _ = send.send(event);
    });
    (tray.unwrap(), events)
}

/// Tên D-Bus của icon trên bus này.
fn item_name() -> String {
    let names = call(BUS, ("/org/freedesktop/DBus", BUS), "ListNames", "", &[]).unwrap();
    let names = names.data[0].as_array().unwrap().iter();
    let mut items = names
        .map(|name| name.as_str().unwrap())
        .filter(|name| name.starts_with("org.kde.StatusNotifierItem-"));
    let item = items.next().expect("icon không có tên trên bus");
    assert_eq!(items.next(), None);
    item.to_owned()
}

#[test]
fn every_call_gets_the_answer_that_the_protocol_wants() {
    let _watchdog = common::watchdog!();
    run_session("answers_session");
}

#[test]
#[ignore = "chạy trong dbus-run-session của every_call_gets_the_answer_that_the_protocol_wants"]
fn answers_session() {
    const NO_ITEM: Result<&str, &str> = Err("InvalidArgs: no such menu item");
    let monitor = Monitor::start();
    let (_tray, _events) = tray();
    let name = &*item_name();
    // `Ok`: chữ ký của câu trả lời. `Err`: tên lỗi và phần đầu của lời.
    let check = |path: &str,
                 interface: &str,
                 member: &str,
                 types: &str,
                 arguments: &[&str],
                 expected: Result<&str, &str>| {
        let place = format!("{path} {interface} {member} {types} {arguments:?}");
        match expected {
            Ok(expected) => {
                let answer = call(name, (path, interface), member, types, arguments);
                let answer = answer.unwrap_or_else(|error| panic!("{place}: {error}"));
                assert_eq!(answer.types, expected, "{place}");
            }
            Err(expected) => {
                let text = monitor.failure(name, (path, interface), member, types, arguments);
                let expected = format!("org.freedesktop.DBus.Error.{expected}");
                assert!(text.starts_with(&expected), "{place}: {text}");
            }
        }
    };
    let nowhere = "/khong/co";
    check(nowhere, PEER, "Ping", "", &[], Ok(""));
    check(nowhere, PEER, "Ping", "i", &["1"], Ok(""));
    check(nowhere, PEER, "GetMachineId", "", &[], Ok("s"));
    let expected = Err("UnknownMethod: Unknown method 'Pong'");
    check(nowhere, PEER, "Pong", "", &[], expected);
    let expected = Err("UnknownObject: Unknown object '/khong/co'");
    check(nowhere, INTROSPECTABLE, "Introspect", "", &[], expected);
    check(nowhere, "a.b", "C", "", &[], Err("UnknownObject"));
    let expected = Err("UnknownInterface: Unknown interface 'a.b'");
    check("/", "a.b", "C", "", &[], expected);
    let zeros = &["0", "0"];
    for path in ["/", MENU.0] {
        let expected = Err("UnknownInterface");
        check(path, ITEM.1, "Activate", "ii", zeros, expected);
    }
    for member in ["ContextMenu", "SecondaryActivate", "Scroll", "activate"] {
        let expected = Err("UnknownMethod");
        check(ITEM.0, ITEM.1, member, "ii", zeros, expected);
    }
    for (types, arguments) in [
        ("i", &["0"][..]),
        ("ui", zeros),
        ("", &[]),
        ("iii", &["0", "0", "0"]),
    ] {
        let expected = Err("InvalidArgs");
        check(ITEM.0, ITEM.1, "Activate", types, arguments, expected);
    }
    // Không công cụ nào chịu gửi lời gọi thiếu giao diện.
    let mut raw = Raw::session();
    let serial = raw.send(&Sample {
        path: ITEM.0,
        member: "Activate",
        destination: name,
        types: "ii",
        body: values(Order::Little, two_zeros),
        ..Sample::default()
    });
    let answer = raw.seen_reply(&monitor, serial);
    assert_eq!(answer["error_name"], "org.freedesktop.DBus.Error.Failed");
    assert_eq!(answer["payload"]["data"], json!(["Missing interface"]));

    let (path, menu) = MENU;
    let layout = "u(ia{sv}av)";
    let query = &["9999", "-1", "0"];
    check(path, menu, "GetLayout", "iias", query, NO_ITEM);
    let query = &["1", "-1", "0"];
    check(path, menu, "GetLayout", "iias", query, Ok(layout));
    let query = &["0", "0", "0"];
    check(path, menu, "GetLayout", "iias", query, Ok(layout));
    let default = Err("InvalidArgs: the property has its default value");
    check(path, menu, "GetProperty", "is", &["1", "enabled"], default);
    check(path, menu, "GetProperty", "is", &["9999", "label"], NO_ITEM);
    let query = &["0", "children-display"];
    check(path, menu, "GetProperty", "is", query, Ok("v"));
    let event = &["0", "clicked", "i", "0", "0"];
    check(path, menu, "Event", "isvu", event, NO_ITEM);
    let event = &["0", "opened", "i", "0", "0"];
    check(path, menu, "Event", "isvu", event, Ok(""));
    let event = &["9999", "hovered", "i", "0", "0"];
    check(path, menu, "Event", "isvu", event, NO_ITEM);
    check(path, menu, "EventGroup", "a(isvu)", &["0"], Ok("ai"));
    check(path, menu, "AboutToShow", "i", &["9999"], NO_ITEM);
    check(path, menu, "AboutToShowGroup", "ai", &["0"], Ok("aiai"));
    check(
        path,
        menu,
        "AboutToShowGroup",
        "ai",
        &["1", "9999"],
        NO_ITEM,
    );

    let unknown = |name: &str| format!("UnknownProperty: Unknown property '{name}'");
    for (path, own) in [ITEM, MENU, ("/", PEER)] {
        for known in [own, PEER, INTROSPECTABLE, PROPERTIES] {
            check(path, PROPERTIES, "GetAll", "s", &[known], Ok("a{sv}"));
        }
        let status = unknown("Status");
        let expected = if path == "/" { Err(&*status) } else { Ok("v") };
        check(path, PROPERTIES, "Get", "ss", &[own, "Status"], expected);
        let nope = unknown("Nope");
        check(path, PROPERTIES, "Get", "ss", &[own, "Nope"], Err(&nope));
        for bad in ["", "ab", ".a.b", "a..b", "1a.b", "a-b.c"] {
            let expected = Err("InvalidArgs");
            check(path, PROPERTIES, "GetAll", "s", &[bad], expected);
            check(path, PROPERTIES, "Get", "ss", &[bad, "Status"], expected);
        }
        let expected = Err("UnknownInterface");
        check(path, PROPERTIES, "GetAll", "s", &["a.b"], expected);
        check(path, PROPERTIES, "Get", "ss", &["a.b", "Nope"], expected);
        let set = &["a.b", "Nope", "s", "x"];
        check(path, PROPERTIES, "Set", "ssv", set, expected);
        let set = &[own, "Status", "s", "x"];
        check(path, PROPERTIES, "Set", "ssv", set, Err(&status));
        check(path, PROPERTIES, "Nope", "", &[], Err("UnknownMethod"));
    }

    // Hỏi cả hai số và tên: số lạ bị bỏ, số lặp lại được trả lại lần nữa, tên lạ bị bỏ.
    let query = [
        "4",
        "9999",
        "2",
        "2",
        "0",
        "3",
        "label",
        "toggle-state",
        "nope",
    ];
    let rows = call(name, MENU, "GetGroupProperties", "aias", &query).unwrap();
    assert_eq!(rows.types, "a(ia{sv})");
    let rows = rows.data[0].as_array().unwrap();
    assert_eq!(
        rows.iter().map(|row| row[0].clone()).collect::<Vec<_>>(),
        [2, 2, 0]
    );
    let size = |row: usize| rows[row][1].as_object().unwrap().len();
    assert_eq!((size(0), size(2)), (2, 0));

    for (path, interface) in [ITEM, MENU] {
        let all = call(name, (path, PROPERTIES), "GetAll", "s", &[interface]).unwrap();
        let all = all.data[0].as_object().unwrap().iter();
        let mut own: Vec<_> = all
            .map(|(name, value)| (name.clone(), value["type"].as_str().unwrap().to_owned()))
            .collect();
        own.sort();
        // Cùng tên và kiểu với những gì XML khai.
        let xml = introspect(name, path);
        let mut declared: Vec<_> = xml.lines().filter_map(declared_property).collect();
        declared.sort();
        assert_eq!(own, declared);
        assert!(!own.is_empty());
        for standard in [interface, PEER, PROPERTIES, INTROSPECTABLE] {
            assert!(
                xml.contains(&format!("<interface name=\"{standard}\">")),
                "{xml}"
            );
        }
        // Khay không gửi `PropertiesChanged`; không khai thì bên gọi được tin rằng có, và giữ giá trị cũ.
        let annotation = "org.freedesktop.DBus.Property.EmitsChangedSignal\" value=\"";
        assert!(xml.contains(annotation), "{xml}");
        assert!(!xml.contains(&format!("{annotation}true")), "{xml}");
        // Gốc mô tả luôn các đối tượng con.
        let root = introspect(name, "/");
        assert!(
            root.contains(&format!("<node name=\"{}\">", &path[1..])),
            "{root}"
        );
        assert_eq!(
            root.matches("<node").count(),
            root.matches("</node>").count()
        );
        // Hai bộ đọc XML của người khác hiểu nó.
        for tool in [
            &[
                "gdbus",
                "introspect",
                "--session",
                "--dest",
                name,
                "--object-path",
                path,
            ][..],
            &["busctl", "--user", "introspect", name, path],
        ] {
            let output = Command::new(tool[0]).args(&tool[1..]).output().unwrap();
            let text = String::from_utf8(output.stdout).unwrap();
            let errors = String::from_utf8(output.stderr).unwrap();
            assert!(output.status.success(), "{tool:?}: {errors}");
            for (property, _) in &declared {
                assert!(text.contains(&**property), "{tool:?} {property}: {text}");
            }
            assert!(text.contains(interface), "{tool:?}: {text}");
        }
    }
}

fn two_zeros(body: &mut Values) {
    body.i32(0);
    body.i32(0);
}

fn introspect(name: &str, path: &str) -> String {
    let xml = call(name, (path, INTROSPECTABLE), "Introspect", "", &[]).unwrap();
    xml.data[0].as_str().unwrap().to_owned()
}

/// Tên và kiểu của một dòng `<property name=".." type=".." ..>`.
fn declared_property(line: &str) -> Option<(String, String)> {
    let mut words = line.trim().strip_prefix("<property ")?.split('"');
    Some((words.nth(1)?.into(), words.nth(1)?.into()))
}

/// Một đầu nối thô tới bus hay tới khay: gửi được cả những byte mà không công cụ nào chịu gửi.
struct Raw {
    stream: UnixStream,
    serial: u32,
    /// Tên riêng trên bus; bus giả thì không có.
    name: String,
}

impl Raw {
    /// Nối tới bus thật của phiên.
    fn session() -> Self {
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap();
        let options = address.strip_prefix("unix:").unwrap().split(',');
        let path = options
            .filter_map(|option| option.strip_prefix("path="))
            .next();
        let mut raw = Self::new(UnixStream::connect(path.expect(&address)).unwrap());
        raw.write(b"\0AUTH EXTERNAL\r\nDATA\r\nBEGIN\r\n");
        assert_eq!(raw.line(), "DATA");
        assert!(raw.line().starts_with("OK "));
        let serial = raw.send(&ask_bus("Hello"));
        let hello = raw.reply_to(serial);
        raw.name = hello.arguments("s", |body| body.str()).unwrap().to_owned();
        raw
    }

    fn new(stream: UnixStream) -> Self {
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        Self {
            stream,
            serial: 0,
            name: String::new(),
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        self.stream.write_all(bytes).unwrap();
    }

    /// Gửi với số kế tiếp, và trả số đó.
    fn send(&mut self, message: &Sample<'_>) -> u32 {
        self.serial += 1;
        let serial = self.serial;
        let message = Sample {
            serial,
            ..message.clone()
        };
        self.write(&message.bytes());
        serial
    }

    fn line(&mut self) -> String {
        let mut line = Vec::new();
        while !line.ends_with(b"\r\n") {
            let mut byte = [0];
            std::io::Read::read_exact(&mut self.stream, &mut byte).unwrap();
            line.extend(byte);
        }
        String::from_utf8(line).unwrap().trim_end().to_owned()
    }

    /// Thông điệp kế tiếp; `None`: đầu kia đã đóng.
    fn next(&mut self) -> Option<Message> {
        match Message::read(&mut self.stream) {
            Ok(Incoming::Message(message)) => {
                message.check_body().unwrap();
                Some(message)
            }
            Ok(other) => panic!("{other:?}"),
            Err(error) => {
                let gone = [ErrorKind::UnexpectedEof, ErrorKind::ConnectionReset];
                assert!(gone.contains(&error.kind()), "{error:?}");
                None
            }
        }
    }

    /// Câu trả lời của lời gọi số `serial`; bỏ mọi thứ khác tới trước nó.
    fn reply_to(&mut self, serial: u32) -> Message {
        loop {
            let message = self.next().expect("mất kết nối khi chờ trả lời");
            if message.reply_to == Some(serial) {
                return message;
            }
        }
    }

    /// Câu trả lời của lời gọi số `serial`, như `busctl` thấy trên bus.
    fn seen_reply(&self, monitor: &Monitor, serial: u32) -> Value {
        monitor.next("câu trả lời", &mut 0, |message| {
            message["destination"] == *self.name && message["reply_cookie"] == serial
        })
    }

    /// Khay còn trả lời ngay sau mọi thứ đã gửi. Trả những thông điệp khác tới trước.
    fn ping(&mut self, name: Option<&str>) -> Vec<Message> {
        let serial = self.send(&Sample {
            path: ITEM.0,
            interface: PEER,
            member: "Ping",
            destination: name.unwrap_or_default(),
            sender: if name.is_some() { "" } else { ":1.7" },
            ..Sample::default()
        });
        let mut others = Vec::new();
        loop {
            let message = self.next().expect("khay đã đóng kết nối");
            if message.reply_to == Some(serial) {
                assert_eq!(message.kind, Kind::Return);
                return others;
            }
            others.push(message);
        }
    }
}

/// Lời gọi không đối số tới chính bus.
fn ask_bus(member: &str) -> Sample<'_> {
    Sample {
        path: "/org/freedesktop/DBus",
        interface: BUS,
        member,
        destination: BUS,
        ..Sample::default()
    }
}

#[test]
fn strange_messages_through_a_real_bus_do_not_stop_the_tray() {
    let _watchdog = common::watchdog!();
    run_session("strange_session");
}

#[test]
#[ignore = "chạy trong dbus-run-session của strange_messages_through_a_real_bus_do_not_stop_the_tray"]
fn strange_session() {
    let monitor = Monitor::start();
    let (_tray, events) = tray();
    // Bus này không có khay nào của desktop.
    expect_available(&events, false);
    let name = &*item_name();
    let mut raw = Raw::session();
    let activate = Sample {
        path: ITEM.0,
        interface: ITEM.1,
        member: "Activate",
        destination: name,
        types: "ii",
        body: values(Order::Little, two_zeros),
        ..Sample::default()
    };

    // Thứ tự byte khác.
    let serial = raw.send(&Sample {
        order: Order::Big,
        body: values(Order::Big, two_zeros),
        ..activate.clone()
    });
    let answer = raw.seen_reply(&monitor, serial);
    assert_eq!(answer["type"], "method_return", "{answer}");
    expect_activated(&events);

    // Không chờ trả lời: việc vẫn làm, nhưng không có câu trả lời nào, kể cả lỗi.
    let quiet = ["Activate", "Nope"].map(|member| {
        raw.send(&Sample {
            flags: 1,
            member,
            ..activate.clone()
        })
    });
    let others = raw.ping(Some(name));
    assert!(
        others.iter().all(|message| match message.reply_to {
            None => true,
            Some(serial) => !quiet.contains(&serial),
        }),
        "{others:?}"
    );
    raw.seen_reply(&monitor, raw.serial);
    for serial in quiet {
        let answers = monitor.all(0, |message| {
            message["destination"] == *raw.name && message["reply_cookie"] == serial
        });
        assert!(answers.is_empty(), "{answers:?}");
    }
    expect_activated(&events);

    // Cờ lạ.
    let serial = raw.send(&Sample {
        flags: 0xf0,
        ..activate.clone()
    });
    let answer = raw.seen_reply(&monitor, serial);
    assert_eq!(answer["type"], "method_return", "{answer}");
    expect_activated(&events);

    // Quá trần của khay, nhưng bus vẫn chuyển.
    let token = "x".repeat(3 * 1024 * 1024);
    let serial = raw.send(&Sample {
        member: "ProvideXdgActivationToken",
        types: "s",
        body: values(Order::Little, |body| body.text(&token)),
        ..activate.clone()
    });
    let answer = raw.seen_reply(&monitor, serial);
    assert_eq!(
        answer["error_name"],
        "org.freedesktop.DBus.Error.LimitsExceeded"
    );

    // Loại thông điệp chưa có trong giao thức. Bus có thể đóng kết nối của bên gửi, nên dùng một đầu nối riêng.
    let mut other = Raw::session();
    other.send(&Sample {
        kind: 9,
        ..activate.clone()
    });

    raw.ping(Some(name));
    raw.send(&activate);
    expect_activated(&events);
    assert_eq!(events.try_recv().ok(), None);
}

#[test]
fn a_real_bus_judges_messages_as_the_tray_does() {
    let _watchdog = common::watchdog!();
    run_session("judged_session");
}

/// `dbus-daemon` đóng kết nối của ai gửi thông điệp trái giao thức.
struct Judge(Option<Raw>);

impl Judge {
    fn accepts(&mut self, bytes: &[u8]) -> bool {
        const LAST: u32 = 0xdead_beef;
        let raw = self.0.get_or_insert_with(Raw::session);
        let last = Sample {
            serial: LAST,
            ..ask_bus("GetId")
        };
        // Đang gửi mà bus đóng thì lần đọc dưới đây thấy.
        let _ = raw.stream.write_all(&[bytes, &last.bytes()].concat());
        loop {
            match Message::read(&mut raw.stream) {
                Ok(Incoming::Message(message)) if message.reply_to == Some(LAST) => return true,
                Ok(_) => {}
                Err(error) => {
                    let gone = [ErrorKind::UnexpectedEof, ErrorKind::ConnectionReset];
                    assert!(gone.contains(&error.kind()), "{error:?}: {bytes:?}");
                    self.0 = None;
                    return false;
                }
            }
        }
    }
}

/// Phán quyết của bộ đọc của khay.
fn own_verdict(bytes: &[u8]) -> Result<(), String> {
    match Message::read(&mut &*bytes) {
        Ok(Incoming::Message(message)) => message.check_body().map_err(|error| error.0.to_owned()),
        Ok(Incoming::TooLarge(_)) => Err("too large".to_owned()),
        Ok(Incoming::Ignored(error)) => Err(error.0.to_owned()),
        Err(error) => Err(error.to_string()),
    }
}

/// Độ dài cả thông điệp theo 16 byte đầu.
fn declared_length(bytes: &[u8]) -> usize {
    let number = |at: usize| {
        let number = bytes[at..at + 4].try_into().unwrap();
        let little = bytes[0] == b'l';
        (if little {
            u32::from_le_bytes(number)
        } else {
            u32::from_be_bytes(number)
        }) as usize
    };
    (16 + number(12)).next_multiple_of(8) + number(4)
}

#[test]
#[ignore = "chạy trong dbus-run-session của a_real_bus_judges_messages_as_the_tray_does"]
fn judged_session() {
    let mut judge = Judge(None);
    for sample in sample::ORDERS.into_iter().flat_map(sample::samples) {
        assert_eq!(own_verdict(&sample), Ok(()));
        assert!(judge.accepts(&sample), "{sample:?}");
    }
    for (types, body, valid) in sample::bodies().into_iter().chain(sample::nested()) {
        let bytes = sample::event(&types, &body);
        let length = body.len();
        assert_eq!(own_verdict(&bytes).is_ok(), valid, "{types} {length}");
        // `h` là chỉ số của một tệp gửi kèm. Khay không thương lượng việc gửi tệp nên không chỉ số nào đúng; bus thì không đối chiếu.
        let bus = valid || types == "h";
        assert_eq!(judge.accepts(&bytes), bus, "bus: {types} {length}");
    }

    // Khay gửi gì thì `busctl` đọc ra đúng thứ đó.
    let monitor = Monitor::start();
    let call = Outgoing::call("a.b", "/x", "a.b.C", "D").with("sua(ia{sv})b", |body| {
        body.str("chữ");
        body.u32(7);
        body.array(8, |body| {
            body.structure();
            body.i32(-1);
            body.array(8, |body| {
                body.structure();
                body.str("k");
                body.signature("i");
                body.i32(9);
            });
        });
        body.bool(true);
    });
    assert!(judge.accepts(&call.encode(3).unwrap()));
    let seen = monitor.next("lời gọi", &mut 0, |message| message["member"] == "D");
    assert_eq!(seen["destination"], "a.b");
    assert_eq!(seen["path"], "/x");
    assert_eq!(seen["interface"], "a.b.C");
    assert_eq!(seen["cookie"], 3);
    let body = json!(["chữ", 7, [[-1, {"k": {"type": "i", "data": 9}}]], true]);
    assert_eq!(
        seen["payload"],
        json!({"type": "sua(ia{sv})b", "data": body})
    );
    drop(monitor);

    // Byte đảo ngẫu nhiên.
    let started = Instant::now();
    let (mut accepted, mut refused, mut cut, mut differ) = (0, 0, 0, 0);
    // Một phần tư là đủ mọi mẫu mà không lâu; cả 60000 đã được so một lần, cùng kết quả.
    for bytes in sample::damaged().into_iter().step_by(4) {
        let verdict = own_verdict(&bytes);
        // Thứ tự byte lạ thì các số sau đó không có nghĩa, và bus từ chối ngay.
        let readable = matches!(bytes[0], b'l' | b'B');
        let length = if readable {
            declared_length(&bytes)
        } else {
            bytes.len()
        };
        if length > bytes.len() {
            // Khai dài hơn dữ liệu: bus chỉ chờ thêm, không có phán quyết.
            cut += 1;
            continue;
        }
        let bus = judge.accepts(&bytes[..length]);
        match &verdict {
            Ok(()) => accepted += 1,
            Err(_) => refused += 1,
        }
        if bus != verdict.is_ok() {
            differ += 1;
            assert!(
                may_differ(&verdict, &bytes),
                "bus: {bus}, khay: {verdict:?}: {bytes:?}"
            );
        }
    }
    println!(
        "nhận {accepted}, từ chối {refused}, cụt {cut}, khác bus {differ}, {:?}",
        started.elapsed()
    );
    assert!(accepted > 1000 && refused > 1000);
}

/// Những chỗ duy nhất mà khay được khác `dbus-daemon`, vì khay theo đúng lời đặc tả hơn.
fn may_differ(verdict: &Result<(), String>, bytes: &[u8]) -> bool {
    match verdict.as_ref().map_err(|problem| &**problem) {
        // Mã trường 10 không có trong đặc tả, nên phải bỏ qua; `dbus-daemon` dùng nó cho riêng mình và đòi kiểu khác.
        Ok(()) => bytes.windows(4).any(|field| field == b"\x0a\x01s\0"),
        // Loại lạ: phải bỏ qua, và khay bỏ qua đúng một thông điệp đó.
        Err("unknown message type") => true,
        // Như `h` ở trên.
        Err("a file descriptor did not arrive") => true,
        // Tên riêng phải có dấu chấm; `dbus-daemon` không đòi.
        Err("a header field has an invalid name") => bytes
            .windows(5)
            .any(|name| name[0] == b':' && name[4] == 0 && !name.contains(&b'.')),
        Err(_) => false,
    }
}

fn expect_activated(events: &Receiver<TrayEvent>) {
    let event = next(events);
    assert!(matches!(event, TrayEvent::Activated { .. }), "{event:?}");
}

/// Chạy test `name` (bị `#[ignore]`) trong một tiến trình con mà bus của phiên là socket của chính test đó. Địa chỉ đầu không nối được,
/// địa chỉ sau có ký tự thoát.
fn run_with_own_bus(name: &str) {
    let socket = format!("pavo tray {name}-{}", std::process::id());
    let address = format!(
        "unix:path=/nonexistent/bus;unix:abstract={}",
        socket.replace(' ', "%20")
    );
    let mut command = Command::new(std::env::current_exe().unwrap());
    command
        .env("DBUS_SESSION_BUS_ADDRESS", address)
        .env("PAVO_TEST_SOCKET", socket);
    run_child(&mut command, name);
}

fn own_listener() -> UnixListener {
    let socket = std::env::var("PAVO_TEST_SOCKET").unwrap();
    UnixListener::bind_addr(&SocketAddr::from_abstract_name(socket).unwrap()).unwrap()
}

/// Bus giả của chính test: gửi được mọi byte tới khay.
#[test]
fn a_hostile_bus_cannot_harm_the_application() {
    let _watchdog = common::watchdog!();
    run_with_own_bus("hostile_bus");
}

/// Trả lời `call` như bus hay như khay của desktop.
fn answer(bus: &mut Raw, call: &Message, sender: &str, types: &str, write: impl Fn(&mut Values)) {
    bus.send(&Sample {
        kind: 2,
        reply_to: call.serial,
        sender,
        types,
        body: values(Order::Little, write),
        ..Sample::default()
    });
}

/// Nhận khay ở đầu bus: xác thực, rồi trả lời các bước chào. Trả đầu nối và tên mà icon đăng ký.
fn welcome(listener: &UnixListener) -> (Raw, String) {
    let mut bus = Raw::new(listener.accept().unwrap().0);
    assert_eq!(bus.line(), "\0AUTH EXTERNAL");
    bus.write(b"DATA\r\n");
    assert_eq!(bus.line(), "DATA");
    bus.write(b"OK 0123456789abcdef0123456789abcdef\r\n");
    assert_eq!(bus.line(), "BEGIN");
    let mut name = String::new();
    for expected in ["Hello", "RequestName", "AddMatch", "AddMatch", "AddMatch"] {
        // Lời gọi của desktop và câu trả lời giả tới giữa chừng.
        let call = bus.next().unwrap();
        assert_eq!(call.member.as_deref(), Some(expected));
        if expected == "RequestName" {
            let asked = call.arguments("su", |body| Ok((body.str()?.to_owned(), body.u32()?)));
            name = asked.unwrap().0;
            let early = bus.send(&Sample {
                path: "/",
                interface: PEER,
                member: "Ping",
                sender: ":1.7",
                ..Sample::default()
            });
            assert_eq!(bus.reply_to(early).kind, Kind::Return);
            bus.send(&Sample {
                kind: 3,
                error: "a.b.Forged",
                reply_to: call.serial,
                sender: ":1.7",
                types: "s",
                body: values(Order::Little, |body| body.text("giả")),
                ..Sample::default()
            });
        }
        // Tín hiệu mang số trả lời: đặc tả đòi bỏ qua số đó, nên đây không phải câu trả lời.
        bus.send(&Sample {
            kind: 4,
            path: "/",
            interface: "a.b",
            member: "C",
            reply_to: call.serial,
            sender: BUS,
            ..Sample::default()
        });
        match expected {
            "Hello" => answer(&mut bus, &call, BUS, "s", |body| body.text(":1.5")),
            "RequestName" => answer(&mut bus, &call, BUS, "u", |body| body.u32(1)),
            _ => answer(&mut bus, &call, BUS, "", |_| {}),
        }
    }
    (bus, name)
}

/// Trả lời một lần đăng ký và câu hỏi về nơi hiển thị.
fn accept_item(bus: &mut Raw, name: &str) {
    accept_registration(bus, name);
    answer_host(bus, true);
}

fn accept_registration(bus: &mut Raw, name: &str) {
    let call = bus.next().unwrap();
    assert_eq!(call.member.as_deref(), Some("RegisterStatusNotifierItem"));
    assert_eq!(call.arguments("s", |body| body.str()), Ok(name));
    answer(bus, &call, ":1.2", "", |_| {});
}

fn next_get(bus: &mut Raw) -> Message {
    let call = bus.next().unwrap();
    assert_eq!(call.member.as_deref(), Some("Get"));
    call
}

fn answer_host(bus: &mut Raw, host: bool) {
    let call = next_get(bus);
    answer(bus, &call, ":1.2", "v", |body| {
        body.types("b");
        body.u32(host.into());
    });
}

/// Tin của bus rằng khay của desktop đổi chủ.
fn change_watcher(bus: &mut Raw, sender: &str, old: &str, new: &str) {
    bus.send(&Sample {
        kind: 4,
        path: "/org/freedesktop/DBus",
        interface: BUS,
        member: "NameOwnerChanged",
        sender,
        types: "sss",
        body: values(Order::Little, |body| {
            for text in [WATCHER, old, new] {
                body.text(text);
            }
        }),
        ..Sample::default()
    });
}

#[test]
#[ignore = "chạy trong tiến trình con của a_hostile_bus_cannot_harm_the_application"]
fn hostile_bus() {
    let listener = own_listener();
    let starting = std::thread::spawn(tray);
    let (mut bus, name) = welcome(&listener);
    let (tray, events) = starting.join().unwrap();
    accept_item(&mut bus, &name);

    let good = Sample {
        path: MENU.0,
        interface: MENU.1,
        member: "Event",
        sender: ":1.7",
        types: "isvu",
        body: values(Order::Little, |body| {
            body.i32(1);
            body.text("clicked");
            body.types("i");
            body.i32(0);
            body.u32(0);
        }),
        ..Sample::default()
    };
    let good = good.bytes();
    // Thân hỏng: khay trả lỗi. Header hỏng hoặc loại lạ: khay lặng lẽ bỏ qua.
    let mut damaged = Vec::new();
    let length = good.len();
    // NUL cuối của tên, độ dài chữ ký, chữ ký, phần đệm.
    for (back, value) in [(13, 1), (12, 2), (11, b'v'), (9, 0xff)] {
        let mut bytes = good.clone();
        bytes[length - back] = value;
        damaged.push(bytes);
    }
    for (at, value) in [(1, 0), (1, 200), (8, 0), (16, 0), (17, 9)] {
        let mut bytes = good.clone();
        if at == 8 {
            bytes[8..12].fill(0);
        } else {
            bytes[at] = value;
        }
        damaged.push(bytes);
    }
    let mut refused = 0;
    for bytes in damaged {
        bus.write(&bytes);
        for answer in bus.ping(None) {
            assert_eq!(
                answer.error.as_deref(),
                Some("org.freedesktop.DBus.Error.InvalidArgs")
            );
            refused += 1;
        }
    }
    assert_eq!(refused, 4, "mỗi thân hỏng một lỗi, header hỏng thì không");

    // Tin về khay của desktop do một tiến trình khác giả: không tin.
    change_watcher(&mut bus, ":1.7", "", "");
    assert!(bus.ping(None).is_empty());
    assert_eq!(events.try_recv().ok(), None);
    // Bus nói thật: khay biến mất rồi trở lại.
    change_watcher(&mut bus, BUS, "", "");
    expect_available(&events, false);
    change_watcher(&mut bus, BUS, "", ":1.3");
    // Câu trả lời dài quá trần là "không", không phải chờ mãi; tin sau vẫn được hỏi lại.
    accept_registration(&mut bus, &name);
    let call = next_get(&mut bus);
    let long = "x".repeat(2 * 1024 * 1024);
    answer(&mut bus, &call, ":1.2", "v", |body| {
        body.types("s");
        body.text(&long);
    });
    bus.send(&Sample {
        kind: 4,
        path: "/StatusNotifierWatcher",
        interface: WATCHER,
        member: "StatusNotifierHostRegistered",
        sender: ":1.3",
        ..Sample::default()
    });
    answer_host(&mut bus, true);
    expect_available(&events, true);

    // Không còn biết thông điệp kết thúc ở đâu: khay bỏ kết nối này và nối lại một lần, với trạng thái mới nhất.
    tray.set_tooltip("sau khi nối lại").unwrap();
    assert_eq!(bus.next().unwrap().member.as_deref(), Some("NewToolTip"));
    bus.write(&[b'x'; 64]);
    assert!(bus.next().is_none());
    let (mut bus, second) = welcome(&listener);
    assert_ne!(second, name);
    accept_item(&mut bus, &second);
    let serial = bus.send(&Sample {
        path: ITEM.0,
        interface: PROPERTIES,
        member: "Get",
        sender: ":1.7",
        types: "ss",
        body: values(Order::Little, |body| {
            body.text(ITEM.1);
            body.text("ToolTip");
        }),
        ..Sample::default()
    });
    let reply = bus.reply_to(serial);
    let wanted = "sau khi nối lại".as_bytes();
    let mut parts = reply.body().windows(wanted.len());
    assert!(parts.any(|part| part == wanted));

    // Mất lần nữa ngay sau đó: dừng, và báo đúng một lần.
    drop(bus);
    let event = next(&events);
    assert!(matches!(event, TrayEvent::Stopped { .. }), "{event:?}");
    assert_eq!(
        events.recv_timeout(LIMIT),
        Err(RecvTimeoutError::Disconnected)
    );
}

/// Hỏi ảnh nhiều lần mà không đọc câu trả lời nào, tới khi luồng đọc của khay kẹt ở việc gửi.
fn clog(bus: &mut Raw) {
    let call = Sample {
        path: ITEM.0,
        interface: PROPERTIES,
        member: "GetAll",
        sender: ":1.7",
        types: "s",
        body: values(Order::Little, |body| body.text(ITEM.1)),
        ..Sample::default()
    };
    let call = call.bytes();
    let limit = Some(Duration::from_millis(500));
    bus.stream.set_write_timeout(limit).unwrap();
    while bus.stream.write_all(&call).is_ok() {}
}

/// Thả `Tray` khi bus không trả lời và không đọc nữa: không treo.
#[test]
fn a_silent_bus_does_not_keep_the_tray_from_closing() {
    let _watchdog = common::watchdog!();
    run_with_own_bus("silent_bus");
}

#[test]
#[ignore = "chạy trong tiến trình con của a_silent_bus_does_not_keep_the_tray_from_closing"]
fn silent_bus() {
    let listener = own_listener();
    let starting = std::thread::spawn(tray);
    let (mut bus, _) = welcome(&listener);
    let (tray, events) = starting.join().unwrap();
    clog(&mut bus);
    let started = Instant::now();
    drop(tray);
    assert!(
        started.elapsed() < Duration::from_millis(900),
        "{:?}",
        started.elapsed()
    );
    assert_eq!(events.try_recv(), Err(TryRecvError::Disconnected));
}

/// Số luồng của khay còn sống trong tiến trình này.
fn tray_threads() -> usize {
    let tasks = std::fs::read_dir("/proc/self/task").unwrap();
    let names =
        tasks.filter_map(|task| std::fs::read_to_string(task.ok()?.path().join("comm")).ok());
    names.filter(|name| name.starts_with("pavo-tray")).count()
}

/// Bus không đọc nữa đúng lúc khay phải báo một thay đổi: luồng khay không được kẹt mãi, mang theo kết nối và icon.
#[test]
fn a_bus_that_stops_reading_does_not_keep_the_tray_thread() {
    let _watchdog = common::watchdog!();
    run_with_own_bus("stuck_bus");
}

#[test]
#[ignore = "chạy trong tiến trình con của a_bus_that_stops_reading_does_not_keep_the_tray_thread"]
fn stuck_bus() {
    let listener = own_listener();
    let starting = std::thread::spawn(tray);
    let (mut bus, _) = welcome(&listener);
    let (tray, _events) = starting.join().unwrap();
    clog(&mut bus);
    // Luồng đọc kẹt ở việc gửi; giờ tới lượt luồng khay.
    tray.set_tooltip("không ai đọc").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    drop(listener);
    drop(tray);
    let started = Instant::now();
    while tray_threads() > 0 {
        assert!(
            started.elapsed() < Duration::from_secs(15),
            "luồng của khay còn sống sau khi thả"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Bus nhận kết nối rồi im lặng: `Tray::new` trả lỗi, không chờ mãi.
#[test]
fn a_bus_that_never_answers_is_an_error() {
    let _watchdog = common::watchdog!();
    run_with_own_bus("mute_bus");
}

#[test]
#[ignore = "chạy trong tiến trình con của a_bus_that_never_answers_is_an_error"]
fn mute_bus() {
    let _listener = own_listener();
    let (send, result) = channel();
    std::thread::spawn(move || {
        let icon = DecodedImage::from_rgba8(16, 16, vec![0; 1024]).unwrap();
        let tray = Tray::new(TrayConfig::new("org.example.App", icon), |_| {});
        let _ = send.send(tray.map(drop));
    });
    let result = result.recv_timeout(Duration::from_secs(20));
    assert!(
        matches!(&result, Ok(Err(TrayError::Unavailable(text))) if text.contains("does not answer")),
        "{result:?}"
    );
}

/// Khay cũ nhả tên mà không trả lời lần đăng ký, và vẫn còn nối với bus: phải đăng ký với khay mới ngay.
#[test]
fn a_new_watcher_does_not_wait_for_the_old_one() {
    let _watchdog = common::watchdog!();
    run_with_own_bus("replaced_watcher");
}

#[test]
#[ignore = "chạy trong tiến trình con của a_new_watcher_does_not_wait_for_the_old_one"]
fn replaced_watcher() {
    let listener = own_listener();
    let starting = std::thread::spawn(tray);
    let (mut bus, name) = welcome(&listener);
    let (_tray, events) = starting.join().unwrap();
    let unanswered = bus.next().unwrap();
    assert_eq!(
        unanswered.member.as_deref(),
        Some("RegisterStatusNotifierItem")
    );
    change_watcher(&mut bus, BUS, ":1.2", ":1.3");
    accept_registration(&mut bus, &name);
    answer_host(&mut bus, false);
    expect_available(&events, false);
    // Câu trả lời muộn của khay cũ không còn nghĩa gì.
    bus.send(&Sample {
        kind: 3,
        error: "a.b.Late",
        reply_to: unanswered.serial,
        sender: ":1.2",
        types: "s",
        body: values(Order::Little, |body| body.text("muộn")),
        ..Sample::default()
    });
    bus.ping(None);
    assert_eq!(events.try_recv().ok(), None);
}
