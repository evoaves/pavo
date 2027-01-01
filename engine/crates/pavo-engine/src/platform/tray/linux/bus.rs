//! Kết nối tới bus của phiên: tìm địa chỉ, xác thực, gửi thông điệp (ADR 0024 QĐ-2). Khay, thông báo và hộp thoại chọn tệp dùng chung;
//! `platform/mod.rs` khai báo.

use std::ffi::OsString;
use std::io::{self, BufReader, Read, Write};
use std::net::Shutdown;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use super::wire::Outgoing;

/// Tên D-Bus của chính bus, cũng là tên giao diện của nó.
pub(super) const BUS: &str = "org.freedesktop.DBus";
pub(super) const BUS_PATH: &str = "/org/freedesktop/DBus";

/// Dòng dài nhất được đọc lúc xác thực.
const MAX_LINE: usize = 4096;

/// Lúc nối tới bus, chờ mỗi câu trả lời của nó tối đa chừng này.
const ANSWER_LIMIT: Duration = Duration::from_secs(10);

/// Bus không đọc gì trong chừng này thì coi như đã mất. Không có hạn thì luồng đang gửi kẹt mãi, kể cả khi ứng dụng đã thả khay.
const SEND_LIMIT: Duration = Duration::from_secs(5);

fn failed(problem: impl Into<String>) -> io::Error {
    io::Error::other(problem.into())
}

/// Nơi bus lắng nghe.
#[derive(Debug, PartialEq, Eq)]
enum Socket {
    File(OsString),
    Abstract(Vec<u8>),
}

#[derive(Debug, PartialEq, Eq)]
struct Address {
    socket: Socket,
    /// Mã của bus mà địa chỉ đòi, chữ thường.
    guid: Option<String>,
}

impl Address {
    /// Một địa chỉ, không có `;`. Khay chỉ nối tới socket Unix có đường dẫn hay tên trừu tượng.
    fn parse(text: &str) -> Result<Self, String> {
        let invalid = || format!("invalid address {text:?}");
        let (transport, options) = text.split_once(':').ok_or_else(invalid)?;
        if transport != "unix" {
            return Err(format!("unsupported transport {transport:?}"));
        }
        let (mut sockets, mut guid) = (Vec::new(), None);
        for option in options.split(',').filter(|option| !option.is_empty()) {
            let (key, value) = option.split_once('=').ok_or_else(invalid)?;
            let value = unescape(value).filter(|value| !value.is_empty());
            let value = value.ok_or_else(invalid)?;
            match key {
                "path" => sockets.push(Socket::File(OsString::from_vec(value))),
                "abstract" => sockets.push(Socket::Abstract(value)),
                "guid" => {
                    let text = String::from_utf8(value).map_err(|_| invalid())?;
                    guid = Some(text.to_ascii_lowercase());
                }
                // Khoá chưa biết. `dir`, `tmpdir`, `runtime` là chỗ để bus lắng nghe, không nối tới được: thiếu socket thì báo lỗi.
                _ => {}
            }
        }
        match (sockets.pop(), sockets.is_empty()) {
            (Some(socket), true) => Ok(Self { socket, guid }),
            _ => Err(invalid()),
        }
    }

    fn connect(&self) -> io::Result<UnixStream> {
        match &self.socket {
            Socket::File(path) => UnixStream::connect(path),
            Socket::Abstract(name) => {
                UnixStream::connect_addr(&SocketAddr::from_abstract_name(name)?)
            }
        }
    }
}

/// Đổi `%XX` thành byte. `None`: sai cách viết.
pub(super) fn unescape(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(byte) = rest.next() {
        bytes.push(if byte == b'%' {
            let mut digit = || char::from(rest.next()?).to_digit(16);
            u8::try_from(digit()? * 16 + digit()?).ok()?
        } else {
            byte
        });
    }
    Some(bytes)
}

/// Các địa chỉ theo thứ tự phải thử. `address`: giá trị của `DBUS_SESSION_BUS_ADDRESS`; không có thì là `bus` trong thư mục của phiên.
fn addresses(address: Option<&str>, runtime_dir: Option<OsString>) -> Vec<Result<Address, String>> {
    if let Some(list) = address {
        let list = list.split(';').filter(|address| !address.is_empty());
        return list.map(Address::parse).collect();
    }
    let mut path = runtime_dir.unwrap_or_else(|| {
        // Chủ của tiến trình; đọc ở đây thì không cần `unsafe` để gọi `geteuid`.
        let user = std::fs::metadata("/proc/self").map_or(0, |process| process.uid());
        format!("/run/user/{user}").into()
    });
    path.push("/bus");
    vec![Ok(Address {
        socket: Socket::File(path),
        guid: None,
    })]
}

/// Nối tới địa chỉ đầu tiên nối được.
fn connect(addresses: Vec<Result<Address, String>>) -> io::Result<(UnixStream, Option<String>)> {
    let mut error = failed("the address of the session bus is empty");
    for address in addresses {
        let connected = address
            .map_err(failed)
            .and_then(|address| Ok((address.connect()?, address.guid)));
        match connected {
            Ok(connected) => return Ok(connected),
            Err(problem) => error = problem,
        }
    }
    Err(error)
}

/// Một dòng của bus, không có `\r\n`.
fn read_line(input: &mut impl Read) -> io::Result<String> {
    let mut line = Vec::new();
    while line.len() < MAX_LINE {
        let mut byte = [0];
        input.read_exact(&mut byte)?;
        line.extend(byte);
        if let Some(text) = line.strip_suffix(b"\r\n") {
            let text = String::from_utf8(text.to_vec());
            return text.map_err(|_| failed("the bus sent a line that is not UTF-8"));
        }
    }
    Err(failed("the bus sent a line that is too long"))
}

/// Xác thực bằng `EXTERNAL`: bus hỏi hệ điều hành ta là ai. Không nêu mã người dùng: bus tự lấy, nên cách này đúng cả trong container.
pub(super) fn authenticate(
    mut output: impl Write,
    input: &mut impl Read,
    guid: Option<&str>,
) -> io::Result<()> {
    output.write_all(b"\0AUTH EXTERNAL\r\n")?;
    let mut answer = read_line(input)?;
    if answer.split(' ').next() == Some("DATA") {
        output.write_all(b"DATA\r\n")?;
        answer = read_line(input)?;
    }
    let own = answer.strip_prefix("OK ").map(str::trim);
    let own = own.ok_or_else(|| failed(format!("the bus refused the connection: {answer:?}")))?;
    if guid.is_some_and(|guid| !own.eq_ignore_ascii_case(guid)) {
        return Err(failed("the bus is not the one that its address names"));
    }
    output.write_all(b"BEGIN\r\n")
}

/// Đầu gửi của kết nối, dùng được từ nhiều luồng.
pub(super) struct Connection {
    stream: UnixStream,
    /// Số của thông điệp gần nhất. Giữ khoá trong lúc gửi, để hai thông điệp không xen vào nhau.
    serial: Mutex<u32>,
}

/// Đầu nhận của kết nối.
pub(super) type Input = BufReader<UnixStream>;

impl Connection {
    /// Nối tới bus của phiên và xác thực; chưa gửi `Hello`.
    pub(super) fn session() -> io::Result<(Self, Input)> {
        // Biến có giá trị không phải UTF-8 thì coi như không có.
        let address = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
        let runtime_dir = std::env::var_os("XDG_RUNTIME_DIR");
        let (stream, guid) = connect(addresses(address.as_deref(), runtime_dir))?;
        stream.set_read_timeout(Some(ANSWER_LIMIT))?;
        stream.set_write_timeout(Some(SEND_LIMIT))?;
        let mut input = BufReader::new(stream.try_clone()?);
        authenticate(&stream, &mut input, guid.as_deref())?;
        let serial = Mutex::new(0);
        Ok((Self { stream, serial }, input))
    }

    /// Đã chào bus xong: từ đây im lặng là bình thường, đọc thì chờ bao lâu cũng được.
    pub(super) fn wait_for_messages(&self) -> io::Result<()> {
        self.stream.set_read_timeout(None)
    }

    /// Lần đọc kế tiếp chờ tối đa chừng này, khác 0. Hết hạn thì kết nối không còn đọc tiếp được: có thể đã đọc một nửa thông điệp.
    #[cfg(feature = "file-dialog")]
    pub(super) fn wait_at_most(&self, limit: Duration) -> io::Result<()> {
        self.stream.set_read_timeout(Some(limit))
    }

    /// Gửi, và trả số của thông điệp. `None`: nó quá dài nên không gửi; kết nối vẫn tốt.
    pub(super) fn send(&self, message: &Outgoing<'_>) -> io::Result<Option<u32>> {
        let mut serial = self.serial.lock().unwrap_or_else(PoisonError::into_inner);
        // Số 0 không hợp lệ.
        let next = serial.checked_add(1).unwrap_or(1);
        let Some(bytes) = message.encode(next) else {
            return Ok(None);
        };
        *serial = next;
        let sent = (&self.stream).write_all(&bytes);
        if sent.is_err() {
            // Có thể mới gửi được một nửa: không thông điệp nào sau đó còn đọc được.
            self.close();
        }
        sent.map(|()| Some(next))
    }

    /// Đóng hai chiều. Luồng đang đọc hay đang gửi thì dừng ngay.
    pub(super) fn close(&self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}

/// Gọi một hàm của chính bus khi chưa có luồng đọc. [`Connection::session`] đã đặt hạn cho mỗi lần đọc.
#[cfg(any(feature = "notifications", feature = "file-dialog"))]
pub(super) fn ask_bus(
    connection: &Connection,
    input: &mut Input,
    member: &str,
    signature: &'static str,
    body: impl FnOnce(&mut super::wire::Writer),
) -> io::Result<()> {
    use super::wire::{Incoming, Kind, Message};

    let call = Outgoing::call(BUS, BUS_PATH, BUS, member).with(signature, body);
    let serial = connection.send(&call)?;
    loop {
        if let Incoming::Message(message) = Message::read(input)?
            && message.kind != Kind::Signal
            && message.reply_to == serial
            && message.sender.as_deref() == Some(BUS)
        {
            return match message.kind {
                Kind::Error => Err(io::Error::other(message.problem())),
                _ => Ok(()),
            };
        }
    }
}

/// Các địa chỉ phải thử, viết thành chữ.
#[cfg(test)]
pub(super) fn describe(address: Option<&str>, runtime_dir: Option<OsString>) -> Vec<String> {
    let describe = |address: Result<Address, String>| match address {
        Err(problem) => format!("error {problem}"),
        Ok(Address { socket, guid }) => {
            let socket = match socket {
                Socket::File(path) => format!("file {}", path.display()),
                Socket::Abstract(name) => format!("abstract {}", String::from_utf8_lossy(&name)),
            };
            guid.map_or(socket.clone(), |guid| format!("{socket} guid {guid}"))
        }
    };
    let addresses = addresses(address, runtime_dir);
    addresses.into_iter().map(describe).collect()
}
