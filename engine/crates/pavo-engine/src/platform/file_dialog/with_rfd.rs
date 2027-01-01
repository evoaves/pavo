//! Hộp thoại chọn tệp của macOS và các Unix khác Linux, qua `rfd` (ADR 0026). Kiểu của `rfd` không ra khỏi tệp này.
//!
//! Linux biên dịch tệp này trong test, để các test dưới đây vẫn chạy.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use rfd::{AsyncFileDialog, FileHandle};
use winit::window::Window;

use super::{Chosen, Wait};
use crate::runtime::file_dialog::{FileDialog, FileDialogError, FileDialogKind};
use crate::time::Instant;

type Answer = Pin<Box<dyn Future<Output = Option<Vec<FileHandle>>> + Send>>;

/// Chuẩn bị hộp thoại gắn với `parent`. Gọi ở luồng vòng lặp: chỉ luồng đó lấy được handle của cửa sổ, và macOS chỉ mở hộp
/// thoại từ đó (lúc gọi hàm này, không chặn). Các Unix khác mở nó khi [`Wait`] chạy.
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
    // macOS thì không cần, và ở đó cửa sổ phải được huỷ từ luồng của vòng lặp.
    let window = cfg!(not(target_os = "macos")).then(|| Arc::clone(parent));
    Box::new(move || {
        let files = crate::block_on(answer);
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
        request = request.set_directory(directory);
    }
    if let Some(name) = &dialog.file_name {
        request = request.set_file_name(name);
    }
    for filter in &dialog.filters {
        request = request.add_filter(&filter.name, &filter.extensions);
    }
    request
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
    use std::path::PathBuf;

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
