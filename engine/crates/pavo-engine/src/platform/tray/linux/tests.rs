//! Bộ đọc và ghi D-Bus với dữ liệu phá hoại, và bước nối tới bus. Cùng các mẫu này, `tests/tray_dbus_wire.rs` hỏi `dbus-daemon` thật.

use std::io::{Cursor, Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Waker;
use std::time::Duration;

use super::bus;
use super::objects::{ITEM, ITEM_PATH};
use super::sample::{
    MENU, MENU_PATH, ORDERS, Order, Sample, bodies, damaged, event, nested, samples, values,
    variants,
};
use super::wire::{Incoming, Kind, MAX_BODY, MAX_FIELDS, Message, Outgoing, Writer};
use super::{Desired, Face, objects};
use crate::graphics::image::DecodedImage;
use crate::platform::tray::worker::Shared;
use crate::platform::tray::{TrayEvent, TrayMenu};

fn read(bytes: &[u8]) -> std::io::Result<Incoming> {
    let mut input = Cursor::new(bytes);
    let read = Message::read(&mut input);
    if read.is_ok() {
        assert_eq!(
            input.position(),
            bytes.len() as u64,
            "chưa đọc hết thông điệp"
        );
    }
    read
}

fn message(bytes: &[u8]) -> Message {
    match read(bytes) {
        Ok(Incoming::Message(message)) => message,
        other => panic!("{other:?}"),
    }
}

fn face() -> Arc<Face> {
    let icon = DecodedImage::from_rgba8(16, 16, [1, 2, 3, 4].repeat(256)).unwrap();
    let menu = TrayMenu::new()
        .item("open", "Mở _tệp")
        .check_item("mute", "Tắt tiếng", true)
        .separator()
        .disabled_item("Mờ");
    Face::new(&Desired {
        id: "org.example.App".into(),
        icon,
        tooltip: "chữ".into(),
        menu,
    })
}

/// Thông điệp thô, little-endian.
fn raw(kind: u8, serial: u32, fields: &[u8], body: &[u8]) -> Vec<u8> {
    let mut bytes = vec![b'l', kind, 0, 1];
    bytes.extend((body.len() as u32).to_le_bytes());
    bytes.extend(serial.to_le_bytes());
    bytes.extend((fields.len() as u32).to_le_bytes());
    bytes.extend(fields);
    bytes.resize(bytes.len().next_multiple_of(8), 0);
    bytes.extend(body);
    bytes
}

/// Một trường của header: mã, chữ ký, giá trị.
fn field(fields: &mut Vec<u8>, code: u8, types: &str, value: &[u8]) {
    fields.resize(fields.len().next_multiple_of(8), 0);
    fields.extend([code, types.len() as u8]);
    fields.extend(types.as_bytes());
    fields.push(0);
    fields.extend(value);
}

fn text(text: &str) -> Vec<u8> {
    let mut bytes = (text.len() as u32).to_le_bytes().to_vec();
    bytes.extend(text.as_bytes());
    bytes.push(0);
    bytes
}

/// Trường của một lời gọi `Event` tới menu, với thân có chữ ký `types`.
fn call_fields(types: &str) -> Vec<u8> {
    let mut fields = Vec::new();
    field(&mut fields, 1, "o", &text(MENU_PATH));
    field(&mut fields, 2, "s", &text(MENU));
    field(&mut fields, 3, "s", &text("Event"));
    let mut signature = vec![types.len() as u8];
    signature.extend(types.as_bytes());
    signature.push(0);
    field(&mut fields, 8, "g", &signature);
    fields
}

fn accepts(bytes: &[u8]) -> bool {
    matches!(read(bytes), Ok(Incoming::Message(message)) if message.check_body().is_ok())
}

#[test]
fn messages_in_both_byte_orders_are_read() {
    for order in ORDERS {
        let samples = samples(order);
        assert!(samples.iter().all(|sample| accepts(sample)));
        let event = message(&samples[0]);
        assert_eq!((event.kind, event.no_reply), (Kind::Call, false));
        assert_eq!(event.path.as_deref(), Some(MENU_PATH));
        assert_eq!(event.interface.as_deref(), Some(MENU));
        assert_eq!(event.member.as_deref(), Some("Event"));
        assert_eq!(event.sender.as_deref(), Some(":1.7"));
        let read = event.arguments("isvu", |body| {
            let start = (body.i32()?, body.str()?);
            body.skip_variant(0)?;
            Ok((start, body.u32()?))
        });
        assert_eq!(read, Ok(((1, "clicked"), 5)));
        // Đúng dữ liệu nhưng khác kiểu.
        assert!(event.arguments("isv", |body| body.i32()).is_err());
        assert!(event.arguments("isvu", |body| body.i32()).is_err());
        let error = message(&samples[7]);
        assert_eq!(error.kind, Kind::Error);
        assert!(error.reply_to.is_some());
        assert_eq!(error.problem(), "a.b.C: lời");
    }
}

#[test]
fn a_message_cut_at_any_byte_is_a_lost_connection_and_nothing_more() {
    for sample in ORDERS.into_iter().flat_map(samples) {
        for length in 0..sample.len() {
            assert!(read(&sample[..length]).is_err(), "{length}");
        }
        // Header nói thân ngắn hơn thật: chữ ký không còn khớp với thân.
        let fields = u32::from_le_bytes(sample[12..16].try_into().unwrap()) as usize;
        let header = 16 + fields.next_multiple_of(8);
        if sample[0] == b'l' && sample.len() > header {
            for length in header..sample.len() {
                let mut cut = sample[..length].to_vec();
                cut[4..8].copy_from_slice(&((length - header) as u32).to_le_bytes());
                assert!(!accepts(&cut), "{length}");
                let _ = objects::answer(&face(), &message(&cut));
            }
        }
    }
}

/// Đảo byte ngẫu nhiên: không panic. `dbus-daemon` có cùng phán quyết hay không: `tests/tray_dbus_wire.rs`.
#[test]
fn damaged_messages_never_panic() {
    let face = face();
    let (mut accepted, mut refused) = (0, 0);
    for bytes in damaged() {
        // Độ dài bị sửa thì thông điệp có thể kết thúc sớm hơn.
        let own = Message::read(&mut Cursor::new(&bytes));
        if let Ok(Incoming::Message(message)) = &own
            && message.kind == Kind::Call
        {
            let _ = objects::answer(&face, message);
        }
        if matches!(&own, Ok(Incoming::Message(message)) if message.check_body().is_ok()) {
            accepted += 1;
        } else {
            refused += 1;
        }
    }
    println!("nhận {accepted}, từ chối {refused}");
    assert!(accepted > 1000 && refused > 1000);
}

#[test]
fn a_huge_length_is_refused_before_any_memory_is_taken() {
    let start = |body: u32, fields: u32| {
        let mut bytes = vec![b'l', 1, 0, 1];
        bytes.extend(body.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(fields.to_le_bytes());
        bytes
    };
    // Dài hơn giao thức cho phép: không thể đi tiếp.
    for (body, fields) in [
        (u32::MAX, 0),
        (0, u32::MAX),
        (u32::MAX, u32::MAX),
        (0, 64 * 1024 * 1024 + 1),
        (128 * 1024 * 1024 - 8, 0),
    ] {
        // Sau phần đầu là dữ liệu vô tận: đọc tiếp thì test không bao giờ xong.
        let mut input = Cursor::new(start(body, fields)).chain(std::io::repeat(0));
        let error = Message::read(&mut input).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
    }

    // Dài hơn trần của ta: bỏ qua từng khúc, và thông điệp sau vẫn đọc được.
    let ping = &samples(Order::Little)[9];
    let body = 100 * 1024 * 1024;
    let mut large = raw(1, 1, &call_fields("s"), &[]);
    large[4..8].copy_from_slice(&(body as u32).to_le_bytes());
    let mut input = Cursor::new(large)
        .chain(std::io::repeat(1).take(body))
        .chain(&**ping);
    let Incoming::TooLarge(message) = Message::read(&mut input).unwrap() else {
        panic!("thân dài phải bị bỏ");
    };
    assert_eq!(
        (message.member.as_deref(), message.body().len()),
        (Some("Event"), 0)
    );
    assert!(matches!(
        Message::read(&mut input).unwrap(),
        Incoming::Message(_)
    ));

    let fields = MAX_FIELDS + 1;
    let bytes = start(8, fields as u32);
    let padding = fields.next_multiple_of(8) as u64 + 8;
    let mut input = Cursor::new(bytes)
        .chain(std::io::repeat(1).take(padding))
        .chain(&**ping);
    assert!(matches!(
        Message::read(&mut input).unwrap(),
        Incoming::Ignored(_)
    ));
    assert!(matches!(
        Message::read(&mut input).unwrap(),
        Incoming::Message(_)
    ));

    // Đúng trần thì vẫn đọc.
    let full = raw(1, 1, &call_fields("ay"), &vec![0; MAX_BODY]);
    assert_eq!(message_length(&full), MAX_BODY);
}

fn message_length(bytes: &[u8]) -> usize {
    message(bytes).body().len()
}

#[test]
fn values_that_break_the_format_are_refused() {
    for (types, body, valid) in bodies() {
        let length = body.len();
        assert_eq!(accepts(&event(&types, &body)), valid, "{types} {length}");
    }
}

#[test]
fn nesting_has_a_limit() {
    for (types, body, valid) in nested() {
        let length = body.len();
        assert_eq!(accepts(&event(&types, &body)), valid, "{types} {length}");
    }

    // Cùng giới hạn cho trường lạ của header, nơi giá trị bị bỏ qua mà không ai dùng.
    for (count, expected) in [(62, true), (70, false), (10_000, false)] {
        let mut fields = call_fields("");
        fields.resize(fields.len().next_multiple_of(8), 0);
        fields.push(200);
        fields.extend(variants(count));
        let read = read(&raw(1, 1, &fields, &[]));
        assert_eq!(
            matches!(read, Ok(Incoming::Message(_))),
            expected,
            "{count}"
        );
    }
}

#[test]
fn a_strange_message_is_skipped_and_the_next_one_is_read() {
    let ping = &samples(Order::Little)[9];
    let fields = call_fields("");
    let with = |code: u8, types: &str, value: &[u8]| {
        let mut fields = fields.clone();
        field(&mut fields, code, types, value);
        raw(1, 1, &fields, &[])
    };
    let strange = [
        raw(0, 1, &fields, &[]),
        raw(9, 1, &fields, &[]),
        raw(1, 0, &fields, &[]),
        raw(1, 1, &[], &[]),
        raw(2, 1, &fields, &[]),
        raw(3, 1, &fields, &[]),
        raw(1, 1, &[1, 1, b'o', 0, 1, 0, 0, 0, b'/'], &[]),
        with(0, "s", &text("x")),
        with(1, "o", &text("/hai")),
        with(5, "u", &[0; 4]),
        with(7, "s", &text("..")),
        with(7, "u", &[1; 4]),
        with(200, "ss", &text("x")),
    ];
    for bytes in strange {
        let mut input = Cursor::new(&bytes).chain(&**ping);
        let read = Message::read(&mut input).unwrap();
        assert!(matches!(read, Incoming::Ignored(_)), "{read:?}");
        assert!(matches!(
            Message::read(&mut input).unwrap(),
            Incoming::Message(_)
        ));
    }
    // Trường và cờ của bản giao thức sau: thông điệp vẫn dùng được.
    let mut future = with(200, "a{sv}", &[0; 8]);
    future[2] = 0xf9;
    assert!(message(&future).no_reply);
    // Không biết thông điệp kết thúc ở đâu.
    for (at, value) in [(0, b'x'), (3, 2)] {
        let mut bytes = ping.clone();
        bytes[at] = value;
        assert!(read(&bytes).is_err());
    }
}

#[test]
fn a_message_over_the_limit_is_not_sent() {
    let mut long = Writer::default();
    long.bytes(&vec![0; super::wire::MAX_SENT]);
    let long = Outgoing {
        signature: "ay",
        body: long,
        ..Outgoing::signal("/x", "a.b", "C")
    };
    assert_eq!(long.encode(1), None);
}

/// Cú bấm tới liên tục, cú nào cũng còn chờ token: luồng khay vẫn phải quay về để giao sự kiện và để đóng được.
#[test]
fn a_flood_of_clicks_does_not_hold_the_tray_thread() {
    let face = face();
    let stop = Arc::new(AtomicBool::new(false));
    let flood = std::thread::spawn({
        let (face, stop) = (face.clone(), stop.clone());
        move || {
            while !stop.load(Ordering::Relaxed) {
                face.click(Some(TrayEvent::Activated {
                    activation_token: None,
                }));
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    });
    std::thread::sleep(Duration::from_millis(5));
    let (done, finished) = std::sync::mpsc::channel();
    let deliver = std::thread::spawn(move || {
        let icon = DecodedImage::from_rgba8(16, 16, vec![0; 1024]).unwrap();
        let shared = Shared::new(Desired {
            id: "x".into(),
            icon,
            tooltip: String::new(),
            menu: TrayMenu::new(),
        });
        face.deliver_clicks(&shared.sink(), Waker::noop());
        let _ = done.send(());
    });
    let returned = finished.recv_timeout(Duration::from_secs(1));
    stop.store(true, Ordering::Relaxed);
    flood.join().unwrap();
    deliver.join().unwrap();
    assert!(returned.is_ok(), "luồng khay kẹt trong lúc cú bấm còn tới");
}

/// Token thật chỉ dài vài chục byte; giữ token dài là để tiến trình khác chiếm bộ nhớ của ứng dụng.
#[test]
fn a_long_token_is_refused() {
    for (length, accepted) in [(4096, true), (4097, false)] {
        let call = Sample {
            path: ITEM_PATH,
            interface: ITEM,
            member: "ProvideXdgActivationToken",
            types: "s",
            body: values(Order::Little, |body| body.text(&"x".repeat(length))),
            ..Sample::default()
        };
        let answer = objects::answer(&face(), &message(&call.bytes()));
        assert_eq!(answer.is_ok(), accepted, "{length}");
        if let Err(failure) = answer {
            assert!(format!("{failure:?}").contains("LimitsExceeded"));
        }
    }
}

/// Hỏi một mục hàng trăm nghìn lần: câu trả lời có trần.
#[test]
fn a_small_question_cannot_get_a_huge_answer() {
    let face = face();
    let label = "x".repeat(4096);
    face.lock().menu = super::NumberedMenu::new(&TrayMenu::new().item("a", label));
    let call = Sample {
        path: MENU_PATH,
        interface: MENU,
        member: "GetGroupProperties",
        types: "aias",
        body: values(Order::Little, |body| {
            body.array(4, |body| (0..200_000).for_each(|_| body.i32(1)));
            body.array(4, |_| {});
        }),
        ..Sample::default()
    };
    let failure = objects::answer(&face, &message(&call.bytes())).unwrap_err();
    assert!(format!("{failure:?}").contains("LimitsExceeded"));
}

#[test]
fn addresses_are_tried_in_order_and_unescaped() {
    let of = |text: &str| bus::describe(Some(text), None);
    assert_eq!(
        of("unix:path=/run/user/1000/bus"),
        ["file /run/user/1000/bus"]
    );
    assert_eq!(
        of("unix:path=/a%20b%2c,guid=00FF;unix:abstract=/tmp/x;"),
        ["file /a b, guid 00ff", "abstract /tmp/x"]
    );
    assert_eq!(of("unix:guid=ab,abstract=%00x"), ["abstract \0x guid ab"]);
    for bad in [
        "unix:",
        "unix",
        "unix:path=",
        "unix:path=/a,abstract=b",
        "unix:path=/a%2",
        "unix:path=/a%zz",
        "unix:path=/a%+1",
        "unix:dir=/tmp",
        "unix:tmpdir=/tmp",
        "unix:runtime=yes",
        "unix:path",
        "tcp:host=localhost,port=1",
        "autolaunch:",
    ] {
        assert_eq!(of(bad).len(), 1, "{bad}");
        assert!(of(bad)[0].starts_with("error "), "{bad}: {:?}", of(bad));
    }
    assert!(of("").is_empty());
    // Không có biến: socket trong thư mục của phiên; `%` trong thư mục là chữ thường.
    let default = bus::describe(None, Some("/run/a%20b".into()));
    assert_eq!(default, ["file /run/a%20b/bus"]);
    let default = bus::describe(None, None);
    assert!(
        default[0].starts_with("file /run/user/") && default[0].ends_with("/bus"),
        "{default:?}"
    );
}

/// Bus giả trả lời từng dòng xác thực. Trả kết quả của khay và mọi byte mà nó gửi.
fn authenticate(answers: &[&str], guid: Option<&str>) -> (std::io::Result<()>, String) {
    let (own, mut bus) = UnixStream::pair().unwrap();
    for answer in answers {
        bus.write_all(answer.as_bytes()).unwrap();
    }
    bus.shutdown(std::net::Shutdown::Write).unwrap();
    let mut input = std::io::BufReader::new(own.try_clone().unwrap());
    let result = bus::authenticate(&own, &mut input, guid);
    drop((own, input));
    // Khay bỏ đi khi chưa đọc hết thì lần đọc đầu báo `ConnectionReset`; những gì nó đã gửi vẫn còn.
    let mut sent = Vec::new();
    while let Err(error) = bus.read_to_end(&mut sent) {
        assert_eq!(error.kind(), std::io::ErrorKind::ConnectionReset);
    }
    (result, String::from_utf8(sent).unwrap())
}

#[test]
fn authentication_lets_the_bus_find_out_the_user() {
    let guid = "0123456789abcdef0123456789abcdef";
    let ok = format!("OK {guid}\r\n");
    let (result, sent) = authenticate(&["DATA\r\n", &ok], Some(guid));
    result.unwrap();
    assert_eq!(sent, "\0AUTH EXTERNAL\r\nDATA\r\nBEGIN\r\n");
    // Bus không hỏi thêm.
    let (result, sent) = authenticate(&[&ok], None);
    result.unwrap();
    assert_eq!(sent, "\0AUTH EXTERNAL\r\nBEGIN\r\n");

    let long = "x".repeat(100_000);
    for answers in [
        &["REJECTED EXTERNAL\r\n"][..],
        &["DATA\r\n", "REJECTED\r\n"],
        &["DATA\r\n", "DATA\r\n"],
        &["ERROR\r\n"],
        &["\r\n"],
        &["OK\r\n"],
        &["OK 12"],
        &[&long],
        &[],
    ] {
        let (result, sent) = authenticate(answers, None);
        assert!(result.is_err() && !sent.contains("BEGIN"), "{answers:?}");
    }
    let (result, _) = authenticate(&[&ok], Some("ffffffffffffffffffffffffffffffff"));
    assert!(result.is_err());
}
