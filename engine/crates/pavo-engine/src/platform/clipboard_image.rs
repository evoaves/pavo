//! Chọn và chép ảnh trên clipboard của Windows ("PNG" trước, rồi `CF_DIBV5`) và macOS (chỉ PNG). Phần gọi hệ điều hành nằm sau [`Formats`], nên thứ
//! tự, giới hạn và lỗi được test trên mọi nền.

use super::dib::decode_dib_v5;
use crate::error::Error;
use crate::graphics::image::{DecodeLimits, decode_png};
use crate::runtime::clipboard::{ClipboardError, ImageJob};

/// Định dạng ảnh đọc được.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    /// Định dạng đăng ký tên "PNG": một tệp PNG, giữ được alpha.
    Png,
    /// `CF_DIBV5`: Windows tự dựng nó từ `CF_DIB` và `CF_BITMAP`.
    DibV5,
}

/// Clipboard đang mở.
pub(super) trait Formats {
    /// Số byte của `format`, không chép gì; `None` nếu clipboard không có nó.
    fn size(&self, format: Format) -> Option<usize>;
    /// Chép `format` vào cuối `out`; lỗi là thông điệp của hệ điều hành.
    fn read(&self, format: Format, out: &mut Vec<u8>) -> Result<(), String>;
}

/// Phần cộng thêm vào giới hạn byte của ảnh khi so với cỡ dữ liệu: header, và phần Windows làm tròn cỡ khối nhớ.
const HEADERS: u64 = 64 << 10;

/// Chép ảnh trên `clipboard` và trả việc giải mã nó, để chạy ở luồng khác.
pub(super) fn image_job(
    clipboard: &impl Formats,
    limits: DecodeLimits,
) -> Result<ImageJob, ClipboardError> {
    if let Some(png) = copy(clipboard, Format::Png, &limits)? {
        return Ok(Box::new(move || {
            decode_png(&png, &limits).map_err(ClipboardError::Image)
        }));
    }
    if let Some(dib) = copy(clipboard, Format::DibV5, &limits)? {
        return Ok(Box::new(move || {
            decode_dib_v5(&dib, &limits).map_err(ClipboardError::Image)
        }));
    }
    Err(ClipboardError::NoImage)
}

/// Chép `format`, sau khi đã biết cỡ của nó vừa `limits`; `None` nếu clipboard không có nó.
fn copy(
    clipboard: &impl Formats,
    format: Format,
    limits: &DecodeLimits,
) -> Result<Option<Vec<u8>>, ClipboardError> {
    let Some(len) = clipboard.size(format) else {
        return Ok(None);
    };
    let refused = |why| ClipboardError::Image(Error::Budget(format!("{len} bytes: {why}")));
    if len as u64 > limits.max_decoded_bytes.saturating_add(HEADERS) {
        return Err(refused("above the limit for a pasted image"));
    }
    let mut data = Vec::new();
    // Bên đọc nối vào `data`, mà thiếu chỗ thì hết bộ nhớ là abort: dành trước ở đây để đó là lỗi trả về.
    data.try_reserve_exact(len)
        .map_err(|_| refused("cannot allocate"))?;
    clipboard
        .read(format, &mut data)
        .map_err(ClipboardError::Os)?;
    Ok(Some(data))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::super::dib::tests::dib;
    use super::*;

    /// Clipboard giả ghi lại các lần chép.
    #[derive(Default)]
    struct Fake {
        png: Option<Vec<u8>>,
        dib: Option<Vec<u8>>,
        /// Cỡ nói với engine thay cho cỡ thật.
        claims: Option<usize>,
        broken: bool,
        reads: RefCell<Vec<Format>>,
    }

    impl Fake {
        fn data(&self, format: Format) -> Option<&Vec<u8>> {
            match format {
                Format::Png => self.png.as_ref(),
                Format::DibV5 => self.dib.as_ref(),
            }
        }
    }

    impl Formats for Fake {
        fn size(&self, format: Format) -> Option<usize> {
            let len = self.data(format)?.len();
            Some(self.claims.unwrap_or(len))
        }

        fn read(&self, format: Format, out: &mut Vec<u8>) -> Result<(), String> {
            self.reads.borrow_mut().push(format);
            if self.broken {
                return Err("mã 5".into());
            }
            out.extend_from_slice(self.data(format).expect("đã hỏi cỡ"));
            Ok(())
        }
    }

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

    fn bitmap() -> Vec<u8> {
        dib((1, 1), 24, 0, [0; 4], &[3, 2, 1, 0])
    }

    fn paste(clipboard: &Fake) -> Result<Vec<u8>, ClipboardError> {
        let image = image_job(clipboard, DecodeLimits::default())?()?;
        Ok(image.rgba().to_vec())
    }

    #[test]
    fn png_comes_before_the_bitmap() {
        let both = Fake {
            // Windows làm tròn cỡ khối nhớ: sau `IEND` có byte thừa.
            png: Some([png([9, 8, 7, 6]), vec![0; 12]].concat()),
            dib: Some(bitmap()),
            ..Fake::default()
        };
        assert_eq!(paste(&both), Ok(vec![9, 8, 7, 6]));
        assert_eq!(*both.reads.borrow(), [Format::Png]);
    }

    #[test]
    fn without_png_the_bitmap_is_used() {
        let only = Fake {
            dib: Some(bitmap()),
            ..Fake::default()
        };
        assert_eq!(paste(&only), Ok(vec![1, 2, 3, 255]));
        assert_eq!(*only.reads.borrow(), [Format::DibV5]);
    }

    #[test]
    fn no_image_format_is_no_image() {
        assert_eq!(paste(&Fake::default()), Err(ClipboardError::NoImage));
    }

    #[test]
    fn data_over_the_limit_is_refused_without_being_copied() {
        for claims in [(256 << 20) + (64 << 10) + 1, usize::MAX] {
            let huge = Fake {
                png: Some(png([0; 4])),
                claims: Some(claims),
                ..Fake::default()
            };
            assert!(matches!(
                paste(&huge),
                Err(ClipboardError::Image(Error::Budget(_)))
            ));
            assert_eq!(*huge.reads.borrow(), []);
        }
    }

    #[test]
    fn a_damaged_image_is_an_image_error() {
        let damaged = Fake {
            png: Some(vec![1; 40]),
            ..Fake::default()
        };
        assert!(matches!(
            paste(&damaged),
            Err(ClipboardError::Image(Error::Image(_)))
        ));
        let damaged = Fake {
            dib: Some(vec![1; 40]),
            ..Fake::default()
        };
        assert!(matches!(
            paste(&damaged),
            Err(ClipboardError::Image(Error::Image(_)))
        ));
    }

    #[test]
    fn a_failed_copy_is_an_os_error() {
        let broken = Fake {
            png: Some(png([0; 4])),
            broken: true,
            ..Fake::default()
        };
        assert_eq!(paste(&broken), Err(ClipboardError::Os("mã 5".into())));
    }
}
