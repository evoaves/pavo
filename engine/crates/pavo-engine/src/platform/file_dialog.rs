//! Hộp thoại chọn tệp của hệ điều hành (ADR 0026, ADR 0031): portal hay `zenity` trên Linux, COM trên Windows, `rfd` trên macOS và các Unix
//! khác.

use std::path::PathBuf;

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
use {crate::runtime::file_dialog::FileDialog, std::sync::Arc, winit::window::Window};

use crate::runtime::file_dialog::FileDialogError;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(any(windows, test))]
mod windows;
#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    all(target_os = "linux", not(test))
)))]
// Trên Linux chỉ để test biên dịch nó, không ai gọi.
#[cfg_attr(target_os = "linux", allow(dead_code))]
mod with_rfd;

#[cfg(target_os = "linux")]
pub(super) use linux::show;
#[cfg(windows)]
pub(super) use windows::show;
#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux"
)))]
pub(super) use with_rfd::show;

/// Nền này có hộp thoại hay không; không có thì `Context::open_file_dialog` trả `false`.
pub(super) const SUPPORTED: bool = cfg!(not(any(
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios"
)));

/// Đường dẫn đã chọn, hay vì sao không có.
type Chosen = Result<Vec<PathBuf>, FileDialogError>;

/// Việc chờ người dùng trả lời; chặn luồng gọi nó.
pub(super) type Wait = Box<dyn FnOnce() -> Chosen + Send>;

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
pub(super) fn show(_dialog: FileDialog, _parent: &Arc<Window>) -> Wait {
    Box::new(|| {
        Err(FileDialogError::Failed(
            "this system has no file dialogs".into(),
        ))
    })
}
