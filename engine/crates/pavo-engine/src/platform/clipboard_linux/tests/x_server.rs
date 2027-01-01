//! X11: X server giả, kiêm ứng dụng đang giữ clipboard.

use std::collections::VecDeque;
use std::io::Read;
use std::os::unix::net::UnixStream;

use x11rb::protocol::xproto::{Screen, Setup};
use x11rb::rust_connection::DefaultStream;
use x11rb::x11_utils::Serialize;

use super::super::x11;
use super::*;

/// Việc ứng dụng giữ clipboard làm sau khi đã gửi hết các đợt.
#[derive(Clone, Copy)]
enum Then {
    /// Đợt rỗng: kết thúc đúng chuẩn.
    End,
    Die,
    Hang,
}

enum Owner {
    Nobody,
    /// Không trả lời lời hỏi nào.
    Silent,
    /// Có các kiểu này, không có ảnh.
    Without(&'static [&'static str]),
    /// Nói có PNG rồi từ chối đưa.
    Refuses,
    Whole(Vec<u8>),
    /// INCR: cỡ báo trước, các đợt, rồi việc cuối.
    Parts(u32, Vec<Vec<u8>>, Then),
}

const OWNER: u32 = 77;
const FIRST_ATOM: u32 = 100;

struct Server {
    stream: UnixStream,
    owner: Owner,
    sequence: u16,
    atoms: Vec<String>,
    /// Property của cửa sổ bên đọc: kiểu, số bit mỗi phần tử, dữ liệu.
    property: Option<(u32, u8, Vec<u8>)>,
    parts: Option<(VecDeque<Vec<u8>>, Then)>,
    /// Số byte nội dung property đã đưa cho bên đọc.
    copied: usize,
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
}

impl Server {
    fn atom(&mut self, name: &str) -> u32 {
        let known = self.atoms.iter().position(|atom| atom == name);
        let index = known.unwrap_or_else(|| {
            self.atoms.push(name.into());
            self.atoms.len() - 1
        });
        FIRST_ATOM + index as u32
    }

    /// Bên đọc có thể đã đóng kết nối: lần đọc sau của `run` sẽ thấy.
    fn send(&mut self, bytes: &[u8]) {
        let _ = self.stream.write_all(bytes);
    }

    /// Phản hồi hay sự kiện 32 byte, cộng dữ liệu theo sau.
    fn packet(&mut self, code: u8, detail: u8, words: &[u32], extra: &[u8]) {
        let mut out = vec![code, detail];
        out.extend(self.sequence.to_ne_bytes());
        for word in words {
            out.extend(word.to_ne_bytes());
        }
        out.resize(32, 0);
        out.extend(extra);
        self.send(&out);
    }

    fn put(&mut self, window: u32, property: u32, content: (u32, u8, Vec<u8>)) {
        self.property = Some(content);
        // PropertyNotify, NewValue
        self.packet(28, 0, &[window, property, 0, 0], &[]);
    }

    fn convert(&mut self, window: u32, selection: u32, target: u32, property: u32) {
        let (targets, png) = (self.atom("TARGETS"), self.atom("image/png"));
        let mut answer = property;
        if target == targets {
            let kinds: &[&str] = match &self.owner {
                Owner::Silent => return,
                Owner::Nobody => &[],
                Owner::Without(kinds) => kinds,
                _ => &["TARGETS", "UTF8_STRING", "image/png"],
            };
            let list: Vec<u32> = kinds.iter().map(|kind| self.atom(kind)).collect();
            if list.is_empty() {
                answer = 0;
            } else {
                let bytes = list.iter().flat_map(|atom| atom.to_ne_bytes()).collect();
                // Kiểu ATOM có số 4.
                self.put(window, property, (4, 32, bytes));
            }
        } else {
            assert_eq!(target, png, "hỏi kiểu lạ");
            match std::mem::replace(&mut self.owner, Owner::Silent) {
                Owner::Whole(data) => self.put(window, property, (png, 8, data)),
                Owner::Parts(size, parts, then) => {
                    let incr = self.atom("INCR");
                    self.put(window, property, (incr, 32, size.to_ne_bytes().to_vec()));
                    self.parts = Some((parts.into(), then));
                }
                Owner::Refuses => answer = 0,
                _ => panic!("hỏi ảnh khi không có ảnh"),
            }
        }
        // SelectionNotify
        self.packet(31, 0, &[0, window, selection, target, answer], &[]);
    }

    /// Bên đọc xoá property: theo INCR là xin đợt kế tiếp.
    fn deleted(&mut self, window: u32, property: u32) {
        if self.property.take().is_none() {
            return;
        }
        self.packet(28, 0, &[window, property, 0, 1], &[]);
        let Some((parts, then)) = &mut self.parts else {
            return;
        };
        let (next, then) = (parts.pop_front(), *then);
        let png = self.atom("image/png");
        if let Some(part) = next {
            return self.put(window, property, (png, 8, part));
        }
        self.parts = None;
        match then {
            Then::End => self.put(window, property, (png, 8, Vec::new())),
            // DestroyNotify
            Then::Die => self.packet(17, 0, &[OWNER, OWNER], &[]),
            Then::Hang => {}
        }
    }

    fn get_property(&mut self, offset: usize, length: usize) {
        let Some((kind, format, data)) = &self.property else {
            return self.packet(1, 0, &[0; 4], &[]);
        };
        let (kind, format) = (*kind, *format);
        let start = (offset * 4).min(data.len());
        let end = (start + length * 4).min(data.len());
        let mut value = data[start..end].to_vec();
        let (after, len) = ((data.len() - end) as u32, value.len());
        self.copied += len;
        value.resize(len.next_multiple_of(4), 0);
        let units = len as u32 / u32::from(format / 8);
        let words = [value.len() as u32 / 4, kind, after, units];
        self.packet(1, format, &words, &value);
    }

    /// Phục vụ tới khi bên đọc đóng kết nối; trả `copied`.
    fn run(mut self) -> usize {
        let mut hello = [0; 12];
        self.stream.read_exact(&mut hello).unwrap();
        let mut setup = Setup {
            status: 1,
            protocol_major_version: 11,
            resource_id_base: 0x20_0000,
            resource_id_mask: 0x1f_ffff,
            maximum_request_length: u16::MAX,
            min_keycode: 8,
            max_keycode: 255,
            roots: vec![Screen {
                root: 1,
                ..Screen::default()
            }],
            ..Setup::default()
        };
        setup.length = (setup.serialize().len() / 4 - 2) as u16;
        self.send(&setup.serialize());
        loop {
            let mut head = [0; 4];
            if self.stream.read_exact(&mut head).is_err() {
                return self.copied;
            }
            let len = usize::from(u16::from_ne_bytes([head[2], head[3]])) * 4;
            let mut body = vec![0; len - 4];
            self.stream.read_exact(&mut body).unwrap();
            self.sequence = self.sequence.wrapping_add(1);
            match head[0] {
                // CreateWindow, ChangeWindowAttributes
                1 | 2 => {}
                // InternAtom
                16 => {
                    let len = usize::from(u16::from_ne_bytes([body[0], body[1]]));
                    let name = String::from_utf8(body[4..4 + len].to_vec()).unwrap();
                    let atom = self.atom(&name);
                    self.packet(1, 0, &[0, atom], &[]);
                }
                // DeleteProperty, GetProperty
                19 => self.deleted(word(&body, 0), word(&body, 4)),
                20 => self.get_property(word(&body, 12) as usize, word(&body, 16) as usize),
                // GetSelectionOwner
                23 => {
                    let nobody = matches!(self.owner, Owner::Nobody);
                    self.packet(1, 0, &[0, if nobody { 0 } else { OWNER }], &[]);
                }
                // ConvertSelection
                24 => {
                    let args = [0, 4, 8, 12].map(|at| word(&body, at));
                    self.convert(args[0], args[1], args[2], args[3]);
                }
                // GetInputFocus: x11rb dùng để đồng bộ.
                43 => self.packet(1, 0, &[0, 1], &[]),
                other => panic!("X server giả không biết yêu cầu {other}"),
            }
        }
    }
}

/// Câu trả lời, và số byte đã rời X server.
fn paste(
    owner: Owner,
    mut incoming: Incoming,
    mut clock: Clock,
) -> (Result<Vec<u8>, ClipboardError>, usize) {
    let (client, server) = UnixStream::pair().unwrap();
    let server = Server {
        stream: server,
        owner,
        sequence: 0,
        atoms: Vec::new(),
        property: None,
        parts: None,
        copied: 0,
    };
    let server = std::thread::spawn(|| server.run());
    let (stream, _) = DefaultStream::from_unix_stream(client).unwrap();
    let conn = RustConnection::connect_to_stream(stream, 0).unwrap();
    let answer = x11::read(&conn, 0, &mut incoming, &mut clock).and_then(|()| incoming.finish());
    drop(conn);
    (answer, server.join().unwrap())
}

#[test]
fn x11_png_arrives_whole() {
    // Lớn hơn một lần đọc property, và không chia hết cho 4.
    let data = pattern(700_001);
    let (answer, _) = paste(Owner::Whole(data.clone()), room(1 << 20), patient());
    assert!(answer.unwrap() == data);
}

#[test]
fn x11_png_in_parts_is_joined_in_order() {
    let data = pattern(500_003);
    let parts = data.chunks(65_537).map(<[u8]>::to_vec).collect();
    // Cỡ báo trước chỉ là cận dưới.
    let owner = Owner::Parts(1000, parts, Then::End);
    let (answer, _) = paste(owner, room(1 << 20), patient());
    assert!(answer.unwrap() == data);
}

#[test]
fn x11_without_an_image_is_no_image() {
    for owner in [
        Owner::Nobody,
        Owner::Without(&[]),
        Owner::Without(&["TARGETS", "UTF8_STRING", "image/jpeg"]),
        Owner::Refuses,
    ] {
        let (answer, _) = paste(owner, room(100), patient());
        assert_eq!(answer, Err(ClipboardError::NoImage));
    }
}

#[test]
fn an_x11_image_over_the_limit_is_refused_without_being_copied() {
    for owner in [
        Owner::Whole(pattern(200_000)),
        Owner::Parts(200_000, vec![pattern(10)], Then::End),
    ] {
        let (answer, copied) = paste(owner, room(100_000), patient());
        assert!(too_large(&answer), "{:?}", answer.map(|data| data.len()));
        assert!(copied < 100, "đã chép {copied} byte");
    }
}

#[test]
fn x11_parts_beyond_the_announced_size_are_cut_at_the_limit() {
    let owner = Owner::Parts(1, vec![vec![7; 50_000]; 100], Then::End);
    let (answer, copied) = paste(owner, room(100_000), patient());
    assert!(too_large(&answer), "{:?}", answer.map(|data| data.len()));
    assert!(copied < 200_000, "đã chép {copied} byte");
}

#[test]
fn an_x11_owner_that_dies_between_two_parts_is_noticed_at_once() {
    let start = Instant::now();
    let owner = Owner::Parts(100, vec![pattern(100)], Then::Die);
    let (answer, _) = paste(owner, room(1000), patient());
    assert!(os_error(&answer, "closed"), "{answer:?}");
    assert!(start.elapsed() < Duration::from_secs(15), "đã chờ hết hạn");
}

#[test]
fn a_silent_x11_owner_is_given_up() {
    for owner in [
        Owner::Silent,
        Owner::Parts(100, vec![pattern(100)], Then::Hang),
    ] {
        let (answer, _) = paste(owner, room(1000), quick());
        assert!(os_error(&answer, "in time"), "{answer:?}");
    }
}

#[test]
fn an_empty_x11_image_is_an_error_of_the_sender() {
    let (answer, _) = paste(Owner::Whole(Vec::new()), room(100), patient());
    assert!(os_error(&answer, "sent nothing"), "{answer:?}");
}
