//! Dùng chung cho `tray_dbus.rs` và `tray_dbus_wire.rs`: chạy trong một bus riêng, hỏi khay và nghe bus bằng phần mềm của người khác.
//!
//! Khay tự viết phần D-Bus của nó, nên người chấm không được là chính mã đó: bus là `dbus-daemon`, bên gọi là `busctl` (sd-bus), `gdbus`
//! (GLib) và `dbus-send` (libdbus), tai nghe là `busctl monitor` và `dbus-monitor`. Máy thiếu một công cụ thì test ĐỎ, không bỏ qua.

// Mỗi tệp test dùng một phần.
#![allow(dead_code)]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pavo_engine::platform::tray::TrayEvent;
use serde_json::Value;

pub const LIMIT: Duration = Duration::from_secs(10);
pub const BUS: &str = "org.freedesktop.DBus";
pub const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// Đường dẫn và giao diện.
pub type Place = (&'static str, &'static str);
pub const ITEM: Place = ("/StatusNotifierItem", "org.kde.StatusNotifierItem");
pub const MENU: Place = ("/MenuBar", "com.canonical.dbusmenu");

/// Đỏ kèm tên công cụ còn thiếu.
fn require_tools() {
    let tools = [
        "dbus-daemon",
        "dbus-run-session",
        "dbus-send",
        "dbus-monitor",
        "gdbus",
        "busctl",
    ];
    let path = std::env::var_os("PATH").unwrap_or_default();
    let found = |tool: &&str| std::env::split_paths(&path).any(|dir| dir.join(tool).is_file());
    let missing: Vec<_> = tools.into_iter().filter(|tool| !found(tool)).collect();
    assert!(
        missing.is_empty(),
        "máy thiếu {missing:?}: test khay cần chúng làm người chấm độc lập \
         (Debian, Ubuntu: apt-get install dbus dbus-daemon dbus-bin libglib2.0-bin systemd)"
    );
}

/// Chạy test `name` (bị `#[ignore]`) của chính tệp này trong một tiến trình con.
pub fn run_child(command: &mut Command, name: &str) {
    require_tools();
    let output = command
        .args([name, "--exact", "--ignored", "--nocapture"])
        .output()
        .expect("không chạy được tiến trình con");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Như [`run_child`], trong một bus riêng.
pub fn run_session(name: &str) {
    let mut command = Command::new("dbus-run-session");
    command.arg("--").arg(std::env::current_exe().unwrap());
    run_child(&mut command, name);
}

pub fn wait<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    for _ in 0..LIMIT.as_millis() / 5 {
        if let Some(value) = ready() {
            return value;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("chờ mãi không thấy: {what}");
}

/// Kiểu và các giá trị của một thân, như `busctl` đọc được. Variant là `{"type": .., "data": ..}`.
#[derive(Debug)]
pub struct Body {
    pub types: String,
    pub data: Vec<Value>,
}

impl Body {
    fn new(json: &Value) -> Self {
        let data = json["data"].as_array();
        Self {
            types: json["type"].as_str().expect("thiếu chữ ký").to_owned(),
            data: data.expect("thiếu dữ liệu").clone(),
        }
    }
}

/// Chạy một công cụ. `Err`: những gì nó in ra khi nó báo lỗi.
fn run(command: &mut Command) -> Result<String, String> {
    let output = command.output().unwrap();
    let text = |bytes| String::from_utf8(bytes).unwrap().trim().to_owned();
    if output.status.success() {
        Ok(text(output.stdout))
    } else {
        Err(text(output.stderr))
    }
}

/// Gọi bằng `busctl`: gửi được mọi chữ ký, và tự kiểm câu trả lời.
pub fn call(
    name: &str,
    (path, interface): (&str, &str),
    member: &str,
    types: &str,
    arguments: &[&str],
) -> Result<Body, String> {
    let mut command = Command::new("busctl");
    command.args(["--user", "--json=short", "--", "call"]);
    command.args([name, path, interface, member]);
    if !types.is_empty() {
        command.arg(types).args(arguments);
    }
    let text = run(&mut command)?;
    if text.is_empty() {
        let types = String::new();
        return Ok(Body {
            types,
            data: Vec::new(),
        });
    }
    Ok(Body::new(&serde_json::from_str(&text).unwrap()))
}

/// Thuộc tính, là một variant.
pub fn property(name: &str, (path, own): Place, property: &str) -> Result<Value, String> {
    let body = call(name, (path, PROPERTIES), "Get", "ss", &[own, property])?;
    assert_eq!(body.types, "v");
    Ok(body.data[0].clone())
}

/// Gọi bằng `gdbus`: nó đọc XML mô tả của đối tượng để biết kiểu của từng đối số.
pub fn gdbus(
    name: &str,
    (path, interface): (&str, &str),
    member: &str,
    arguments: &[&str],
) -> Result<String, String> {
    let mut command = Command::new("gdbus");
    command.args(["call", "--session", "--dest", name, "--object-path", path]);
    command.args(["--method", &format!("{interface}.{member}")]);
    // Sau `--`, số âm không bị hiểu là tuỳ chọn.
    run(command.arg("--").args(arguments))
}

/// Gọi bằng `dbus-send`. Đối số viết như `int32:0`.
pub fn dbus_send(
    name: &str,
    (path, interface): (&str, &str),
    member: &str,
    arguments: &[&str],
) -> Result<String, String> {
    let mut command = Command::new("dbus-send");
    command.args(["--session", "--print-reply", &format!("--dest={name}")]);
    command.args([path, &format!("{interface}.{member}")]);
    run(command.args(arguments))
}

/// Tên riêng (`:1.7`) của kết nối đang giữ `name`.
pub fn owner(name: &str) -> String {
    let body = call(
        BUS,
        ("/org/freedesktop/DBus", BUS),
        "GetNameOwner",
        "s",
        &[name],
    );
    body.unwrap().data[0].as_str().unwrap().to_owned()
}

/// Một công cụ nghe mọi thông điệp của bus, từng dòng một.
pub struct Listener {
    child: Child,
    lines: Arc<Mutex<Vec<String>>>,
}

impl Listener {
    fn start(command: &mut Command) -> Self {
        let mut child = command.stdout(Stdio::piped()).spawn().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        let lines = Arc::<Mutex<Vec<String>>>::default();
        let own = lines.clone();
        std::thread::spawn(move || {
            for line in output.lines().map_while(Result::ok) {
                own.lock().unwrap().push(line);
            }
        });
        let listener = Self { child, lines };
        // Chưa thấy tín hiệu thử thì nó chưa nghe.
        wait("công cụ nghe bus", || {
            let probe = Command::new("dbus-send")
                .args(["--session", "--type=signal", "/probe", "a.b.Probe"])
                .status();
            assert!(probe.unwrap().success());
            let lines = listener.lines.lock().unwrap();
            lines
                .iter()
                .any(|line| line.contains("Probe"))
                .then_some(())
        });
        listener
    }

    /// `dbus-monitor` (libdbus), in chữ cho người đọc.
    pub fn dbus_monitor() -> Self {
        Self::start(&mut Command::new("dbus-monitor"))
    }

    /// Chờ một dòng có đủ các chữ này.
    pub fn wait_for(&self, words: &[&str]) {
        wait(&format!("{words:?}"), || {
            let lines = self.lines.lock().unwrap();
            let found = |line: &String| words.iter().all(|word| line.contains(word));
            lines.iter().any(found).then_some(())
        });
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// `busctl monitor` (sd-bus): mỗi thông điệp là một dòng JSON.
pub struct Monitor(Listener);

impl Monitor {
    pub fn start() -> Self {
        let mut command = Command::new("busctl");
        Self(Listener::start(command.args([
            "--user",
            "--json=short",
            "monitor",
        ])))
    }

    /// Số thông điệp đã thấy; dùng làm chỗ bắt đầu tìm.
    pub fn seen(&self) -> usize {
        self.0.lines.lock().unwrap().len()
    }

    /// Các thông điệp hợp ý từ chỗ `start`.
    pub fn all(&self, start: usize, wanted: impl Fn(&Value) -> bool) -> Vec<Value> {
        let lines = self.0.lines.lock().unwrap();
        let messages = lines[start..]
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).unwrap());
        messages.filter(wanted).collect()
    }

    /// Chờ thông điệp hợp ý đầu tiên từ chỗ `at`, và dời `at` tới sau nó.
    pub fn next(&self, what: &str, at: &mut usize, wanted: impl Fn(&Value) -> bool) -> Value {
        wait(what, || {
            let lines = self.0.lines.lock().unwrap();
            while *at < lines.len() {
                let message = serde_json::from_str(&lines[*at]).unwrap();
                *at += 1;
                if wanted(&message) {
                    return Some(message);
                }
            }
            None
        })
    }

    /// Gọi bằng `busctl` và chờ khay trả lỗi. Trả tên lỗi (`busctl` không in ra) và lời, như bus đã thấy: `"tên: lời"`.
    pub fn failure(
        &self,
        name: &str,
        place: (&str, &str),
        member: &str,
        types: &str,
        arguments: &[&str],
    ) -> String {
        let mut at = self.seen();
        let printed = call(name, place, member, types, arguments);
        let printed = printed.expect_err("lời gọi phải bị từ chối");
        let error = self.next("câu trả lời lỗi", &mut at, |message| {
            message["type"] == "error" && message["sender"] != BUS
        });
        let text = error["payload"]["data"][0].as_str().unwrap_or_default();
        assert!(printed.contains(text), "{printed}\n{error}");
        format!("{}: {text}", error["error_name"].as_str().unwrap())
    }
}

/// Thân của một thông điệp mà [`Monitor`] thấy.
pub fn payload(message: &Value) -> Body {
    Body::new(&message["payload"])
}

pub fn next(events: &Receiver<TrayEvent>) -> TrayEvent {
    events.recv_timeout(LIMIT).expect("thiếu sự kiện")
}

pub fn expect_available(events: &Receiver<TrayEvent>, expected: bool) {
    let event = next(events);
    assert!(
        matches!(event, TrayEvent::AvailabilityChanged { available, .. } if available == expected),
        "chờ {expected}, có {event:?}"
    );
}
