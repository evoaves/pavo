//! Windows: khoá là một mutex có tên trong phiên, đường truyền là một named pipe.
//!
//! Tên của mutex nằm trong `Local\`, nên phiên khác không thấy nó. Tên của ống thì chung cho cả máy, nên ống được giữ bằng bốn lớp: mô tả
//! an ninh chỉ cho đúng người dùng này, cấm bên có mức toàn vẹn thấp hơn, từ chối máy khác, và số phiên của bên gửi được so khi nối. Bên gửi
//! cũng kiểm tiến trình ở đầu kia trước khi đưa tham số ra.
//!
//! Bản chạy bằng quyền quản trị có tên riêng: chương trình thường không được đưa tham số vào nó.

use std::ffi::{OsStr, OsString};
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::OwnedHandle;
use std::thread;
use std::time::Duration;

use self::win32::Security;
use super::active::check_answer;
use super::{InstanceError, wire};
use crate::time::Instant;

#[allow(unsafe_code)]
mod win32;

/// Ống của bản vừa thoát còn sống thêm một lúc: tới khi luồng nghe của nó đọc xong và mọi bên gửi đóng.
const OLD_PIPE: Duration = Duration::from_secs(4);
/// Khoảng nghỉ khi đợi dữ liệu trong ống.
const POLL: Duration = Duration::from_millis(5);

/// Chỗ gặp nhau của các bản có cùng định danh.
#[derive(Debug, Clone)]
pub(super) struct Place {
    mutex: String,
    pipe: String,
    /// Mô tả an ninh của cả hai, dạng SDDL.
    access: String,
    user: String,
    session: u32,
}

/// Khoá của bản đầu: mutex còn tồn tại chừng nào còn ai mở nó.
#[derive(Debug)]
pub(super) struct Lock(#[allow(dead_code)] OwnedHandle);

#[derive(Debug)]
pub(super) struct Listener {
    place: Place,
    /// Ống đang đợi bên gửi kế tiếp. Luôn dựng trước khi xử lý ống vừa nối, để tên không lúc nào trống.
    free: Option<File>,
}

#[derive(Debug)]
pub(super) struct Peer(File);

fn unavailable(what: &str, error: io::Error) -> InstanceError {
    InstanceError::Unavailable(format!("{what}: {error}"))
}

impl Place {
    pub(super) fn new(id: &str) -> Result<Self, InstanceError> {
        let user = win32::user_of_this_process().map_err(|error| unavailable("the user", error))?;
        let elevated = win32::is_elevated().map_err(|error| unavailable("the rights", error))?;
        let session = win32::session_of(std::process::id())
            .map_err(|error| unavailable("the session", error))?;
        let (role, level) = if elevated {
            ("admin", "HI")
        } else {
            ("user", "ME")
        };
        Ok(Self {
            mutex: format!(r"Local\pavo-instance-{user}-{role}-{id}"),
            pipe: format!(r"\\.\pipe\pavo-instance-{session}-{user}-{role}-{id}"),
            // Chỉ người dùng này; bên có mức toàn vẹn thấp hơn không ghi được.
            access: format!("D:P(A;;GA;;;{user})S:(ML;;NW;;;{level})"),
            user,
            session,
        })
    }

    fn security(&self) -> io::Result<Security> {
        Security::from_sddl(&self.access)
    }

    /// `None` khi tiến trình khác đang giữ.
    pub(super) fn lock(&self) -> Result<Option<Lock>, InstanceError> {
        let mutex = self
            .security()
            .and_then(|security| win32::create_mutex(&self.mutex, &security))
            .map_err(|error| unavailable("the mutex", error))?;
        Ok(mutex.map(Lock))
    }

    /// Một đầu nghe. Với `only`, có ống nào khác cùng tên là lỗi: không để ai dựng ống trước rồi đón hộ.
    fn pipe(&self, only: bool) -> io::Result<File> {
        win32::create_pipe(&self.pipe, only, &self.security()?)
    }

    /// Chỉ gọi khi đang giữ khoá.
    pub(super) fn listen(&self) -> Result<Listener, InstanceError> {
        let deadline = Instant::now() + OLD_PIPE;
        loop {
            match self.pipe(true) {
                Ok(pipe) => {
                    return Ok(Listener {
                        place: self.clone(),
                        free: Some(pipe),
                    });
                }
                Err(error) if Instant::now() >= deadline => {
                    return Err(unavailable("the pipe", error));
                }
                Err(_) => thread::sleep(POLL),
            }
        }
    }

    pub(super) fn connect(&self) -> io::Result<File> {
        OpenOptions::new()
            .read(true)
            .write(true)
            // Đầu kia biết ta là ai nhưng không mượn được quyền của ta.
            .security_qos_flags(win32::IDENTIFICATION)
            .open(&self.pipe)
    }

    /// Gửi, rồi đợi câu trả lời. Không có hạn giờ: `claim_place` bỏ luồng này lại khi hết giờ.
    pub(super) fn send(&self, message: &[u8], _: Duration) -> io::Result<()> {
        let mut pipe = self.connect()?;
        let server = win32::server_of(&pipe)?;
        if win32::session_of(server)? != self.session || win32::user_of(server)? != self.user {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        // Người dùng vừa mở ta, nên ta được quyền lên trước; nhường quyền đó để `WindowCommand::Raise` của bản đầu có tác dụng.
        win32::allow_foreground(server);
        pipe.write_all(message)?;
        let mut answer = [0];
        pipe.read_exact(&mut answer)?;
        check_answer(answer[0])
    }

    /// Đánh thức luồng nghe để nó thấy là phải thôi.
    pub(super) fn close(&self) {
        let _ = self.connect();
    }
}

impl Listener {
    pub(super) fn accept(&mut self) -> io::Result<Peer> {
        let pipe = match self.free.take() {
            Some(pipe) => pipe,
            None => self.place.pipe(true)?,
        };
        let connected = win32::wait_for_client(&pipe);
        self.free = self.place.pipe(false).ok();
        connected?;
        if win32::client_session(&pipe)? != self.place.session {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(Peer(pipe))
    }
}

impl Peer {
    /// Đọc một mẩu, đợi không quá `limit`. Đọc thẳng thì không có hạn giờ, nên hỏi trước xem có gì chưa.
    pub(super) fn read(&mut self, buffer: &mut [u8], limit: Duration) -> io::Result<usize> {
        let deadline = Instant::now() + limit;
        loop {
            let ready = win32::available(&self.0)?.min(buffer.len());
            if ready > 0 {
                return self.0.read(&mut buffer[..ready]);
            }
            if Instant::now() >= deadline {
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(POLL);
        }
    }

    /// Báo rằng ứng dụng đã lấy lần mở. `false` khi bên gửi không còn đó. Không chờ: ống còn trống nguyên chiều này, và luồng giao diện
    /// gọi hàm này.
    pub(super) fn answer(&mut self) -> bool {
        self.0.write_all(&[wire::TAKEN]).is_ok()
    }
}

/// Đơn vị UTF-16, kể cả nửa cặp thay thế lẻ mà Windows cho phép trong tên tệp.
pub(super) fn to_bytes(text: &OsStr) -> Vec<u8> {
    text.encode_wide().flat_map(u16::to_le_bytes).collect()
}

pub(super) fn from_bytes(bytes: &[u8]) -> Option<OsString> {
    let (units, rest) = bytes.as_chunks::<2>();
    let units: Vec<_> = units.iter().copied().map(u16::from_le_bytes).collect();
    rest.is_empty().then(|| OsString::from_wide(&units))
}
