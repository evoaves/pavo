//! Chép và dán văn bản, dán danh sách tệp qua selection `CLIPBOARD` của X11 (ICCCM mục 2).
//!
//! X server không giữ nội dung: ứng dụng đã chép phải trả lời mọi lời hỏi, nên [`Selection`] có một kết nối, một cửa sổ ẩn và một
//! luồng trả lời, sống tới khi cửa sổ của ứng dụng đóng. Lúc đó nó nhờ trình quản lý clipboard giữ hộ, nếu có.
//! Mỗi lần dán dùng kết nối riêng ([`Reader`]), ngay trên vòng lặp sự kiện, nên mọi lần chờ đều có hạn.

use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use x11rb::connection::{Connection, SequenceNumber};
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux, EventMask,
    PropMode, Property, PropertyNotifyEvent, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
    SelectionRequestEvent, Window, WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, CURRENT_TIME, NONE};

use super::x11::Reader;
use super::{Clock, Incoming, os};
use crate::runtime::clipboard::{ClipboardError, MAX_CLIPBOARD_TEXT_BYTES, check_text_len};
use crate::time::Instant;

/// Bên giữ clipboard im lặng lâu hơn mức này thì hỏi kiểu kế tiếp. Vòng lặp sự kiện đứng chờ trong lúc đó.
pub(super) const SILENCE: Duration = Duration::from_secs(4);

/// Cả lần dán không quá số lần [`SILENCE`] này, dù dữ liệu còn tới: bằng khi cả sáu kiểu văn bản đều bị im lặng.
pub(super) const TOTAL: u32 = 6;

/// Trình quản lý clipboard phải lấy xong nội dung trong thời gian này khi cửa sổ đóng.
pub(super) const HAND_OVER: Duration = Duration::from_millis(100);
/// Văn bản dài gửi từng đợt: mỗi đợt được lấy thì hạn trên tính lại, nhưng cả việc không quá mức này.
const HAND_OVER_TOTAL: Duration = Duration::from_secs(4);

/// Một property dài nhất chừng này byte; dài hơn thì gửi từng đợt (INCR).
const PART: usize = 256 << 10;
/// Số lần gửi từng đợt cùng lúc, và hạn của bên nhận đã im lặng khi có lời hỏi mới.
pub(super) const MAX_TRANSFERS: usize = 32;
pub(super) const STALE: Duration = Duration::from_secs(30);
/// Số cặp nhiều nhất trong một lời hỏi `MULTIPLE`.
const MAX_PAIRS: u32 = 256;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        CLIPBOARD_MANAGER,
        SAVE_TARGETS,
        TARGETS,
        TIMESTAMP,
        MULTIPLE,
        ATOM_PAIR,
        INCR,
        UTF8_STRING,
        UTF8_LOWER: b"text/plain;charset=utf-8",
        UTF8_UPPER: b"text/plain;charset=UTF-8",
        TEXT,
        PLAIN: b"text/plain",
        URI_LIST: b"text/uri-list",
        PAVO_CLIPBOARD_TIME,
    }
}

/// Văn bản ISO Latin-1. Giao thức cho nó số cố định, như `AtomEnum::STRING`.
const STRING: Atom = 31;

pub(super) struct Selection {
    display: Option<String>,
    shared: Arc<Shared>,
    /// [`HAND_OVER`], trừ khi test cần lâu hơn.
    hand_over: Duration,
    /// Kết thúc khi cửa sổ bị huỷ hay mất kết nối.
    thread: Option<JoinHandle<()>>,
}

struct Shared {
    conn: RustConnection,
    window: Window,
    atoms: Atoms,
    state: Mutex<State>,
    /// `State::hand_over` vừa đổi.
    handed: Condvar,
}

#[derive(Default)]
struct State {
    /// Văn bản đang giữ; `None` khi ứng dụng khác đã nhận clipboard.
    text: Option<Arc<str>>,
    /// Yêu cầu nhận clipboard gần nhất. Tin "đã mất" có số nhỏ hơn là của lần chép trước.
    owned_at: SequenceNumber,
    /// Giờ của X server lúc chép.
    since: u32,
    hand_over: Option<HandOver>,
}

/// Việc giao nội dung cho trình quản lý clipboard.
struct HandOver {
    /// Nội dung đã được lấy trọn.
    taken: bool,
    /// Trình quản lý đã báo xong. Có bản báo trước khi lấy, nên phải đủ cả hai.
    answered: bool,
    /// Lần gần nhất có một đợt được lấy.
    moved: Instant,
}

impl Selection {
    /// Nối tới X server `display` (`None`: biến `DISPLAY`) và bật luồng trả lời.
    pub(super) fn open(display: Option<&str>, hand_over: Duration) -> Result<Self, ClipboardError> {
        let (conn, screen) =
            RustConnection::connect(display).map_err(|_| ClipboardError::Unavailable)?;
        let shared = Shared::new(conn, screen).map_err(|_| ClipboardError::Unavailable)?;
        let shared = Arc::new(shared);
        let server = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("pavo-clipboard".into())
            .spawn(move || server.serve())
            .map_err(|_| ClipboardError::Unavailable)?;
        Ok(Self {
            display: display.map(Into::into),
            shared,
            hand_over,
            thread: Some(thread),
        })
    }

    pub(super) fn set_text(&self, text: String) -> Result<(), ClipboardError> {
        if self.thread.as_ref().is_none_or(JoinHandle::is_finished) {
            return Err(lost());
        }
        let shared = &*self.shared;
        // Giữ khoá tới khi đã gửi: luồng trả lời không được thấy văn bản mới với số thứ tự cũ.
        let mut state = shared.state();
        state.text = Some(text.into());
        // Ghi thêm 0 byte: `PropertyNotify` của nó cho biết giờ của X server.
        shared
            .conn
            .change_property8(
                PropMode::APPEND,
                shared.window,
                shared.atoms.PAVO_CLIPBOARD_TIME,
                AtomEnum::INTEGER,
                &[],
            )
            .map_err(os)?;
        state.owned_at = shared
            .conn
            .set_selection_owner(shared.window, shared.atoms.CLIPBOARD, CURRENT_TIME)
            .map_err(os)?
            .sequence_number();
        shared.conn.flush().map_err(os)
    }

    /// Văn bản của chính ta, nếu ta đang giữ clipboard. Nó có thể vừa mất sau khi X server trả lời: khi đó hỏi chủ mới.
    fn own_text(&self) -> Result<Option<Arc<str>>, ClipboardError> {
        Ok(match self.shared.owns()? {
            true => self.shared.state().text.clone(),
            false => None,
        })
    }

    pub(super) fn text(&self, silence: Duration) -> Result<String, ClipboardError> {
        let atoms = &self.shared.atoms;
        if let Some(text) = self.own_text()? {
            return Ok(text.as_ref().into());
        }
        let names = [
            atoms.UTF8_STRING,
            atoms.UTF8_LOWER,
            atoms.UTF8_UPPER,
            STRING,
            atoms.TEXT,
            atoms.PLAIN,
        ];
        let (name, data) = self.read(&names, MAX_CLIPBOARD_TEXT_BYTES as u64, silence)?;
        if name == STRING {
            let wide = data.iter().filter(|byte| !byte.is_ascii()).count();
            check_text_len(data.len() + wide)?;
            return Ok(data.into_iter().map(char::from).collect());
        }
        String::from_utf8(data).map_err(|_| ClipboardError::NotText)
    }

    /// Các đường dẫn tuyệt đối trong danh sách tệp.
    pub(super) fn files(&self, silence: Duration) -> Result<Vec<PathBuf>, ClipboardError> {
        let list = match self.own_text()? {
            Some(_) => Err(ClipboardError::NotText),
            // Tài liệu của `request_clipboard_files` hứa không giới hạn độ dài.
            None => self.read(&[self.shared.atoms.URI_LIST], u64::MAX, silence),
        };
        match list {
            Ok((_, list)) => Ok(paths(&list)),
            Err(ClipboardError::NotText) => Err(ClipboardError::NoFiles),
            Err(error) => Err(error),
        }
    }

    /// Dữ liệu, nhiều nhất `max` byte, ở dạng đầu tiên trong `names` mà bên giữ clipboard đưa; `NotText` nếu không có dạng nào.
    fn read(
        &self,
        names: &[Atom],
        max: u64,
        silence: Duration,
    ) -> Result<(Atom, Vec<u8>), ClipboardError> {
        let (conn, screen) = RustConnection::connect(self.display.as_deref()).map_err(os)?;
        let atoms = &self.shared.atoms;
        let mut clock = Clock::for_text(silence, silence * TOTAL);
        let reader = Reader::open(&conn, screen, atoms.CLIPBOARD, atoms.INCR, &clock)?;
        let Some(reader) = reader else {
            return Err(ClipboardError::NotText);
        };
        for &name in names {
            clock.progress();
            let mut incoming = Incoming::text(max);
            // Mỗi dạng một property: câu trả lời muộn cho dạng trước không lẫn vào dạng sau.
            match reader.receive(name, name, &mut incoming, &mut clock) {
                Ok(Some(kind)) if kind == name => return Ok((name, incoming.data)),
                Ok(Some(_)) => {
                    return Err(ClipboardError::Os(
                        "the application that copied sent another type than it was asked for"
                            .into(),
                    ));
                }
                // Bị từ chối, hết giờ, hay bên kia vừa đóng.
                Ok(None) | Err(ClipboardError::NotText) => {}
                Err(error) => return Err(error),
            }
        }
        Err(ClipboardError::NotText)
    }

    /// Nhờ trình quản lý clipboard lấy nội dung trước khi nó mất theo cửa sổ (freedesktop `ClipboardManager`).
    fn hand_over(&self) -> Result<(), ClipboardError> {
        let shared = &*self.shared;
        if !shared.owns()? {
            return Ok(());
        }
        let mut state = shared.state();
        if state.text.is_none() {
            return Ok(());
        }
        let start = Instant::now();
        state.hand_over = Some(HandOver {
            taken: false,
            answered: false,
            moved: start,
        });
        shared
            .conn
            .convert_selection(
                shared.window,
                shared.atoms.CLIPBOARD_MANAGER,
                shared.atoms.SAVE_TARGETS,
                shared.atoms.SAVE_TARGETS,
                CURRENT_TIME,
            )
            .map_err(os)?;
        shared.conn.flush().map_err(os)?;
        while let Some(job) = &state.hand_over {
            let end = (job.moved + self.hand_over).min(start + HAND_OVER_TOTAL);
            let left = end.saturating_duration_since(Instant::now());
            if (job.taken && job.answered) || left.is_zero() {
                break;
            }
            let woken = shared.handed.wait_timeout(state, left);
            state = woken.unwrap_or_else(PoisonError::into_inner).0;
        }
        Ok(())
    }
}

impl Drop for Selection {
    /// Lỗi ở đây nghĩa là kết nối đã mất: luồng trả lời cũng thấy và tự kết thúc.
    fn drop(&mut self) {
        let _ = self.hand_over();
        if let Ok(cookie) = self.shared.conn.destroy_window(self.shared.window) {
            drop(cookie);
        }
        let _ = self.shared.conn.flush();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn lost() -> ClipboardError {
    ClipboardError::Os("the connection of the clipboard to the X server is lost".into())
}

/// Một văn bản dài đang gửi từng đợt cho một ứng dụng khác.
struct Transfer {
    window: Window,
    property: Atom,
    kind: Atom,
    data: Arc<[u8]>,
    sent: usize,
    moved: Instant,
}

impl Shared {
    fn new(conn: RustConnection, screen: usize) -> Result<Self, ClipboardError> {
        let atoms = Atoms::new(&conn).map_err(os)?.reply().map_err(os)?;
        let events = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
        let window = hidden_window(&conn, screen, events)?;
        conn.flush().map_err(os)?;
        Ok(Self {
            conn,
            window,
            atoms,
            state: Mutex::default(),
            handed: Condvar::new(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// X server có đang coi ta là bên giữ clipboard không.
    fn owns(&self) -> Result<bool, ClipboardError> {
        let owner = self.conn.get_selection_owner(self.atoms.CLIPBOARD);
        let owner = owner.map_err(os)?.reply().map_err(os)?.owner;
        Ok(owner == self.window)
    }

    /// Thân của luồng trả lời. Lỗi của một ứng dụng khác (vd. cửa sổ của nó đã mất) tới dưới dạng sự kiện và được bỏ qua.
    fn serve(&self) {
        let mut transfers = Vec::new();
        while let Ok((event, sequence)) = self.conn.wait_for_event_with_sequence() {
            match event {
                Event::DestroyNotify(event) if event.window == self.window => return,
                Event::DestroyNotify(event) => {
                    transfers.retain(|transfer: &Transfer| transfer.window != event.window);
                }
                Event::SelectionClear(event) if event.selection == self.atoms.CLIPBOARD => {
                    let mut state = self.state();
                    if sequence >= state.owned_at {
                        state.text = None;
                    }
                }
                Event::SelectionRequest(event) => self.answer(&event, &mut transfers),
                Event::SelectionNotify(event)
                    if event.selection == self.atoms.CLIPBOARD_MANAGER =>
                {
                    self.progress(|job| job.answered = true);
                }
                Event::PropertyNotify(event) if event.window == self.window => {
                    if event.atom == self.atoms.PAVO_CLIPBOARD_TIME {
                        self.state().since = event.time;
                    }
                }
                Event::PropertyNotify(event) if event.state == Property::DELETE => {
                    self.send_part(&event, &mut transfers);
                }
                _ => {}
            }
            if self.conn.flush().is_err() {
                return;
            }
        }
    }

    /// Ghi tiến triển của việc giao nội dung, nếu đang giao.
    fn progress(&self, change: impl FnOnce(&mut HandOver)) {
        if let Some(job) = &mut self.state().hand_over {
            change(job);
            self.handed.notify_all();
        }
    }

    fn answer(&self, event: &SelectionRequestEvent, transfers: &mut Vec<Transfer>) {
        transfers.retain(|transfer| transfer.moved.elapsed() < STALE);
        let (text, since) = {
            let state = self.state();
            (state.text.clone(), state.since)
        };
        // Ứng dụng đời cũ không nêu property: ICCCM bảo dùng tên của kiểu.
        let property = match event.property {
            NONE => event.target,
            property => property,
        };
        let done = match text {
            Some(text) if event.selection == self.atoms.CLIPBOARD => {
                let mut offer = Offer {
                    shared: self,
                    text,
                    since,
                    requestor: event.requestor,
                    transfers,
                };
                if event.target == self.atoms.MULTIPLE {
                    event.property != NONE && offer.put_each(property)
                } else {
                    offer.put(event.target, property)
                }
            }
            _ => false,
        };
        let answer = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: event.time,
            requestor: event.requestor,
            selection: event.selection,
            target: event.target,
            property: if done { property } else { NONE },
        };
        // Mất kết nối thì `serve` thấy ở lần chờ kế tiếp.
        let _ = self
            .conn
            .send_event(false, event.requestor, EventMask::NO_EVENT, answer);
    }

    /// Bên nhận vừa xoá property: theo INCR là xin đợt kế tiếp. Đợt rỗng nghĩa là hết.
    fn send_part(&self, event: &PropertyNotifyEvent, transfers: &mut Vec<Transfer>) {
        let asked = |transfer: &Transfer| {
            (transfer.window, transfer.property) == (event.window, event.atom)
        };
        let Some(index) = transfers.iter().position(asked) else {
            return;
        };
        let transfer = &mut transfers[index];
        let end = (transfer.sent + self.longest_property()).min(transfer.data.len());
        let part = &transfer.data[transfer.sent..end];
        let _ = self.conn.change_property8(
            PropMode::REPLACE,
            transfer.window,
            transfer.property,
            transfer.kind,
            part,
        );
        let finished = part.is_empty();
        transfer.sent = end;
        transfer.moved = Instant::now();
        if finished {
            transfers.swap_remove(index);
            if transfers.iter().all(|other| other.window != event.window) {
                self.watch(event.window, EventMask::NO_EVENT);
            }
        }
        self.progress(|job| {
            job.moved = Instant::now();
            job.taken |= finished;
        });
    }

    fn watch(&self, window: Window, events: EventMask) {
        let events = ChangeWindowAttributesAux::new().event_mask(events);
        let _ = self.conn.change_window_attributes(window, &events);
    }

    /// Vừa trong một yêu cầu X11 thường, không cần phần mở rộng BIG-REQUESTS.
    fn longest_property(&self) -> usize {
        let request = usize::from(self.conn.setup().maximum_request_length) * 4;
        // Phần đầu của yêu cầu ChangeProperty là 24 byte. Giao thức hứa một yêu cầu dài ít nhất 16 KiB.
        request.saturating_sub(64).clamp(4, PART)
    }
}

/// Trả lời một lời hỏi của `requestor`.
struct Offer<'a> {
    shared: &'a Shared,
    text: Arc<str>,
    since: u32,
    requestor: Window,
    transfers: &'a mut Vec<Transfer>,
}

impl Offer<'_> {
    /// Đặt clipboard ở dạng `target` vào `property`; `false` là từ chối.
    fn put(&mut self, target: Atom, property: Atom) -> bool {
        let atoms = &self.shared.atoms;
        // Lời hỏi mới dùng lại property nghĩa là bên nhận đã bỏ dở lần gửi cũ. Giữ lại thì khi nó xoá câu trả lời này, ta sẽ đặt một đợt
        // của văn bản cũ vào đó.
        self.transfers
            .retain(|old| (old.window, old.property) != (self.requestor, property));
        if target == atoms.TARGETS {
            return self.put_words(property, AtomEnum::ATOM.into(), &self.targets());
        }
        if target == atoms.TIMESTAMP {
            return self.put_words(property, AtomEnum::INTEGER.into(), &[self.since]);
        }
        if target == STRING {
            let data = latin_1(&self.text);
            return data.is_some_and(|data| self.put_text(property, STRING, data.into()));
        }
        let same = [
            atoms.UTF8_STRING,
            atoms.UTF8_LOWER,
            atoms.UTF8_UPPER,
            atoms.PLAIN,
        ];
        let kind = if target == atoms.TEXT {
            atoms.UTF8_STRING
        } else if same.contains(&target) {
            target
        } else {
            return false;
        };
        self.put_text(property, kind, self.text.clone().into())
    }

    /// `MULTIPLE`: `property` chứa các cặp kiểu và property. Cặp nào hỏng thì property của nó được đổi thành `NONE`.
    fn put_each(&mut self, property: Atom) -> bool {
        let conn = &self.shared.conn;
        let words = MAX_PAIRS * 2;
        let list = conn.get_property(false, self.requestor, property, AtomEnum::ANY, 0, words);
        let Some(list) = list.ok().and_then(|cookie| cookie.reply().ok()) else {
            return false;
        };
        let Some(mut pairs) = list.value32().map(Iterator::collect::<Vec<u32>>) else {
            return false;
        };
        if pairs.is_empty() || pairs.len() % 2 != 0 || list.bytes_after != 0 {
            return false;
        }
        let mut failed = false;
        for pair in pairs.as_chunks_mut::<2>().0 {
            // `put` không nhận `MULTIPLE`, nên không lồng nhau được.
            if pair[1] == NONE || !self.put(pair[0], pair[1]) {
                pair[1] = NONE;
                failed = true;
            }
        }
        !failed || self.put_words(property, self.shared.atoms.ATOM_PAIR, &pairs)
    }

    fn targets(&self) -> Vec<Atom> {
        let atoms = &self.shared.atoms;
        let mut targets = vec![
            atoms.UTF8_STRING,
            atoms.UTF8_LOWER,
            atoms.UTF8_UPPER,
            atoms.TEXT,
            atoms.PLAIN,
        ];
        if latin_1(&self.text).is_some() {
            targets.push(STRING);
        }
        // `SAVE_TARGETS` chỉ để báo cho trình quản lý clipboard là ta sẽ nhờ nó giữ hộ.
        targets.extend([
            atoms.TARGETS,
            atoms.TIMESTAMP,
            atoms.MULTIPLE,
            atoms.SAVE_TARGETS,
        ]);
        targets
    }

    fn put_words(&self, property: Atom, kind: Atom, words: &[u32]) -> bool {
        let conn = &self.shared.conn;
        conn.change_property32(PropMode::REPLACE, self.requestor, property, kind, words)
            .is_ok()
    }

    /// Đặt trọn một lần nếu vừa, không thì bắt đầu gửi từng đợt: property chỉ chứa cỡ, và các đợt đi khi bên nhận xoá nó.
    fn put_text(&mut self, property: Atom, kind: Atom, data: Arc<[u8]>) -> bool {
        let shared = self.shared;
        if data.len() <= shared.longest_property() {
            let put = shared.conn.change_property8(
                PropMode::REPLACE,
                self.requestor,
                property,
                kind,
                &data,
            );
            shared.progress(|job| job.taken = true);
            return put.is_ok();
        }
        let (window, len) = (self.requestor, data.len() as u32);
        if self.transfers.len() >= MAX_TRANSFERS {
            return false;
        }
        // Xin sự kiện trước khi đặt, để không lỡ lần xoá nào.
        shared.watch(
            window,
            EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY,
        );
        self.transfers.push(Transfer {
            window,
            property,
            kind,
            data,
            sent: 0,
            moved: Instant::now(),
        });
        shared.progress(|job| job.moved = Instant::now());
        self.put_words(property, shared.atoms.INCR, &[len])
    }
}

/// `None` nếu có chữ nằm ngoài Latin-1: thà từ chối còn hơn đổi chữ của người dùng thành dấu hỏi.
fn latin_1(text: &str) -> Option<Vec<u8>> {
    text.chars().map(|c| u8::try_from(c).ok()).collect()
}

/// Cửa sổ không bao giờ hiện, chỉ để nhận sự kiện và property.
pub(super) fn hidden_window(
    conn: &RustConnection,
    screen: usize,
    events: EventMask,
) -> Result<Window, ClipboardError> {
    let root = conn.setup().roots.get(screen);
    let root = root.ok_or(ClipboardError::Unavailable)?.root;
    let window = conn.generate_id().map_err(os)?;
    conn.create_window(
        COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        COPY_FROM_PARENT,
        &CreateWindowAux::new().event_mask(events),
    )
    .map_err(os)?;
    Ok(window)
}

/// Các tệp trong một `text/uri-list` (RFC 2483). Dòng không phải `file://` bị bỏ, và cả tệp trên máy khác (`file://máy/tệp`): bỏ
/// tên máy đi là nhầm sang tệp của máy này.
fn paths(list: &[u8]) -> Vec<PathBuf> {
    let lines = list.split(|byte| *byte == b'\n');
    lines
        .filter_map(|line| {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let path = unescape(line.strip_prefix(b"file://")?);
            // Tên không phải UTF-8 bị bỏ, như trước.
            std::str::from_utf8(&path).ok()?;
            Some(PathBuf::from(std::ffi::OsString::from_vec(path)))
        })
        .filter(|path| path.is_absolute())
        .collect()
}

/// Đổi `%XX` thành byte; dấu `%` không kèm hai chữ số hex thì để nguyên.
fn unescape(mut text: &[u8]) -> Vec<u8> {
    let hex = |byte: u8| char::from(byte).to_digit(16).map(|digit| digit as u8);
    let mut out = Vec::with_capacity(text.len());
    while let [first, rest @ ..] = text {
        text = rest;
        let code = match rest {
            [high, low, ..] if *first == b'%' => hex(*high).zip(hex(*low)),
            _ => None,
        };
        if let Some((high, low)) = code {
            out.push(high << 4 | low);
            text = &rest[2..];
        } else {
            out.push(*first);
        }
    }
    out
}
