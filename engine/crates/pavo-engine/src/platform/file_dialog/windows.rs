//! Hộp thoại chọn tệp của Windows (ADR 0031): đổi yêu cầu sang cách nói của Windows, và đọc câu trả lời. Không có lời gọi hệ điều hành nào ở
//! đây, nên phần này được test trên mọi hệ; `windows/win32.rs` gọi COM.

#[cfg(test)]
mod tests;
#[cfg(windows)]
#[allow(unsafe_code)]
mod win32;

use std::path::{Path, PathBuf};

use super::Chosen;
use crate::runtime::file_dialog::{FileDialog, FileDialogError, FileDialogKind, FileFilter};

/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`: người dùng đóng hộp thoại mà không chọn.
const CANCELLED: i32 = 0x8007_04C7_u32.cast_signed();
const ANY_FILE: &str = "*.*";

/// Gọi ở luồng vòng lặp: chỉ luồng đó lấy được handle của cửa sổ. Hộp thoại mở khi [`Wait`](super::Wait) chạy, ở luồng riêng của nó.
#[cfg(windows)]
pub(in crate::platform) fn show(
    dialog: FileDialog,
    parent: &std::sync::Arc<winit::window::Window>,
) -> super::Wait {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let owner = match parent.window_handle().map(|handle| handle.as_raw()) {
        Ok(RawWindowHandle::Win32(window)) => Some(window.hwnd),
        _ => None,
    };
    Box::new(move || chosen(win32::ask(&Plan::new(&dialog), owner)))
}

/// Một hộp thoại theo cách nói của Windows. Chữ là UTF-16, không có số 0 ở cuối.
#[derive(Debug, Default, PartialEq, Eq)]
struct Plan {
    save: bool,
    folders: bool,
    many: bool,
    title: Option<Vec<u16>>,
    folder: Option<Vec<u16>>,
    file_name: Option<Vec<u16>>,
    /// Tên và các mẫu, như `*.png;*.jpg`.
    filters: Vec<(Vec<u16>, Vec<u16>)>,
    /// Đuôi được thêm vào khi người dùng không gõ đuôi.
    extension: Option<Vec<u16>>,
}

impl Plan {
    fn new(dialog: &FileDialog) -> Self {
        let folders = dialog.kind == FileDialogKind::OpenFolder;
        let wide = |text: &str| text.encode_utf16().collect::<Vec<_>>();
        let plan = Self {
            save: dialog.kind == FileDialogKind::SaveFile,
            folders,
            many: dialog.kind == FileDialogKind::OpenFiles,
            title: dialog.title.as_deref().map(wide),
            folder: dialog.directory.as_deref().and_then(native_folder),
            ..Self::default()
        };
        if folders {
            return plan;
        }
        let mut filters: Vec<_> = dialog
            .filters
            .iter()
            .map(|filter| (wide(&filter.name), wide(&patterns(filter))))
            .collect();
        if filters.is_empty() {
            filters.push((wide("All Files"), wide(ANY_FILE)));
        }
        let first = dialog.filters.first();
        let extension = first.and_then(|filter| filter.extensions.first());
        Self {
            file_name: dialog.file_name.as_deref().map(wide),
            filters,
            extension: extension.filter(|e| !is_any(e)).map(|e| wide(e)),
            ..plan
        }
    }
}

fn is_any(extension: &str) -> bool {
    matches!(extension, "*" | "")
}

fn patterns(filter: &FileFilter) -> String {
    let pattern = |extension: &String| {
        if is_any(extension) {
            ANY_FILE.to_owned()
        } else {
            format!("*.{extension}")
        }
    };
    let patterns: Vec<_> = filter.extensions.iter().map(pattern).collect();
    patterns.join(";")
}

/// Thư mục theo cách viết mà `SHCreateItemFromParsingName` hiểu: nó không nhận dấu `/` hay tiền tố `\\?\`. `None`: không thể là thư mục nào.
fn native_folder(folder: &Path) -> Option<Vec<u16>> {
    #[cfg(windows)]
    let mut path: Vec<u16> = {
        use std::os::windows::ffi::OsStrExt;
        folder.as_os_str().encode_wide().collect()
    };
    #[cfg(not(windows))]
    let mut path: Vec<u16> = folder.to_string_lossy().encode_utf16().collect();

    let (slash, backslash) = (u16::from(b'/'), u16::from(b'\\'));
    for unit in path.iter_mut().filter(|unit| **unit == slash) {
        *unit = backslash;
    }
    for (prefix, instead) in [(r"\\?\UNC\", r"\\"), (r"\\?\", "")] {
        let prefix: Vec<u16> = prefix.encode_utf16().collect();
        if path.starts_with(&prefix) {
            path.splice(..prefix.len(), instead.encode_utf16());
            break;
        }
    }
    (!path.is_empty() && !path.contains(&0)).then_some(path)
}

/// Vì sao không có câu trả lời.
#[derive(Debug)]
struct Problem {
    /// Lỗi của chính lời gọi hiện hộp thoại.
    showing: bool,
    code: i32,
    text: String,
}

/// `answer`: các mục đã chọn; `None` là mục không có đường dẫn tệp, như ảnh trên điện thoại.
fn chosen(answer: Result<Vec<Option<PathBuf>>, Problem>) -> Chosen {
    match answer {
        Ok(items) => {
            let paths: Option<Vec<_>> = items.into_iter().collect();
            let paths = paths.filter(|paths| !paths.is_empty());
            paths.ok_or(FileDialogError::Cancelled)
        }
        Err(problem) if problem.showing && problem.code == CANCELLED => {
            Err(FileDialogError::Cancelled)
        }
        Err(Problem { code, text, .. }) => {
            Err(FileDialogError::Failed(format!("{text} (0x{code:08X})")))
        }
    }
}
