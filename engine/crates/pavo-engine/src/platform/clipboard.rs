//! Clipboard của hệ điều hành. Linux và Windows dùng mã của engine cho văn bản, danh sách tệp và ảnh, ở `clipboard_linux` và
//! `clipboard_windows`. macOS và các Unix khác: văn bản và danh sách tệp qua `arboard` (ADR 0016 QĐ-9, phương án A), ảnh qua
//! `NSPasteboard` trên macOS (ADR 0026). Chỉ đường cửa sổ dùng; quy tắc (cử chỉ, focus, giới hạn byte, chuẩn hoá kết quả) nằm ở
//! `runtime::clipboard`, ở đây chỉ gọi OS và đổi lỗi.
//!
//! `arboard` không có nền `wasm32` (ADR 0018 mục 1.1), Android hay iOS (trên iOS nó biên dịch nhầm sang
//! đường X11): trên ba đích này dùng stub `UnavailableClipboard`, luôn trả `ClipboardError::Unavailable`. Trên
//! `wasm32` app hiện không tới được stub: `platform::run` trả `Error::EventLoop` trước khi dựng backend.
//! Clipboard bất đồng bộ của trình duyệt là việc của scheduler web (ADR 0018 QĐ-10).

#[cfg(not(any(windows, target_os = "linux")))]
use std::path::PathBuf;

#[cfg(not(any(windows, target_os = "linux")))]
use crate::graphics::image::DecodeLimits;
#[cfg(not(any(windows, target_os = "linux")))]
use crate::runtime::clipboard::{ClipboardBackend, ClipboardError, ImageJob};

/// Backend clipboard của đường cửa sổ trên nền đang biên dịch.
#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux"
)))]
pub(crate) type SystemClipboard = ArboardBackend;
/// Backend clipboard của đường cửa sổ trên Linux: mã của engine, không qua `arboard`.
#[cfg(target_os = "linux")]
pub(crate) type SystemClipboard = super::clipboard_linux::LinuxClipboard;
/// Backend clipboard của đường cửa sổ trên Windows: mã của engine, không qua `arboard`.
#[cfg(windows)]
pub(crate) type SystemClipboard = super::clipboard_windows::WindowsClipboard;
/// Backend clipboard của đường cửa sổ trên `wasm32`, Android và iOS: chưa có.
#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
pub(crate) type SystemClipboard = UnavailableClipboard;

/// Clipboard không có (`wasm32` theo ADR 0018, Android, iOS): mọi lệnh trả
/// `ClipboardError::Unavailable`, không chạm trình duyệt hay hệ điều hành. Không chặn và không panic.
#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
#[derive(Default)]
pub(crate) struct UnavailableClipboard;

#[cfg(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))]
impl ClipboardBackend for UnavailableClipboard {
    fn get_text(&mut self) -> Result<String, ClipboardError> {
        Err(ClipboardError::Unavailable)
    }

    fn set_text(&mut self, _text: String) -> Result<(), ClipboardError> {
        Err(ClipboardError::Unavailable)
    }

    fn get_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
        Err(ClipboardError::Unavailable)
    }

    fn get_image(&mut self, _limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        Err(ClipboardError::Unavailable)
    }
}

/// Giữ MỘT `arboard::Clipboard` suốt vòng đời cửa sổ, tạo lười ở lần dùng đầu: trên X11 (các Unix khác) nội dung đã ghi
/// mất khi đối tượng bị huỷ. Tạo lỗi thì thử lại ở lần dùng sau.
#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux"
)))]
#[derive(Default)]
pub(crate) struct ArboardBackend {
    clipboard: Option<arboard::Clipboard>,
}

#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux"
)))]
impl ArboardBackend {
    fn clipboard(&mut self) -> Result<&mut arboard::Clipboard, ClipboardError> {
        if self.clipboard.is_none() {
            // Không giữ thông điệp lỗi lúc tạo: `Unavailable` là đủ cho app (vd. Linux không có display).
            self.clipboard =
                Some(arboard::Clipboard::new().map_err(|_| ClipboardError::Unavailable)?);
        }
        self.clipboard.as_mut().ok_or(ClipboardError::Unavailable)
    }
}

#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux"
)))]
impl ClipboardBackend for ArboardBackend {
    /// `arboard` trả trọn chuỗi; trần 16 MiB (`MAX_CLIPBOARD_TEXT_BYTES`) chỉ áp SAU đó, ở `read_text`. Nó
    /// giới hạn dữ liệu trả cho ứng dụng, không giới hạn lượng `arboard` đọc hay cấp phát; chưa đo chi phí đọc
    /// của backend với clipboard lớn.
    fn get_text(&mut self) -> Result<String, ClipboardError> {
        self.clipboard()?.get_text().map_err(map_error)
    }

    fn set_text(&mut self, text: String) -> Result<(), ClipboardError> {
        self.clipboard()?.set_text(text).map_err(map_error)
    }

    fn get_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
        let files = self.clipboard()?.get().file_list();
        files.map(absolute).map_err(map_files_error)
    }

    /// Không qua `arboard`: nó giải mã trọn ảnh trước khi engine kiểm được cỡ, và kéo thêm crate (ADR 0026).
    #[cfg(target_os = "macos")]
    fn get_image(&mut self, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        mac_image::read(limits)
    }

    /// Các Unix khác: chưa làm.
    #[cfg(not(target_os = "macos"))]
    fn get_image(&mut self, _limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        Err(ClipboardError::Unavailable)
    }
}

/// Ảnh trên clipboard của macOS: chỉ PNG. Đọc ở vòng lặp như văn bản và tệp, vì AppKit không hứa `NSPasteboard` dùng được ở luồng khác.
#[cfg(target_os = "macos")]
mod mac_image {
    use std::ops::Deref;

    use objc2_app_kit::NSPasteboard;
    use objc2_foundation::{NSData, NSString};

    use super::super::clipboard_image::{Format, Formats, image_job};
    use super::{ClipboardError, DecodeLimits, ImageJob};

    pub(super) fn read(limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        // Giá trị của `NSPasteboardTypePNG`; đọc chính hằng đó cần `unsafe`.
        let png = NSString::from_str("public.png");
        let data = NSPasteboard::generalPasteboard().dataForType(&png);
        image_job(&Png(data), limits)
    }

    /// Dữ liệu PNG trên clipboard, nếu có. Hệ điều hành đã đưa nó vào tiến trình; trần áp trước khi chép và giải mã.
    struct Png<D>(Option<D>);

    impl<D: Deref<Target = NSData>> Formats for Png<D> {
        fn size(&self, format: Format) -> Option<usize> {
            match format {
                Format::Png => self.0.as_ref().map(|data| data.len()),
                Format::DibV5 => None,
            }
        }

        fn read(&self, _: Format, out: &mut Vec<u8>) -> Result<(), String> {
            let data = self.0.as_ref().ok_or("the image is gone")?;
            out.extend_from_slice(&data.to_vec());
            Ok(())
        }
    }
}

/// Bỏ đường dẫn tương đối: trên X11 `arboard` đổi `file://máy/tệp` thành `máy/tệp`, mở ra là nhầm tệp trong thư mục hiện tại.
#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux"
)))]
fn absolute(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.retain(|file| file.is_absolute());
    files
}

/// Như `map_error`, khi hỏi danh sách tệp.
#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux"
)))]
fn map_files_error(error: arboard::Error) -> ClipboardError {
    match map_error(error) {
        ClipboardError::NotText => ClipboardError::NoFiles,
        other => other,
    }
}

/// Đổi lỗi của `arboard` sang `ClipboardError`. Thông điệp của `arboard` chỉ mô tả lỗi, không chứa nội
/// dung clipboard.
#[cfg(not(any(
    windows,
    target_arch = "wasm32",
    target_os = "android",
    target_os = "ios",
    target_os = "linux"
)))]
fn map_error(error: arboard::Error) -> ClipboardError {
    match error {
        // Rỗng hoặc không có định dạng văn bản; hoặc không đổi được sang UTF-8.
        arboard::Error::ContentNotAvailable | arboard::Error::ConversionFailure => {
            ClipboardError::NotText
        }
        arboard::Error::ClipboardNotSupported => ClipboardError::Unavailable,
        // Gồm `ClipboardOccupied` và `Unknown`; `arboard::Error` là `#[non_exhaustive]`.
        other => ClipboardError::Os(other.to_string()),
    }
}

// `arboard` và `map_error` chỉ dùng ngoài Windows, Linux, `wasm32`, Android và iOS.
#[cfg(all(
    test,
    not(any(
        windows,
        target_arch = "wasm32",
        target_os = "android",
        target_os = "ios",
        target_os = "linux"
    ))
))]
mod tests {
    use super::*;

    #[test]
    fn a_clipboard_without_files_is_no_files() {
        assert_eq!(
            map_files_error(arboard::Error::ContentNotAvailable),
            ClipboardError::NoFiles
        );
        assert_eq!(
            map_files_error(arboard::Error::ClipboardNotSupported),
            ClipboardError::Unavailable
        );
    }

    #[test]
    fn files_named_on_another_host_are_left_out() {
        let here = std::env::temp_dir().join("a");
        assert!(here.is_absolute());
        assert_eq!(absolute(vec!["host/a".into(), here.clone()]), [here]);
    }

    /// Chỉ đổi lỗi; KHÔNG tạo `arboard::Clipboard` (test không chạm clipboard thật).
    #[test]
    fn arboard_errors_map_to_clipboard_errors() {
        assert_eq!(
            map_error(arboard::Error::ContentNotAvailable),
            ClipboardError::NotText
        );
        assert_eq!(
            map_error(arboard::Error::ConversionFailure),
            ClipboardError::NotText
        );
        assert_eq!(
            map_error(arboard::Error::ClipboardNotSupported),
            ClipboardError::Unavailable
        );
        assert!(matches!(
            map_error(arboard::Error::ClipboardOccupied),
            ClipboardError::Os(_)
        ));
        assert_eq!(
            map_error(arboard::Error::Unknown {
                description: "mã 5".into()
            }),
            ClipboardError::Os("Unknown error while interacting with the clipboard: mã 5".into())
        );
    }
}
