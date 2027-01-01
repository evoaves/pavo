//! Wayland: compositor giả nói phần giao thức mà mã đọc và chép dùng. Nhiều kết nối cùng nói với một [`Session`] thì thấy chung một
//! clipboard, như các ứng dụng trên một desktop.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::File;
use std::io::{IoSlice, IoSliceMut, PipeReader};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recvmsg, sendmsg,
};

use super::super::wayland;
use super::*;

const EXT: &str = "ext_data_control_manager_v1";
const WLR: &str = "zwlr_data_control_manager_v1";

/// Những gì compositor có.
#[derive(Clone, Copy)]
pub(super) struct Desk {
    /// Các giao thức đọc clipboard, theo thứ tự báo. Hai giao thức đánh số yêu cầu và sự kiện như nhau.
    pub(super) data_control: &'static [&'static str],
    /// Các kiểu MIME của clipboard khi chưa ai chép qua [`Session`]; `None` là clipboard rỗng.
    pub(super) offer: Option<&'static [&'static str]>,
    /// Không trả lời gì.
    pub(super) frozen: bool,
    /// Số ghế, mỗi ghế một clipboard.
    pub(super) seats: u32,
}

pub(super) const PNG: Desk = Desk {
    data_control: &[EXT],
    offer: Some(&["text/html", "image/png", "image/bmp"]),
    frozen: false,
    seats: 1,
};

/// Như [`PNG`], trên compositor wlroots cũ.
pub(super) const OLD_PNG: Desk = Desk {
    data_control: &[WLR],
    ..PNG
};

/// `id` đầu tiên mà compositor tự đặt cho offer, ở mỗi kết nối.
const OFFER: u32 = 0xff00_0000;

pub(in crate::platform) fn message(object: u32, opcode: u16, args: &[u8]) -> Vec<u8> {
    let len = (8 + args.len()) as u32;
    let mut out = object.to_ne_bytes().to_vec();
    out.extend(((len << 16) | u32::from(opcode)).to_ne_bytes());
    out.extend(args);
    out
}

pub(in crate::platform) fn text(value: &str) -> Vec<u8> {
    let mut out = (value.len() as u32 + 1).to_ne_bytes().to_vec();
    out.extend(value.as_bytes());
    out.resize(4 + (value.len() + 1).next_multiple_of(4), 0);
    out
}

pub(in crate::platform) fn word(bytes: &[u8], index: usize) -> u32 {
    u32::from_ne_bytes(bytes[index * 4..][..4].try_into().unwrap())
}

/// Chuỗi ở đầu `args`.
pub(in crate::platform) fn string(args: &[u8]) -> String {
    let len = word(args, 0) as usize;
    String::from_utf8(args[4..4 + len - 1].to_vec()).unwrap()
}

/// Ứng dụng đã chép trước khi test chạy: nhận kiểu được hỏi và đầu ghi.
type Source = Box<dyn FnOnce(String, File) + Send>;

pub(super) struct Session {
    desk: Desk,
    source: Mutex<Option<Source>>,
    board: Mutex<Board>,
}

#[derive(Default)]
pub(super) struct Board {
    /// Bên đã chép qua compositor này, theo ghế.
    copied: BTreeMap<u32, Copied>,
    /// Số kết nối đã mở từ đầu.
    pub(super) connections: u32,
    /// Offer (kết nối, `id`) mà bên nhận chưa huỷ.
    pub(super) offers: BTreeSet<(u32, u32)>,
    pub(super) frozen: bool,
}

struct Copied {
    client: u32,
    stream: UnixStream,
    source: u32,
    kinds: Vec<String>,
}

impl Copied {
    /// Nhờ bên đã chép gửi dữ liệu kiểu `kind` vào `pipe`. Nó có thể vừa đóng: khi đó ống đóng theo.
    fn send(&self, kind: &str, pipe: impl AsFd) {
        let bytes = message(self.source, 0, &text(kind));
        let fds = [pipe.as_fd()];
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
        let mut control = SendAncillaryBuffer::new(&mut space);
        assert!(control.push(SendAncillaryMessage::ScmRights(&fds)));
        let into = [IoSlice::new(&bytes)];
        if let Ok(sent) = sendmsg(&self.stream, &into, &mut control, SendFlags::NOSIGNAL) {
            assert_eq!(sent, bytes.len());
        }
    }
}

/// Một kết nối, với các `id` mà bên kia đã đặt.
struct Client {
    number: u32,
    stream: UnixStream,
    registry: u32,
    seats: BTreeMap<u32, u32>,
    managers: BTreeMap<u32, &'static str>,
    devices: BTreeMap<u32, u32>,
    sources: BTreeMap<u32, Vec<String>>,
    /// Offer của clipboard, theo ghế. Không có offer của primary selection: không ai được hỏi dữ liệu của nó.
    offers: BTreeMap<u32, u32>,
    made: u32,
    used: Option<&'static str>,
}

impl Client {
    /// Báo nội dung mới cho `device`: `event` là 1 (`selection`) hay 3 (`primary_selection`).
    fn introduce(
        &mut self,
        board: &mut Board,
        device: u32,
        event: u16,
        kinds: Option<&[String]>,
    ) -> Vec<u8> {
        let Some(kinds) = kinds else {
            return message(device, event, &[0; 4]);
        };
        let offer = OFFER + self.made;
        self.made += 1;
        board.offers.insert((self.number, offer));
        if event == 1 {
            self.offers.insert(offer, self.devices[&device]);
        }
        let mut out = message(device, 0, &offer.to_ne_bytes());
        for kind in kinds {
            out.extend(message(offer, 0, &text(kind)));
        }
        out.extend(message(device, event, &offer.to_ne_bytes()));
        out
    }
}

impl Session {
    pub(super) fn new(desk: Desk, source: impl FnOnce(String, File) + Send + 'static) -> Arc<Self> {
        Arc::new(Self {
            desk,
            source: Mutex::new(Some(Box::new(source))),
            board: Mutex::new(Board {
                frozen: desk.frozen,
                ..Board::default()
            }),
        })
    }

    pub(super) fn board(&self) -> MutexGuard<'_, Board> {
        self.board.lock().unwrap()
    }

    /// Clipboard của một cửa sổ trong phiên này, không có X server.
    pub(super) fn clipboard(self: &Arc<Self>) -> LinuxClipboard {
        let session = Arc::clone(self);
        LinuxClipboard {
            wayland: Box::new(move || {
                let (client, server) = UnixStream::pair().unwrap();
                session.talk(server);
                Some(client)
            }),
            ..LinuxClipboard::on("unix/:59999".into())
        }
    }

    /// Các kiểu mà bên đã chép ở `seat` đưa ra.
    pub(super) fn kinds(&self, seat: u32) -> Option<Vec<String>> {
        Some(self.board().copied.get(&seat)?.kinds.clone())
    }

    /// Hỏi bên đã chép như một ứng dụng khác; chưa đọc gì.
    pub(super) fn ask(&self, seat: u32, kind: &str) -> PipeReader {
        let (reader, writer) = std::io::pipe().unwrap();
        self.ask_into(seat, kind, writer);
        reader
    }

    pub(super) fn ask_into(&self, seat: u32, kind: &str, pipe: impl AsFd) {
        self.board().copied[&seat].send(kind, pipe);
    }

    /// Cắt kết nối của bên đã chép.
    pub(super) fn hang_up(&self, seat: u32) {
        let stream = &self.board().copied[&seat].stream;
        stream.shutdown(std::net::Shutdown::Both).unwrap();
    }

    /// Nói chuyện với một kết nối tới khi bên kia đóng. Trả về giao thức mà nó đã hỏi clipboard.
    fn talk(self: &Arc<Self>, stream: UnixStream) -> JoinHandle<Option<&'static str>> {
        let session = Arc::clone(self);
        let number = {
            let mut board = self.board();
            board.connections += 1;
            board.connections
        };
        std::thread::spawn(move || {
            let mut client = Client {
                number,
                stream,
                registry: 0,
                seats: BTreeMap::new(),
                managers: BTreeMap::new(),
                devices: BTreeMap::new(),
                sources: BTreeMap::new(),
                offers: BTreeMap::new(),
                made: 0,
                used: None,
            };
            session.listen(&mut client);
            // Nội dung mất theo bên đã chép.
            let mut board = session.board();
            board.copied.retain(|_, copied| copied.client != number);
            board.offers.retain(|(client, _)| *client != number);
            client.used
        })
    }

    fn listen(&self, client: &mut Client) {
        let (mut bytes, mut fds) = (Vec::new(), VecDeque::new());
        loop {
            let mut chunk = [0; 4096];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let mut into = [IoSliceMut::new(&mut chunk)];
            let flags = RecvFlags::CMSG_CLOEXEC;
            let Ok(got) = recvmsg(&client.stream, &mut into, &mut control, flags) else {
                return;
            };
            for part in control.drain() {
                if let RecvAncillaryMessage::ScmRights(sent) = part {
                    fds.extend(sent);
                }
            }
            if got.bytes == 0 {
                return;
            }
            bytes.extend(&chunk[..got.bytes]);
            while bytes.len() >= 8 && bytes.len() >= (word(&bytes, 1) >> 16) as usize {
                let head = word(&bytes, 1);
                let request: Vec<u8> = bytes.drain(..(head >> 16) as usize).collect();
                // Giữ khoá tới khi gửi xong: hai luồng không viết xen vào một kết nối.
                let mut board = self.board();
                if board.frozen {
                    continue;
                }
                let out = self.answer(client, &mut board, head & 0xffff, &request, &mut fds);
                if client.stream.write_all(&out).is_err() {
                    return;
                }
            }
        }
    }

    fn answer(
        &self,
        client: &mut Client,
        board: &mut Board,
        opcode: u32,
        request: &[u8],
        fds: &mut VecDeque<OwnedFd>,
    ) -> Vec<u8> {
        let (object, args) = (word(request, 0), &request[8..]);
        let mut out = Vec::new();
        match opcode {
            // `wl_display.get_registry`
            1 if object == 1 => {
                client.registry = word(args, 0);
                let seats = (0..self.desk.seats).map(|_| &"wl_seat");
                for (name, interface) in (0u32..).zip(seats.chain(self.desk.data_control)) {
                    let mut global = name.to_ne_bytes().to_vec();
                    global.extend(text(interface));
                    global.extend(1u32.to_ne_bytes());
                    out.extend(message(client.registry, 0, &global));
                }
            }
            // `wl_display.sync`
            0 if object == 1 => out.extend(message(word(args, 0), 0, &[0; 4])),
            // `wl_registry.bind`: id mới là từ cuối.
            0 if object == client.registry => {
                let (name, id) = (word(args, 0), word(args, args.len() / 4 - 1));
                match name.checked_sub(self.desk.seats) {
                    Some(index) => {
                        let manager = self.desk.data_control[index as usize];
                        client.managers.insert(id, manager);
                    }
                    None => drop(client.seats.insert(id, name)),
                }
            }
            // `create_data_source`
            0 if client.managers.contains_key(&object) => {
                client.sources.insert(word(args, 0), Vec::new());
            }
            // `get_data_device`
            1 if client.managers.contains_key(&object) => {
                let protocol = client.managers[&object];
                client.used = Some(protocol);
                let (device, seat) = (word(args, 0), client.seats[&word(args, 1)]);
                client.devices.insert(device, seat);
                let before = self.desk.offer.map(|kinds| {
                    let kinds = kinds.iter().map(|kind| (*kind).to_owned());
                    kinds.collect::<Vec<_>>()
                });
                let kinds = match board.copied.get(&seat) {
                    Some(copied) => Some(copied.kinds.clone()),
                    None => before,
                };
                out.extend(client.introduce(board, device, 1, kinds.as_deref()));
                // Bản 1 của `wlr` chưa có primary selection.
                if protocol == EXT {
                    let marked = ["text/plain".to_owned()];
                    out.extend(client.introduce(board, device, 3, Some(&marked)));
                }
            }
            // `source.offer`
            0 if client.sources.contains_key(&object) => {
                client.sources.entry(object).or_default().push(string(args));
            }
            // `set_selection`
            0 if client.devices.contains_key(&object) => {
                let (source, seat) = (word(args, 0), client.devices[&object]);
                let kinds = client.sources[&source].clone();
                out.extend(client.introduce(board, object, 1, Some(&kinds)));
                let new = Copied {
                    client: client.number,
                    stream: client.stream.try_clone().unwrap(),
                    source,
                    kinds,
                };
                if let Some(mut old) = board.copied.insert(seat, new) {
                    // `cancelled`; bên cũ có thể vừa đóng.
                    let _ = old.stream.write_all(&message(old.source, 1, &[]));
                }
            }
            // `receive`
            0 if object >= OFFER => {
                let (kind, fd) = (string(args), fds.pop_front().expect("không có fd"));
                let seat = client.offers[&object];
                if let Some(copied) = board.copied.get(&seat) {
                    copied.send(&kind, fd);
                } else {
                    let source = self.source.lock().unwrap().take();
                    let source = source.expect("hỏi dữ liệu hai lần");
                    std::thread::spawn(move || source(kind, File::from(fd)));
                }
            }
            // `offer.destroy`
            1 if object >= OFFER => {
                assert!(board.offers.remove(&(client.number, object)), "huỷ hai lần");
            }
            _ => {}
        }
        out
    }
}

/// Chạy compositor cho một kết nối duy nhất.
fn serve(
    stream: UnixStream,
    desk: Desk,
    source: impl FnOnce(String, File) + Send + 'static,
) -> JoinHandle<Option<&'static str>> {
    Session::new(desk, source).talk(stream)
}

fn paste(
    desk: Desk,
    mut incoming: Incoming,
    mut clock: Clock,
    source: impl FnOnce(String, File) + Send + 'static,
) -> Result<Vec<u8>, ClipboardError> {
    let (client, server) = UnixStream::pair().unwrap();
    let compositor = serve(server, desk, source);
    let answered = wayland::read(client, &mut incoming, &mut clock);
    compositor.join().unwrap();
    assert!(answered?, "compositor có giao thức mà không được dùng");
    incoming.finish()
}

#[test]
fn wayland_png_arrives_whole() {
    for desk in [PNG, OLD_PNG] {
        let data = pattern(300_000);
        let sent = data.clone();
        let answer = paste(desk, room(1 << 20), patient(), move |kind, mut file| {
            assert_eq!(kind, "image/png");
            file.write_all(&sent).unwrap();
        });
        assert!(answer.unwrap() == data);
    }
}

#[test]
fn wayland_without_an_image_is_no_image() {
    for data_control in [PNG.data_control, OLD_PNG.data_control] {
        for offer in [None, Some(&["text/plain", "image/jpeg"][..])] {
            let desk = Desk {
                data_control,
                offer,
                ..PNG
            };
            let answer = paste(desk, room(100), patient(), |_, _| {});
            assert_eq!(answer, Err(ClipboardError::NoImage));
        }
    }
}

#[test]
fn a_compositor_with_both_protocols_is_asked_through_ext() {
    for data_control in [&[EXT, WLR], &[WLR, EXT]] {
        let desk = Desk {
            data_control,
            ..PNG
        };
        let (client, server) = UnixStream::pair().unwrap();
        let compositor = serve(server, desk, |_, mut file| file.write_all(&[1]).unwrap());
        let answer = wayland::read(client, &mut room(100), &mut patient());
        assert_eq!(answer, Ok(true));
        assert_eq!(compositor.join().unwrap(), Some(EXT), "{data_control:?}");
    }
}

#[test]
fn a_compositor_without_the_protocol_leaves_the_work_to_x11() {
    let desk = Desk {
        data_control: &[],
        ..PNG
    };
    let (client, server) = UnixStream::pair().unwrap();
    let compositor = serve(server, desk, |_, _| {});
    let answer = wayland::read(client, &mut room(100), &mut patient());
    assert_eq!(answer, Ok(false));
    assert_eq!(compositor.join().unwrap(), None);
}

#[test]
fn a_wayland_sender_that_never_stops_is_cut_at_the_limit() {
    for desk in [PNG, OLD_PNG] {
        let answer = paste(desk, room(100_000), patient(), |_, mut file| {
            while file.write_all(&[7; 4096]).is_ok() {}
        });
        assert!(too_large(&answer), "{:?}", answer.map(|data| data.len()));
    }
}

#[test]
fn a_silent_wayland_sender_is_given_up() {
    for desk in [PNG, OLD_PNG] {
        let (_hold, wait) = std::sync::mpsc::channel::<()>();
        let answer = paste(desk, room(100), quick(), move |_, mut file| {
            file.write_all(&[1; 10]).unwrap();
            let _ = wait.recv_timeout(Duration::from_secs(15));
        });
        assert!(os_error(&answer, "in time"), "{answer:?}");
    }
}

#[test]
fn a_wayland_sender_that_dies_at_once_is_an_error() {
    for desk in [PNG, OLD_PNG] {
        let answer = paste(desk, room(100), patient(), |_, file| drop(file));
        assert!(os_error(&answer, "sent nothing"), "{answer:?}");
    }
}

#[test]
fn a_frozen_compositor_is_given_up() {
    let desk = Desk {
        frozen: true,
        ..PNG
    };
    let answer = paste(desk, room(100), quick(), |_, _| {});
    assert!(os_error(&answer, "in time"), "{answer:?}");
}
