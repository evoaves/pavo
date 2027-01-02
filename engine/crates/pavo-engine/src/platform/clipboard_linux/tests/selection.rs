//! Chép và dán văn bản, dán danh sách tệp qua X11, với ứng dụng khác là một kết nối thứ hai tới cùng X server giả
//! ([`Display`]). Mấy test cuối để chính `arboard`, thư viện dùng trước đây, chép, dán và đọc cùng một clipboard làm mốc so.

use std::io::{BufRead, BufReader, Lines, Read};
use std::path::PathBuf;
use std::process::{Child, ChildStdout, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode, Property,
    SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

use super::display::Display;
use super::*;
use crate::runtime::clipboard::{ClipboardBackend, MAX_CLIPBOARD_TEXT_BYTES};

const TEXT: &str = "Tiếng Việt, e\u{301}, 日本, 🎉\r\n\tdòng hai";

/// Clipboard của ta trên `display`.
fn ours(display: &Display) -> LinuxClipboard {
    LinuxClipboard::on(display.name())
}

/// Như [`ours`], cho dữ liệu lớn: bên gửi đặt trọn nó rồi mới trả lời, và khi máy đang tải cao việc đó có thể lâu hơn hạn im lặng bốn giây.
fn patient(display: &Display) -> LinuxClipboard {
    let mut ours = ours(display);
    ours.silence = Duration::from_secs(60);
    ours
}

/// Chép, và chờ X server nhận: `set_text` không chờ. Đọc lại đi qua cùng kết nối, nên tới sau lệnh chép.
fn copy(ours: &mut LinuxClipboard, text: &str) {
    ours.set_text(text.into()).unwrap();
    assert!(ours.get_text().as_deref() == Ok(text));
}

/// Một ứng dụng X11 khác.
struct Other {
    conn: RustConnection,
    window: u32,
}

impl Other {
    fn new(display: &Display) -> Self {
        let (conn, _) = RustConnection::connect(Some(&display.name())).unwrap();
        let window = conn.generate_id().unwrap();
        conn.create_window(
            COPY_DEPTH_FROM_PARENT,
            window,
            conn.setup().roots[0].root,
            0,
            0,
            1,
            1,
            0,
            WindowClass::INPUT_OUTPUT,
            COPY_FROM_PARENT,
            &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )
        .unwrap();
        Self { conn, window }
    }

    fn atom(&self, name: &str) -> u32 {
        let cookie = self.conn.intern_atom(false, name.as_bytes()).unwrap();
        cookie.reply().unwrap().atom
    }

    fn name(&self, atom: u32) -> String {
        let reply = self.conn.get_atom_name(atom).unwrap().reply().unwrap();
        String::from_utf8(reply.name).unwrap()
    }

    fn own(&self, selection: &str) {
        let selection = self.atom(selection);
        self.conn
            .set_selection_owner(self.window, selection, CURRENT_TIME)
            .unwrap();
        self.conn.sync().unwrap();
    }

    /// Sự kiện kế tiếp; đỏ nếu chờ quá lâu.
    fn event(&self) -> Event {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            if let Some(event) = self.conn.poll_for_event().unwrap() {
                return event;
            }
            assert!(Instant::now() < end, "không có sự kiện nào");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn convert(&self, target: u32, property: u32) {
        let clipboard = self.atom("CLIPBOARD");
        self.conn
            .convert_selection(self.window, clipboard, target, property, CURRENT_TIME)
            .unwrap();
        self.conn.flush().unwrap();
    }

    /// Property mà bên giữ clipboard nói là đã đặt; `NONE` là bị từ chối.
    fn answer(&self) -> u32 {
        loop {
            if let Event::SelectionNotify(event) = self.event() {
                return event.property;
            }
        }
    }

    /// Lấy trọn một property rồi xoá nó: kiểu và dữ liệu.
    fn take(&self, property: u32) -> (String, Vec<u8>) {
        let all = u32::MAX / 4;
        let cookie = self
            .conn
            .get_property(true, self.window, property, AtomEnum::ANY, 0, all);
        let reply = cookie.unwrap().reply().unwrap();
        (self.name(reply.type_), reply.value)
    }

    /// Chờ property được đặt lại, theo INCR.
    fn next_part(&self, property: u32) {
        loop {
            if let Event::PropertyNotify(event) = self.event()
                && event.atom == property
                && event.state == Property::NEW_VALUE
            {
                return;
            }
        }
    }

    /// Dữ liệu ở `property`, kể cả khi nó tới từng đợt; số đợt là 0 nếu tới một lần.
    fn receive(&self, property: u32) -> (String, Vec<u8>, usize) {
        // `PropertyNotify` của lần đặt đầu đã tới trước `SelectionNotify`, nên không lẫn với các đợt.
        let (kind, data) = self.take(property);
        if kind != "INCR" {
            return (kind, data, 0);
        }
        let (mut joined, mut parts) = (Vec::new(), 0);
        loop {
            self.next_part(property);
            let (kind, data) = self.take(property);
            if data.is_empty() {
                return (kind, joined, parts);
            }
            joined.extend(data);
            parts += 1;
        }
    }

    /// Dán ở dạng `target`: kiểu, dữ liệu, số đợt.
    fn paste(&self, target: &str) -> Option<(String, Vec<u8>, usize)> {
        let property = self.atom("OTHER_PASTE");
        self.convert(self.atom(target), property);
        (self.answer() != NONE).then(|| self.receive(property))
    }

    fn paste_text(&self, target: &str) -> Option<(String, String)> {
        let (kind, data, _) = self.paste(target)?;
        Some((kind, String::from_utf8(data).unwrap()))
    }
}

/// Ứng dụng khác đang giữ clipboard trả lời thế nào khi được hỏi một kiểu.
#[derive(Clone)]
enum Reply {
    /// Trọn một lần, với kiểu này.
    Whole(&'static str, Vec<u8>),
    /// INCR: cỡ báo trước, các đợt, chờ bao lâu trước mỗi đợt.
    Parts(u32, Vec<Vec<u8>>, Duration),
    Silent,
}

/// Một ứng dụng khác đang giữ clipboard, chạy ở luồng của nó.
struct Owner {
    other: Arc<Other>,
    stop: Arc<AtomicBool>,
    /// Các kiểu đã được hỏi, theo thứ tự.
    thread: Option<JoinHandle<Vec<String>>>,
}

impl Owner {
    fn new(display: &Display, replies: Vec<(&'static str, Reply)>) -> Self {
        let shared = Arc::new(Other::new(display));
        shared.own("CLIPBOARD");
        let other = Arc::clone(&shared);
        let stop = Arc::new(AtomicBool::new(false));
        let seen = Arc::clone(&stop);
        let thread = std::thread::spawn(move || {
            let mut asked = Vec::new();
            let mut sending: Option<(
                SelectionRequestEvent,
                std::vec::IntoIter<Vec<u8>>,
                Duration,
            )> = None;
            while !seen.load(Ordering::Relaxed) {
                match other.conn.poll_for_event() {
                    Ok(Some(Event::SelectionRequest(event))) => {
                        let name = other.name(event.target);
                        let reply = replies.iter().find(|(target, _)| *target == name);
                        asked.push(name);
                        let property = match reply.map(|(_, reply)| reply.clone()) {
                            Some(Reply::Silent) => continue,
                            Some(Reply::Whole(kind, data)) => {
                                put_all(&other, &event, kind, &data);
                                event.property
                            }
                            Some(Reply::Parts(size, parts, pause)) => {
                                watch(&other, event.requestor);
                                let incr = other.atom("INCR");
                                other
                                    .conn
                                    .change_property32(
                                        PropMode::REPLACE,
                                        event.requestor,
                                        event.property,
                                        incr,
                                        &[size],
                                    )
                                    .unwrap();
                                sending = Some((event, parts.into_iter(), pause));
                                event.property
                            }
                            None => NONE,
                        };
                        notify(&other, &event, property);
                    }
                    Ok(Some(Event::PropertyNotify(event))) => {
                        if event.state == Property::DELETE
                            && let Some((request, parts, pause)) = &mut sending
                            && event.window == request.requestor
                        {
                            std::thread::sleep(*pause);
                            let part = parts.next();
                            let last = part.is_none();
                            let part = part.unwrap_or_default();
                            put(&other, request, request.target, PropMode::REPLACE, &part);
                            other.conn.flush().unwrap();
                            if last {
                                sending = None;
                            }
                        }
                    }
                    Ok(Some(_)) => {}
                    Ok(None) => std::thread::sleep(Duration::from_millis(1)),
                    Err(_) => break,
                }
            }
            asked
        });
        Self {
            other: shared,
            stop,
            thread: Some(thread),
        }
    }

    /// Đóng ứng dụng đó, cả kết nối; trả các kiểu nó đã được hỏi.
    fn close(mut self) -> Vec<String> {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.take().unwrap().join().unwrap()
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

fn watch(other: &Other, window: u32) {
    use x11rb::protocol::xproto::ChangeWindowAttributesAux;
    let mask = ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE);
    other.conn.change_window_attributes(window, &mask).unwrap();
}

fn put(other: &Other, to: &SelectionRequestEvent, kind: u32, mode: PropMode, data: &[u8]) {
    other
        .conn
        .change_property8(mode, to.requestor, to.property, kind, data)
        .unwrap();
}

/// Một property dài hơn một yêu cầu X11 thì ghép dần.
fn put_all(other: &Other, to: &SelectionRequestEvent, kind: &str, data: &[u8]) {
    let kind = other.atom(kind);
    put(other, to, kind, PropMode::REPLACE, &[]);
    for part in data.chunks(200_000) {
        put(other, to, kind, PropMode::APPEND, part);
    }
}

fn notify(other: &Other, event: &SelectionRequestEvent, property: u32) {
    let answer = SelectionNotifyEvent {
        response_type: SELECTION_NOTIFY_EVENT,
        sequence: 0,
        time: event.time,
        requestor: event.requestor,
        selection: event.selection,
        target: event.target,
        property,
    };
    other
        .conn
        .send_event(false, event.requestor, EventMask::NO_EVENT, answer)
        .unwrap();
    other.conn.flush().unwrap();
}

fn utf8(text: &str) -> Reply {
    Reply::Whole("UTF8_STRING", text.into())
}

// ---- Chép: ứng dụng khác dán thứ ta đã chép ----

#[test]
fn a_copied_text_is_pasted_by_another_application() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, TEXT);
    let pasted = Other::new(&display).paste_text("UTF8_STRING");
    assert_eq!(pasted, Some(("UTF8_STRING".into(), TEXT.into())));
}

#[test]
fn a_copied_text_is_offered_under_the_older_names_too() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, TEXT);
    let other = Other::new(&display);
    for (target, kind) in [
        ("text/plain;charset=utf-8", "text/plain;charset=utf-8"),
        ("text/plain;charset=UTF-8", "text/plain;charset=UTF-8"),
        ("text/plain", "text/plain"),
        // Bên giữ clipboard tự chọn cách mã hoá, và nói ra bằng kiểu.
        ("TEXT", "UTF8_STRING"),
    ] {
        let pasted = other.paste_text(target);
        assert_eq!(pasted, Some((kind.into(), TEXT.into())), "{target}");
    }
}

#[test]
fn string_is_latin_1_and_is_refused_when_letters_would_be_lost() {
    let display = Display::new();
    let mut ours = ours(&display);
    let other = Other::new(&display);
    copy(&mut ours, "café\n");
    let pasted = other.paste("STRING");
    assert_eq!(pasted, Some(("STRING".into(), b"caf\xe9\n".to_vec(), 0)));
    copy(&mut ours, "Việt");
    assert_eq!(other.paste("STRING"), None);
}

fn targets(other: &Other) -> Vec<String> {
    let (kind, data, _) = other.paste("TARGETS").unwrap();
    assert_eq!(kind, "ATOM");
    let atoms = data.chunks(4);
    atoms
        .map(|atom| other.name(u32::from_ne_bytes(atom.try_into().unwrap())))
        .collect()
}

#[test]
fn targets_lists_exactly_what_can_be_asked() {
    let display = Display::new();
    let mut ours = ours(&display);
    let other = Other::new(&display);
    copy(&mut ours, "Việt");
    let mut expected = vec![
        "UTF8_STRING",
        "text/plain;charset=utf-8",
        "text/plain;charset=UTF-8",
        "TEXT",
        "text/plain",
        "TARGETS",
        "TIMESTAMP",
        "MULTIPLE",
        "SAVE_TARGETS",
    ];
    assert_eq!(targets(&other), expected);
    copy(&mut ours, "viet");
    expected.insert(5, "STRING");
    assert_eq!(targets(&other), expected);
}

#[test]
fn an_unknown_target_is_refused() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, TEXT);
    let other = Other::new(&display);
    assert_eq!(other.paste("image/png"), None);
    assert!(other.paste("UTF8_STRING").is_some());
}

/// Ứng dụng đời cũ không nêu property: khi đó tên property là tên kiểu.
#[test]
fn a_request_without_a_property_is_answered_under_the_name_of_the_target() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, TEXT);
    let other = Other::new(&display);
    let target = other.atom("UTF8_STRING");
    other.convert(target, NONE);
    assert_eq!(other.answer(), target);
    assert_eq!(other.take(target).1, TEXT.as_bytes());
}

#[test]
fn timestamp_is_when_the_text_was_copied() {
    let display = Display::new();
    let mut ours = ours(&display);
    let other = Other::new(&display);
    copy(&mut ours, "một");
    let mut earlier = 0;
    for text in ["hai", "ba"] {
        let before = display.time();
        copy(&mut ours, text);
        let (kind, data, _) = other.paste("TIMESTAMP").unwrap();
        assert_eq!(kind, "INTEGER");
        let time = u32::from_ne_bytes(data.try_into().unwrap());
        let (_, owned) = display.owner().unwrap();
        assert!(before < time && time <= owned, "{before} {time} {owned}");
        assert!(earlier < time);
        earlier = time;
    }
}

#[test]
fn multiple_answers_every_pair_and_marks_the_ones_that_failed() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, TEXT);
    let other = Other::new(&display);
    let pairs = [
        ("UTF8_STRING", "A"),
        ("image/png", "B"),
        ("MULTIPLE", "C"),
        ("TEXT", "D"),
    ]
    .map(|(target, property)| [other.atom(target), other.atom(property)]);
    let (multiple, list) = (other.atom("MULTIPLE"), other.atom("LIST"));
    let pair = other.atom("ATOM_PAIR");
    other
        .conn
        .change_property32(PropMode::REPLACE, other.window, list, pair, &pairs.concat())
        .unwrap();
    other.convert(multiple, list);
    assert_eq!(other.answer(), list);
    let (_, left) = other.take(list);
    let left: Vec<u32> = left
        .chunks(4)
        .map(|atom| u32::from_ne_bytes(atom.try_into().unwrap()))
        .collect();
    let [a, b, c, d] = pairs;
    assert_eq!(left, [a[0], a[1], b[0], NONE, c[0], NONE, d[0], d[1]]);
    assert_eq!(other.take(a[1]).1, TEXT.as_bytes());
    assert_eq!(other.take(d[1]), ("UTF8_STRING".into(), TEXT.into()));
    // Không có danh sách nào thì là từ chối.
    other.convert(multiple, other.atom("NOTHING_HERE"));
    assert_eq!(other.answer(), NONE);
}

/// Văn bản dài hơn một yêu cầu X11 thường, nên phải gửi từng đợt.
fn long_text() -> String {
    (0..150_000).map(|i| format!("dòng {i}\n")).collect()
}

#[test]
fn a_long_copied_text_is_sent_in_parts() {
    let display = Display::new();
    let mut ours = ours(&display);
    let text = long_text();
    copy(&mut ours, &text);
    let (kind, data, parts) = Other::new(&display).paste("UTF8_STRING").unwrap();
    assert_eq!(kind, "UTF8_STRING");
    assert!(data == text.as_bytes());
    assert!(parts > 1);
    assert!(display.longest() <= 256 << 10, "{}", display.longest());
}

#[test]
fn a_text_being_sent_survives_a_new_copy_and_a_paste_by_someone_else() {
    let display = Display::new();
    let mut ours = ours(&display);
    let text = long_text();
    copy(&mut ours, &text);
    let slow = Other::new(&display);
    let property = slow.atom("OTHER_PASTE");
    slow.convert(slow.atom("UTF8_STRING"), property);
    assert_eq!(slow.answer(), property);
    // Chưa lấy đợt nào.
    copy(&mut ours, "mới");
    let pasted = Other::new(&display).paste_text("UTF8_STRING");
    assert_eq!(pasted.unwrap().1, "mới");
    assert!(slow.receive(property).1 == text.as_bytes());
}

#[test]
fn an_application_that_closes_between_two_parts_does_no_harm() {
    let display = Display::new();
    let mut ours = ours(&display);
    let text = long_text();
    copy(&mut ours, &text);
    let gone = Other::new(&display);
    let property = gone.atom("OTHER_PASTE");
    gone.convert(gone.atom("UTF8_STRING"), property);
    assert_eq!(gone.answer(), property);
    gone.take(property);
    gone.next_part(property);
    drop(gone);
    let (_, data, _) = Other::new(&display).paste("UTF8_STRING").unwrap();
    assert!(data == text.as_bytes());
}

/// Bên nhận bỏ dở một văn bản dài rồi dùng lại property đó: nó chỉ được thấy câu trả lời mới, không phải một đợt của văn bản cũ.
#[test]
fn a_new_request_for_the_same_property_ends_the_old_sending() {
    for (target, kind) in [("UTF8_STRING", "UTF8_STRING"), ("TARGETS", "ATOM")] {
        let display = Display::new();
        let mut ours = ours(&display);
        copy(&mut ours, &long_text());
        let other = Other::new(&display);
        let property = other.atom("OTHER_PASTE");
        other.convert(other.atom("UTF8_STRING"), property);
        assert_eq!(other.answer(), property);
        copy(&mut ours, "mới");
        other.convert(other.atom(target), property);
        assert_eq!(other.answer(), property);
        // `take` xoá property, và với một lần gửi từng đợt thì đó là xin đợt kế tiếp.
        assert_eq!(other.take(property).0, kind);
        // Câu trả lời này đi sau mọi thứ mà lần xoá trên gây ra.
        other.convert(other.atom("TIMESTAMP"), other.atom("OTHER_TIME"));
        assert_ne!(other.answer(), NONE);
        let left = other
            .conn
            .get_property(false, other.window, property, AtomEnum::ANY, 0, 0);
        assert_eq!(left.unwrap().reply().unwrap().type_, NONE, "{target}");
    }
}

// ---- Quyền giữ clipboard ----

#[test]
fn our_own_text_is_read_back_right_after_it_is_written() {
    let display = Display::new();
    let mut ours = ours(&display);
    assert_eq!(ours.get_text(), Err(ClipboardError::NotText));
    for text in ["một", TEXT, ""] {
        ours.set_text(text.into()).unwrap();
        assert_eq!(ours.get_text().as_deref(), Ok(text));
    }
    assert_eq!(ours.get_files(), Err(ClipboardError::NoFiles));
}

#[test]
fn another_application_that_copies_takes_the_clipboard() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, "của ta");
    let _owner = Owner::new(&display, vec![("UTF8_STRING", utf8("của người khác"))]);
    assert_eq!(ours.get_text().as_deref(), Ok("của người khác"));
}

/// Tin "đã mất clipboard" của lần trước có thể tới sau khi ta đã chép lại: nó không được xoá văn bản mới.
#[test]
fn an_old_loss_does_not_drop_a_newer_text() {
    let display = Display::new();
    let mut ours = ours(&display);
    let (taker, other) = (Other::new(&display), Other::new(&display));
    for i in 0..200 {
        copy(&mut ours, &format!("cũ {i}"));
        taker.own("CLIPBOARD");
        let text = format!("mới {i}");
        ours.set_text(text.clone()).unwrap();
        assert_eq!(ours.get_text(), Ok(text.clone()));
        let pasted = other.paste_text("UTF8_STRING");
        assert_eq!(pasted.map(|(_, text)| text), Some(text));
    }
}

/// Đổi chủ đúng lúc ta đang hỏi ai giữ clipboard: câu trả lời là văn bản cũ hay mới, không phải "không có văn bản".
#[test]
fn a_paste_while_the_clipboard_changes_hands_still_finds_a_text() {
    let display = Display::new();
    let owner = Owner::new(&display, vec![("UTF8_STRING", utf8("của họ"))]);
    let mut ours = ours(&display);
    let clipboard = owner.other.atom("CLIPBOARD");
    for _ in 0..300 {
        copy(&mut ours, "của ta");
        let (conn, window) = (&owner.other.conn, owner.other.window);
        conn.set_selection_owner(window, clipboard, CURRENT_TIME)
            .unwrap();
        conn.flush().unwrap();
        let text = ours.get_text();
        assert!(
            matches!(text.as_deref(), Ok("của ta" | "của họ")),
            "{text:?}"
        );
        // Yêu cầu trên không được tới sau lệnh chép của vòng kế tiếp.
        conn.sync().unwrap();
    }
}

// ---- Dán: ta đọc thứ ứng dụng khác đã chép ----

/// Câu trả lời của `get_text`, và các kiểu đã hỏi.
fn pasted(replies: Vec<(&'static str, Reply)>) -> (Result<String, ClipboardError>, Vec<String>) {
    let display = Display::new();
    let owner = Owner::new(&display, replies);
    let answer = patient(&display).get_text();
    (answer, owner.close())
}

#[test]
fn text_is_asked_for_in_the_order_from_the_best_to_the_oldest_name() {
    let (answer, asked) = pasted(vec![("image/png", utf8("không phải chữ"))]);
    assert_eq!(answer, Err(ClipboardError::NotText));
    let order = [
        "UTF8_STRING",
        "text/plain;charset=utf-8",
        "text/plain;charset=UTF-8",
        "STRING",
        "TEXT",
        "text/plain",
    ];
    assert_eq!(asked, order);
    for target in order.into_iter().filter(|target| *target != "STRING") {
        let (answer, _) = pasted(vec![(target, Reply::Whole(target, TEXT.into()))]);
        assert_eq!(answer.as_deref(), Ok(TEXT), "{target}");
    }
}

#[test]
fn string_is_read_as_latin_1() {
    let (answer, _) = pasted(vec![("STRING", Reply::Whole("STRING", b"caf\xe9".into()))]);
    assert_eq!(answer.as_deref(), Ok("café"));
}

#[test]
fn bytes_that_are_not_utf_8_are_not_text() {
    let (answer, _) = pasted(vec![(
        "UTF8_STRING",
        Reply::Whole("UTF8_STRING", vec![0xff]),
    )]);
    assert_eq!(answer, Err(ClipboardError::NotText));
}

#[test]
fn data_of_another_type_than_asked_is_an_error() {
    let (answer, _) = pasted(vec![("TEXT", Reply::Whole("COMPOUND_TEXT", b"a".into()))]);
    assert!(matches!(answer, Err(ClipboardError::Os(_))), "{answer:?}");
}

#[test]
fn a_long_text_that_arrives_in_parts_is_joined() {
    let text = long_text();
    let parts = text.as_bytes().chunks(65_537).map(<[u8]>::to_vec).collect();
    let (answer, _) = pasted(vec![(
        "UTF8_STRING",
        Reply::Parts(1, parts, Duration::ZERO),
    )]);
    assert!(answer.unwrap() == text);
}

/// Bản cũ chỉ chờ 10 ms giữa hai đợt, rồi coi như không có văn bản.
#[test]
fn a_sender_that_pauses_between_two_parts_is_waited_for() {
    let parts = vec![b"mot ".to_vec(), b"hai".to_vec()];
    let pause = Duration::from_millis(60);
    let (answer, _) = pasted(vec![("UTF8_STRING", Reply::Parts(7, parts, pause))]);
    assert_eq!(answer.as_deref(), Ok("mot hai"));
}

#[test]
fn a_text_at_the_limit_is_pasted_and_a_longer_one_is_refused_without_being_copied() {
    let limit = MAX_CLIPBOARD_TEXT_BYTES;
    let (answer, _) = pasted(vec![("UTF8_STRING", utf8(&"a".repeat(limit)))]);
    assert_eq!(answer.map(|text| text.len()), Ok(limit));
    for (reply, len) in [
        (utf8(&"a".repeat(limit + 1)), limit + 1),
        // Cỡ báo trước đã quá trần.
        (Reply::Parts(1 << 30, vec![], Duration::ZERO), 1 << 30),
    ] {
        let display = Display::new();
        let _owner = Owner::new(&display, vec![("UTF8_STRING", reply)]);
        let answer = patient(&display).get_text();
        assert_eq!(answer, Err(ClipboardError::TooLarge { len }));
        assert!(display.copied() < 1000, "đã chép {}", display.copied());
    }
}

#[test]
fn parts_beyond_the_limit_are_not_copied() {
    let display = Display::new();
    let parts = vec![vec![b'a'; 200_000]; 200];
    let _owner = Owner::new(
        &display,
        vec![("UTF8_STRING", Reply::Parts(1, parts, Duration::ZERO))],
    );
    let answer = ours(&display).get_text();
    assert!(
        matches!(answer, Err(ClipboardError::TooLarge { len }) if len > MAX_CLIPBOARD_TEXT_BYTES)
    );
    assert!(display.copied() <= MAX_CLIPBOARD_TEXT_BYTES + 1000);
}

/// Mỗi byte từ 0x80 của Latin-1 thành hai byte UTF-8.
#[test]
fn the_limit_counts_the_bytes_of_the_result() {
    let bytes = vec![0xe9; MAX_CLIPBOARD_TEXT_BYTES / 2 + 1];
    let (answer, _) = pasted(vec![("STRING", Reply::Whole("STRING", bytes))]);
    let len = MAX_CLIPBOARD_TEXT_BYTES + 2;
    assert_eq!(answer, Err(ClipboardError::TooLarge { len }));
}

#[test]
fn a_silent_owner_is_given_up_format_by_format() {
    let display = Display::new();
    let owner = Owner::new(
        &display,
        vec![
            ("UTF8_STRING", Reply::Silent),
            ("STRING", Reply::Whole("STRING", b"cu".into())),
        ],
    );
    let mut ours = ours(&display);
    ours.silence = Duration::from_millis(300);
    let start = Instant::now();
    assert_eq!(ours.get_text().as_deref(), Ok("cu"));
    assert!(start.elapsed() >= Duration::from_millis(300));
    drop(owner);

    let _owner = Owner::new(&display, vec![("text/uri-list", Reply::Silent)]);
    assert_eq!(ours.get_files(), Err(ClipboardError::NoFiles));
    assert!(start.elapsed() < Duration::from_secs(30));
}

#[test]
fn an_owner_that_closes_while_it_is_asked_is_noticed_at_once() {
    let display = Display::new();
    let owner = Owner::new(&display, vec![("UTF8_STRING", Reply::Silent)]);
    let mut ours = ours(&display);
    ours.silence = Duration::from_secs(60);
    let closer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        owner.close();
    });
    let start = Instant::now();
    assert_eq!(ours.get_text(), Err(ClipboardError::NotText));
    assert!(start.elapsed() < Duration::from_secs(30), "đã chờ hết hạn");
    closer.join().unwrap();
}

const LIST: &str = "# ghi chú\r\nfile:///tmp/a%20b.txt\r\nfile:///tmp/%E1%BA%BF%5c\n\
    file:///tmp/100%\r\nfile:///tmp/%zz%4\r\nfile://host/tmp/c\r\nhttps://example.com/d\r\n\
    file:///tmp/%ff\r\nfile:///tmp/e f?#g\r\n";

fn list() -> Reply {
    Reply::Whole("text/uri-list", LIST.into())
}

#[test]
fn copied_files_are_read_with_their_real_names() {
    let display = Display::new();
    let _owner = Owner::new(&display, vec![("text/uri-list", list())]);
    let expected = ["a b.txt", "ế\\", "100%", "%zz%4", "e f?#g"];
    let expected: Vec<PathBuf> = expected.map(|name| PathBuf::from("/tmp").join(name)).into();
    assert_eq!(ours(&display).get_files(), Ok(expected));
}

/// Tài liệu của `request_clipboard_files` hứa không giới hạn độ dài; trần 16 MiB chỉ là của văn bản.
#[test]
fn a_list_of_files_may_be_longer_than_the_limit_of_text() {
    let line = format!("file:///{}\r\n", "a".repeat(200));
    let count = MAX_CLIPBOARD_TEXT_BYTES / line.len() + 2;
    let display = Display::new();
    let list = Reply::Whole("text/uri-list", line.repeat(count).into());
    let _owner = Owner::new(&display, vec![("text/uri-list", list)]);
    let files = patient(&display).get_files();
    assert_eq!(files.map(|files| files.len()), Ok(count));
}

/// Danh sách tệp không có trần, nên chỉ cỡ đã hỏi lúc đầu mới cho lời đọc một điểm dừng.
#[test]
fn a_list_that_grows_while_it_is_read_does_not_go_on_forever() {
    let line = format!("file:///{}\r\n", "a".repeat(200));
    let list = line.repeat(1 + (1 << 20) / line.len());
    let (count, len) = (list.lines().count(), list.len());
    let display = Display::new();
    let list = Reply::Whole("text/uri-list", list.into());
    let _owner = Owner::new(&display, vec![("text/uri-list", list)]);
    display.grow();
    let files = ours(&display).get_files().unwrap();
    assert!(display.copied() < 2 * len, "{} bytes", display.copied());
    assert_eq!(files.len(), count);
}

#[test]
fn text_is_not_files_and_files_are_not_text() {
    let display = Display::new();
    let mut ours = ours(&display);
    let text = Owner::new(&display, vec![("UTF8_STRING", utf8("file:///a"))]);
    assert_eq!(ours.get_files(), Err(ClipboardError::NoFiles));
    text.close();
    let _files = Owner::new(&display, vec![("text/uri-list", list())]);
    assert_eq!(ours.get_text(), Err(ClipboardError::NotText));
}

// ---- Mở, đóng, mất kết nối ----

#[test]
fn without_a_display_the_clipboard_is_unavailable_until_there_is_one() {
    let mut ours = LinuxClipboard::on("unix/:59999".into());
    assert_eq!(ours.get_text(), Err(ClipboardError::Unavailable));
    assert_eq!(ours.set_text("a".into()), Err(ClipboardError::Unavailable));
    assert_eq!(ours.get_files(), Err(ClipboardError::Unavailable));
    let display = Display::new();
    ours.display = Some(display.name());
    assert_eq!(ours.set_text("a".into()), Ok(()));
}

#[test]
fn a_lost_connection_is_an_error_and_closing_does_not_hang() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, "a");
    display.hang_up();
    let end = Instant::now() + Duration::from_secs(20);
    while ours.set_text("b".into()).is_ok() {
        assert!(Instant::now() < end, "không thấy mất kết nối");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(
        ours.set_text("b".into()),
        Err(ClipboardError::Os(_))
    ));
    assert!(matches!(ours.get_text(), Err(ClipboardError::Os(_))));
}

/// Trình quản lý clipboard: lấy văn bản khi được nhờ giữ hộ. `early`: báo xong trước khi lấy, như KDE Plasma.
fn manager(display: &Display, early: bool) -> JoinHandle<Vec<u8>> {
    let manager = Other::new(display);
    manager.own("CLIPBOARD_MANAGER");
    std::thread::spawn(move || {
        let request = loop {
            if let Event::SelectionRequest(event) = manager.event() {
                break event;
            }
        };
        assert_eq!(manager.name(request.target), "SAVE_TARGETS");
        if early {
            notify(&manager, &request, NONE);
        }
        assert!(targets(&manager).contains(&"SAVE_TARGETS".into()));
        let (_, data, _) = manager.paste("UTF8_STRING").unwrap();
        if !early {
            notify(&manager, &request, request.property);
        }
        data
    })
}

#[test]
fn closing_hands_the_text_to_the_clipboard_manager() {
    for early in [false, true] {
        for text in [TEXT.to_string(), long_text()] {
            let display = Display::new();
            let mut ours = ours(&display);
            // Máy kiểm có thể đang bận: hạn thật, 100 ms, có test riêng.
            ours.hand_over = Duration::from_secs(4);
            copy(&mut ours, &text);
            let manager = manager(&display, early);
            drop(ours);
            assert!(manager.join().unwrap() == text.as_bytes());
            assert_eq!(display.owner(), None);
        }
    }
}

#[test]
fn closing_without_a_manager_gives_the_clipboard_up_soon() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, TEXT);
    assert!(display.owner().is_some());
    let start = Instant::now();
    drop(ours);
    assert!(start.elapsed() >= Duration::from_millis(100));
    assert!(start.elapsed() < Duration::from_secs(10));
    assert_eq!(display.owner(), None);
}

#[test]
fn closing_leaves_the_clipboard_of_another_application_alone() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, "của ta");
    let other = Other::new(&display);
    other.own("CLIPBOARD");
    drop(ours);
    assert_eq!(
        display.owner().map(|(window, _)| window),
        Some(other.window)
    );
}

// ---- So với `arboard` ----

const ROLE: &str = "PAVO_TEST_ARBOARD";
const MARK: &str = "arboard:";

/// Không phải một test: `arboard` chỉ nhận X server qua biến `DISPLAY`, nên nó chạy trong một tiến trình con của các test dưới đây.
#[test]
#[ignore = "only run by the other tests, in a process of its own"]
fn arboard_process() {
    let Ok(role) = std::env::var(ROLE) else {
        return;
    };
    let mut clipboard = arboard::Clipboard::new().unwrap();
    let report = |answer: String| println!("\n{MARK}{answer}");
    match role.as_str() {
        "text" => report(format!("{:?}", kind_of(clipboard.get_text()))),
        "files" => {
            let files = clipboard.get().file_list().map(|mut files| {
                // Như engine đã làm với kết quả của `arboard`.
                files.retain(|file| file.is_absolute());
                files
            });
            report(format!("{:?}", kind_of(files)));
        }
        "copy" => {
            clipboard.set_text(TEXT).unwrap();
            report(String::new());
            // Giữ clipboard tới khi tiến trình cha đóng ống.
            let _ = std::io::stdin().read(&mut [0]);
        }
        other => panic!("{other}"),
    }
}

fn kind_of<T>(answer: Result<T, arboard::Error>) -> Result<T, &'static str> {
    answer.map_err(|error| match error {
        arboard::Error::ContentNotAvailable | arboard::Error::ConversionFailure => "nothing",
        _ => "error",
    })
}

/// Cùng cách phân loại, cho câu trả lời của ta.
fn kind_of_ours<T>(answer: Result<T, ClipboardError>) -> Result<T, &'static str> {
    answer.map_err(|error| match error {
        ClipboardError::NotText | ClipboardError::NoFiles => "nothing",
        _ => "error",
    })
}

/// `arboard` đang chạy trong tiến trình của nó.
struct Arboard {
    child: Child,
    lines: Lines<BufReader<ChildStdout>>,
}

impl Arboard {
    /// Giao vai `role`; trả cả câu trả lời.
    fn new(display: &Display, role: &str) -> (Self, String) {
        let name = concat!(module_path!(), "::arboard_process");
        let name = name.split_once("::").unwrap().1;
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args([name, "--exact", "--ignored", "--nocapture"])
            .env("DISPLAY", display.name())
            .env_remove("WAYLAND_DISPLAY")
            .env(ROLE, role)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let answer = lines.find_map(|line| Some(line.unwrap().strip_prefix(MARK)?.to_string()));
        (
            Self { child, lines },
            answer.expect("arboard không trả lời"),
        )
    }

    /// Cho nó đóng, và chờ.
    fn close(mut self) {
        drop(self.child.stdin.take());
        self.lines.by_ref().for_each(drop);
        assert!(self.child.wait().unwrap().success());
    }
}

#[test]
fn arboard_pastes_what_we_copy_and_we_paste_what_it_copies() {
    let display = Display::new();
    let mut ours = ours(&display);
    copy(&mut ours, TEXT);
    let (arboard, answer) = Arboard::new(&display, "text");
    assert_eq!(answer, format!("{:?}", Ok::<_, &str>(TEXT)));
    arboard.close();

    let (arboard, _) = Arboard::new(&display, "copy");
    assert_eq!(ours.get_text().as_deref(), Ok(TEXT));
    arboard.close();
    assert_eq!(ours.get_text(), Err(ClipboardError::NotText));
}

#[test]
fn our_answers_are_those_of_arboard() {
    let whole = |kind, data: &[u8]| Reply::Whole(kind, data.into());
    let clipboards = [
        vec![],
        vec![("UTF8_STRING", utf8(TEXT))],
        vec![("UTF8_STRING", utf8(""))],
        vec![("UTF8_STRING", whole("UTF8_STRING", b"a\xff"))],
        vec![("UTF8_STRING", whole("STRING", b"a"))],
        vec![("UTF8_STRING", utf8("a\0b"))],
        vec![("STRING", whole("STRING", b"caf\xe9 \x80"))],
        vec![
            ("STRING", whole("STRING", b"a")),
            ("text/plain", whole("text/plain", b"b")),
        ],
        vec![("TEXT", whole("TEXT", TEXT.as_bytes()))],
        vec![("TEXT", whole("COMPOUND_TEXT", b"a"))],
        vec![("text/plain", whole("text/plain", TEXT.as_bytes()))],
        vec![("text/uri-list", list())],
        vec![("text/uri-list", whole("text/uri-list", b""))],
        vec![(
            "text/uri-list",
            whole("text/uri-list", b"file:///a%0Ab\nfile:///%2e%2E/c%"),
        )],
        vec![("text/uri-list", whole("UTF8_STRING", b"file:///a"))],
    ];
    for replies in clipboards {
        let display = Display::new();
        let owner = Owner::new(&display, replies);
        let mut ours = ours(&display);
        let text = format!("{:?}", kind_of_ours(ours.get_text()));
        let files = format!("{:?}", kind_of_ours(ours.get_files()));
        for (role, answer) in [("text", text), ("files", files)] {
            let (arboard, expected) = Arboard::new(&display, role);
            arboard.close();
            assert_eq!(answer, expected, "{role}");
        }
        owner.close();
    }
}
