//! Phần của tệp font mà một mặt font, rồi từng glyph, cần tới. Font chữ Hán hay emoji nặng hàng chục MiB, gần hết là nét và
//! ảnh của các glyph không bao giờ được vẽ.
//!
//! Mở một mặt font thì đọc mọi bảng của nó trừ thân của các bảng lớn ([`Parts::of`]): `glyf`, `gvar`, nét của `CFF ` có mã
//! CID, `CBDT`, `sbix`, `SVG `. Vẽ một glyph thì đọc thêm đúng phần của glyph đó ([`Parts::load_glyph`]). Hai loại font phải đọc trọn
//! bảng nét: font mà bộ hinting tự động xử lý, vì nó lấy mẫu từ các glyph khác và bộ chặn đi qua mọi glyph; và font biến
//! thiên không có `HVAR`, vì bề rộng của glyph phải tính từ nét.

use std::collections::HashSet;
use std::ops::Range;

use skrifa::FontRef;
use skrifa::raw::TableProvider;
use skrifa::raw::tables::postscript::dict::{self, Entry};

use super::color::{colr_v1_has_glyph, table, table_range, u16_at, u32_at};
use super::glyph::GlyphKey;
use super::store::FontBytes;
use super::{colr, nesting, strikes};

/// Các bảng không được đọc trọn khi mở mặt font. `EBDT` không có ai đọc.
const LARGE: [&[u8; 4]; 7] = [
    b"glyf", b"gvar", b"CFF ", b"CBDT", b"EBDT", b"sbix", b"SVG ",
];
/// Số glyph nhiều nhất mà một glyph kéo theo; hơn thì đọc trọn bảng nét.
const MAX_PARTS: usize = 4096;
/// Số thành phần nhiều nhất được xem, kể cả lặp lại; hơn thì cũng đọc trọn. Nhiều glyph có thể cùng trỏ vào một danh sách dài.
/// `nesting.rs` từ chối vẽ glyph cần ít hơn thế nhiều.
const MAX_LISTED: usize = 1 << 16;

/// Chỗ của các bảng lớn của một mặt font.
#[derive(Default)]
pub(super) struct Parts {
    offset: usize,
    /// Bảng `loca` và `glyf`.
    glyf: Option<[Range<usize>; 2]>,
    /// `loca` có vị trí 32 bit.
    long: bool,
    /// Bảng `gvar`.
    gvar: Option<Range<usize>>,
    /// `CFF ` có mã CID.
    cff: Option<Charstrings>,
    svg: Option<Range<usize>>,
    /// Nét của mọi glyph phải có trước khi vẽ glyph đầu tiên.
    hinted_from_outlines: bool,
}

/// Chỉ mục của các charstring trong `CFF `.
struct Charstrings {
    /// Chỗ của các vị trí, mỗi vị trí `size` byte.
    offsets: Range<usize>,
    size: usize,
    /// Byte ngay trước nét đầu tiên: vị trí trong chỉ mục tính từ đây.
    base: usize,
}

/// Số `size` byte ở `at`.
fn number(data: &[u8], at: usize, size: usize) -> Option<usize> {
    let bytes = data.get(at..at.checked_add(size)?)?;
    Some(
        bytes
            .iter()
            .fold(0, |value, byte| (value << 8) | usize::from(*byte)),
    )
}

fn range(start: usize, length: usize) -> Range<usize> {
    start..start.saturating_add(length)
}

/// Chỗ của thư mục bảng của mặt font `index`.
pub(super) fn directory_offset(data: &[u8], index: u32) -> Option<usize> {
    if data.starts_with(b"ttcf") {
        return u32_at(data, 12 + 4 * index as usize);
    }
    Some(0)
}

impl Parts {
    /// Đọc những gì cần để mở mặt font `index` và dàn chữ với nó. `None` khi tệp không đọc được.
    pub(super) fn of(bytes: &FontBytes, index: u32) -> Option<Self> {
        let all_here = bytes.is_whole();
        if !bytes.load([0..12, range(12 + 4 * index as usize, 4)]) {
            return None;
        }
        let offset = directory_offset(&bytes.bytes(), index)?;
        if all_here {
            return Some(Self {
                offset,
                ..Self::default()
            });
        }
        let directory = offset.checked_add(12)?;
        let loaded = bytes.load([range(offset, 12)]);
        let count = usize::from(u16_at(&bytes.bytes(), offset + 4)?);
        if !(loaded && bytes.load([range(directory, 16 * count)])) {
            return None;
        }
        let small: Vec<_> = {
            let data = bytes.bytes();
            let records = (0..count).filter_map(|i| {
                let record = data.get(directory + 16 * i..)?.first_chunk::<16>()?;
                let large = LARGE.iter().any(|tag| record.starts_with(*tag));
                let table = range(u32_at(record, 8)?, u32_at(record, 12)?);
                (!large).then_some(table)
            });
            records.collect()
        };
        if !bytes.load(small) {
            return None;
        }
        let find = |tag| table_range(&bytes.bytes(), offset, tag);
        let mut parts = Self {
            offset,
            glyf: find(b"loca").zip(find(b"glyf")).map(<[_; 2]>::from),
            long: table(&bytes.bytes(), offset, b"head").and_then(|head| u16_at(head, 50))
                == Some(1),
            gvar: find(b"gvar"),
            cff: None,
            svg: find(b"SVG "),
            hinted_from_outlines: false,
        };
        if let Some(gvar) = &parts.gvar
            && !load_gvar_index(bytes, gvar)
        {
            return None;
        }
        if let Some(cff) = find(b"CFF ") {
            parts.cff = load_cff(bytes, &cff)?;
        }
        let maxp = table(&bytes.bytes(), offset, b"maxp").and_then(|maxp| u16_at(maxp, 4));
        if let Some(sbix) = find(b"sbix")
            && !load_sbix_index(bytes, &sbix, maxp.unwrap_or(0).into())
        {
            return None;
        }
        if let Some(svg) = &parts.svg
            && !load_svg_index(bytes, svg)
        {
            return None;
        }
        let needs_outlines = {
            let data = bytes.bytes();
            let font = FontRef::from_index(&data, index).ok()?;
            parts.hinted_from_outlines = nesting::hinted_automatically(&font);
            parts.gvar.is_some() && font.hvar().is_err()
        };
        (!needs_outlines || parts.load_outlines(bytes)).then_some(parts)
    }

    pub(super) fn offset(&self) -> usize {
        self.offset
    }

    /// Đọc nét của mọi glyph.
    pub(super) fn load_outlines(&self, bytes: &FontBytes) -> bool {
        let glyf = self.glyf.iter().flatten().cloned();
        bytes.load(glyf.chain(self.gvar.clone()))
    }

    /// Đọc mọi thứ cần để vẽ glyph `key`. `false` khi tệp không đọc được nữa.
    pub(super) fn load_glyph(&self, bytes: &FontBytes, key: &GlyphKey) -> bool {
        if bytes.is_whole() {
            return true;
        }
        let px = f32::from_bits(key.font_size_bits);
        self.load_image(bytes, key.glyph_id, px)
            && self.load_drawing(bytes, key.glyph_id)
            && self.load_outline(bytes, key.glyph_id)
    }

    fn load_image(&self, bytes: &FontBytes, glyph: u16, px: f32) -> bool {
        // Một ảnh của `sbix` có thể chỉ tới ảnh của glyph khác: đầu ảnh phải có trước khi tìm.
        for _ in 0..2 {
            let heads = strikes::heads(&bytes.bytes(), self.offset, glyph);
            if !bytes.load(heads) {
                return false;
            }
        }
        let found = strikes::find(&bytes.bytes(), self.offset, glyph, px);
        bytes.load(found.map(|found| found.bytes))
    }

    /// Tài liệu SVG.
    fn load_drawing(&self, bytes: &FontBytes, glyph: u16) -> bool {
        let Some(svg) = &self.svg else {
            return true;
        };
        let document = {
            let data = bytes.bytes();
            let svg = &data[svg.clone()];
            super::color::svg_document_range(svg, glyph)
        };
        // Mục bị cắt cụt cho một khoảng ở ngoài mọi bảng.
        let at = |place: usize| svg.start.saturating_add(place);
        bytes.load(document.map(|d| at(d.start)..at(d.end)))
    }

    fn load_outline(&self, bytes: &FontBytes, glyph: u16) -> bool {
        if self.hinted_from_outlines && self.glyf.is_some() {
            return self.load_outlines(bytes);
        }
        let mut seen = HashSet::from([glyph]);
        {
            let data = bytes.bytes();
            let layers = nesting::color_layers(&data, self.offset, glyph);
            seen.extend(
                layers
                    .into_iter()
                    .flatten()
                    .map_while(|layer| Some(layer?.0)),
            );
            if table(&data, self.offset, b"COLR").is_some_and(|t| colr_v1_has_glyph(t, glyph)) {
                seen.extend(colr::clip_glyphs(&data, self.offset, glyph));
            }
        }
        let mut level: Vec<u16> = seen.iter().copied().collect();
        let mut listed = 0;
        while !level.is_empty() || listed > MAX_LISTED {
            if seen.len() > MAX_PARTS || listed > MAX_LISTED {
                let cff = (self.cff.iter()).map(|cff| cff.base..cff.end(&bytes.bytes()));
                let cff: Vec<_> = cff.collect();
                return bytes.load(cff) && self.load_outlines(bytes);
            }
            let ranges: Vec<_> = {
                let data = bytes.bytes();
                let places = level
                    .iter()
                    .flat_map(|glyph| self.outline_places(&data, *glyph));
                places.collect()
            };
            if !bytes.load(ranges) {
                return false;
            }
            let data = bytes.bytes();
            let mut below = Vec::new();
            for glyph in level {
                let Some(range) = self.glyph_range(&data, glyph) else {
                    continue;
                };
                let parts = components(&data[range], (MAX_LISTED + 1).saturating_sub(listed));
                listed += parts.len();
                below.extend(parts.into_iter().filter(|glyph| seen.insert(*glyph)));
            }
            level = below;
        }
        true
    }

    /// Nét và biến thiên của riêng `glyph`.
    fn outline_places(
        &self,
        data: &[u8],
        glyph: u16,
    ) -> impl Iterator<Item = Range<usize>> + use<> {
        let deltas = self.gvar.as_ref().and_then(|gvar| {
            let table = data.get(gvar.clone())?;
            let long = u16_at(table, 14)? & 1 != 0;
            let array = gvar.start.checked_add(u32_at(table, 16)?)?;
            let at = |i: usize| match long {
                true => u32_at(table, 20 + 4 * i),
                false => Some(2 * usize::from(u16_at(table, 20 + 2 * i)?)),
            };
            let glyph = usize::from(glyph);
            Some(array.checked_add(at(glyph)?)?..array.checked_add(at(glyph + 1)?)?)
        });
        let charstring = self
            .cff
            .as_ref()
            .and_then(|cff| cff.range(data, glyph.into()));
        [self.glyph_range(data, glyph), deltas, charstring]
            .into_iter()
            .flatten()
    }

    /// Chỗ của `glyph` trong `glyf`, nằm trong tệp.
    fn glyph_range(&self, data: &[u8], glyph: u16) -> Option<Range<usize>> {
        let [loca, glyf] = self.glyf.as_ref()?;
        let loca = data.get(loca.clone())?;
        let at = |i: usize| match self.long {
            true => u32_at(loca, 4 * i),
            false => Some(2 * usize::from(u16_at(loca, 2 * i)?)),
        };
        let glyph = usize::from(glyph);
        let start = glyf.start.checked_add(at(glyph)?)?;
        let end = glyf.start.checked_add(at(glyph + 1)?)?.min(data.len());
        (start <= end).then_some(start..end)
    }
}

impl Charstrings {
    fn at(&self, data: &[u8], index: usize) -> Option<usize> {
        let at = self.offsets.start + index * self.size;
        if at >= self.offsets.end {
            return None;
        }
        self.base.checked_add(number(data, at, self.size)?)
    }

    fn range(&self, data: &[u8], index: usize) -> Option<Range<usize>> {
        Some(self.at(data, index)?..self.at(data, index + 1)?)
    }

    fn end(&self, data: &[u8]) -> usize {
        number(data, self.offsets.end - self.size, self.size)
            .map_or(0, |end| self.base.saturating_add(end))
    }
}

/// Các glyph mà glyph ghép `glyph` (dữ liệu trong `glyf`) gọi tới, nhiều nhất `most`.
fn components(glyph: &[u8], most: usize) -> Vec<u16> {
    let mut out = Vec::new();
    if u16_at(glyph, 0).is_none_or(|contours| contours < 0x8000) {
        return out;
    }
    let mut at = 10;
    while let Some((flags, part)) = u16_at(glyph, at).zip(u16_at(glyph, at + 2)) {
        if out.len() >= most {
            break;
        }
        out.push(part);
        at += 4 + if flags & 1 != 0 { 4 } else { 2 };
        at += match flags {
            _ if flags & 0x08 != 0 => 2,
            _ if flags & 0x40 != 0 => 4,
            _ if flags & 0x80 != 0 => 8,
            _ => 0,
        };
        if flags & 0x20 == 0 {
            break;
        }
    }
    out
}

/// Đọc đầu bảng, các vị trí và các điểm dùng chung của `gvar`, tức là mọi thứ trước dữ liệu của glyph.
fn load_gvar_index(bytes: &FontBytes, gvar: &Range<usize>) -> bool {
    if !bytes.load([range(gvar.start, 20)]) {
        return false;
    }
    let ranges = {
        let data = bytes.bytes();
        let table = &data[gvar.clone()];
        let field = |at| u16_at(table, at).map_or(0, usize::from);
        let size = if field(14) & 1 != 0 { 4 } else { 2 };
        let shared = gvar.start.saturating_add(u32_at(table, 8).unwrap_or(0));
        [
            range(gvar.start + 20, (field(12) + 1) * size),
            // Tích này vượt 32 bit được.
            range(shared, (2 * field(4)).saturating_mul(field(6))),
        ]
    };
    bytes.load(ranges)
}

/// Đọc các vị trí của mọi bộ ảnh trong `sbix` của font có `glyphs` glyph.
fn load_sbix_index(bytes: &FontBytes, sbix: &Range<usize>, glyphs: usize) -> bool {
    if !bytes.load([range(sbix.start, 8 + 4 * strikes::MAX_STRIKES)]) {
        return false;
    }
    let ranges: Vec<_> = {
        let data = bytes.bytes();
        let table = &data[sbix.clone()];
        let count = u32_at(table, 4).unwrap_or(0).min(strikes::MAX_STRIKES);
        let places = (0..count).filter_map(|i| u32_at(table, 8 + 4 * i));
        places
            .map(|at| range(sbix.start.saturating_add(at), 8 + 4 * glyphs))
            .collect()
    };
    bytes.load(ranges)
}

/// Đọc danh sách tài liệu của `SVG `.
fn load_svg_index(bytes: &FontBytes, svg: &Range<usize>) -> bool {
    if !bytes.load([range(svg.start, 10)]) {
        return false;
    }
    let list = u32_at(&bytes.bytes()[svg.clone()], 2).unwrap_or(0);
    let list = svg.start.saturating_add(list);
    if !bytes.load([range(list, 2)]) {
        return false;
    }
    let count = u16_at(&bytes.bytes(), list).map_or(0, usize::from);
    bytes.load([range(list, 2 + 12 * count)])
}

/// Đọc `CFF `: trừ các charstring khi font có mã CID, không thì cả bảng. Chỉ font có mã CID mới lớn, và ở đó không charstring nào
/// gọi glyph khác. `None` khi tệp không đọc được, `Some(None)` khi đã đọc cả bảng.
fn load_cff(bytes: &FontBytes, cff: &Range<usize>) -> Option<Option<Charstrings>> {
    /// Đầu bảng, tên font và Top DICT của mọi font thật nằm gọn trong phần này.
    const HEAD: usize = 64 << 10;
    let head = range(cff.start, HEAD.min(cff.len()));
    if !bytes.load([head.clone()]) {
        return None;
    }
    let charstrings = {
        let data = bytes.bytes();
        cid_charstrings(&data[head]).filter(|at| *at < cff.len())
    };
    let found = charstrings.and_then(|at| {
        let at = cff.start + at;
        bytes.load([range(at, 3)]).then_some(())?;
        let (count, size) = {
            let data = bytes.bytes();
            (
                usize::from(u16_at(&data, at)?),
                usize::from(*data.get(at + 2)?),
            )
        };
        let offsets = range(at + 3, (count + 1) * size);
        let fits = count > 0 && (1..=4).contains(&size) && offsets.end <= cff.end;
        (fits && bytes.load([offsets.clone()])).then(|| Charstrings {
            base: offsets.end - 1,
            offsets,
            size,
        })
    });
    let rest = match &found {
        Some(found) => {
            let end = found.end(&bytes.bytes()).clamp(found.offsets.end, cff.end);
            [cff.start..found.offsets.end, end..cff.end]
        }
        None => [cff.clone(), 0..0],
    };
    bytes.load(rest).then_some(found)
}

/// Chỗ của chỉ mục charstring, từ đầu `CFF `, khi Top DICT có toán tử `ROS`.
fn cid_charstrings(cff: &[u8]) -> Option<usize> {
    // Phần tử đầu tiên và chỗ kết thúc của chỉ mục ở `at`.
    let index = |at: usize| {
        let count = usize::from(u16_at(cff, at)?);
        if count == 0 {
            return Some((0..0, at + 2));
        }
        let size = usize::from(*cff.get(at + 2)?);
        let base = at + 2 + (count + 1) * size;
        let offset = |i: usize| base.checked_add(number(cff, at + 3 + i * size, size)?);
        Some((offset(0)?..offset(1)?, offset(count)?))
    };
    let (_, names_end) = index(usize::from(*cff.get(2)?))?;
    let (top, _) = index(names_end)?;
    let (mut place, mut cid) = (None, false);
    for entry in dict::entries(cff.get(top)?, None) {
        match entry.ok()? {
            Entry::CharstringsOffset(at) => place = Some(at),
            Entry::Ros { .. } => cid = true,
            _ => {}
        }
    }
    place.filter(|_| cid)
}

#[cfg(test)]
mod tests;
