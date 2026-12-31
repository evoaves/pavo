//! Hộp thoại chọn tệp qua `rfd` (ADR 0026). Kiểu của `rfd` không ra khỏi tệp này.

use std::path::PathBuf;
use std::sync::Arc;

use winit::window::Window;

use crate::runtime::file_dialog::{FileDialog, FileDialogError};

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

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub(super) use desktop::show;

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
mod desktop {
    use std::borrow::Cow;
    use std::future::Future;
    use std::path::Path;
    use std::pin::Pin;
    use std::time::Duration;

    use rfd::{AsyncFileDialog, FileHandle};

    use super::*;
    use crate::runtime::file_dialog::FileDialogKind;
    use crate::time::Instant;

    type Answer = Pin<Box<dyn Future<Output = Option<Vec<FileHandle>>> + Send>>;

    /// Chuẩn bị hộp thoại gắn với `parent`. Gọi ở luồng vòng lặp: chỉ luồng đó lấy được handle của cửa sổ, và macOS chỉ mở hộp
    /// thoại từ đó (lúc gọi hàm này, không chặn). Windows và Linux mở nó khi [`Wait`] chạy.
    pub(in crate::platform) fn show(dialog: FileDialog, parent: &Arc<Window>) -> Wait {
        let request = request(&dialog).set_parent(&**parent);
        // Tính từ trước lời gọi `pick_*`: trên macOS nó có thể mở và đóng hộp thoại ngay trong lời gọi.
        let asked = Instant::now();
        // Lời gọi `pick_*` nằm ngoài `async`: phần của macOS trong đó phải chạy ngay tại đây.
        let answer: Answer = match dialog.kind {
            FileDialogKind::OpenFile => Box::pin(one(request.pick_file())),
            FileDialogKind::OpenFiles => Box::pin(request.pick_files()),
            FileDialogKind::OpenFolder => Box::pin(one(request.pick_folder())),
            FileDialogKind::SaveFile => Box::pin(one(request.save_file())),
        };
        // Trên Wayland `rfd` dùng con trỏ `wl_display` của cửa sổ ở luồng nền, nên cửa sổ phải sống tới khi hộp thoại đóng.
        // Windows và macOS thì không cần, và ở đó cửa sổ phải được huỷ từ luồng của vòng lặp.
        let window = cfg!(not(any(windows, target_os = "macos"))).then(|| Arc::clone(parent));
        Box::new(move || {
            let files = pollster::block_on(answer);
            drop(window);
            chosen(files, asked.elapsed())
        })
    }

    fn request(dialog: &FileDialog) -> AsyncFileDialog {
        let mut request = AsyncFileDialog::new();
        if let Some(title) = &dialog.title {
            request = request.set_title(title);
        }
        if let Some(directory) = &dialog.directory {
            request = request.set_directory(native_directory(directory));
        }
        if let Some(name) = &dialog.file_name {
            request = request.set_file_name(name);
        }
        for filter in &dialog.filters {
            request = request.add_filter(&filter.name, &filter.extensions);
        }
        request
    }

    /// Thư mục theo cách viết của hệ thống. Trên Windows `rfd` đưa nguyên chuỗi cho `SHCreateItemFromParsingName`, hàm không
    /// nhận dấu `/`, rồi bỏ qua lỗi: hộp thoại mở ở chỗ khác.
    fn native_directory(directory: &Path) -> Cow<'_, Path> {
        #[cfg(windows)]
        {
            use std::ffi::OsString;
            use std::os::windows::ffi::{OsStrExt, OsStringExt};
            let mut path: Vec<u16> = directory.as_os_str().encode_wide().collect();
            native_separators(&mut path);
            Cow::Owned(OsString::from_wide(&path).into())
        }
        #[cfg(not(windows))]
        Cow::Borrowed(directory)
    }

    /// Đổi `/` thành `\` trong đường dẫn Windows (UTF-16). Cả với tiền tố `\\?\`, nơi `/` không phải dấu ngăn: `rfd` bỏ tiền tố đó.
    #[cfg(any(windows, test))]
    fn native_separators(path: &mut [u16]) {
        let (slash, backslash) = (u16::from(b'/'), u16::from(b'\\'));
        for unit in path.iter_mut().filter(|unit| **unit == slash) {
            *unit = backslash;
        }
    }

    async fn one(file: impl Future<Output = Option<FileHandle>>) -> Option<Vec<FileHandle>> {
        file.await.map(|file| vec![file])
    }

    /// Không ai kịp thấy hộp thoại rồi đóng nó trong thời gian này.
    const TOO_FAST: Duration = Duration::from_millis(100);

    /// Câu trả lời của `rfd` sau `took`; danh sách rỗng cũng là không chọn gì. `rfd` bỏ mất lỗi của hệ điều hành và trả `None` như
    /// khi huỷ, nên chỉ còn thời gian để phân biệt. Lỗi tới chậm hơn thì vẫn là `Cancelled`.
    fn chosen(files: Option<Vec<FileHandle>>, took: Duration) -> Chosen {
        let files = files.unwrap_or_default();
        if files.is_empty() {
            return Err(if took < TOO_FAST {
                FileDialogError::Failed("the system did not show it".into())
            } else {
                FileDialogError::Cancelled
            });
        }
        Ok(files.iter().map(|f| f.path().to_path_buf()).collect())
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// `rfd` không cho đọc lại yêu cầu, chỉ in được bằng `Debug`.
        #[test]
        fn every_option_reaches_the_dialog() {
            let dialog = FileDialog::save_file()
                .with_title("tiêu đề")
                .with_directory("thu-muc")
                .with_file_name("ten.png")
                .with_filter("Ảnh", &["png", "jpg"])
                .with_filter("Mọi tệp", &["*"]);
            let expected = AsyncFileDialog::new()
                .set_title("tiêu đề")
                .set_directory("thu-muc")
                .set_file_name("ten.png")
                .add_filter("Ảnh", &["png", "jpg"])
                .add_filter("Mọi tệp", &["*"]);
            assert_eq!(format!("{:?}", request(&dialog)), format!("{expected:?}"));
            let plain = request(&FileDialog::open_file());
            assert_eq!(
                format!("{plain:?}"),
                format!("{:?}", AsyncFileDialog::new())
            );
        }

        #[test]
        fn a_suggested_folder_gets_the_separators_of_windows() {
            for (written, expected) in [
                ("C:/Người dùng/ảnh", r"C:\Người dùng\ảnh"),
                (r"C:\a/b\c/", r"C:\a\b\c\"),
                ("//server/share", r"\\server\share"),
                (r"C:\a", r"C:\a"),
                ("", ""),
                (r"\\?\C:\a/b", r"\\?\C:\a\b"),
            ] {
                let mut path: Vec<u16> = written.encode_utf16().collect();
                native_separators(&mut path);
                assert_eq!(String::from_utf16_lossy(&path), expected, "{written}");
            }
        }

        #[test]
        fn the_dialog_gets_the_folder_in_the_form_of_the_system() {
            let folder = if cfg!(windows) { r"a\b" } else { "a/b" };
            let expected = AsyncFileDialog::new().set_directory(folder);
            let asked = request(&FileDialog::open_folder().with_directory("a/b"));
            assert_eq!(format!("{asked:?}"), format!("{expected:?}"));
        }

        #[test]
        fn a_dialog_that_the_user_closed_is_cancelled() {
            let took = Duration::from_secs(1);
            for nothing in [None, Some(Vec::new())] {
                assert_eq!(chosen(nothing, took), Err(FileDialogError::Cancelled));
            }
        }

        /// `rfd` trả `None` cho cả huỷ lẫn lỗi, nhưng không ai kịp huỷ một hộp thoại trong thời gian đó.
        #[test]
        fn an_answer_faster_than_any_user_is_a_failure() {
            let took = Duration::from_millis(20);
            for nothing in [None, Some(Vec::new())] {
                let answer = chosen(nothing, took);
                assert!(
                    matches!(answer, Err(FileDialogError::Failed(_))),
                    "{answer:?}"
                );
            }
        }

        #[test]
        fn chosen_files_are_an_answer_at_any_speed() {
            for took in [Duration::ZERO, Duration::from_secs(60)] {
                let files = vec![FileHandle::from(PathBuf::from("a"))];
                assert_eq!(chosen(Some(files), took), Ok(vec!["a".into()]));
            }
        }
    }
}
