//! Clipboard của Linux. Văn bản và ảnh đi qua Wayland (`wayland.rs`) bằng `ext-data-control-v1` hay bản cũ `wlr-data-control`; nơi không
//! có chúng, và mọi danh sách tệp, đi qua X11 hay XWayland (`selection.rs`, `x11.rs`). Ảnh (ADR 0026 QĐ-5) chỉ nhận `image/png`, và cả
//! việc đọc lẫn giải mã chạy ở luồng nền.
//!
//! Dữ liệu do ứng dụng khác gửi và nó có thể gửi chậm, gửi mãi, hay chết giữa chừng, nên mọi lần chờ đều có hạn ([`Clock`]) và số
//! byte có trần ([`Incoming`]).

mod selection;
mod wayland;
mod x11;

#[cfg(test)]
pub(in crate::platform) mod tests;

use std::fmt::Display;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use x11rb::rust_connection::RustConnection;

use selection::Selection;

use crate::error::Error;
use crate::graphics::image::{DecodeLimits, decode_png};
use crate::runtime::clipboard::{
    ClipboardBackend, ClipboardError, ImageJob, MAX_CLIPBOARD_TEXT_BYTES,
};
use crate::time::Instant;

/// Định dạng duy nhất được nhận, cũng là tên đích (target) trên X11.
const MIME: &str = "image/png";

/// Phần cộng thêm vào giới hạn byte của ảnh khi so với cỡ dữ liệu.
const HEADERS: u64 = 64 << 10;

/// Bên gửi im lặng lâu hơn mức này thì thôi. Ứng dụng nguồn thường chỉ nén PNG khi được hỏi, nên một ảnh lớn cần vài giây.
const SILENCE: Duration = Duration::from_secs(10);
/// Hạn cho cả lần đọc, kể cả khi dữ liệu vẫn nhỏ giọt tới.
const TOTAL: Duration = Duration::from_secs(30);

/// Clipboard của đường cửa sổ. Kết nối X11, và kết nối Wayland của mỗi lần chép, giữ tới khi cửa sổ đóng, vì nội dung đã chép mất theo
/// nó. Không mở được đường nào thì lần dùng sau thử lại.
pub(crate) struct LinuxClipboard {
    /// X server; `None` là theo biến `DISPLAY`.
    display: Option<String>,
    /// Nối với compositor; `None` nếu không có phiên Wayland.
    wayland: Box<dyn Fn() -> Option<UnixStream> + Send>,
    /// Chờ bên giữ clipboard bao lâu cho mỗi kiểu dữ liệu.
    silence: Duration,
    /// Chờ trình quản lý clipboard bao lâu khi đóng.
    hand_over: Duration,
    /// [`selection::STALE`], trừ khi test cần ngắn hơn.
    stale: Duration,
    selection: Option<Selection>,
    /// Văn bản đi qua Wayland hay không; `None` khi chưa chọn được.
    over_wayland: Option<bool>,
    /// Các lần chép qua Wayland còn việc: lần cuối, và lần cũ đang gửi dở cho ai đó.
    copied: Vec<wayland::Copied>,
}

impl Default for LinuxClipboard {
    fn default() -> Self {
        Self {
            display: None,
            wayland: Box::new(wayland::connect),
            silence: selection::SILENCE,
            hand_over: selection::HAND_OVER,
            stale: selection::STALE,
            selection: None,
            over_wayland: None,
            copied: Vec::new(),
        }
    }
}

impl LinuxClipboard {
    /// Chỉ X11, dù máy chạy test đang ở phiên Wayland.
    #[cfg(test)]
    fn on(display: String) -> Self {
        Self {
            display: Some(display),
            wayland: Box::new(|| None),
            ..Self::default()
        }
    }

    fn selection(&mut self) -> Result<&Selection, ClipboardError> {
        match &mut self.selection {
            Some(selection) => Ok(selection),
            closed => {
                let opened = Selection::open(self.display.as_deref(), self.hand_over)?;
                Ok(closed.insert(opened))
            }
        }
    }

    /// Văn bản đi đường nào, chọn một lần như `arboard` 3.7.0: Wayland nếu compositor có giao thức và trả lời, không thì X11.
    fn over_wayland(&mut self) -> Result<bool, ClipboardError> {
        if let Some(chosen) = self.over_wayland {
            return Ok(chosen);
        }
        let clock = Clock::for_text(self.silence, self.silence);
        let found = (self.wayland)().is_some_and(|stream| wayland::available(stream, &clock));
        if !found {
            self.selection()?;
        }
        self.over_wayland = Some(found);
        Ok(found)
    }

    fn connect(&self) -> Result<UnixStream, ClipboardError> {
        (self.wayland)().ok_or(ClipboardError::Unavailable)
    }
}

impl ClipboardBackend for LinuxClipboard {
    /// Trần 16 MiB (`MAX_CLIPBOARD_TEXT_BYTES`) áp trước khi chép: quá thì bỏ dở.
    fn get_text(&mut self) -> Result<String, ClipboardError> {
        let silence = self.silence;
        if !self.over_wayland()? {
            return self.selection()?.text(silence);
        }
        let mut incoming = Incoming::text(MAX_CLIPBOARD_TEXT_BYTES as u64);
        let mut clock = Clock::for_text(silence, silence * selection::TOTAL);
        if !wayland::read(self.connect()?, &mut incoming, &mut clock)? {
            return Err(ClipboardError::Unavailable);
        }
        String::from_utf8(incoming.data).map_err(|_| ClipboardError::NotText)
    }

    fn set_text(&mut self, text: String) -> Result<(), ClipboardError> {
        if !self.over_wayland()? {
            return self.selection()?.set_text(text);
        }
        let clock = Clock::for_text(self.silence, self.silence);
        let copied = wayland::copy(self.connect()?, text, &clock, self.stale)?;
        self.copied.retain(|old| !old.is_over());
        self.copied.push(copied);
        Ok(())
    }

    fn get_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
        let silence = self.silence;
        self.selection()?.files(silence)
    }

    /// Trả ngay: cả việc đọc nằm trong `ImageJob` (ADR 0026 QĐ-5), nên `NoImage` và `Unavailable` cũng tới sau.
    fn get_image(&mut self, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        Ok(image_job(limits))
    }
}

/// Đang đọc gì: quyết định kiểu để hỏi trên Wayland, và lỗi khi bên giữ clipboard im lặng, đóng, hay gửi quá nhiều.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Purpose {
    Image,
    /// Văn bản hay danh sách tệp. Không lấy được thì như không có: [`ClipboardError::NotText`].
    Text,
}

impl Purpose {
    fn late(self) -> ClipboardError {
        match self {
            Self::Image => ClipboardError::Os(
                "the application that copied the image did not answer in time".into(),
            ),
            Self::Text => ClipboardError::NotText,
        }
    }

    fn closed(self) -> ClipboardError {
        match self {
            Self::Image => {
                ClipboardError::Os("the application that copied the image has closed".into())
            }
            Self::Text => ClipboardError::NotText,
        }
    }
}

/// Đọc và giải mã ảnh trên clipboard; chạy ở luồng khác.
fn image_job(limits: DecodeLimits) -> ImageJob {
    Box::new(move || {
        let png = fetch(Incoming::new(&limits), Clock::new(SILENCE, TOTAL))?;
        decode_png(&png, &limits).map_err(ClipboardError::Image)
    })
}

fn fetch(mut incoming: Incoming, mut clock: Clock) -> Result<Vec<u8>, ClipboardError> {
    let answered = match wayland::connect() {
        Some(stream) => wayland::read(stream, &mut incoming, &mut clock)?,
        None => false,
    };
    if !answered {
        let (conn, screen) =
            RustConnection::connect(None).map_err(|_| ClipboardError::Unavailable)?;
        x11::read(&conn, screen, &mut incoming, &mut clock)?;
    }
    incoming.finish()
}

/// Hạn chờ của một lần đọc.
struct Clock {
    purpose: Purpose,
    silence: Duration,
    /// Hết hạn nếu bên gửi vẫn im lặng.
    quiet_until: Instant,
    /// Hết hạn dù dữ liệu còn tới.
    end: Instant,
}

impl Clock {
    fn new(silence: Duration, total: Duration) -> Self {
        Self::of(Purpose::Image, silence, total)
    }

    fn for_text(silence: Duration, total: Duration) -> Self {
        Self::of(Purpose::Text, silence, total)
    }

    fn of(purpose: Purpose, silence: Duration, total: Duration) -> Self {
        let now = Instant::now();
        Self {
            purpose,
            silence,
            quiet_until: now + silence,
            end: now + total,
        }
    }

    /// Vừa nhận thêm dữ liệu.
    fn progress(&mut self) {
        self.quiet_until = Instant::now() + self.silence;
    }

    /// Còn được chờ bao lâu; hết thì là lỗi. Mọi vòng lặp đọc phải hỏi, kể cả khi luôn có thứ để đọc.
    fn left(&self) -> Result<Duration, ClipboardError> {
        let left = self
            .quiet_until
            .min(self.end)
            .saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(self.purpose.late());
        }
        Ok(left)
    }

    /// Chờ `fd` có thứ để đọc (hay bị đóng); `false` nếu chưa có.
    fn wait(&self, fd: impl AsFd) -> Result<bool, ClipboardError> {
        let left = Timespec::try_from(self.left()?).map_err(os)?;
        match poll(&mut [PollFd::new(&fd, PollFlags::IN)], Some(&left)) {
            Ok(ready) => Ok(ready > 0),
            Err(Errno::INTR) => Ok(false),
            Err(error) => Err(os(error)),
        }
    }
}

/// Dữ liệu đã nhận, không bao giờ quá trần.
struct Incoming {
    purpose: Purpose,
    data: Vec<u8>,
    max: u64,
}

impl Incoming {
    /// Trần như trên Windows: ảnh nén không có lý do lớn hơn ảnh đã giải nén cộng header.
    fn new(limits: &DecodeLimits) -> Self {
        Self {
            purpose: Purpose::Image,
            data: Vec::new(),
            max: limits.max_decoded_bytes.saturating_add(HEADERS),
        }
    }

    fn text(max: u64) -> Self {
        Self {
            purpose: Purpose::Text,
            data: Vec::new(),
            max,
        }
    }

    /// Lỗi nếu nhận thêm `more` byte thì quá trần. Không cấp phát: con số có thể là bên gửi bịa ra.
    fn check(&self, more: usize) -> Result<(), ClipboardError> {
        let len = (self.data.len() as u64).saturating_add(more as u64);
        if len > self.max {
            return Err(match self.purpose {
                Purpose::Image => refused(len, "above the limit for a pasted image"),
                Purpose::Text => ClipboardError::TooLarge { len: len as usize },
            });
        }
        Ok(())
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), ClipboardError> {
        self.check(bytes.len())?;
        self.data
            .try_reserve(bytes.len())
            .map_err(|_| match self.purpose {
                Purpose::Image => refused(self.data.len() as u64, "cannot allocate more"),
                Purpose::Text => ClipboardError::Os("not enough memory for the clipboard".into()),
            })?;
        self.data.extend_from_slice(bytes);
        Ok(())
    }

    fn finish(self) -> Result<Vec<u8>, ClipboardError> {
        if self.data.is_empty() {
            return Err(ClipboardError::Os(
                "the application that copied the image sent nothing".into(),
            ));
        }
        Ok(self.data)
    }
}

fn refused(len: u64, why: &str) -> ClipboardError {
    ClipboardError::Image(Error::Budget(format!("{len} bytes: {why}")))
}

fn os(error: impl Display) -> ClipboardError {
    ClipboardError::Os(error.to_string())
}
