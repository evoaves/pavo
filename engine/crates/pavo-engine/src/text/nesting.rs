//! Chặn glyph bắt `skrifa` làm quá nhiều việc TRƯỚC khi lấy nét: glyph ghép lồng nhau và chương trình con CFF lồng nhau.
//!
//! `skrifa` chỉ chặn độ sâu (32), và chỉ kiểm số điểm sau khi đã đi HẾT cây ghép, nên
//! một font hơn một kilobyte có thể bắt nó đi 2^32 lượt mà không dừng giữa chừng được. Bộ đi ở đây đếm trước và bỏ cuộc ở
//! [`MAX_STEPS`]. Nó đi mọi nhánh, kể cả sau chỗ hỏng, nên số lượt chỉ có thể bằng hoặc nhiều hơn của `skrifa`.
//!
//! Các đường tới glyph ghép: glyph được vẽ, các lớp COLR v0 của nó, và các glyph mẫu mà bộ hinting tự động của
//! `skrifa` tự chọn để đo hệ chữ (glyph được vẽ có thể lành mà glyph mẫu thì không). Glyph của bảng VARC (bản nháp của
//! chuẩn) bị từ chối hết, dù nét gốc là `glyf` hay CFF.
//!
//! Nét CFF và CFF2 không có glyph ghép mà có chương trình con gọi nhau; bộ đếm của chúng ở [`cff`].

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak};

use skrifa::raw::tables::glyf::{Glyf, Glyph};
use skrifa::raw::tables::gvar::Gvar;
use skrifa::raw::tables::layout::CoverageTable;
use skrifa::raw::tables::loca::Loca;
use skrifa::raw::{ReadError, TableProvider};
use skrifa::{FontRef, GlyphId, Tag};

use self::cff::{Cff, Reader};
use super::TextSystem;
use super::color::{u16_at, u32_at};
use super::face::FaceId;
use super::fonts::OpenFace;
use super::glyph::{GlyphFlags, GlyphKey};
use super::store::FontBytes;

mod cff;

/// Trần số bước cho một glyph được vẽ (mọi lớp màu cộng lại). Font thật cần ít hơn nhiều: trong 220 mặt font đo ngày
/// 2026-12-25, nhiều nhất là 307 bước.
pub(super) const MAX_STEPS: u32 = 4096;
/// Trần tổng số điểm (và số đường viền) của một glyph được vẽ. `skrifa` từ chối quá số này, nhưng sau khi đã xin bộ đệm.
const MAX_POINTS: usize = u16::MAX as usize;
/// Trần số bước cho mọi nét của một emoji COLR v1 cộng lại; từng nét vẫn theo [`MAX_STEPS`]. Cao hơn chữ thường vì cây
/// paint được cắt theo hàng nghìn nét.
const MAX_PAINT_STEPS: u32 = 1 << 16;
/// Trần tổng số điểm cho mọi nét của một emoji COLR v1; từng nét vẫn theo [`MAX_POINTS`].
const MAX_PAINT_POINTS: usize = 1 << 19;
/// Trần phần công charstring CFF cho mọi nét của một emoji COLR v1; từng nét vẫn theo [`MAX_CHARSTRING`].
const MAX_PAINT_CHARSTRING: usize = 1 << 22;
/// Độ sâu mà `skrifa` còn nhận.
const MAX_DEPTH: usize = 32;
/// Giá của một glyph có mã hinting: `skrifa` cho mỗi chương trình chạy tới một triệu lệnh.
const PROGRAM_STEPS: usize = 32;
/// Mỗi bước trả cho ngần này byte `gvar`.
const BYTES_PER_STEP: usize = 64;
/// Mỗi bước trả cho ngần này trục và điểm mà các bộ delta của `gvar` đọc: số byte không chặn được, vì bộ dài 4 byte vẫn đọc
/// mọi trục (đỉnh vùng dùng chung) và nội suy mọi điểm. Trong 6 mặt font biến thiên của Windows đo ngày 2026-12-30, nhiều
/// nhất là 1 bước cho một glyph.
const VARIATION_PER_STEP: usize = 1024;
/// Trần số bước khi xét cả font cho hinting tự động.
const MAX_FONT_STEPS: u32 = 1 << 22;
/// Trần phần công charstring CFF của một glyph được vẽ, và của việc dựng hinting cho mọi Font DICT. Đơn vị là một lệnh
/// hay một số của charstring, hay một byte DICT.
const MAX_CHARSTRING: usize = 1 << 20;
/// Số glyph bị từ chối được nhớ; đầy thì bỏ hết và xét lại khi gặp.
const MAX_REFUSED: usize = 4096;

/// Đã hết phần công: glyph phải bị từ chối.
#[derive(Debug, PartialEq)]
pub(super) struct Refused;

/// Phần công còn lại. Dùng chung một `Work` cho mọi nét của một glyph được vẽ.
pub(super) struct Work {
    steps: u32,
    points: usize,
    charstring: usize,
    /// Giá của một chương trình hinting; 0 khi nét được lấy không hinting.
    program: usize,
    /// Bản `read-fonts` sẽ đọc nét CFF.
    reader: Reader,
}

impl Work {
    pub(super) fn new() -> Self {
        Self {
            steps: MAX_STEPS,
            points: MAX_POINTS,
            charstring: MAX_CHARSTRING,
            program: PROGRAM_STEPS,
            reader: reader(),
        }
    }

    fn step(&mut self, count: usize) -> Result<(), Refused> {
        let count = u32::try_from(count).map_err(|_| Refused)?;
        self.steps = self.steps.checked_sub(count).ok_or(Refused)?;
        Ok(())
    }

    fn points(&mut self, count: usize) -> Result<(), Refused> {
        self.points = self.points.checked_sub(count).ok_or(Refused)?;
        Ok(())
    }

    /// Trừ phần công của charstring CFF.
    fn charge(&mut self, count: usize) -> Result<(), Refused> {
        self.charstring = self.charstring.checked_sub(count).ok_or(Refused)?;
        Ok(())
    }
}

/// Phần công còn lại của một emoji COLR v1. Nét của nó được lấy không hinting, mỗi lần cắt một nét.
pub(super) struct PaintWork {
    steps: u32,
    points: usize,
    charstring: usize,
}

impl PaintWork {
    pub(super) fn new() -> Self {
        Self {
            steps: MAX_PAINT_STEPS,
            points: MAX_PAINT_POINTS,
            charstring: MAX_PAINT_CHARSTRING,
        }
    }

    /// Trừ phần công của việc lấy nét glyph `id`; lỗi khi nét đó vượt trần của một nét, hoặc cả emoji hết phần.
    pub(super) fn spend(&mut self, outlines: &Outlines<'_>, id: GlyphId) -> Result<(), Refused> {
        let left = |reader| {
            let mut work = Work {
                program: 0,
                reader,
                ..Work::new()
            };
            outlines.spend(id, &mut work).map(|()| work)
        };
        let mut outline = left(Reader::V37)?;
        // Nét CFF phải vừa trần theo cả hai bản `read-fonts`, và tính theo bản tốn hơn.
        if !outlines.cff.is_empty() {
            let other = left(Reader::V41)?;
            outline.points = outline.points.min(other.points);
            outline.charstring = outline.charstring.min(other.charstring);
        }
        let take = |left: usize, used: usize| left.checked_sub(used).ok_or(Refused);
        let steps = MAX_STEPS - outline.steps;
        self.steps = self.steps.checked_sub(steps).ok_or(Refused)?;
        self.points = take(self.points, MAX_POINTS - outline.points)?;
        self.charstring = take(self.charstring, MAX_CHARSTRING - outline.charstring)?;
        Ok(())
    }

    /// `(bước, điểm)` đã dùng.
    #[cfg(test)]
    pub(super) fn used(&self) -> (u32, usize) {
        (MAX_PAINT_STEPS - self.steps, MAX_PAINT_POINTS - self.points)
    }
}

/// Các bảng nét của một mặt font.
pub(super) struct Outlines<'a> {
    /// `None` khi nét gốc không phải `glyf`.
    glyf: Option<(Loca<'a>, Glyf<'a>)>,
    gvar: Option<Gvar<'a>>,
    /// Glyph của bảng VARC; `Err` khi bảng không đọc được ở đây.
    varc: Option<Result<CoverageTable<'a>, ReadError>>,
    /// Bảng CFF2 và CFF nào có trong font; `None` khi bảng không đọc được ở đây. Xét cả hai: `skrifa` dùng bảng sau khi
    /// bảng trước hỏng. Rỗng khi có `glyf`: cả hai bản `skrifa` chọn `glyf` trước, với cùng điều kiện đọc được
    /// (`head`, `loca`), và thiếu `hmtx` thì chúng không vẽ được cả CFF.
    cff: Vec<Option<Cff<'a>>>,
}

impl<'a> Outlines<'a> {
    /// `None` khi font không có bảng nét nào: không có gì để kiểm.
    pub(super) fn new(font: &FontRef<'a>) -> Option<Self> {
        let varc = (font.data_for_tag(Tag::new(b"VARC"))).map(|_| font.varc()?.coverage());
        let glyf = font.loca(None).ok().zip(font.glyf().ok());
        let cff: Vec<_> = [(b"CFF2", true), (b"CFF ", false)]
            .into_iter()
            .filter(|_| glyf.is_none())
            .filter_map(|(tag, two)| Some((font.data_for_tag(Tag::new(tag))?, two)))
            .map(|(data, two)| Cff::new(data.as_bytes(), two))
            .collect();
        (glyf.is_some() || varc.is_some() || !cff.is_empty()).then(|| Self {
            glyf,
            gvar: font.gvar().ok(),
            varc,
            cff,
        })
    }

    /// Trừ vào `work` phần công của việc lấy nét glyph `id`; lỗi khi không đủ.
    pub(super) fn spend(&self, id: GlyphId, work: &mut Work) -> Result<(), Refused> {
        // Thành phần VARC cũng lồng nhau, mà `skrifa` 0.40 không cho đọc chúng trỏ tới glyph nào: không đếm trước được.
        let variable = match &self.varc {
            Some(Ok(glyphs)) => glyphs.get(id).is_some(),
            Some(Err(_)) => true,
            None => false,
        };
        if variable {
            return Err(Refused);
        }
        for cff in &self.cff {
            cff.as_ref().ok_or(Refused)?.spend(id, work)?;
        }
        self.glyf_glyph(id, 0, work)
    }

    fn glyf_glyph(&self, id: GlyphId, depth: usize, work: &mut Work) -> Result<(), Refused> {
        if depth > MAX_DEPTH {
            return Err(Refused);
        }
        let Some((loca, glyf)) = &self.glyf else {
            return Ok(());
        };
        work.step(1)?;
        let offset = |i: usize| loca.get_raw(i).map(|at| at as usize);
        let index = id.to_u32() as usize;
        let data = (offset(index).zip(offset(index + 1)))
            .and_then(|(start, end)| glyf.offset_data().as_bytes().get(start..end))
            .unwrap_or_default();
        // Trước khi xét glyph rỗng: `skrifa` vẫn đọc delta cho các điểm đo của nó.
        let mut tuples = 0;
        if let Some(gvar) = &self.gvar
            && let Ok(Some(deltas)) = gvar.data_for_gid(id)
        {
            work.step(deltas.len() / BYTES_PER_STEP)?;
            tuples = usize::from(u16_at(deltas.as_bytes(), 0).unwrap_or(0) & 0x0FFF);
            work.step(tuples * usize::from(gvar.axis_count()) / VARIATION_PER_STEP)?;
        }
        let Some(contours) = u16_at(data, 0) else {
            return Ok(());
        };
        // Glyph đơn đọc tay: `skrifa` 0.40 (dùng ở đây) coi glyph cụt là lỗi, bản 0.44 (bộ tô cũ dùng) thì đi tiếp.
        if contours.cast_signed() >= 0 {
            let contours = usize::from(contours);
            let last = 8 + 2 * contours;
            let points = match u16_at(data, last) {
                Some(last) if contours > 0 => usize::from(last) + 1,
                _ => 0,
            };
            work.points(points.max(contours))?;
            work.step(tuples * points / VARIATION_PER_STEP)?;
            if u16_at(data, last + 2).is_some_and(|len| len != 0) {
                work.step(work.program)?;
            }
            return Ok(());
        }
        let Ok(Some(Glyph::Composite(glyph))) = loca.get_glyf(id, glyf) else {
            return Ok(());
        };
        // `skrifa` đếm cả danh sách trước khi đi xuống.
        let (count, program) = glyph.count_and_instructions();
        work.step(count)?;
        if program.is_some_and(|code| !code.is_empty()) {
            work.step(work.program)?;
        }
        for (component, _) in glyph.component_glyphs_and_flags() {
            self.glyf_glyph(component.into(), depth + 1, work)?;
        }
        Ok(())
    }

    /// Mọi glyph của font đều trong giới hạn, nên bộ hinting tự động đo glyph mẫu nào cũng được?
    fn all_within_limits(&self) -> bool {
        // Glyph của bảng VARC đều bị từ chối, kể cả glyph nằm ngoài `loca` (nền CFF không có `loca`).
        let variable = match &self.varc {
            Some(Ok(glyphs)) => glyphs.iter().next().is_some(),
            Some(Err(_)) => true,
            None => false,
        };
        // Font có VARC thì bộ hinting tự động đo cả nét CFF; không đi hết các charstring để xét.
        if variable || (self.varc.is_some() && !self.cff.is_empty()) {
            return false;
        }
        let Some((loca, _)) = &self.glyf else {
            return true;
        };
        let mut left = MAX_FONT_STEPS;
        (0..loca.len()).all(|id| {
            let mut work = Work::new();
            work.steps = work.steps.min(left);
            let before = work.steps;
            let fits =
                u32::try_from(id).is_ok_and(|id| self.spend(GlyphId::new(id), &mut work).is_ok());
            left -= before - work.steps;
            fits
        })
    }
}

/// Glyph được vẽ với bộ hinting tự động cho font `glyf` này? Cùng điều kiện với `skrifa`: có VARC, hoặc không có mã hinting nào.
pub(super) fn hinted_automatically(font: &FontRef<'_>) -> bool {
    let has = |tag| font.data_for_tag(tag).is_some_and(|data| !data.is_empty());
    let programs = has(Tag::new(b"fpgm"))
        || has(Tag::new(b"prep"))
        || (font.maxp()).is_ok_and(|maxp| maxp.max_size_of_instructions().unwrap_or(0) != 0);
    !programs || font.data_for_tag(Tag::new(b"VARC")).is_some()
}

/// Các lớp COLR v0 của `glyph`: glyph và chỉ số màu của từng lớp, `None` khi lớp nằm ngoài tệp. Tìm nhị phân cả bảng thư mục
/// lẫn bản ghi, và không dừng ở cuối bảng COLR, như bộ tô cũ.
pub(super) fn color_layers(
    data: &[u8],
    offset: usize,
    glyph: u16,
) -> Option<impl Iterator<Item = Option<(u16, u16)>>> {
    let search = |count: usize, key: u32, read: &dyn Fn(usize) -> Option<u32>| {
        let (mut low, mut high) = (0, count);
        while low < high {
            let middle = usize::midpoint(low, high);
            match key.cmp(&read(middle)?) {
                std::cmp::Ordering::Less => high = middle,
                std::cmp::Ordering::Greater => low = middle + 1,
                std::cmp::Ordering::Equal => return Some(middle),
            }
        }
        None
    };
    let directory = data.get(offset..)?;
    let tables = usize::from(u16_at(directory, 4)?);
    let table = search(tables, u32::from_be_bytes(*b"COLR"), &|i| {
        u32::try_from(u32_at(directory, 12 + 16 * i)?).ok()
    })?;
    let colr = data.get(u32_at(directory, 12 + 16 * table + 8)?..)?;
    let records = colr.get(u32_at(colr, 4)?..)?;
    let record = search(usize::from(u16_at(colr, 2)?), u32::from(glyph), &|i| {
        u16_at(records, 6 * i).map(u32::from)
    })?;
    let first = usize::from(u16_at(records, 6 * record + 2)?);
    let count = usize::from(u16_at(records, 6 * record + 4)?);
    let layers = colr.get(u32_at(colr, 8)?..)?.get(4 * first..)?;
    let layer = move |i| Some((u16_at(layers, 4 * i)?, u16_at(layers, 4 * i + 2)?));
    Some((0..count).map(layer))
}

/// Bản `read-fonts` mà bộ tô đang dùng đọc nét CFF.
fn reader() -> Reader {
    #[cfg(any(test, feature = "legacy-text"))]
    if super::old_ink::active() {
        return Reader::V41;
    }
    Reader::V37
}

/// Điều đã biết về các mặt font đã vẽ; quên đi khi tệp của mặt font được đọc lại, vì nó có thể đã đổi.
#[derive(Default)]
pub(super) struct Nesting {
    /// Lần đọc tệp mà các điều dưới đây nói tới.
    files: HashMap<FaceId, Weak<FontBytes>>,
    /// Mặt font được dùng hinting hay không.
    hinting: HashMap<FaceId, bool>,
    /// Glyph đã bị từ chối, để cỡ chữ khác không phải đi lại.
    refused: HashSet<(FaceId, u16)>,
}

impl Nesting {
    /// Khoá để giao cho bộ tô, hoặc `None` khi glyph vượt giới hạn. Khoá chỉ khác `key` (tắt hinting) khi dựng
    /// hinting cho font có thể vượt giới hạn: bộ tự động có thể chọn đúng glyph vượt giới hạn làm mẫu, và font CFF phải
    /// đọc mọi Font DICT.
    fn admit(&mut self, font: &OpenFace, index: u32, mut key: GlyphKey) -> Option<GlyphKey> {
        let (id, file) = (key.font_id, font.file());
        let known = self.files.get(&id).map(Weak::as_ptr);
        if known != Some(Arc::as_ptr(file)) {
            self.files.insert(id, Arc::downgrade(file));
            self.hinting.remove(&id);
            self.refused.retain(|(font, _)| *font != id);
        }
        if self.refused.contains(&(key.font_id, key.glyph_id)) {
            return None;
        }
        let data = font.data();
        let Ok(face) = FontRef::from_index(&data, index) else {
            return Some(key);
        };
        let Some(outlines) = Outlines::new(&face) else {
            return Some(key);
        };
        let mut work = Work::new();
        let layers = color_layers(&data, font.offset(), key.glyph_id);
        let fits = (layers.into_iter().flatten().flatten())
            .map(|(layer, _)| layer)
            .chain([key.glyph_id])
            .all(|id| outlines.spend(id.into(), &mut work).is_ok());
        if !fits {
            if self.refused.len() >= MAX_REFUSED {
                self.refused.clear();
            }
            self.refused.insert((key.font_id, key.glyph_id));
            return None;
        }
        let hinting = *(self.hinting.entry(key.font_id)).or_insert_with(|| {
            let mut cff = outlines.cff.iter().flatten();
            (!hinted_automatically(&face) || outlines.all_within_limits())
                && cff.all(Cff::hinting_within_limits)
        });
        if !hinting {
            key.flags = key.flags.with(GlyphFlags::DISABLE_HINTING);
        }
        Some(key)
    }
}

impl TextSystem {
    /// Như [`Nesting::admit`]; font không tìm thấy thì để bộ tô trả lời.
    pub(super) fn admit_nesting(&mut self, key: GlyphKey) -> Option<GlyphKey> {
        let index = self.fonts.face(key.font_id).map(|face| face.index);
        let font = self.fonts.open_glyph(&key);
        match index.zip(font) {
            Some((index, font)) => self.nesting.admit(&font, index, key),
            None => Some(key),
        }
    }
}

#[cfg(test)]
mod cff_tests;
#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod test_cff;
#[cfg(test)]
pub(super) mod test_font;
#[cfg(test)]
mod tests;
