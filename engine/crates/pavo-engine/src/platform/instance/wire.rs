//! Thông điệp giữa hai tiến trình: phần đầu 9 byte (tên giao thức, phiên bản, độ dài), rồi thư mục và các tham số, mỗi thứ là
//! độ dài kèm byte. Số viết kiểu little-endian. Hai bản đang nói chuyện có thể dựng từ hai phiên bản engine, nên định dạng này
//! không được đổi mà không tăng [`VERSION`].

use std::ffi::{OsStr, OsString};

use super::Launch;
use super::active::system::{from_bytes, to_bytes};

const NAME: [u8; 4] = *b"pavo";
const VERSION: u8 = 1;

/// Phần thân dài nhất.
pub(super) const MAX_BODY: usize = 1 << 20;
/// Số byte của phần đầu.
pub(super) const HEADER: usize = 9;
/// Câu trả lời duy nhất: ứng dụng đã lấy lần mở này.
pub(super) const TAKEN: u8 = 6;

/// Thông điệp của `launch`; `None` nếu thân dài quá [`MAX_BODY`].
pub(super) fn encode(launch: &Launch) -> Option<Vec<u8>> {
    let mut message = vec![0; HEADER];
    push(&mut message, launch.directory.as_os_str())?;
    for argument in &launch.arguments {
        push(&mut message, argument)?;
    }
    let length = u32::try_from(message.len() - HEADER).ok()?;
    message[..4].copy_from_slice(&NAME);
    message[4] = VERSION;
    message[5..HEADER].copy_from_slice(&length.to_le_bytes());
    Some(message)
}

fn push(message: &mut Vec<u8>, text: &OsStr) -> Option<()> {
    let bytes = to_bytes(text);
    if message.len() - HEADER + 4 + bytes.len() > MAX_BODY {
        return None;
    }
    message.extend(u32::try_from(bytes.len()).ok()?.to_le_bytes());
    message.extend(bytes);
    Some(())
}

/// Độ dài phần thân mà phần đầu báo; `None` nếu không phải giao thức này hoặc dài quá.
pub(super) fn body_length(header: [u8; HEADER]) -> Option<usize> {
    let [a, b, c, d, version, length @ ..] = header;
    let length = usize::try_from(u32::from_le_bytes(length)).ok()?;
    ([a, b, c, d] == NAME && version == VERSION && length <= MAX_BODY).then_some(length)
}

/// Đọc phần thân; `None` nếu nó không đúng định dạng.
pub(super) fn decode(mut body: &[u8]) -> Option<Launch> {
    let directory = pop(&mut body)?.into();
    let mut arguments = Vec::new();
    while !body.is_empty() {
        arguments.push(pop(&mut body)?);
    }
    Some(Launch {
        arguments,
        directory,
    })
}

fn pop(body: &mut &[u8]) -> Option<OsString> {
    let (length, rest) = body.split_first_chunk()?;
    let length = usize::try_from(u32::from_le_bytes(*length)).ok()?;
    let (text, rest) = rest.split_at_checked(length)?;
    *body = rest;
    from_bytes(text)
}
