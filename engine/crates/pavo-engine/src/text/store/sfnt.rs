//! Đọc thông tin của các mặt font trong một tệp `.ttf`, `.otf`, `.ttc` hay `.otc`: tên, độ đậm, kiểu, độ giãn, đơn cách.
//!
//! Chỉ đọc thư mục bảng và ba bảng `name`, `OS/2`, `post`, không đọc cả tệp. Tệp không tin cậy: số mặt font, số tên, độ dài
//! tên và tổng số byte đọc đều có trần.

use std::io::{Read, Seek, SeekFrom};
use std::ops::Range;

use crate::text::FontStyle;
use crate::text::color::{u16_at, u32_at};

/// Số mặt font tối đa của một tệp; các mặt font sau bị bỏ.
pub(super) const MAX_FACES: usize = 1024;
/// Số tên họ tối đa của một mặt font.
pub(super) const MAX_NAMES: usize = 128;
/// Độ dài tối đa (byte trong tệp) của một tên; tên dài hơn coi như không có.
pub(super) const MAX_NAME: usize = 1024;
/// Tổng byte tên giữ lại cho một tệp; mặt font làm vượt trần bị bỏ.
pub(super) const MAX_FILE_NAMES: usize = 1 << 20;
/// Tổng byte đọc từ một tệp, không kể [`HEAD`] byte đầu.
const MAX_READ: usize = 64 << 20;
/// Bảng `name` dùng không quá chừng này: 65535 bản ghi, rồi hai khoảng dời 16 bit và một độ dài 16 bit.
const MAX_NAME_TABLE: usize = 1 << 20;
/// Số byte đầu tệp đọc một lần; đủ cho thư mục bảng của tệp một font.
const HEAD: usize = 1024;

const FAMILY: u16 = 1;
const POST_SCRIPT_NAME: u16 = 6;
const TYPOGRAPHIC_FAMILY: u16 = 16;

/// Ký tự của bảng mã MacRoman từ 0x80.
const MAC_ROMAN: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

/// Thông tin một mặt font, đọc từ chính tệp.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::text) struct FaceInfo {
    /// Số thứ tự trong tệp nhiều font.
    pub(in crate::text) index: u32,
    /// Các tên họ, tên tiếng Anh (Mỹ) trước nếu có; không rỗng.
    pub(in crate::text) families: Vec<String>,
    pub(in crate::text) post_script_name: String,
    pub(in crate::text) weight: u16,
    pub(in crate::text) style: FontStyle,
    /// Độ giãn, từ 1 (hẹp nhất) tới 9.
    pub(in crate::text) width: u16,
    pub(in crate::text) monospaced: bool,
    /// Có bảng glyph màu.
    pub(in crate::text) colour: bool,
}

/// Tệp đang quét.
struct Input<R> {
    source: R,
    len: usize,
    head: Vec<u8>,
    /// Số byte còn được đọc.
    left: usize,
}

impl<R: Read + Seek> Input<R> {
    fn new(mut source: R) -> Option<Self> {
        let len = usize::try_from(source.seek(SeekFrom::End(0)).ok()?).ok()?;
        let mut input = Self {
            source,
            len,
            head: Vec::new(),
            left: MAX_READ,
        };
        input.head = input.read(0, len.min(HEAD))?;
        Some(input)
    }

    /// `None` khi khoảng này không nằm trọn trong tệp, hoặc đã đọc quá nhiều.
    fn read(&mut self, at: usize, len: usize) -> Option<Vec<u8>> {
        let end = at.checked_add(len)?;
        if let Some(bytes) = self.head.get(at..end) {
            return Some(bytes.to_vec());
        }
        if end > self.len {
            return None;
        }
        self.left = self.left.checked_sub(len)?;
        self.source.seek(SeekFrom::Start(at as u64)).ok()?;
        let mut bytes = vec![0; len];
        self.source.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    /// Chỗ bắt đầu của từng mặt font; `None` bên trong khi chỗ đó không hợp lệ.
    fn face_offsets(&mut self) -> Option<Vec<Option<usize>>> {
        let magic = self.read(0, 4)?;
        if is_sfnt(&magic) {
            return Some(vec![Some(0)]);
        }
        if magic != *b"ttcf" {
            return None;
        }
        let count = u32_at(&self.read(8, 4)?, 0)?;
        let start = count.checked_mul(4)?.checked_add(12)?;
        if start > self.len {
            return None;
        }
        let kept = count.min(MAX_FACES);
        let offsets = self.read(12, 4 * kept)?;
        let offset = |i| u32_at(&offsets, 4 * i).filter(|offset| *offset >= start);
        Some((0..kept).map(offset).collect())
    }

    fn face(&mut self, offset: usize, index: u32) -> Option<FaceInfo> {
        let header = self.read(offset, 12)?;
        if !is_sfnt(&header) {
            return None;
        }
        let count = usize::from(u16_at(&header, 4)?);
        let directory = self.read(offset.checked_add(12)?, 16 * count)?;
        // Nét chỉ có ở dạng `hvgl` riêng của Apple: `cmap` nói có chữ, nhưng engine không vẽ được chữ nào.
        let has = |tag: &[u8]| {
            let (tables, _) = directory.as_chunks::<16>();
            tables.iter().any(|table| table.starts_with(tag))
        };
        if has(b"hvgl") && ![b"glyf", b"CFF ", b"CFF2"].iter().any(|tag| has(*tag)) {
            return None;
        }
        let colour = [b"CBDT", b"COLR", b"SVG ", b"sbix"];
        let colour = colour.iter().any(|tag| has(*tag));
        let (name, _) = self.table(&directory, b"name", MAX_NAME_TABLE)?;
        let (families, post_script_name) = names(&name)?;
        let os2 = self.table(&directory, b"OS/2", 100);
        let (mut style, weight, width) = os2
            .and_then(|(table, len)| style_weight_width(&table, len))
            .unwrap_or((FontStyle::Normal, 400, 5));
        let post = self.table(&directory, b"post", 16);
        // Bảng quá ngắn được coi như có số khác 0.
        let not_zero = |range: Range<usize>| {
            let zero = |(table, _): &(Vec<u8>, usize)| table.get(range) == Some(&[0; 4][..]);
            post.as_ref().is_some_and(|post| !zero(post))
        };
        let (slanted, monospaced) = (not_zero(4..8), not_zero(12..16));
        if style == FontStyle::Normal && slanted {
            style = FontStyle::Italic;
        }
        Some(FaceInfo {
            index,
            families,
            post_script_name,
            weight,
            style,
            width,
            monospaced,
            colour,
        })
    }

    /// Tối đa `most` byte đầu của bảng `tag`, và độ dài thật của nó.
    ///
    /// Tìm nhị phân đúng như `ttf-parser`, để thư mục bảng không được sắp cũng cho cùng kết quả.
    fn table(&mut self, directory: &[u8], tag: &[u8; 4], most: usize) -> Option<(Vec<u8>, usize)> {
        let tag_at = |i: usize| directory.get(16 * i..16 * i + 4);
        let (mut base, mut size) = (0, directory.len() / 16);
        while size > 1 {
            let half = size / 2;
            if tag_at(base + half)? <= &tag[..] {
                base += half;
            }
            size -= half;
        }
        if tag_at(base)? != tag {
            return None;
        }
        let (offset, len) = (
            u32_at(directory, 16 * base + 8)?,
            u32_at(directory, 16 * base + 12)?,
        );
        if offset.checked_add(len)? > self.len {
            return None;
        }
        Some((self.read(offset, len.min(most))?, len))
    }
}

fn is_sfnt(header: &[u8]) -> bool {
    matches!(header.get(..4), Some(b"\0\x01\0\0" | b"true" | b"OTTO"))
}

/// Các mặt font dùng được của tệp `source`. Mặt font hỏng, không có tên họ, không có tên PostScript hay chỉ có nét ở dạng mà
/// engine không đọc được bị bỏ.
pub(super) fn read_faces(source: impl Read + Seek) -> Vec<FaceInfo> {
    let Some(mut input) = Input::new(source) else {
        return Vec::new();
    };
    let mut names_left = MAX_FILE_NAMES;
    let offsets = input.face_offsets().unwrap_or_default();
    (0..)
        .zip(offsets)
        .filter_map(|(index, offset)| {
            let face = input.face(offset?, index)?;
            let names = face.families.iter().chain([&face.post_script_name]);
            names_left = names_left.checked_sub(names.map(String::len).sum())?;
            Some(face)
        })
        .collect()
}

/// Tệp một font chỉ gồm các bảng `tags` của mặt font thứ `index`, chép nguyên. `tags` phải sắp theo tên; bảng không có thì bỏ
/// qua.
pub(super) fn extract(source: impl Read + Seek, index: u32, tags: &[&[u8; 4]]) -> Option<Vec<u8>> {
    let mut input = Input::new(source)?;
    let offset = (*input.face_offsets()?.get(index as usize)?)?;
    let header = input.read(offset, 12)?;
    let count = usize::from(u16_at(&header, 4)?);
    let directory = input.read(offset.checked_add(12)?, 16 * count)?;
    let tables: Vec<_> = tags
        .iter()
        .filter_map(|tag| Some((*tag, input.table(&directory, tag, usize::MAX)?.0)))
        .collect();
    let mut out = header.get(..4)?.to_vec();
    out.extend((tables.len() as u16).to_be_bytes());
    out.extend([0; 6]);
    let mut at = 12 + 16 * tables.len();
    for (tag, table) in &tables {
        out.extend(*tag);
        for field in [0, at, table.len()] {
            out.extend(u32::try_from(field).ok()?.to_be_bytes());
        }
        at += table.len();
    }
    out.extend(tables.iter().flat_map(|(_, table)| table));
    Some(out)
}

fn style_weight_width(table: &[u8], len: usize) -> Option<(FontStyle, u16, u16)> {
    let version = u16_at(table, 0)?;
    let least = match version {
        0 => 78,
        1 => 86,
        2..=4 => 96,
        5 => 100,
        _ => return None,
    };
    if len < least {
        return None;
    }
    let selection = u16_at(table, 62)?;
    let style = if selection & 1 != 0 {
        FontStyle::Italic
    } else if version >= 4 && selection & (1 << 9) != 0 {
        FontStyle::Oblique
    } else {
        FontStyle::Normal
    };
    let width = u16_at(table, 6).filter(|width| (1..=9).contains(width));
    Some((style, u16_at(table, 4)?, width.unwrap_or(5)))
}

/// Một bản ghi của bảng `name`.
#[derive(Clone, Copy)]
struct Name<'a> {
    platform: u16,
    encoding: u16,
    language: u16,
    id: u16,
    bytes: &'a [u8],
}

impl Name<'_> {
    fn is_unicode(&self) -> bool {
        self.platform == 0 || (self.platform == 3 && self.encoding <= 1)
    }

    fn is_mac_roman(&self) -> bool {
        self.platform == 1 && self.encoding == 0
    }

    fn is_english(&self) -> bool {
        match self.platform {
            1 => self.encoding == 0 && self.language == 0,
            3 => self.language == 0x0409,
            _ => false,
        }
    }

    /// `None` với bảng mã khác, UTF-16 hỏng, hay tên dài quá [`MAX_NAME`].
    fn decode(&self) -> Option<String> {
        if self.bytes.len() > MAX_NAME {
            return None;
        }
        if self.is_unicode() {
            let (units, _) = self.bytes.as_chunks();
            let units: Vec<u16> = units.iter().copied().map(u16::from_be_bytes).collect();
            return String::from_utf16(&units).ok();
        }
        self.is_mac_roman()
            .then(|| self.bytes.iter().map(|&byte| mac_roman(byte)).collect())
    }
}

fn mac_roman(byte: u8) -> char {
    match byte {
        0x11 => '⌘',
        0x12 => '⇧',
        0x13 => '⌥',
        0x14 => '⌃',
        0..0x80 => char::from(byte),
        _ => {
            (MAC_ROMAN.chars().nth(usize::from(byte) - 0x80)).unwrap_or(char::REPLACEMENT_CHARACTER)
        }
    }
}

/// Các bản ghi của bảng `name`, tới bản ghi hỏng đầu tiên.
fn records(table: &[u8]) -> Option<impl Iterator<Item = Name<'_>> + Clone> {
    let count = usize::from(u16_at(table, 2)?);
    let storage = usize::from(u16_at(table, 4)?);
    let first = match u16_at(table, 0)? {
        0 => 6,
        // Các thẻ ngôn ngữ đứng trước bản ghi.
        1 => 8 + usize::from(u16_at(table, 6)?.checked_mul(4)?),
        _ => return None,
    };
    let end = first + 12 * count;
    let records = table.get(first..end)?;
    let storage = table.get(storage.max(end)..)?;
    Some(records.as_chunks::<12>().0.iter().map_while(move |record| {
        let field = |i: usize| u16_at(record, 2 * i);
        let start = usize::from(field(5)?);
        let bytes = storage.get(start..start + usize::from(field(4)?))?;
        let platform = field(0).filter(|platform| *platform <= 4)?;
        Some(Name {
            platform,
            encoding: field(1)?,
            language: field(2)?,
            id: field(3)?,
            bytes,
        })
    }))
}

/// Các tên họ (tên tiếng Anh trước) và tên PostScript.
fn names(table: &[u8]) -> Option<(Vec<String>, String)> {
    let records = records(table)?;
    let families = |id: u16| {
        let named = records.clone().filter(move |name| name.id == id);
        let decoded = |name: Name<'_>| Some((name.decode()?, name.is_english()));
        let unicode = named.clone().filter(Name::is_unicode);
        let mut families: Vec<_> = unicode.filter_map(decoded).take(MAX_NAMES).collect();
        if !families.iter().any(|(_, english)| *english) {
            families.extend(named.filter(Name::is_mac_roman).find_map(decoded));
        }
        families
    };
    let mut families = match families(TYPOGRAPHIC_FAMILY) {
        none if none.is_empty() => families(FAMILY),
        found => found,
    };
    if let Some(english) = families.iter().position(|(_, english)| *english) {
        families.swap(0, english);
    }
    if families.is_empty() {
        return None;
    }
    let mut readable = records.filter(|name| name.is_unicode() || name.is_mac_roman());
    let post_script_name = readable
        .find(|name| name.id == POST_SCRIPT_NAME)?
        .decode()?;
    let families = families.into_iter().map(|(name, _)| name).collect();
    Some((families, post_script_name))
}
