//! Hộp thoại chọn tệp trên Linux (ADR 0031): portal của desktop, không có thì `zenity`.

mod portal;
#[cfg(test)]
mod tests;
mod wayland;
mod zenity;

use std::fmt::Display;
use std::sync::Arc;
use std::time::Duration;

use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::Window;

use super::{Chosen, Wait};
use crate::runtime::file_dialog::{FileDialog, FileDialogError};

/// Portal phải nhận lời xin trong chừng này, kể cả lúc bus phải khởi động nó. Sau đó người dùng muốn chọn bao lâu cũng được.
const PORTAL_LIMIT: Duration = Duration::from_secs(25);

/// Compositor phải xuất xong cửa sổ trong chừng này; quá thì hộp thoại mở mà không gắn với cửa sổ.
const EXPORT_LIMIT: Duration = Duration::from_secs(1);

/// Số ký tự dài nhất của một lý do.
const WHY_LIMIT: usize = 500;

/// Gọi ở luồng vòng lặp: chỉ luồng đó lấy được handle của cửa sổ. Hộp thoại mở khi [`Wait`] chạy.
pub(in crate::platform) fn show(dialog: FileDialog, parent: &Arc<Window>) -> Wait {
    let handle = parent.window_handle().ok().map(|handle| handle.as_raw());
    let on_wayland = matches!(handle, Some(RawWindowHandle::Wayland(_)));
    let window = on_wayland.then(|| Arc::clone(parent));
    let parent = parent_id(handle);
    Box::new(move || {
        // Phải hỏi compositor và chờ, nên không làm ở luồng vòng lặp.
        let exported = window.and_then(|window| wayland::export(window, EXPORT_LIMIT));
        let parent = exported
            .as_ref()
            .map_or(parent, |window| window.parent_id());
        let answer = ask(&dialog, &parent, PORTAL_LIMIT);
        // Compositor gỡ hộp thoại khỏi cửa sổ khi phần đã xuất bị huỷ, nên nó phải sống tới đây.
        drop(exported);
        answer
    })
}

/// Cửa sổ cha theo cách viết của portal; chuỗi rỗng là không có. Cửa sổ Wayland chưa có tên cho tới khi được xuất ([`wayland::export`]).
fn parent_id(window: Option<RawWindowHandle>) -> String {
    match window {
        Some(RawWindowHandle::Xlib(window)) => format!("x11:{:x}", window.window),
        Some(RawWindowHandle::Xcb(window)) => format!("x11:{:x}", window.window),
        _ => String::new(),
    }
}

/// Hỏi portal; nó chưa kịp mở gì mà đã hỏng thì hỏi `zenity`.
fn ask(dialog: &FileDialog, parent: &str, limit: Duration) -> Chosen {
    portal::ask(dialog, parent, limit).unwrap_or_else(|no_portal| {
        zenity::ask(dialog).unwrap_or_else(|no_zenity| {
            Err(failed(format!(
                "the desktop portal: {no_portal}; zenity: {no_zenity}"
            )))
        })
    })
}

/// Lý do để ghi log: một dòng, có trần. Portal và `zenity` viết gì cũng được.
fn failed(why: impl Display) -> FileDialogError {
    let why = why.to_string();
    let why = why.chars().take(WHY_LIMIT);
    FileDialogError::Failed(
        why.map(|c| if c.is_control() { ' ' } else { c })
            .collect::<String>(),
    )
}
