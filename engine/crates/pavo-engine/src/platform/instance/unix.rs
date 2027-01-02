//! Linux và macOS: khoá là một tệp với `flock`, đường truyền là Unix socket, cả hai trong một thư mục chỉ người dùng mở được.
//!
//! Tệp khoá không bao giờ bị xoá: xoá nó thì hai tiến trình có thể khoá hai tệp cùng tên. Tệp socket của bản đã chết do bản đầu kế tiếp
//! xoá, lúc đang giữ khoá.

use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions, TryLockError};
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::active::check_answer;
use super::{InstanceError, wire};

/// Chỗ gặp nhau của các bản có cùng định danh.
#[derive(Debug, Clone)]
pub(super) struct Place {
    lock: PathBuf,
    socket: PathBuf,
}

/// Khoá của bản đầu; hệ điều hành nhả nó khi tệp đóng.
#[derive(Debug)]
pub(super) struct Lock(#[allow(dead_code)] File);

#[derive(Debug)]
pub(super) struct Listener(UnixListener);

#[derive(Debug)]
pub(super) struct Peer(UnixStream);

fn unavailable(what: &Path, why: impl std::fmt::Display) -> InstanceError {
    InstanceError::Unavailable(format!("{}: {why}", what.display()))
}

impl Place {
    pub(super) fn new(id: &str) -> Result<Self, InstanceError> {
        Self::inside(&base()?, id, &display())
    }

    /// Chỗ của `id` trên màn hình `display`, trong một thư mục con của `base`.
    pub(super) fn inside(base: &Path, id: &str, display: &str) -> Result<Self, InstanceError> {
        let directory = private_directory(base)?;
        // Đường dẫn của socket chỉ dài được khoảng 100 byte, nên tên là một mã băm.
        let name = hash(&[id.as_bytes(), &[0], display.as_bytes()].concat());
        let file = format!("{name:016x}.sock");
        let mut socket = directory.join(&file);
        // Thư mục người dùng dài quá thế (ứng dụng trong sandbox, thư mục trên mạng) thì socket sang `/tmp`, trong một thư mục cũng chỉ
        // người dùng này mở được. Khoá vẫn ở chỗ cũ, và mọi bản có cùng `base` đều chọn như nhau.
        if SocketAddr::from_pathname(&socket).is_err() {
            let me = rustix::process::geteuid().as_raw();
            socket = only_mine(Path::new("/tmp").join(format!("pavo-instance-{me}")))?.join(file);
        }
        Ok(Self {
            lock: directory.join(format!("{name:016x}.lock")),
            socket,
        })
    }

    /// `None` khi tiến trình khác đang giữ.
    pub(super) fn lock(&self) -> Result<Option<Lock>, InstanceError> {
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&self.lock)
            .map_err(|error| unavailable(&self.lock, error))?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Lock(file))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(unavailable(&self.lock, error)),
        }
    }

    /// Chỉ gọi khi đang giữ khoá: socket còn lại ở đó là của một bản đã chết.
    pub(super) fn listen(&self) -> Result<Listener, InstanceError> {
        match fs::remove_file(&self.socket) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(unavailable(&self.socket, error));
            }
            _ => {}
        }
        let listener = UnixListener::bind(&self.socket);
        listener
            .map(Listener)
            .map_err(|error| unavailable(&self.socket, error))
    }

    pub(super) fn connect(&self) -> io::Result<UnixStream> {
        UnixStream::connect(&self.socket)
    }

    /// Gửi, rồi đợi câu trả lời.
    pub(super) fn send(&self, message: &[u8], limit: Duration) -> io::Result<()> {
        let mut stream = self.connect()?;
        stream.set_write_timeout(Some(limit))?;
        stream.set_read_timeout(Some(limit))?;
        stream.write_all(message)?;
        let mut answer = [0];
        stream.read_exact(&mut answer)?;
        check_answer(answer[0])
    }

    /// Đánh thức luồng nghe để nó thấy là phải thôi, và bỏ tên socket.
    pub(super) fn close(&self) {
        let _ = self.connect();
        let _ = fs::remove_file(&self.socket);
    }
}

impl Listener {
    pub(super) fn accept(&mut self) -> io::Result<Peer> {
        self.0.accept().map(|(stream, _)| Peer(stream))
    }
}

impl Peer {
    /// Đọc một mẩu, đợi không quá `limit` (khác 0).
    pub(super) fn read(&mut self, buffer: &mut [u8], limit: Duration) -> io::Result<usize> {
        self.0.set_read_timeout(Some(limit))?;
        self.0.read(buffer)
    }

    /// Báo rằng ứng dụng đã lấy lần mở. `false` khi bên gửi không còn đó. Không chờ: luồng giao diện gọi hàm này.
    pub(super) fn answer(&mut self) -> bool {
        self.0.set_nonblocking(true).is_ok() && self.0.write_all(&[wire::TAKEN]).is_ok()
    }
}

/// Thư mục của người dùng mà hệ điều hành dành cho việc này.
fn base() -> Result<PathBuf, InstanceError> {
    let absolute = |name: &str| {
        let path = PathBuf::from(std::env::var_os(name)?);
        path.is_absolute().then_some(path)
    };
    if cfg!(target_os = "linux")
        && let Some(runtime) = absolute("XDG_RUNTIME_DIR")
    {
        return Ok(runtime);
    }
    let home = absolute("HOME").map(|home| {
        home.join(if cfg!(target_os = "macos") {
            "Library/Caches"
        } else {
            ".cache"
        })
    });
    let base = home
        .ok_or_else(|| InstanceError::Unavailable("no home directory in the environment".into()))?;
    let made = DirBuilder::new().recursive(true).mode(0o700).create(&base);
    made.map_err(|error| unavailable(&base, error))?;
    Ok(base)
}

/// Màn hình mà cửa sổ sẽ nằm: hai phiên của cùng người dùng có hai màn hình. Wayland trước X11, như winit chọn.
fn display() -> String {
    if cfg!(target_os = "macos") {
        return String::new();
    }
    let value = |name| std::env::var_os(name).filter(|value| !value.is_empty());
    let name = |value: OsString| value.to_string_lossy().into_owned();
    if let Some(wayland) = value("WAYLAND_DISPLAY") {
        return name(wayland);
    }
    let x11 = value("DISPLAY").map(name).unwrap_or_default();
    server_of(&x11).to_owned()
}

/// Bỏ số màn hình phụ của X11: `:0.0` và `:0` là một máy chủ.
fn server_of(display: &str) -> &str {
    match display.rsplit_once('.') {
        Some((server, screen))
            if server.contains(':') && screen.bytes().all(|byte| byte.is_ascii_digit()) =>
        {
            server
        }
        _ => display,
    }
}

/// Thư mục `pavo-instance` trong `base`, là thư mục của chính người dùng này.
fn private_directory(base: &Path) -> Result<PathBuf, InstanceError> {
    // `sudo` giữ biến môi trường của người dùng: root không được tạo gì trong thư mục của họ.
    let owner = fs::metadata(base).map_err(|error| unavailable(base, error))?;
    if owner.uid() != rustix::process::geteuid().as_raw() {
        return Err(unavailable(base, "it belongs to another user"));
    }
    only_mine(base.join("pavo-instance"))
}

/// Tạo `directory` nếu chưa có, rồi kiểm: của chính người dùng này, và không ai khác mở được. Quyền của thư mục là thứ giữ người
/// dùng khác ở ngoài, trên mọi hệ; quyền của tệp socket thì có hệ bỏ qua. Dùng được cả trong `/tmp`: thư mục hay liên kết mà người
/// khác đặt sẵn ở đó thì không qua phép kiểm.
fn only_mine(directory: PathBuf) -> Result<PathBuf, InstanceError> {
    let me = rustix::process::geteuid().as_raw();
    match DirBuilder::new().mode(0o700).create(&directory) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => {
            return Err(unavailable(&directory, error));
        }
        _ => {}
    }
    let found = fs::symlink_metadata(&directory).map_err(|error| unavailable(&directory, error))?;
    if !found.is_dir() || found.uid() != me || found.mode() & 0o077 != 0 {
        return Err(unavailable(
            &directory,
            "it is not a directory that only this user can open",
        ));
    }
    Ok(directory)
}

/// FNV-1a 64 bit. Tên phải giống nhau giữa các bản dựng, điều mà bộ băm của thư viện chuẩn không hứa.
fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

pub(super) fn to_bytes(text: &OsStr) -> Vec<u8> {
    text.as_bytes().to_vec()
}

pub(super) fn from_bytes(bytes: &[u8]) -> Option<OsString> {
    Some(OsString::from_vec(bytes.to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_never_change() {
        // Trị mẫu của FNV-1a; đổi hàm băm thì bản cũ và bản mới của ứng dụng không thấy nhau.
        assert_eq!(hash(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(hash(b"foobar"), 0x8594_4171_f739_67e8);
    }

    #[test]
    fn the_screens_of_one_x11_server_are_one_display() {
        for (display, server) in [
            (":0", ":0"),
            (":0.1", ":0"),
            ("host.example:10.0", "host.example:10"),
            ("host.example:10", "host.example:10"),
            ("", ""),
        ] {
            assert_eq!(server_of(display), server);
        }
    }
}
