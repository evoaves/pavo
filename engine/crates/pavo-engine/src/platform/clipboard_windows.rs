//! Clipboard của Windows: văn bản, danh sách tệp và ảnh (ADR 0030). Ở đây là phần an toàn: đổi định dạng, kiểm cỡ, thử mở lại, đổi lỗi.
//! Nó chạy trên [`Open`], nên test được trên mọi hệ. Lời gọi Win32 nằm hết ở `win32`.

use std::io;
use std::path::PathBuf;
#[cfg(windows)]
use std::time::Duration;

use super::clipboard_image::{Format, Formats, image_job};
use crate::graphics::image::DecodeLimits;
use crate::runtime::clipboard::{ClipboardError, ImageJob, check_text_len};

#[cfg(test)]
mod tests;

/// Loại dữ liệu engine đọc hay ghi; mọi loại đều là một khối nhớ toàn cục.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Data {
    /// `CF_UNICODETEXT`: UTF-16, kết thúc bằng số 0.
    Text,
    /// `CF_HDROP`: danh sách tệp, hỏi qua [`Open::files`].
    #[cfg(windows)]
    Files,
    /// Định dạng đăng ký tên `PNG`.
    Png,
    /// `CF_DIBV5`; Windows tự dựng nó từ `CF_DIB` và `CF_BITMAP`.
    DibV5,
}

/// Hỏi danh sách tệp như `DragQueryFileW`: [`ALL`] cho số tệp; ô trống cho độ dài của tên, không tính số 0 ở cuối; ô khác được ghi tên
/// và số 0, trả số đơn vị đã ghi không tính số 0. Trả 0 là lỗi.
pub(super) type Ask<'a> = &'a dyn Fn(u32, &mut [u16]) -> u32;

/// Chỉ số có nghĩa "bao nhiêu tệp".
pub(super) const ALL: u32 = u32::MAX;

/// Clipboard đang mở.
pub(super) trait Open {
    /// Đưa `read` xem dữ liệu tại chỗ, không chép. Khối nhớ có thể dài hơn dữ liệu.
    fn bytes<R>(&self, data: Data, read: impl FnOnce(&[u8]) -> R) -> io::Result<R>;
    /// Đưa `read` cách hỏi danh sách tệp.
    fn files<R>(&self, read: impl FnOnce(Ask<'_>) -> R) -> io::Result<R>;
    /// Thay cả clipboard bằng `len` byte mà `fill` ghi. Không đủ bộ nhớ thì nội dung cũ còn nguyên.
    fn replace(&mut self, data: Data, len: usize, fill: impl FnOnce(&mut [u8])) -> io::Result<()>;
}

/// Gọi `open`, rồi thử lại tối đa `times` lần, `pause` trước mỗi lần thử lại.
fn retry<T>(
    times: usize,
    mut open: impl FnMut() -> io::Result<T>,
    mut pause: impl FnMut(),
) -> io::Result<T> {
    for _ in 0..times {
        if let Ok(opened) = open() {
            return Ok(opened);
        }
        pause();
    }
    open()
}

/// Không mở được clipboard để đọc hay ghi văn bản và tệp.
fn occupied(_: io::Error) -> ClipboardError {
    ClipboardError::Os(
        "The native clipboard is not accessible due to being held by another party.".into(),
    )
}

fn os(error: io::Error) -> ClipboardError {
    ClipboardError::Os(error.to_string())
}

/// Các chữ của `data` tới số 0 đầu tiên. Nửa cặp surrogate thành U+FFFD, như `WideCharToMultiByte`.
fn characters(data: &[u8]) -> impl Iterator<Item = char> {
    let units = data
        .as_chunks()
        .0
        .iter()
        .map(|unit| u16::from_ne_bytes(*unit))
        .take_while(|unit| *unit != 0);
    char::decode_utf16(units).map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
}

/// Đếm độ dài UTF-8 tại chỗ, nên văn bản quá trần bị từ chối trước khi cấp phát.
fn text(clipboard: &impl Open) -> Result<String, ClipboardError> {
    let decode = |data: &[u8]| {
        let len = characters(data).map(char::len_utf8).sum();
        check_text_len(len)?;
        let mut text = String::new();
        text.try_reserve_exact(len)
            .map_err(|_| ClipboardError::Os(format!("cannot allocate {len} bytes")))?;
        text.extend(characters(data));
        Ok(text)
    };
    // Lỗi của Windows ở đây nghĩa là không có văn bản, như trước khi engine tự đọc.
    clipboard
        .bytes(Data::Text, decode)
        .unwrap_or(Err(ClipboardError::NotText))
}

fn set_text(clipboard: &mut impl Open, text: &str) -> Result<(), ClipboardError> {
    let units = || text.encode_utf16().chain([0]);
    let fill = |out: &mut [u8]| {
        for (slot, unit) in out.as_chunks_mut().0.iter_mut().zip(units()) {
            *slot = unit.to_ne_bytes();
        }
    };
    clipboard
        .replace(Data::Text, units().count() * 2, fill)
        .map_err(os)
}

/// Các tệp có đường dẫn tuyệt đối. Một tên không đọc được thì coi như không có danh sách.
fn files(clipboard: &impl Open) -> Result<Vec<PathBuf>, ClipboardError> {
    let list = clipboard.files(|ask| {
        let mut files = Vec::new();
        let mut name = Vec::new();
        for file in 0..ask(ALL, &mut []) {
            let len = ask(file, &mut []) as usize;
            let room = len.checked_add(1).filter(|_| len > 0)?;
            name.clear();
            name.try_reserve(room).ok()?;
            name.resize(room, 0);
            let written = ask(file, &mut name) as usize;
            let path = path(name.get(..written).filter(|name| !name.is_empty())?);
            if path.is_absolute() {
                files.push(path);
            }
        }
        Some(files)
    });
    list.ok().flatten().ok_or(ClipboardError::NoFiles)
}

#[cfg(windows)]
fn path(name: &[u16]) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(name).into()
}

/// Chỉ cho test của phần an toàn.
#[cfg(not(windows))]
fn path(name: &[u16]) -> PathBuf {
    String::from_utf16_lossy(name).into()
}

/// Danh sách trong khối `CF_HDROP` kết thúc bên trong khối. Header là `DROPFILES`: chỗ bắt đầu của tên đầu tiên ở byte 0, cờ UTF-16 ở
/// byte 16. Mỗi tên có số 0 ở cuối, và một tên rỗng kết thúc danh sách.
///
/// Windows không hứa `DragQueryFileW` dừng ở cuối khối, mà khối do ứng dụng khác ghi: danh sách không kết thúc thì không được hỏi.
fn is_whole_list(data: &[u8]) -> bool {
    let field = |at: usize| {
        let bytes = data.get(at..at + 4)?;
        Some(u32::from_ne_bytes(bytes.try_into().ok()?))
    };
    let (Some(start), Some(wide)) = (field(0), field(16)) else {
        return false;
    };
    let Some(names) = data.get(start as usize..) else {
        return false;
    };
    if wide == 0 {
        has_empty_name(names.iter().map(|byte| *byte == 0))
    } else {
        has_empty_name(names.as_chunks().0.iter().map(|unit| *unit == [0, 0]))
    }
}

/// `zeros` cho biết từng đơn vị có phải số 0 không.
fn has_empty_name(zeros: impl Iterator<Item = bool>) -> bool {
    let mut name_is_empty = true;
    for zero in zeros {
        if zero && name_is_empty {
            return true;
        }
        name_is_empty = zero;
    }
    false
}

/// Giữ clipboard mở suốt lúc hỏi cỡ và chép, nên không ai đổi được nội dung ở giữa.
fn image(clipboard: &impl Open, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
    image_job(&Pictures(clipboard), limits)
}

struct Pictures<'a, C>(&'a C);

fn kind(format: Format) -> Data {
    match format {
        Format::Png => Data::Png,
        Format::DibV5 => Data::DibV5,
    }
}

impl<C: Open> Formats for Pictures<'_, C> {
    fn size(&self, format: Format) -> Option<usize> {
        let size = self.0.bytes(kind(format), <[u8]>::len).ok()?;
        (size > 0).then_some(size)
    }

    fn read(&self, format: Format, out: &mut Vec<u8>) -> Result<(), String> {
        self.0
            .bytes(kind(format), |data| out.extend_from_slice(data))
            .map_err(|error| error.to_string())
    }
}

#[cfg(windows)]
pub(crate) use backend::WindowsClipboard;

#[cfg(windows)]
#[allow(unsafe_code)]
mod win32;

/// Nối phần an toàn với clipboard thật.
#[cfg(windows)]
mod backend {
    use super::*;
    use crate::runtime::clipboard::ClipboardBackend;

    /// Số lần thử mở lại khi chương trình khác đang giữ clipboard: văn bản và tệp, rồi ảnh.
    const RETRIES: usize = 5;
    const IMAGE_RETRIES: usize = 10;
    const PAUSE: Duration = Duration::from_millis(5);

    pub(super) fn open(times: usize) -> io::Result<win32::Clipboard> {
        retry(times, win32::Clipboard::open, || std::thread::sleep(PAUSE))
    }

    /// Clipboard của đường cửa sổ. Mỗi lời gọi mở rồi đóng ngay: cả hệ thống chỉ có một bên được mở nó. Nội dung đã chép do Windows
    /// giữ, nên còn lại sau khi cửa sổ đóng.
    #[derive(Default)]
    pub(crate) struct WindowsClipboard;

    impl ClipboardBackend for WindowsClipboard {
        /// Trần 16 MiB (`MAX_CLIPBOARD_TEXT_BYTES`) áp trước khi cấp phát.
        fn get_text(&mut self) -> Result<String, ClipboardError> {
            text(&open(RETRIES).map_err(occupied)?)
        }

        fn set_text(&mut self, text: String) -> Result<(), ClipboardError> {
            set_text(&mut open(RETRIES).map_err(occupied)?, &text)
        }

        fn get_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
            files(&open(RETRIES).map_err(occupied)?)
        }

        fn get_image(&mut self, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
            image(&open(IMAGE_RETRIES).map_err(os)?, limits)
        }
    }
}
