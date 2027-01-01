//! `zenity`, cho desktop không có portal (ADR 0031 QĐ-2). Đối số theo `rfd` 0.18, thêm tiêu đề và trừ [`SEPARATOR`].

use std::borrow::Cow;
use std::ffi::OsString;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use super::super::Chosen;
use super::failed;
use crate::runtime::file_dialog::{FileDialog, FileDialogError, FileDialogKind};

/// Mã thoát khi người dùng bấm Cancel, Escape hay đóng cửa sổ.
const CANCELLED: i32 = 1;

/// Giữa hai đường dẫn. Đường dẫn tuyệt đối mà GTK trả không bao giờ có hai dấu `/` liền nhau, còn xuống dòng thì tên tệp có thể có.
const SEPARATOR: &str = "//";

/// Mẫu tên tệp của một đuôi.
pub(super) fn pattern(extension: &str) -> Cow<'static, str> {
    match extension {
        "*" | "" => "*".into(),
        extension => format!("*.{extension}").into(),
    }
}

fn command(dialog: &FileDialog) -> Command {
    let mut command = Command::new("zenity");
    command.arg("--no-markup");
    if let Some(title) = &dialog.title {
        command.args(["--title", title]);
    }
    if dialog.kind != FileDialogKind::OpenFolder {
        for filter in &dialog.filters {
            let patterns: Vec<_> = filter.extensions.iter().map(|e| pattern(e)).collect();
            // Dấu `|` đầu tiên là hết tên.
            let name = filter.name.replace('|', "/");
            let filter = format!("{name} | {}", patterns.join(" "));
            command.args(["--file-filter", &filter]);
        }
    }
    if let Some(name) = &dialog.file_name {
        command.args(["--filename", name]);
    }
    // Thư mục không có thì tiến trình không khởi động được.
    if let Some(directory) = dialog.directory.as_ref().filter(|path| path.is_dir()) {
        command.current_dir(directory);
    }
    command.arg("--file-selection");
    match dialog.kind {
        FileDialogKind::OpenFile => &mut command,
        FileDialogKind::OpenFiles => command
            .arg("--multiple")
            .arg(format!("--separator={SEPARATOR}")),
        FileDialogKind::OpenFolder => command.arg("--directory"),
        FileDialogKind::SaveFile => command.args(["--save", "--confirm-overwrite"]),
    };
    command
}

/// Mở hộp thoại và chờ người dùng. `Err`: không chạy được `zenity`.
pub(super) fn ask(dialog: &FileDialog) -> Result<Chosen, String> {
    let output = command(dialog).stdin(Stdio::null()).output();
    let output = output.map_err(|error| error.to_string())?;
    let text = output.stdout.strip_suffix(b"\n").unwrap_or(&output.stdout);
    if text.is_empty() {
        if output.status.code() == Some(CANCELLED) {
            return Ok(Err(FileDialogError::Cancelled));
        }
        let said = String::from_utf8_lossy(&output.stderr);
        let said = said.trim().lines().last().unwrap_or_default();
        return Ok(Err(failed(format!(
            "zenity named no file ({}): {said}",
            output.status
        ))));
    }
    let paths = paths(text, dialog.kind == FileDialogKind::OpenFiles);
    Ok(if paths.is_empty() {
        Err(FileDialogError::Cancelled)
    } else {
        Ok(paths)
    })
}

/// Mục không có đường dẫn thì `zenity` in `(null)`: bỏ nó, như một URI của portal không phải tệp của máy.
fn paths(mut text: &[u8], many: bool) -> Vec<PathBuf> {
    let separator = SEPARATOR.as_bytes();
    let mut paths = Vec::new();
    loop {
        let end = many.then(|| text.windows(separator.len()).position(|at| at == separator));
        let end = end.flatten();
        let path = &text[..end.unwrap_or(text.len())];
        if path.starts_with(b"/") {
            paths.push(OsString::from_vec(path.to_vec()).into());
        }
        let Some(end) = end else {
            return paths;
        };
        text = &text[end + separator.len()..];
    }
}
