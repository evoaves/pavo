//! `org.freedesktop.portal.FileChooser`, trên phần D-Bus của engine (ADR 0031 QĐ-2).
//!
//! Mỗi hộp thoại một kết nối. Portal trả lời hai lần: trả về đường dẫn của yêu cầu khi đã nhận, rồi gửi tín hiệu `Response` ở đường dẫn đó khi
//! người dùng đã chọn. Đóng kết nối thì portal đóng hộp thoại.

use std::io;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::time::Duration;

use super::super::Chosen;
use super::failed;
use crate::platform::bus::{BUS, Connection, Input, ask_bus, unescape};
use crate::platform::wire::{Incoming, Invalid, Kind, Message, Outgoing, Writer};
use crate::runtime::file_dialog::{FileDialog, FileDialogError, FileDialogKind, FileFilter};
use crate::time::Instant;

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const FILE_CHOOSER: &str = "org.freedesktop.portal.FileChooser";
const REQUEST: &str = "org.freedesktop.portal.Request";

/// Đăng ký trước khi hỏi, không nêu đường dẫn của yêu cầu: portal cũ tự đặt đường dẫn đó, và câu trả lời có thể tới rất sớm.
const RULES: [&str; 2] = [
    "type='signal',sender='org.freedesktop.portal.Desktop',interface='org.freedesktop.portal.Request',member='Response'",
    "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged',\
     arg0='org.freedesktop.portal.Desktop'",
];

/// Phần cuối của đường dẫn yêu cầu. Mỗi kết nối chỉ hỏi một lần, nên không cần khác nhau.
const TOKEN: &str = "pavo_file_dialog";

/// Câu trả lời dài nhất được đọc: trần của D-Bus cho một mảng. Chọn hàng nghìn tệp thì nó dài hơn trần thường.
const MAX_ANSWER: usize = 64 * 1024 * 1024;
/// Số tín hiệu được giữ lại trong lúc portal chưa nhận lời xin. Tiến trình nào cùng phiên cũng gửi tới ta được.
const MAX_EARLY: usize = 16;
/// Không ai kịp thấy hộp thoại rồi đóng nó trong thời gian này.
const TOO_FAST: Duration = Duration::from_millis(100);

/// Mở hộp thoại và chờ người dùng. `Err`: portal chưa nhận lời xin trong `limit`, nên chưa có gì hiện ra.
pub(super) fn ask(dialog: &FileDialog, parent: &str, limit: Duration) -> Result<Chosen, String> {
    let (connection, mut input) = connect().map_err(|error| error.to_string())?;
    let opened = open(&connection, &mut input, &request(dialog, parent), limit)?;
    let answer = connection
        .wait_for_messages()
        .and_then(|()| opened.wait(&mut input));
    let answer = match answer {
        Ok(answer) => answer,
        Err(error) => Err(failed(format!("the D-Bus connection was lost: {error}"))),
    };
    Ok(answer.map(|mut paths| {
        if dialog.kind != FileDialogKind::OpenFiles {
            paths.truncate(1);
        }
        paths
    }))
}

fn connect() -> io::Result<(Connection, Input)> {
    let (connection, mut input) = Connection::session()?;
    ask_bus(&connection, &mut input, "Hello", "", |_| {})?;
    for rule in RULES {
        ask_bus(&connection, &mut input, "AddMatch", "s", |body| {
            body.str(rule);
        })?;
    }
    Ok((connection, input))
}

fn request<'a>(dialog: &FileDialog, parent: &'a str) -> Outgoing<'a> {
    let save = dialog.kind == FileDialogKind::SaveFile;
    let folder = dialog.kind == FileDialogKind::OpenFolder;
    let member = if save { "SaveFile" } else { "OpenFile" };
    Outgoing::call(PORTAL, PORTAL_PATH, FILE_CHOOSER, member).with("ssa{sv}", |body| {
        body.str(parent);
        body.str(dialog.title.as_deref().unwrap_or_default());
        body.array(8, |body| {
            option(body, "handle_token", "s");
            body.str(TOKEN);
            if !save {
                option(body, "multiple", "b");
                body.bool(dialog.kind == FileDialogKind::OpenFiles);
            }
            if folder {
                option(body, "directory", "b");
                body.bool(true);
            }
            if let (true, Some(name)) = (save, &dialog.file_name) {
                option(body, "current_name", "s");
                body.str(name);
            }
            if let Some(directory) = &dialog.directory {
                let mut path = directory.as_os_str().as_bytes().to_vec();
                // Đặc tả đòi đúng một số 0, ở cuối.
                if !path.contains(&0) {
                    path.push(0);
                    option(body, "current_folder", "ay");
                    body.bytes(&path);
                }
            }
            if !folder && !dialog.filters.is_empty() {
                option(body, "filters", "a(sa(us))");
                write_filters(body, &dialog.filters);
            }
        });
    })
}

/// Mở đầu một mục của từ điển `a{sv}`; giá trị đi ngay sau.
fn option(body: &mut Writer, name: &str, types: &'static str) {
    body.structure();
    body.str(name);
    body.signature(types);
}

fn write_filters(body: &mut Writer, filters: &[FileFilter]) {
    body.array(8, |body| {
        for filter in filters {
            body.structure();
            body.str(&filter.name);
            body.array(8, |body| {
                for extension in &filter.extensions {
                    body.structure();
                    // 0: mẫu tên tệp; 1 là kiểu MIME.
                    body.u32(0);
                    body.str(&super::zenity::pattern(extension));
                }
            });
        }
    });
}

/// Hộp thoại mà portal đã nhận.
struct Opened {
    /// Tên riêng của portal: chỉ nó được trả lời.
    portal: String,
    handle: String,
    /// Lúc portal nhận.
    since: Instant,
    /// Tín hiệu tới trước khi portal nhận.
    early: Vec<Message>,
}

fn open(
    connection: &Connection,
    input: &mut Input,
    request: &Outgoing<'_>,
    limit: Duration,
) -> Result<Opened, String> {
    let sent = connection.send(request);
    let serial = sent.map_err(|error| error.to_string())?;
    let serial = serial.ok_or("the request is too long")?;
    let deadline = Instant::now() + limit;
    let mut early = Vec::new();
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        // Xem hạn trước: tin khác tới dồn dập cũng không kéo dài nó.
        if left.is_zero() {
            return Err("it did not answer in time".into());
        }
        let message = connection.wait_at_most(left).and_then(|()| read(input));
        let message = match message {
            Ok(message) => message,
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => continue,
            Err(error) => return Err(error.to_string()),
        };
        match message.kind {
            Kind::Signal if early.len() < MAX_EARLY => early.push(message),
            Kind::Error if message.reply_to == Some(serial) => return Err(message.problem()),
            Kind::Return if message.reply_to == Some(serial) => {
                let handle = message.arguments("o", |body| Ok(body.object_path()?.to_owned()));
                let (Ok(handle), Some(portal)) = (handle, message.sender) else {
                    return Err("it sent a wrong answer".into());
                };
                return Ok(Opened {
                    portal,
                    handle,
                    since: Instant::now(),
                    early,
                });
            }
            _ => {}
        }
    }
}

fn read(input: &mut Input) -> io::Result<Message> {
    loop {
        match Message::read_up_to(input, MAX_ANSWER)? {
            Incoming::Ignored(_) => {}
            // Thân đã bỏ thì không khớp chữ ký nào, nên câu trả lời quá dài là câu trả lời sai.
            Incoming::Message(message) | Incoming::TooLarge(message) => return Ok(message),
        }
    }
}

impl Opened {
    fn wait(mut self, input: &mut Input) -> io::Result<Chosen> {
        for message in std::mem::take(&mut self.early) {
            if let Some(answer) = self.receive(&message) {
                return Ok(answer);
            }
        }
        loop {
            if let Some(answer) = self.receive(&read(input)?) {
                return Ok(answer);
            }
        }
    }

    /// Câu trả lời, nếu thông điệp này là nó. Gửi thẳng tới ta thì không qua bộ lọc của bus, nên phải xem ai gửi.
    fn receive(&self, message: &Message) -> Option<Chosen> {
        if message.kind != Kind::Signal {
            return None;
        }
        let sender = message.sender.as_deref()?;
        let interface = message.interface.as_deref()?;
        match message.member.as_deref()? {
            "Response"
                if sender == self.portal
                    && interface == REQUEST
                    && message.path.as_deref() == Some(&self.handle) =>
            {
                Some(answer(message, self.since.elapsed()))
            }
            "NameOwnerChanged" if sender == BUS && interface == BUS => {
                let change = message.arguments("sss", |body| {
                    let (name, old) = (body.str()?, body.str()?);
                    body.str()?;
                    Ok((name, old))
                });
                (change == Ok((PORTAL, &self.portal)))
                    .then(|| Err(failed("the desktop portal went away")))
            }
            _ => None,
        }
    }
}

/// Đọc `Response`, tới `took` sau khi portal nhận lời xin. Mã 1 là người dùng huỷ. Mã 2 có hai nghĩa: portal GTK tới 1.15.3 và portal GNOME cũ
/// trả nó khi người dùng bấm Escape hay nút X, và portal nào cũng trả nó khi không hiện được hộp thoại; chỉ còn thời gian để phân biệt.
fn answer(response: &Message, took: Duration) -> Chosen {
    let read = response.arguments("ua{sv}", |body| {
        let code = body.u32()?;
        let mut uris = None;
        body.array(8, |body| {
            body.structure()?;
            if body.str()? != "uris" {
                // Trong mảng và mục của từ điển.
                return body.skip_variant(2);
            }
            if body.variant()? != b"as" {
                return Err(Invalid("the files have the wrong type"));
            }
            uris = Some(body.array(4, |body| Ok(path(body.str()?)))?);
            Ok(())
        })?;
        Ok((code, uris))
    });
    match read {
        Ok((0, Some(paths))) => {
            let paths: Vec<_> = paths.into_iter().flatten().collect();
            if paths.is_empty() {
                return Err(FileDialogError::Cancelled);
            }
            Ok(paths)
        }
        Ok((0, None)) => Err(failed("the desktop portal did not name the files")),
        Ok((1, _)) => Err(FileDialogError::Cancelled),
        Ok((2, _)) if took >= TOO_FAST => Err(FileDialogError::Cancelled),
        Ok((code, _)) => Err(failed(format!(
            "the desktop portal ended the dialog (response {code})"
        ))),
        Err(Invalid(problem)) => Err(failed(format!(
            "the desktop portal sent a wrong answer: {problem}"
        ))),
    }
}

/// Đường dẫn của một URI `file://` trên máy này.
pub(super) fn path(uri: &str) -> Option<PathBuf> {
    let path = uri.strip_prefix("file://")?;
    let path = path.strip_prefix("localhost").unwrap_or(path);
    let path = unescape(path)?;
    let local = path.starts_with(b"/") && !path.contains(&0);
    local.then(|| std::ffi::OsString::from_vec(path).into())
}
