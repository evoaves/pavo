//! Một X server giả cho nhiều ứng dụng cùng lúc, có số hiệu riêng như X server thật: đủ phần cửa sổ, property và selection để ứng dụng X11
//! thật (kể cả `arboard`) chép và dán qua nó. Không vẽ gì, không có phần mở rộng nào.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use x11rb::protocol::xproto::{Screen, Setup};
use x11rb::x11_utils::Serialize;

/// Số có sẵn theo giao thức; tên khác được cấp từ 100.
const KNOWN_ATOMS: [(&str, u32); 5] = [
    ("PRIMARY", 1),
    ("SECONDARY", 2),
    ("ATOM", 4),
    ("INTEGER", 19),
    ("STRING", 31),
];
const FIRST_ATOM: u32 = 100;
const STRUCTURE_NOTIFY: u32 = 0x2_0000;
const PROPERTY_CHANGE: u32 = 0x40_0000;

pub(super) struct Display {
    name: String,
    state: Arc<Mutex<State>>,
}

/// Property từ chừng này byte là dài, và dài nhất tới đâu, theo [`Display::grow`].
const LONG: usize = 64 << 10;
const GROWN: usize = 64 << 20;

#[derive(Default)]
struct State {
    atoms: Vec<String>,
    windows: HashMap<u32, Window>,
    /// Theo tên selection: cửa sổ giữ nó, và lúc nhận.
    selections: HashMap<u32, (u32, u32)>,
    clients: HashMap<u32, Client>,
    /// Tăng một sau mỗi yêu cầu.
    time: u32,
    /// Số byte nội dung property đã đưa cho các ứng dụng.
    copied: usize,
    /// Property dài nhất từng được đặt.
    longest: usize,
    /// Xem [`Display::grow`].
    grows: bool,
}

struct Window {
    client: u32,
    /// Sự kiện mà mỗi kết nối đã xin.
    masks: HashMap<u32, u32>,
    /// Kiểu, số bit mỗi phần tử, dữ liệu.
    properties: HashMap<u32, (u32, u8, Vec<u8>)>,
}

struct Client {
    stream: UnixStream,
    sequence: u16,
}

fn word(bytes: &[u8], at: usize) -> u32 {
    u32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
}

impl Display {
    pub(super) fn new() -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // Ứng dụng X11 thử không gian tên trừu tượng trước, nên không có tệp nào phải dọn. Số đã có ai dùng thì thử số khác.
        let (number, listener) = loop {
            let taken = std::process::id() + NEXT.fetch_add(1, Ordering::Relaxed);
            let number = 1000 + taken % 50_000;
            let address = SocketAddr::from_abstract_name(format!("/tmp/.X11-unix/X{number}"));
            if let Ok(listener) = UnixListener::bind_addr(&address.unwrap()) {
                break (number, listener);
            }
        };
        let state = Arc::new(Mutex::new(State::default()));
        let shared = Arc::clone(&state);
        // Kết thúc cùng tiến trình test.
        std::thread::spawn(move || {
            for (id, stream) in (1..).zip(listener.incoming()) {
                let shared = Arc::clone(&shared);
                std::thread::spawn(move || serve(&shared, id, stream.unwrap()));
            }
        });
        // Chỉ qua socket: không thử TCP.
        let name = format!("unix/:{number}");
        Self { name, state }
    }

    /// Giá trị cho biến `DISPLAY`.
    pub(super) fn name(&self) -> String {
        self.name.clone()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// Cửa sổ đang giữ `CLIPBOARD`, và lúc nó nhận.
    pub(super) fn owner(&self) -> Option<(u32, u32)> {
        let mut state = self.state();
        let clipboard = state.atom("CLIPBOARD");
        state.selections.get(&clipboard).copied()
    }

    pub(super) fn time(&self) -> u32 {
        self.state().time
    }

    pub(super) fn copied(&self) -> usize {
        self.state().copied
    }

    pub(super) fn longest(&self) -> usize {
        self.state().longest
    }

    /// Từ nay một property dài lại dài thêm sau mỗi lần được đọc, tới [`GROWN`]: như khi bên gửi nối thêm nhanh hơn bên nhận đọc.
    pub(super) fn grow(&self) {
        self.state().grows = true;
    }

    /// Cắt mọi kết nối, như khi X server chết.
    pub(super) fn hang_up(&self) {
        for client in self.state().clients.values() {
            let _ = client.stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

impl State {
    fn atom(&mut self, name: &str) -> u32 {
        if let Some((_, atom)) = KNOWN_ATOMS.iter().find(|(known, _)| *known == name) {
            return *atom;
        }
        let known = self.atoms.iter().position(|atom| atom == name);
        let index = known.unwrap_or_else(|| {
            self.atoms.push(name.into());
            self.atoms.len() - 1
        });
        FIRST_ATOM + index as u32
    }

    fn atom_name(&self, atom: u32) -> String {
        match KNOWN_ATOMS.iter().find(|(_, known)| *known == atom) {
            Some((name, _)) => (*name).into(),
            None => self.atoms[(atom - FIRST_ATOM) as usize].clone(),
        }
    }

    /// Phản hồi, lỗi hay sự kiện 32 byte, cộng dữ liệu theo sau. Ứng dụng đã đóng thì bỏ qua.
    fn packet(&mut self, client: u32, code: u8, detail: u8, words: &[u32], extra: &[u8]) {
        let Some(client) = self.clients.get_mut(&client) else {
            return;
        };
        let mut out = vec![code, detail];
        out.extend(client.sequence.to_ne_bytes());
        out.extend(words.iter().flat_map(|word| word.to_ne_bytes()));
        out.resize(32, 0);
        out.extend(extra);
        let _ = client.stream.write_all(&out);
    }

    /// Sự kiện cho mọi kết nối đã xin `mask` trên `window`.
    fn tell(&mut self, window: u32, mask: u32, code: u8, words: &[u32]) {
        let Some(target) = self.windows.get(&window) else {
            return;
        };
        let wants = target.masks.iter().filter(|(_, has)| **has & mask != 0);
        let clients: Vec<u32> = wants.map(|(client, _)| *client).collect();
        for client in clients {
            self.packet(client, code, 0, words, &[]);
        }
    }

    fn property_notify(&mut self, window: u32, property: u32, deleted: bool) {
        let words = [window, property, self.time, u32::from(deleted)];
        self.tell(window, PROPERTY_CHANGE, 28, &words);
    }

    fn change_property(&mut self, append: bool, body: &[u8]) {
        let (window, property, kind) = (word(body, 0), word(body, 4), word(body, 8));
        let format = body[12];
        let len = word(body, 16) as usize * usize::from(format / 8);
        let Some(target) = self.windows.get_mut(&window) else {
            return;
        };
        let held = target.properties.entry(property);
        let held = held.or_insert_with(|| (kind, format, Vec::new()));
        if !append {
            *held = (kind, format, Vec::new());
        }
        held.2.extend(&body[20..20 + len]);
        self.longest = self.longest.max(held.2.len());
        self.property_notify(window, property, false);
    }

    fn delete_property(&mut self, window: u32, property: u32) {
        let target = self.windows.get_mut(&window);
        if target.is_some_and(|target| target.properties.remove(&property).is_some()) {
            self.property_notify(window, property, true);
        }
    }

    fn get_property(&mut self, client: u32, delete: bool, body: &[u8]) {
        let (window, property, asked) = (word(body, 0), word(body, 4), word(body, 8));
        let (offset, length) = (word(body, 12) as usize, word(body, 16) as usize);
        let held = self.windows.get(&window);
        let Some((kind, format, data)) = held.and_then(|held| held.properties.get(&property))
        else {
            return self.packet(client, 1, 0, &[0; 4], &[]);
        };
        let (kind, format) = (*kind, *format);
        if asked != 0 && asked != kind {
            let words = [0, kind, data.len() as u32, 0];
            return self.packet(client, 1, format, &words, &[]);
        }
        let start = (offset * 4).min(data.len());
        let end = (start + length * 4).min(data.len());
        let mut value = data[start..end].to_vec();
        let (after, len) = ((data.len() - end) as u32, value.len());
        self.copied += len;
        value.resize(len.next_multiple_of(4), 0);
        let units = len as u32 / u32::from(format / 8);
        let words = [value.len() as u32 / 4, kind, after, units];
        self.packet(client, 1, format, &words, &value);
        if delete && after == 0 {
            self.delete_property(window, property);
        } else if self.grows && len >= LONG {
            let held = self.windows.get_mut(&window);
            let held = held.and_then(|held| held.properties.get_mut(&property));
            let data = &mut held.unwrap().2;
            data.resize((data.len() + len).min(GROWN), b'a');
        }
    }

    fn own(&mut self, window: u32, selection: u32) {
        let before = self.selections.remove(&selection);
        let client_of = |window| self.windows.get(&window).map(|window| window.client);
        if let Some((old, _)) = before
            && client_of(old) != client_of(window)
            && let Some(client) = client_of(old)
        {
            self.packet(client, 29, 0, &[self.time, old, selection], &[]);
        }
        if window != 0 {
            self.selections.insert(selection, (window, self.time));
        }
    }

    fn convert(&mut self, client: u32, body: &[u8]) {
        let [requestor, selection, target, property] = [0, 4, 8, 12].map(|at| word(body, at));
        if let Some((owner, _)) = self.selections.get(&selection).copied() {
            let words = [0, owner, requestor, selection, target, property];
            let client = self.windows[&owner].client;
            self.packet(client, 30, 0, &words, &[]);
        } else {
            self.packet(client, 31, 0, &[0, requestor, selection, target, 0], &[]);
        }
    }

    fn send_event(&mut self, body: &[u8]) {
        let Some(target) = self.windows.get(&word(body, 0)) else {
            return;
        };
        let words: Vec<u32> = (12..40).step_by(4).map(|at| word(body, at)).collect();
        self.packet(target.client, body[8] | 0x80, body[9], &words, &[]);
    }

    fn destroy(&mut self, window: u32) {
        self.tell(window, STRUCTURE_NOTIFY, 17, &[window, window]);
        self.windows.remove(&window);
        self.selections.retain(|_, (owner, _)| *owner != window);
    }

    fn request(&mut self, client: u32, code: u8, detail: u8, body: &[u8]) {
        self.time += 1;
        if let Some(client) = self.clients.get_mut(&client) {
            client.sequence = client.sequence.wrapping_add(1);
        }
        match code {
            // CreateWindow, ChangeWindowAttributes
            1 | 2 => {
                let window = word(body, 0);
                if code == 1 {
                    let new = Window {
                        client,
                        masks: HashMap::new(),
                        properties: HashMap::new(),
                    };
                    self.windows.insert(window, new);
                }
                let Some(target) = self.windows.get_mut(&window) else {
                    // BadWindow; yêu cầu số 2.
                    return self.packet(client, 0, 3, &[window, 2 << 16], &[]);
                };
                let at = if code == 1 { 24 } else { 4 };
                let set = word(body, at);
                // Event mask là giá trị của bit 11; các giá trị nằm theo thứ tự bit.
                if set & 0x800 != 0 {
                    let before = (set & 0x7ff).count_ones() as usize;
                    target.masks.insert(client, word(body, at + 4 + before * 4));
                }
            }
            4 => self.destroy(word(body, 0)),
            // InternAtom, GetAtomName
            16 => {
                let len = usize::from(u16::from_ne_bytes([body[0], body[1]]));
                let atom = self.atom(std::str::from_utf8(&body[4..4 + len]).unwrap());
                self.packet(client, 1, 0, &[0, atom], &[]);
            }
            17 => {
                let mut name = self.atom_name(word(body, 0)).into_bytes();
                let len = name.len() as u32;
                name.resize(name.len().next_multiple_of(4), 0);
                self.packet(client, 1, 0, &[name.len() as u32 / 4, len], &name);
            }
            18 => self.change_property(detail == 2, body),
            19 => self.delete_property(word(body, 0), word(body, 4)),
            20 => self.get_property(client, detail == 1, body),
            22 => self.own(word(body, 0), word(body, 4)),
            23 => {
                let owner = self.selections.get(&word(body, 0));
                let owner = owner.map_or(0, |(window, _)| *window);
                self.packet(client, 1, 0, &[0, owner], &[]);
            }
            24 => self.convert(client, body),
            25 => self.send_event(body),
            // GetInputFocus, dùng để đồng bộ; QueryExtension: không có phần mở rộng nào.
            43 | 98 => self.packet(client, 1, 0, &[0; 2], &[]),
            other => panic!("X server giả không biết yêu cầu {other}"),
        }
    }

    fn leave(&mut self, client: u32) {
        self.clients.remove(&client);
        let owned = self.windows.iter().filter(|(_, w)| w.client == client);
        let owned: Vec<u32> = owned.map(|(window, _)| *window).collect();
        for window in owned {
            self.destroy(window);
        }
        for window in self.windows.values_mut() {
            window.masks.remove(&client);
        }
    }
}

fn hello(stream: &mut UnixStream, id: u32) -> std::io::Result<()> {
    let mut head = [0; 12];
    stream.read_exact(&mut head)?;
    let padded = |at| usize::from(u16::from_ne_bytes([head[at], head[at + 1]])).next_multiple_of(4);
    stream.read_exact(&mut vec![0; padded(6) + padded(8)])?;
    let mut setup = Setup {
        status: 1,
        protocol_major_version: 11,
        resource_id_base: id * 0x20_0000,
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
    stream.write_all(&setup.serialize())
}

fn serve(state: &Mutex<State>, id: u32, mut stream: UnixStream) {
    if hello(&mut stream, id).is_err() {
        return;
    }
    let client = Client {
        stream: stream.try_clone().unwrap(),
        sequence: 0,
    };
    state.lock().unwrap().clients.insert(id, client);
    loop {
        let mut head = [0; 4];
        if stream.read_exact(&mut head).is_err() {
            break;
        }
        let len = usize::from(u16::from_ne_bytes([head[2], head[3]])) * 4;
        let mut body = vec![0; len - 4];
        if stream.read_exact(&mut body).is_err() {
            break;
        }
        state.lock().unwrap().request(id, head[0], head[1], &body);
    }
    state.lock().unwrap().leave(id);
}
