//! Clipboard văn bản, danh sách tệp (qua `arboard`) và ảnh (ADR 0026: Windows qua `clipboard-win`, macOS qua `NSPasteboard`, Linux ở `clipboard_linux`) của hệ điều hành (ADR 0016 QĐ-9, phương án A). Chỉ đường cửa sổ dùng;
//! quy tắc (cử chỉ, focus, giới hạn byte, chuẩn hoá kết quả) nằm ở `runtime::clipboard`, ở đây chỉ gọi OS và
//! đổi lỗi.
//!
//! `arboard` không có nền `wasm32` (ADR 0018 mục 1.1), Android hay iOS (trên iOS nó biên dịch nhầm sang
//! đường X11): trên ba đích này dùng stub `UnavailableClipboard`, luôn trả `ClipboardError::Unavailable`. Trên
//! `wasm32` app hiện không tới được stub: `platform::run` trả `Error::EventLoop` trước khi dựng backend.
//! Clipboard bất đồng bộ của trình duyệt là việc của scheduler web (ADR 0018 QĐ-10).

use std::path::PathBuf;

use crate::graphics::image::DecodeLimits;
use crate::runtime::clipboard::{ClipboardBackend, ClipboardError, ImageJob};

/// Backend clipboard của đường cửa sổ trên nền đang biên dịch.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
pub(crate) type SystemClipboard = ArboardBackend;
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

/// Giữ MỘT `arboard::Clipboard` suốt vòng đời cửa sổ, tạo lười ở lần dùng đầu: trên X11 nội dung đã ghi
/// mất khi đối tượng bị huỷ. Tạo lỗi thì thử lại ở lần dùng sau.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
#[derive(Default)]
pub(crate) struct ArboardBackend {
    clipboard: Option<arboard::Clipboard>,
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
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

#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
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

    /// Không qua `arboard`: nó giải mã trọn ảnh trước khi engine kiểm được cỡ, và kéo thêm bốn crate (ADR 0026).
    #[cfg(windows)]
    fn get_image(&mut self, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        windows_image::read(limits)
    }

    /// Trả ngay: cả việc đọc nằm trong `ImageJob` (ADR 0026 QĐ-5), nên `NoImage` và `Unavailable` cũng tới sau.
    #[cfg(target_os = "linux")]
    fn get_image(&mut self, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        Ok(super::clipboard_linux::image_job(limits))
    }

    #[cfg(target_os = "macos")]
    fn get_image(&mut self, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        mac_image::read(limits)
    }

    /// Các Unix khác: chưa làm.
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    fn get_image(&mut self, _limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        Err(ClipboardError::Unavailable)
    }
}

/// Ảnh trên clipboard của Windows. Mọi hàm của `clipboard-win` dùng ở đây đều an toàn.
#[cfg(windows)]
mod windows_image {
    use clipboard_win::formats::CF_DIBV5;
    use clipboard_win::{Clipboard, raw, register_format, size};

    use super::super::clipboard_image::{Format, Formats, image_job};
    use super::{ClipboardError, DecodeLimits, ImageJob};

    /// Số lần thử mở lại, cách nhau 5 ms, khi tiến trình khác đang giữ clipboard.
    const ATTEMPTS: usize = 10;

    pub(super) fn read(limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        // Giữ mở suốt lúc hỏi cỡ và chép, nên không ai đổi được nội dung ở giữa.
        let _open = Clipboard::new_attempts(ATTEMPTS)
            .map_err(|error| ClipboardError::Os(error.to_string()))?;
        image_job(&Open, limits)
    }

    struct Open;

    fn code(format: Format) -> Option<u32> {
        match format {
            Format::Png => register_format("PNG").map(|code| code.get()),
            Format::DibV5 => Some(CF_DIBV5),
        }
    }

    impl Formats for Open {
        fn size(&self, format: Format) -> Option<usize> {
            size(code(format)?).map(|len| len.get())
        }

        fn read(&self, format: Format, out: &mut Vec<u8>) -> Result<(), String> {
            let code = code(format).ok_or("the format is not registered")?;
            raw::get_vec(code, out)
                .map(drop)
                .map_err(|error| error.to_string())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::graphics::image::DecodedImage;
        use crate::platform::dib::tests::dib;

        fn png(pixel: [u8; 4]) -> Vec<u8> {
            let mut out = Vec::new();
            let mut encoder = png::Encoder::new(&mut out, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&pixel).unwrap();
            writer.finish().unwrap();
            out
        }

        fn pasted() -> Result<DecodedImage, ClipboardError> {
            read(DecodeLimits::default())?()
        }

        /// Ghi đè clipboard của người đang dùng máy, nên chỉ chạy khi được gọi tên (`docs/CHECK-DESKTOP.md`).
        #[test]
        #[ignore = "replaces the content of the real clipboard"]
        fn real_clipboard_image() {
            let write = |format, data: &[u8], clear: bool| {
                let _open = Clipboard::new_attempts(ATTEMPTS).unwrap();
                let code = code(format).unwrap();
                if clear {
                    raw::set(code, data).unwrap();
                } else {
                    raw::set_without_clear(code, data).unwrap();
                }
            };
            write(
                Format::DibV5,
                &dib((1, 1), 24, 0, [0; 4], &[3, 2, 1, 0]),
                true,
            );
            assert_eq!(pasted().unwrap().rgba(), [1, 2, 3, 255]);
            write(Format::Png, &png([9, 8, 7, 6]), false);
            assert_eq!(pasted().unwrap().rgba(), [9, 8, 7, 6]);
            clipboard_win::set_clipboard_string("chữ").unwrap();
            assert_eq!(pasted().err(), Some(ClipboardError::NoImage));
        }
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

/// Bỏ đường dẫn tương đối: trên Linux `arboard` đổi `file://máy/tệp` thành `máy/tệp`, mở ra là nhầm tệp trong thư mục hiện tại.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn absolute(mut files: Vec<PathBuf>) -> Vec<PathBuf> {
    files.retain(|file| file.is_absolute());
    files
}

/// Như `map_error`, khi hỏi danh sách tệp.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn map_files_error(error: arboard::Error) -> ClipboardError {
    match map_error(error) {
        ClipboardError::NotText => ClipboardError::NoFiles,
        other => other,
    }
}

/// Đổi lỗi của `arboard` sang `ClipboardError`. Thông điệp của `arboard` chỉ mô tả lỗi, không chứa nội
/// dung clipboard.
#[cfg(not(any(target_arch = "wasm32", target_os = "android", target_os = "ios")))]
fn map_error(error: arboard::Error) -> ClipboardError {
    match error {
        // Rỗng hoặc không có định dạng văn bản; hoặc không đổi được sang UTF-8.
        arboard::Error::ContentNotAvailable | arboard::Error::ConversionFailure => {
            ClipboardError::NotText
        }
        arboard::Error::ClipboardNotSupported => ClipboardError::Unavailable,
        // Gồm `ClipboardOccupied` (tiến trình khác đang giữ; arboard đã tự thử lại trên Windows) và
        // `Unknown`; `arboard::Error` là `#[non_exhaustive]`.
        other => ClipboardError::Os(other.to_string()),
    }
}

// Test của `map_error`: `arboard` và `map_error` chỉ dùng ngoài `wasm32`, Android và iOS.
#[cfg(all(
    test,
    not(any(target_arch = "wasm32", target_os = "android", target_os = "ios"))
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
