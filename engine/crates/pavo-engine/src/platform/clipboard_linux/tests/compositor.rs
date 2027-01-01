//! Wayland: compositor giả nói phần giao thức mà mã đọc dùng.

use std::collections::{BTreeMap, VecDeque};
use std::fs::File;
use std::io::IoSliceMut;
use std::mem::MaybeUninit;
use std::os::unix::net::UnixStream;
use std::thread::JoinHandle;

use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, recvmsg};

use super::super::wayland;
use super::*;

const EXT: &str = "ext_data_control_manager_v1";
const WLR: &str = "zwlr_data_control_manager_v1";

/// Những gì compositor có.
struct Desk {
    /// Các giao thức đọc clipboard, theo thứ tự báo. Hai giao thức đánh số yêu cầu và sự kiện như nhau.
    data_control: &'static [&'static str],
    /// Các kiểu MIME của clipboard; `None` là clipboard rỗng.
    offer: Option<&'static [&'static str]>,
    /// Không trả lời gì.
    frozen: bool,
}

const PNG: Desk = Desk {
    data_control: &[EXT],
    offer: Some(&["text/html", "image/png", "image/bmp"]),
    frozen: false,
};

/// Như [`PNG`], trên compositor wlroots cũ.
const OLD_PNG: Desk = Desk {
    data_control: &[WLR],
    ..PNG
};

/// `id` mà compositor tự đặt cho offer.
const OFFER: u32 = 0xff00_0000;

fn message(object: u32, opcode: u16, args: &[u8]) -> Vec<u8> {
    let len = (8 + args.len()) as u32;
    let mut out = object.to_ne_bytes().to_vec();
    out.extend(((len << 16) | u32::from(opcode)).to_ne_bytes());
    out.extend(args);
    out
}

fn text(value: &str) -> Vec<u8> {
    let mut out = (value.len() as u32 + 1).to_ne_bytes().to_vec();
    out.extend(value.as_bytes());
    out.resize(4 + (value.len() + 1).next_multiple_of(4), 0);
    out
}

fn word(bytes: &[u8], index: usize) -> u32 {
    u32::from_ne_bytes(bytes[index * 4..][..4].try_into().unwrap())
}

/// Chạy compositor tới khi bên đọc đóng kết nối. `source` là ứng dụng đã chép ảnh: nhận kiểu được hỏi và đầu ghi.
/// Trả về giao thức mà bên đọc đã hỏi clipboard.
fn serve(
    mut stream: UnixStream,
    desk: Desk,
    source: impl FnOnce(String, File) + Send + 'static,
) -> JoinHandle<Option<&'static str>> {
    std::thread::spawn(move || {
        let mut source = Some(source);
        let (mut bytes, mut fds) = (Vec::new(), VecDeque::new());
        let (mut registry, mut managers) = (0, BTreeMap::new());
        let mut used = None;
        loop {
            let mut chunk = [0; 4096];
            let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(4))];
            let mut control = RecvAncillaryBuffer::new(&mut space);
            let mut into = [IoSliceMut::new(&mut chunk)];
            let got = recvmsg(&stream, &mut into, &mut control, RecvFlags::CMSG_CLOEXEC);
            let Ok(got) = got else { return used };
            for part in control.drain() {
                if let RecvAncillaryMessage::ScmRights(sent) = part {
                    fds.extend(sent);
                }
            }
            if got.bytes == 0 {
                return used;
            }
            bytes.extend(&chunk[..got.bytes]);
            if desk.frozen {
                continue;
            }
            while bytes.len() >= 8 && bytes.len() >= (word(&bytes, 1) >> 16) as usize {
                let head = word(&bytes, 1);
                let request: Vec<u8> = bytes.drain(..(head >> 16) as usize).collect();
                let (object, args) = (word(&request, 0), &request[8..]);
                let mut out = Vec::new();
                match head & 0xffff {
                    // `wl_display.get_registry`
                    1 if object == 1 => {
                        registry = word(args, 0);
                        for (name, interface) in
                            (0u32..).zip(["wl_seat"].iter().chain(desk.data_control))
                        {
                            let mut global = name.to_ne_bytes().to_vec();
                            global.extend(text(interface));
                            global.extend(1u32.to_ne_bytes());
                            out.extend(message(registry, 0, &global));
                        }
                    }
                    // `wl_display.sync`
                    0 if object == 1 => out.extend(message(word(args, 0), 0, &[0; 4])),
                    // `wl_registry.bind`: id mới là từ cuối.
                    0 if object == registry => {
                        if let Some(index) = word(args, 0).checked_sub(1) {
                            let id = word(args, args.len() / 4 - 1);
                            managers.insert(id, desk.data_control[index as usize]);
                        }
                    }
                    // `get_data_device`
                    1 if managers.contains_key(&object) => {
                        used = Some(managers[&object]);
                        let device = word(args, 0);
                        if let Some(kinds) = desk.offer {
                            out.extend(message(device, 0, &OFFER.to_ne_bytes()));
                            for kind in kinds {
                                out.extend(message(OFFER, 0, &text(kind)));
                            }
                            out.extend(message(device, 1, &OFFER.to_ne_bytes()));
                        } else {
                            out.extend(message(device, 1, &[0; 4]));
                        }
                    }
                    // `receive`
                    0 if object == OFFER => {
                        let len = word(args, 0) as usize;
                        let kind = String::from_utf8(args[4..4 + len - 1].to_vec()).unwrap();
                        let fd = fds.pop_front().expect("không có fd");
                        let source = source.take().expect("hỏi dữ liệu hai lần");
                        std::thread::spawn(move || source(kind, File::from(fd)));
                    }
                    _ => {}
                }
                if stream.write_all(&out).is_err() {
                    return used;
                }
            }
        }
    })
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
