//! Đọc khung gzip (RFC 1952) của tài liệu SVG trong font; phần nén do [`crate::zlib`] giải.

use crate::zlib::{Codes, Inflater};

/// Nội dung của tệp gzip `data`. `None`: hỏng, cụt, hoặc dài hơn `limit` byte. CRC-32 ở đuôi không được so: một font có
/// tổng kiểm sai vẫn vẽ được như trước.
pub(super) fn gunzip(data: &[u8], limit: usize) -> Option<Vec<u8>> {
    let [0x1f, 0x8b, 8, flags, ..] = *data else {
        return None;
    };
    let mut at = 10;
    if flags & 4 != 0 {
        let extra = data.get(at..at + 2)?;
        at += 2 + usize::from(u16::from_le_bytes([extra[0], extra[1]]));
    }
    // Tên tệp, rồi ghi chú: chuỗi kết thúc bằng byte 0.
    for flag in [8, 16] {
        if flags & flag != 0 {
            at += data.get(at..)?.iter().position(|b| *b == 0)? + 1;
        }
    }
    if flags & 2 != 0 {
        at += 2;
    }
    let mut inflater = Inflater::new(std::iter::once(data.get(at..)?), Codes::AllowIncomplete);
    // Chưa biết độ dài: đoán, rồi gấp đôi tới `limit`, thêm một byte vì chỉ khi còn chỗ mới biết luồng đã hết.
    let most = limit.saturating_add(1);
    let mut out = vec![0; data.len().saturating_mul(4).min(most)];
    let mut filled = 0;
    loop {
        filled = inflater.inflate(&mut out, filled).ok()?;
        if inflater.is_done() {
            break;
        }
        if out.len() > limit {
            return None;
        }
        out.resize(out.len().saturating_mul(2).min(most), 0);
    }
    out.truncate(filled);
    // Đuôi: CRC-32, rồi độ dài nội dung.
    let [_, _, _, _, len @ ..] = inflater.trailer::<8>().ok()?;
    (usize::try_from(u32::from_le_bytes(len)) == Ok(filled)).then_some(out)
}
