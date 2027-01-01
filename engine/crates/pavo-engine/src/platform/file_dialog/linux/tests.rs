//! Hộp thoại chọn tệp của Linux với một portal giả trên D-Bus riêng (`dbus-run-session`), và với một `zenity` giả; không chạm desktop của máy.
//!
//! Portal giả đọc bằng mã D-Bus của chính engine, nên người chấm độc lập là `dbus-daemon`, và `rfd`: nó gửi lời xin bằng libdbus, và
//! portal giả phải đọc ra hai lời xin như nhau. Máy thiếu công cụ thì test ĐỎ, không bỏ qua.

mod wayland;

use std::collections::VecDeque;
use std::fs;
use std::num::NonZeroU32;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use winit::raw_window_handle::{
    RawWindowHandle, WaylandWindowHandle, XcbWindowHandle, XlibWindowHandle,
};

use super::{ask, parent_id, portal};
use crate::platform::bus::{Connection, Input, ask_bus};
use crate::platform::file_dialog::Chosen;
use crate::platform::wire::{Incoming, Kind, Message, Outgoing, Reader, Writer};
use crate::runtime::file_dialog::{FileDialog, FileDialogError, FileDialogKind};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const REQUEST: &str = "org.freedesktop.portal.Request";
/// Cho những câu trả lời phải tới.
const LIMIT: Duration = Duration::from_secs(20);

/// Bus không khởi động được dịch vụ nào của máy: portal thật mà chạy thì nó trả lời thay portal giả.
const BUS_CONFIG: &str = r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
"#;

/// Thư mục tạm, tự xoá.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        // `:` ngăn các thư mục trong `PATH`.
        let name = name.replace("::", "-");
        let folder = format!("pavo-file-dialog-{name}-{}", std::process::id());
        let folder = std::env::temp_dir().join(folder);
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        Self(folder)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Chạy test `name` (bị `#[ignore]`) của tệp này trong một tiến trình con. `PATH` của nó chỉ có một thư mục rỗng, cho `zenity` giả.
fn run_child(name: &str, with_bus: bool) {
    let folder = Folder::new(name);
    let tools = folder.0.join("bin");
    fs::create_dir(&tools).unwrap();
    let config = folder.0.join("bus.conf");
    fs::write(&config, BUS_CONFIG).unwrap();
    let mut command = if with_bus {
        let mut command = Command::new("dbus-run-session");
        command.arg(format!("--config-file={}", config.display()));
        command.args(["--", "env"]);
        command
    } else {
        let mut command = Command::new("env");
        command.arg("DBUS_SESSION_BUS_ADDRESS=unix:path=/nonexistent/bus");
        command
    };
    let output = command
        .arg(format!("PATH={}", tools.display()))
        // Chỉ compositor giả của `tests/wayland.rs` nghe ở đây.
        .arg(format!("WAYLAND_DISPLAY={}/wayland", folder.0.display()))
        .arg(std::env::current_exe().unwrap())
        .arg(format!("platform::file_dialog::linux::tests::{name}"))
        .args(["--exact", "--ignored", "--nocapture"])
        .output()
        .expect("thiếu dbus-run-session (Debian, Ubuntu: apt-get install dbus dbus-daemon)");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Một lời xin hộp thoại như portal đọc được.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Request {
    member: String,
    parent: String,
    title: String,
    /// Tên, và giá trị viết thành chữ; đúng thứ tự trên dây.
    options: Vec<(String, String)>,
}

impl Request {
    fn read(call: &Message) -> Self {
        let value = |body: &mut Reader<'_>| {
            Ok(match body.variant()? {
                b"s" => format!("{:?}", body.str()?),
                b"b" => body.bool()?.to_string(),
                b"ay" => String::from_utf8(body.array(1, Reader::u8)?)
                    .unwrap()
                    .escape_debug()
                    .to_string(),
                b"a(sa(us))" => {
                    let filters = body.array(8, |body| {
                        body.structure()?;
                        let name = body.str()?;
                        let patterns = body.array(8, |body| {
                            body.structure()?;
                            Ok((body.u32()?, body.str()?))
                        })?;
                        Ok((name, patterns))
                    })?;
                    format!("{filters:?}")
                }
                other => panic!("kiểu lạ {:?}", String::from_utf8_lossy(other)),
            })
        };
        let read = call.arguments("ssa{sv}", |body| {
            let (parent, title) = (body.str()?.to_owned(), body.str()?.to_owned());
            let options = body.array(8, |body| {
                body.structure()?;
                Ok((body.str()?.to_owned(), value(body)?))
            })?;
            Ok((parent, title, options))
        });
        let (parent, title, options) = read.unwrap();
        Self {
            member: call.member.clone().unwrap(),
            parent,
            title,
            options,
        }
    }

    fn option(&self, name: &str) -> Option<&str> {
        let option = self.options.iter().find(|(key, _)| key == name);
        option.map(|(_, value)| &**value)
    }
}

/// Một lời xin đang chờ portal giả trả lời.
struct Call<'a> {
    connection: &'a Connection,
    call: &'a Message,
    /// Đường dẫn của yêu cầu, tính như đặc tả: từ tên riêng của bên gọi và `handle_token`.
    handle: String,
}

impl Call<'_> {
    fn accept(&self) {
        self.accept_as(&self.handle);
    }

    fn accept_as(&self, handle: &str) {
        let reply = Outgoing::reply(self.call).with("o", |body| body.str(handle));
        self.connection.send(&reply).unwrap().unwrap();
    }

    fn refuse(&self, error: &str, text: &str) {
        let error = Outgoing::error(self.call, error, text);
        self.connection.send(&error).unwrap().unwrap();
    }

    fn answer(&self, code: u32, uris: &[&str]) {
        self.answer_on(self.connection, &self.handle, code, uris);
    }

    /// `Response`, gửi riêng cho bên gọi như portal thật làm.
    fn answer_on(&self, connection: &Connection, handle: &str, code: u32, uris: &[&str]) {
        self.respond(connection, handle, "ua{sv}", |body| {
            body.u32(code);
            body.array(8, |body| {
                // Khoá mà engine không dùng, đứng trước.
                body.structure();
                body.str("current_filter");
                body.signature("(sa(us))");
                body.structure();
                body.str("Ảnh");
                body.array(8, |_| {});
                body.structure();
                body.str("uris");
                body.signature("as");
                body.strings(uris);
            });
        });
    }

    fn respond(
        &self,
        connection: &Connection,
        handle: &str,
        types: &'static str,
        body: impl FnOnce(&mut Writer),
    ) {
        let signal = Outgoing {
            destination: self.call.sender.as_deref().unwrap(),
            ..Outgoing::signal(handle, REQUEST, "Response").with(types, body)
        };
        connection.send(&signal).unwrap().unwrap();
    }
}

type Act = Box<dyn FnOnce(&Call<'_>) + Send>;

/// Portal giả. Mỗi lời xin được trả lời bằng việc kế tiếp trong `acts`.
struct Portal {
    connection: Arc<Connection>,
    acts: Arc<Mutex<VecDeque<Act>>>,
    requests: Receiver<Request>,
}

/// Kết nối mới tới bus, đã chào.
fn connect() -> (Connection, Input) {
    let (connection, mut input) = Connection::session().unwrap();
    ask_bus(&connection, &mut input, "Hello", "", |_| {}).unwrap();
    (connection, input)
}

impl Portal {
    fn start() -> Self {
        let (connection, mut input) = connect();
        // 3: lấy tên từ portal giả trước, nếu nó chưa kịp mất.
        ask_bus(&connection, &mut input, "RequestName", "su", |body| {
            body.str(PORTAL);
            body.u32(3);
        })
        .unwrap();
        connection.wait_for_messages().unwrap();
        let connection = Arc::new(connection);
        let acts = Arc::<Mutex<VecDeque<Act>>>::default();
        let (sender, requests) = channel();
        let (own, queue) = (connection.clone(), acts.clone());
        thread::spawn(move || serve(&own, &mut input, &queue, &sender));
        Self {
            connection,
            acts,
            requests,
        }
    }

    fn then(&self, act: impl FnOnce(&Call<'_>) + Send + 'static) {
        self.acts.lock().unwrap().push_back(Box::new(act));
    }

    fn request(&self) -> Request {
        self.requests
            .recv_timeout(LIMIT)
            .expect("portal không được hỏi")
    }
}

impl Drop for Portal {
    fn drop(&mut self) {
        self.connection.close();
    }
}

fn serve(
    connection: &Connection,
    input: &mut Input,
    acts: &Mutex<VecDeque<Act>>,
    requests: &Sender<Request>,
) {
    while let Ok(incoming) = Message::read(input) {
        let Incoming::Message(call) = incoming else {
            continue;
        };
        if call.kind != Kind::Call {
            continue;
        }
        assert_eq!(call.path.as_deref(), Some(PORTAL_PATH));
        let interface = call.interface.as_deref();
        assert_eq!(interface, Some("org.freedesktop.portal.FileChooser"));
        let request = Request::read(&call);
        let sender = call.sender.as_deref().unwrap();
        let sender = sender.trim_start_matches(':').replace('.', "_");
        let token = request.option("handle_token").unwrap().trim_matches('"');
        let handle = format!("{PORTAL_PATH}/request/{sender}/{token}");
        let act = acts
            .lock()
            .unwrap()
            .pop_front()
            .expect("lời xin ngoài dự tính");
        let _ = requests.send(request);
        act(&Call {
            connection,
            call: &call,
            handle,
        });
    }
}

fn open(dialog: &FileDialog) -> Chosen {
    ask(dialog, "x11:2a", LIMIT)
}

/// Vì sao không mở được; đỏ nếu đó không phải là lỗi.
#[track_caller]
fn failure(answer: Chosen) -> String {
    match answer {
        Err(FileDialogError::Failed(why)) => why,
        other => panic!("phải là lỗi: {other:?}"),
    }
}

fn with_everything(dialog: FileDialog) -> FileDialog {
    dialog
        .with_title("Tiêu đề")
        .with_directory("/tmp/thư mục")
        .with_file_name("tên.png")
        .with_filter("Ảnh", &["png", "jpg"])
        .with_filter("Mọi tệp", &["*"])
}

/// Cùng hộp thoại bằng `rfd`.
fn open_with_rfd(dialog: &FileDialog) -> Option<Vec<PathBuf>> {
    let mut old = rfd::FileDialog::new();
    if let Some(title) = &dialog.title {
        old = old.set_title(title);
    }
    if let Some(directory) = &dialog.directory {
        old = old.set_directory(directory);
    }
    if let Some(name) = &dialog.file_name {
        old = old.set_file_name(name);
    }
    // Engine không dùng bộ lọc khi chọn thư mục.
    if dialog.kind != FileDialogKind::OpenFolder {
        for filter in &dialog.filters {
            old = old.add_filter(&filter.name, &filter.extensions);
        }
    }
    match dialog.kind {
        FileDialogKind::OpenFile => old.pick_file().map(|file| vec![file]),
        FileDialogKind::OpenFiles => old.pick_files(),
        FileDialogKind::OpenFolder => old.pick_folder().map(|file| vec![file]),
        FileDialogKind::SaveFile => old.save_file().map(|file| vec![file]),
    }
}

fn every_dialog() -> Vec<FileDialog> {
    let kinds: [fn() -> FileDialog; 4] = [
        FileDialog::open_file,
        FileDialog::open_files,
        FileDialog::open_folder,
        FileDialog::save_file,
    ];
    let full = kinds.map(|kind| with_everything(kind()));
    kinds.map(|kind| kind()).into_iter().chain(full).collect()
}

#[test]
fn only_a_window_of_x11_has_an_identifier() {
    let xlib = RawWindowHandle::Xlib(XlibWindowHandle::new(0x2a0_0007));
    let xcb = RawWindowHandle::Xcb(XcbWindowHandle::new(NonZeroU32::new(0x2a).unwrap()));
    assert_eq!(parent_id(Some(xlib)), "x11:2a00007");
    assert_eq!(parent_id(Some(xcb)), "x11:2a");
    let wayland = WaylandWindowHandle::new(std::ptr::NonNull::dangling());
    assert_eq!(parent_id(Some(RawWindowHandle::Wayland(wayland))), "");
    assert_eq!(parent_id(None), "");
}

#[test]
fn only_a_uri_of_a_local_file_is_a_path() {
    for (uri, expected) in [
        ("file:///tmp/a", Some("/tmp/a")),
        (
            "file:///tmp/%E1%BA%A3nh%20m%E1%BB%9Bi%25",
            Some("/tmp/ảnh mới%"),
        ),
        ("file://localhost/tmp/a", Some("/tmp/a")),
        ("file://server/share/a", None),
        ("smb://server/share/a", None),
        ("file:///tmp/a%0", None),
        ("file:///tmp/a%00b", None),
        ("/tmp/a", None),
        ("", None),
    ] {
        let expected = expected.map(PathBuf::from);
        assert_eq!(portal::path(uri), expected, "{uri}");
    }
    // Tên tệp của Linux là byte bất kỳ.
    let bytes = portal::path("file:///tmp/%FF%0A").unwrap();
    assert_eq!(bytes.as_os_str().as_encoded_bytes(), b"/tmp/\xff\n");
}

#[test]
fn the_portal_gets_the_same_request_as_from_rfd() {
    run_child("requests_session", true);
}

#[test]
fn every_answer_of_the_portal_keeps_its_meaning() {
    run_child("answers_session", true);
}

#[test]
fn only_the_portal_that_was_asked_can_answer() {
    run_child("forged_session", true);
}

#[test]
fn a_portal_that_goes_away_is_a_failure() {
    run_child("lost_session", true);
}

#[test]
fn without_a_portal_the_dialog_comes_from_zenity() {
    run_child("no_portal_session", true);
}

#[test]
fn zenity_is_called_as_by_rfd() {
    run_child("zenity_session", false);
}

#[test]
#[ignore = "chạy trong bus riêng của the_portal_gets_the_same_request_as_from_rfd"]
fn requests_session() {
    let portal = Portal::start();
    for dialog in every_dialog() {
        let mut requests = Vec::new();
        for old in [false, true] {
            portal.then(|call| {
                call.accept();
                call.answer(0, &["file:///tmp/%E1%BA%A3nh.png"]);
            });
            let chosen = if old {
                open_with_rfd(&dialog)
            } else {
                open(&dialog).ok()
            };
            assert_eq!(chosen, Some(vec!["/tmp/ảnh.png".into()]), "{dialog:?}");
            let mut request = portal.request();
            // `rfd` không biết cửa sổ nào trong test này; mỗi bên có một token riêng.
            assert_eq!(request.parent, if old { "" } else { "x11:2a" });
            request.parent.clear();
            assert_eq!(request.options.remove(0).0, "handle_token");
            requests.push(request);
        }
        assert_eq!(requests[0], requests[1], "{dialog:?}");
    }

    portal.then(|call| {
        call.accept();
        call.answer(1, &[]);
    });
    let _ = open(&with_everything(FileDialog::save_file()));
    let save = portal.request();
    assert_eq!((&*save.member, &*save.title), ("SaveFile", "Tiêu đề"));
    assert_eq!(save.option("current_name"), Some("\"tên.png\""));
    assert_eq!(save.option("current_folder"), Some("/tmp/thư mục\\0"));
    assert_eq!(
        save.option("filters"),
        Some(r#"[("Ảnh", [(0, "*.png"), (0, "*.jpg")]), ("Mọi tệp", [(0, "*")])]"#)
    );
}

#[test]
#[ignore = "chạy trong bus riêng của every_answer_of_the_portal_keeps_its_meaning"]
fn answers_session() {
    let portal = Portal::start();
    let (file, files) = (FileDialog::open_file(), FileDialog::open_files());

    // Huỷ ngay lập tức vẫn là huỷ.
    portal.then(|call| {
        call.accept();
        call.answer(1, &[]);
    });
    assert_eq!(open(&file), Err(FileDialogError::Cancelled));
    // Portal GTK tới 1.15.3 trả mã 2 khi người dùng bấm Escape hay nút X; mã 2 tới ngay thì không ai kịp bấm gì.
    for (code, wait, cancelled) in [(2, 300, true), (2, 0, false), (3, 300, false)] {
        portal.then(move |call| {
            call.accept();
            thread::sleep(Duration::from_millis(wait));
            call.answer(code, &[]);
        });
        let answer = open(&file);
        if cancelled {
            assert_eq!(answer, Err(FileDialogError::Cancelled));
        } else {
            failure(answer);
        }
    }

    // Nhiều tệp giữ thứ tự; mục không phải tệp của máy bị bỏ.
    portal.then(|call| {
        call.accept();
        call.answer(0, &["file:///b", "mtp://phone/c", "file:///a"]);
    });
    assert_eq!(open(&files), Ok(vec!["/b".into(), "/a".into()]));
    for nothing in [&["mtp://phone/c"][..], &[]] {
        portal.then(move |call| {
            call.accept();
            call.answer(0, nothing);
        });
        assert_eq!(open(&files), Err(FileDialogError::Cancelled));
    }
    // Xin một tệp thì không bao giờ có hai.
    portal.then(|call| {
        call.accept();
        call.answer(0, &["file:///b", "file:///a"]);
    });
    assert_eq!(open(&file), Ok(vec!["/b".into()]));

    // Câu trả lời tới trước khi portal nhận lời xin.
    portal.then(|call| {
        call.answer(0, &["file:///early"]);
        call.accept();
    });
    assert_eq!(open(&file), Ok(vec!["/early".into()]));
    // Portal cũ tự đặt đường dẫn của yêu cầu.
    portal.then(|call| {
        let own = "/org/freedesktop/portal/desktop/request/7";
        call.accept_as(own);
        call.answer_on(call.connection, own, 0, &["file:///old"]);
    });
    assert_eq!(open(&file), Ok(vec!["/old".into()]));

    // Danh sách dài hơn trần thường của một thông điệp.
    portal.then(|call| {
        call.accept();
        let uris: Vec<_> = (0..30_000)
            .map(|i| format!("file:///tmp/{}{i}", "x".repeat(80)))
            .collect();
        let uris: Vec<_> = uris.iter().map(|uri| &**uri).collect();
        call.answer(0, &uris);
    });
    assert_eq!(open(&files).map(|files| files.len()), Ok(30_000));

    // Sai kiểu là lỗi, không phải huỷ.
    portal.then(|call| {
        call.accept();
        call.respond(call.connection, &call.handle, "s", |body| body.str("gì"));
    });
    failure(open(&file));
    portal.then(|call| {
        call.accept();
        call.respond(call.connection, &call.handle, "ua{sv}", |body| {
            body.u32(0);
            body.array(8, |body| {
                body.structure();
                body.str("uris");
                body.signature("s");
                body.str("file:///a");
            });
        });
    });
    failure(open(&file));
}

#[test]
#[ignore = "chạy trong bus riêng của only_the_portal_that_was_asked_can_answer"]
fn forged_session() {
    let portal = Portal::start();
    let (stranger, _input) = connect();
    portal.then(move |call| {
        // Trước và sau khi portal nhận: người lạ gửi thẳng, không qua bộ lọc của bus.
        call.answer_on(&stranger, &call.handle, 0, &["file:///forged"]);
        call.accept();
        call.answer_on(&stranger, &call.handle, 0, &["file:///forged"]);
        thread::sleep(Duration::from_millis(100));
        // Câu trả lời cho yêu cầu khác.
        let other = format!("{}x", call.handle);
        call.answer_on(call.connection, &other, 0, &["file:///other"]);
        call.answer(0, &["file:///real"]);
    });
    let answer = open(&FileDialog::open_file());
    assert_eq!(answer, Ok(vec!["/real".into()]));
}

#[test]
#[ignore = "chạy trong bus riêng của a_portal_that_goes_away_is_a_failure"]
fn lost_session() {
    fake_zenity("/from-zenity", 0);
    let portal = Portal::start();
    // Đã nhận lời xin rồi chết: người dùng đã thấy một hộp thoại, không mở cái thứ hai bằng `zenity`.
    portal.then(|call| {
        call.accept();
        thread::sleep(Duration::from_millis(100));
        call.connection.close();
    });
    let start = Instant::now();
    failure(open(&FileDialog::open_file()));
    assert!(start.elapsed() < LIMIT / 2);

    // Chết trước khi nhận, không trả lời, hay không có phần chọn tệp: chưa có gì hiện ra, nên còn `zenity`.
    let from_zenity = Ok(vec!["/from-zenity".into()]);
    let portal = Portal::start();
    portal.then(|call| call.refuse("org.freedesktop.DBus.Error.UnknownMethod", "không có"));
    assert_eq!(open(&FileDialog::open_file()), from_zenity);
    portal.then(|_| {});
    let limit = Duration::from_millis(500);
    let start = Instant::now();
    assert_eq!(ask(&FileDialog::open_file(), "", limit), from_zenity);
    assert!(start.elapsed() >= limit);
    portal.then(|call| call.connection.close());
    assert_eq!(open(&FileDialog::open_file()), from_zenity);
}

/// Đặt một `zenity` giả vào `PATH` của tiến trình này: nó ghi lại thư mục đang đứng và các đối số, in `says` rồi thoát với mã `code`.
fn fake_zenity(says: &str, code: i32) -> PathBuf {
    let tools = PathBuf::from(std::env::var_os("PATH").unwrap());
    let (program, log) = (tools.join("zenity"), tools.join("log"));
    let script = format!(
        "#!/bin/sh\n{{ pwd; printf '[%s]\\n' \"$@\"; }} > '{}'\nprintf '%s' '{says}'\necho 'lời của zenity' >&2\nexit {code}\n",
        log.display()
    );
    // Ghi sang tên khác rồi đổi tên: tệp đang được ghi thì không chạy được.
    let new = tools.join("new");
    fs::write(&new, script).unwrap();
    fs::set_permissions(&new, fs::Permissions::from_mode(0o755)).unwrap();
    fs::rename(&new, &program).unwrap();
    log
}

#[test]
#[ignore = "chạy trong bus riêng của without_a_portal_the_dialog_comes_from_zenity"]
fn no_portal_session() {
    let file = FileDialog::open_file();
    // Không có cả hai: lỗi nêu cả hai lý do.
    let why = failure(open(&file));
    assert!(why.contains("ServiceUnknown"), "{why}");
    assert!(why.contains("zenity"), "{why}");
    fake_zenity("/tmp/tệp\n", 0);
    assert_eq!(open(&file), Ok(vec!["/tmp/tệp".into()]));
}

#[test]
#[ignore = "chạy trong tiến trình con của zenity_is_called_as_by_rfd"]
fn zenity_session() {
    let folder = Folder::new("zenity-start");
    for dialog in every_dialog() {
        let dialog = match dialog.directory {
            Some(_) => dialog.with_directory(&folder.0),
            None => dialog,
        };
        let log = fake_zenity("/tmp/a\n", 0);
        assert_eq!(open(&dialog), Ok(vec!["/tmp/a".into()]));
        let new = fs::read_to_string(&log).unwrap();
        assert_eq!(open_with_rfd(&dialog), Some(vec!["/tmp/a".into()]));
        let old = fs::read_to_string(&log).unwrap();
        // `rfd` bỏ quên tiêu đề.
        let title = "[--title]\n[Tiêu đề]\n";
        assert_eq!(new.contains(title), dialog.title.is_some(), "{new}");
        // `rfd` tách các đường dẫn bằng xuống dòng, là chữ có thể có trong tên tệp.
        let new = new
            .replace(title, "")
            .replace("--separator=//", "--separator=\n");
        assert_eq!(new, old);
    }

    let (file, files) = (FileDialog::open_file(), FileDialog::open_files());
    fake_zenity("/tmp/b|///tmp/a\nc\n", 0);
    assert_eq!(open(&files), Ok(vec!["/tmp/b|".into(), "/tmp/a\nc".into()]));
    // Xuống dòng là một phần của tên.
    fake_zenity("/tmp/b\nc\n", 0);
    assert_eq!(open(&file), Ok(vec!["/tmp/b\nc".into()]));
    // `zenity` in `(null)` cho mục không có đường dẫn.
    fake_zenity("(null)///tmp/a\n", 0);
    assert_eq!(open(&files), Ok(vec!["/tmp/a".into()]));
    fake_zenity("(null)\n", 0);
    assert_eq!(open(&file), Err(FileDialogError::Cancelled));
    // Với `zenity`, dấu `|` đầu tiên là hết tên của bộ lọc.
    let log = fake_zenity("/tmp/a\n", 0);
    let _ = open(&FileDialog::open_file().with_filter("A | B", &["png"]));
    let log = fs::read_to_string(&log).unwrap();
    assert!(log.contains("[A / B | *.png]"), "{log}");

    fake_zenity("", 1);
    assert_eq!(open(&file), Err(FileDialogError::Cancelled));
    fake_zenity("", 255);
    let why = failure(open(&file));
    assert!(why.contains("lời của zenity"), "{why}");
    fake_zenity("", 0);
    failure(open(&file));

    // Thư mục không có thì hệ thống tự chọn, không phải lỗi.
    fake_zenity("/tmp/a\n", 0);
    let missing = FileDialog::open_file().with_directory(Path::new("/nonexistent/folder"));
    assert_eq!(open(&missing), Ok(vec!["/tmp/a".into()]));
}
