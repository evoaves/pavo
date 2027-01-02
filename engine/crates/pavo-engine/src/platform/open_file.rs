//! Mở một tệp bằng ứng dụng mặc định của hệ điều hành (ADR 0029), hay một liên kết bằng trình duyệt (ADR 0033). Mọi hàm ở đây, trừ [`absolute`], chạy ở luồng nền: ổ mạng, hộp hỏi của
//! hệ thống và ứng dụng được mở đều có thể bắt chờ lâu.

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod command;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(target_os = "macos", all(test, target_os = "linux")))]
mod macos;
#[cfg(any(windows, test))]
mod rules;
#[cfg(test)]
mod tests;
#[cfg(windows)]
mod windows;

use std::io;
use std::path::{Path, PathBuf};

use crate::runtime::open_file::OpenFileError;

/// Nền này mở được tệp hay không; không thì `Context::open_with_default_app` trả `Unsupported`.
pub(super) const SUPPORTED: bool = cfg!(any(windows, target_os = "linux", target_os = "macos"));

/// Số tệp và liên kết đang mở cùng lúc: mỗi cái giữ một luồng.
pub(super) const LIMIT: usize = 8;

pub(super) type Outcome = Result<(), OpenFileError>;

/// Nhận kết quả đúng một lần. Gọi được trước khi việc mở kết thúc hẳn.
pub(super) type Tell = Box<dyn FnOnce(Outcome) + Send>;

/// Đường dẫn tuyệt đối, tính theo thư mục đang đứng lúc ứng dụng gọi. Nhờ nó không tên nào bị hiểu là tuỳ chọn (`-x`) hay URL.
pub(super) fn absolute(path: &Path) -> Result<PathBuf, OpenFileError> {
    std::path::absolute(path).map_err(|error| problem(&error))
}

/// Mở `path` (đã qua [`absolute`]) rồi gọi `tell`. Chặn luồng gọi nó.
pub(super) fn open(path: &Path, tell: Tell) {
    if let Err(error) = check(path) {
        return tell(Err(error));
    }
    #[cfg(target_os = "linux")]
    linux::open(path, tell);
    #[cfg(target_os = "macos")]
    macos::open(path, tell);
    #[cfg(windows)]
    windows::open(path, tell);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    tell(Err(OpenFileError::Unsupported));
}

/// Mở `url` (đã qua `check_link`) bằng trình duyệt rồi gọi `tell`. Chặn luồng gọi nó.
pub(super) fn open_link(url: &str, tell: Tell) {
    #[cfg(target_os = "linux")]
    linux::open_link(url, tell);
    #[cfg(target_os = "macos")]
    macos::open_link(url, tell);
    #[cfg(windows)]
    windows::open_link(url, tell);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = url;
        tell(Err(OpenFileError::Unsupported));
    }
}

/// `path` là một tệp đang có.
fn check(path: &Path) -> Outcome {
    match std::fs::metadata(path) {
        Ok(found) if found.is_file() => Ok(()),
        Ok(_) => Err(OpenFileError::Failed("it is not a file".into())),
        Err(error) => Err(problem(&error)),
    }
}

/// Lỗi của hệ thống tệp. Tên mà hệ thống không nhận thì cũng không có tệp nào mang.
fn problem(error: &io::Error) -> OpenFileError {
    match error.kind() {
        io::ErrorKind::NotFound
        | io::ErrorKind::NotADirectory
        | io::ErrorKind::InvalidInput
        | io::ErrorKind::InvalidFilename => OpenFileError::NotFound,
        _ => OpenFileError::Failed(error.to_string()),
    }
}
