//! Đọc bảng của font, và nhận biết glyph màu COLR v1 (vẽ bằng `colr.rs`) và SVG (vẽ bằng `svg.rs`). Glyph nền của chúng là một
//! hình đơn sắc sai hoặc rỗng, nên phải hỏi hai bảng đó trước khi dùng nét của glyph. COLR v0, CBDT và sbix: xem `draw.rs`.

use std::ops::Range;

pub(super) fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(
        data.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

pub(super) fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    let bytes: [u8; 4] = data.get(at..at.checked_add(4)?)?.try_into().ok()?;
    usize::try_from(u32::from_be_bytes(bytes)).ok()
}

/// Dữ liệu bảng `tag` của một mặt font trong `data` (sfnt bắt đầu tại `offset`; TTC thì `offset` là của
/// mặt đó). `None` nếu không có hoặc bảng thư mục hỏng.
pub(super) fn table<'a>(data: &'a [u8], offset: usize, tag: &[u8; 4]) -> Option<&'a [u8]> {
    data.get(table_range(data, offset, tag)?)
}

/// Chỗ của bảng `tag` trong `data`; như [`table`].
pub(super) fn table_range(data: &[u8], offset: usize, tag: &[u8; 4]) -> Option<Range<usize>> {
    let count = usize::from(u16_at(data, offset.checked_add(4)?)?);
    for i in 0..count {
        let record = offset.checked_add(12)?.checked_add(i.checked_mul(16)?)?;
        if data.get(record..record.checked_add(4)?)? == tag {
            let start = u32_at(data, record.checked_add(8)?)?;
            let len = u32_at(data, record.checked_add(12)?)?;
            let range = start..start.checked_add(len)?;
            return (range.end <= data.len()).then_some(range);
        }
    }
    None
}

/// `glyph` có bản vẽ COLR v1 (nằm trong `BaseGlyphList`) không. Bảng v0 hoặc hỏng thì `false`.
pub(super) fn colr_v1_has_glyph(colr: &[u8], glyph: u16) -> bool {
    colr_v1_lookup(colr, glyph).unwrap_or(false)
}

fn colr_v1_lookup(colr: &[u8], glyph: u16) -> Option<bool> {
    if u16_at(colr, 0)? < 1 {
        return Some(false);
    }
    let list = u32_at(colr, 14)?;
    if list == 0 {
        return Some(false);
    }
    let count = u32_at(colr, list)?;
    // Mỗi bản ghi: glyphID (u16) + paintOffset (u32); đã sắp theo glyphID.
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let id = u16_at(colr, list.checked_add(4)?.checked_add(mid.checked_mul(6)?)?)?;
        match id.cmp(&glyph) {
            std::cmp::Ordering::Equal => return Some(true),
            std::cmp::Ordering::Less => lo = mid + 1,
            std::cmp::Ordering::Greater => hi = mid,
        }
    }
    Some(false)
}

/// Tài liệu SVG (có thể nén gzip) chứa `glyph` trong bảng `SVG `. `None` khi glyph không có tài liệu hay danh sách hỏng;
/// rỗng khi bản ghi của glyph chỉ ra ngoài bảng: glyph vẫn là glyph SVG, chỉ là không vẽ được.
pub(super) fn svg_document(svg: &[u8], glyph: u16) -> Option<&[u8]> {
    Some(svg.get(svg_document_range(svg, glyph)?).unwrap_or_default())
}

/// Chỗ của tài liệu đó trong bảng, có thể ở ngoài bảng. `None` như [`svg_document`].
pub(super) fn svg_document_range(svg: &[u8], glyph: u16) -> Option<Range<usize>> {
    let list = u32_at(svg, 2)?;
    let count = usize::from(u16_at(svg, list)?);
    for i in 0..count {
        // Mỗi bản ghi: startGlyphID, endGlyphID (u16), svgDocOffset, svgDocLength (u32).
        let at = list.checked_add(2)?.checked_add(i.checked_mul(12)?)?;
        if (u16_at(svg, at)?..=u16_at(svg, at + 2)?).contains(&glyph) {
            let place = || {
                let start = list.checked_add(u32_at(svg, at + 4)?)?;
                Some(start..start.checked_add(u32_at(svg, at + 8)?)?)
            };
            return Some(place().unwrap_or(svg.len()..usize::MAX));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn be16(v: u16) -> [u8; 2] {
        v.to_be_bytes()
    }

    #[test]
    fn colr_v1_base_glyph_list_is_searched_and_bounds_checked() {
        // Bảng tối thiểu: v1, danh sách tại 34, hai glyph (3 và 9).
        let mut t = vec![0u8; 34];
        t[1] = 1;
        t[14..18].copy_from_slice(&34u32.to_be_bytes());
        t.extend(2u32.to_be_bytes());
        for g in [3u16, 9] {
            t.extend(be16(g));
            t.extend(0u32.to_be_bytes());
        }
        assert!(colr_v1_has_glyph(&t, 3) && colr_v1_has_glyph(&t, 9));
        assert!(!colr_v1_has_glyph(&t, 4));
        // Cắt cụt giữa danh sách, hoặc rỗng/v0: không panic, không có glyph.
        assert!(!colr_v1_has_glyph(&t[..40], 9));
        assert!(!colr_v1_has_glyph(&[], 3));
        let mut v0 = t.clone();
        v0[1] = 0;
        assert!(!colr_v1_has_glyph(&v0, 3));
    }

    #[test]
    fn svg_document_ranges_are_searched_and_bounds_checked() {
        let mut t = vec![0u8; 2];
        t.extend(10u32.to_be_bytes()); // danh sách tại 10 -> offset 6..10 đệm
        t.extend([0u8; 4]);
        t.extend(be16(2)); // hai bản ghi
        // Danh sách dài 26 byte; tài liệu của glyph 8 chỉ ra ngoài bảng.
        for (a, b, offset, len) in [(1u16, 3u16, 26u32, 3u32), (8, 8, 27, 9)] {
            t.extend(be16(a));
            t.extend(be16(b));
            t.extend(offset.to_be_bytes());
            t.extend(len.to_be_bytes());
        }
        t.extend(b"svg");
        assert_eq!(svg_document(&t, 2), Some(&b"svg"[..]));
        assert_eq!(svg_document(&t, 8), Some(&[][..]));
        assert_eq!(svg_document(&t, 5), None);
        assert_eq!(svg_document(&t[..14], 8), None);
        assert_eq!(svg_document(&[], 1), None);
    }
}
