//! Ảnh trên clipboard của Linux (ADR 0026 QĐ-5): Wayland qua `ext-data-control-v1` hay bản cũ `wlr-data-control`, nơi khác qua
//! X11 (hay XWayland). Chỉ nhận `image/png`. Dữ liệu do ứng dụng khác gửi và nó có thể gửi chậm, gửi mãi, hay chết giữa chừng, nên mọi lần chờ đều có hạn
//! ([`Clock`]) và số byte có trần ([`Incoming`]). Cả việc đọc lẫn giải mã chạy ở luồng nền, không ở vòng lặp sự kiện.

mod wayland;
mod x11;

#[cfg(test)]
mod tests;

use std::fmt::Display;
use std::os::fd::AsFd;
use std::time::Duration;

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use x11rb::rust_connection::RustConnection;

use crate::error::Error;
use crate::graphics::image::{DecodeLimits, decode_png};
use crate::runtime::clipboard::{ClipboardError, ImageJob};
use crate::time::Instant;

/// Định dạng duy nhất được nhận, cũng là tên đích (target) trên X11.
const MIME: &str = "image/png";

/// Phần cộng thêm vào giới hạn byte của ảnh khi so với cỡ dữ liệu.
const HEADERS: u64 = 64 << 10;

/// Bên gửi im lặng lâu hơn mức này thì thôi. Ứng dụng nguồn thường chỉ nén PNG khi được hỏi, nên một ảnh lớn cần vài giây.
const SILENCE: Duration = Duration::from_secs(10);
/// Hạn cho cả lần đọc, kể cả khi dữ liệu vẫn nhỏ giọt tới.
const TOTAL: Duration = Duration::from_secs(30);

/// Đọc và giải mã ảnh trên clipboard; chạy ở luồng khác.
pub(super) fn image_job(limits: DecodeLimits) -> ImageJob {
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
    silence: Duration,
    /// Hết hạn nếu bên gửi vẫn im lặng.
    quiet_until: Instant,
    /// Hết hạn dù dữ liệu còn tới.
    end: Instant,
}

impl Clock {
    fn new(silence: Duration, total: Duration) -> Self {
        let now = Instant::now();
        Self {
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
            return Err(ClipboardError::Os(
                "the application that copied the image did not answer in time".into(),
            ));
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
    data: Vec<u8>,
    max: u64,
}

impl Incoming {
    /// Trần như trên Windows: ảnh nén không có lý do lớn hơn ảnh đã giải nén cộng header.
    fn new(limits: &DecodeLimits) -> Self {
        Self {
            data: Vec::new(),
            max: limits.max_decoded_bytes.saturating_add(HEADERS),
        }
    }

    /// Lỗi nếu nhận thêm `more` byte thì quá trần. Không cấp phát: con số có thể là bên gửi bịa ra.
    fn check(&self, more: usize) -> Result<(), ClipboardError> {
        let len = (self.data.len() as u64).saturating_add(more as u64);
        if len > self.max {
            return Err(refused(len, "above the limit for a pasted image"));
        }
        Ok(())
    }

    fn push(&mut self, bytes: &[u8]) -> Result<(), ClipboardError> {
        self.check(bytes.len())?;
        self.data
            .try_reserve(bytes.len())
            .map_err(|_| refused(self.data.len() as u64, "cannot allocate more"))?;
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
