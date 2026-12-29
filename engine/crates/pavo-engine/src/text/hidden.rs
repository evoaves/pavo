//! Chữ chắc chắn không thấy: bỏ cả đoạn trước khi dàn ([`TextSystem::text_misses`]), và biết hộp ảnh của một glyph mà
//! không rasterize ([`TextSystem::image_box`]).
//!
//! Phép bỏ cả đoạn chỉ dùng số đo của font sẽ được dùng để dàn. Font dự phòng do cosmic-text chọn trong lúc dàn, nên đoạn có ký tự mà
//! font yêu cầu không có thì vẫn được dàn; nhờ vậy số glyph thiếu và glyph dự phòng ở `TextStats` cũng không đổi.

use std::collections::HashMap;

use cosmic_text::{CacheKey, CacheKeyFlags, fontdb};
use swash::zeno::{self, Fill, Vector};

use super::raster::{FAR_EMS, FAR_PX, Reach, font_box_reach};
use super::shaping::is_break;
use super::style::{effective_size, line_height, wrap_limit};
use super::{FontFamily, FontStyle, FontWeight, Span, TextStyle, TextSystem, color};
use crate::geometry::Zoom;

/// Số hộp ảnh được nhớ; đầy thì quên hết.
const MAX_BOXES: usize = 4096;

/// Số tổ hợp họ font, độ đậm và kiểu nghiêng được nhớ; đầy thì quên hết.
const MAX_FACES: usize = 64;

/// Số dấu cách của một tab khi cosmic-text dàn chữ.
const TAB_SPACES: f64 = 8.0;

/// Hộp của ảnh một glyph so với vị trí bút: lệch `(left, top)` và cỡ như của `GlyphBitmap`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ImageBox {
    pub(crate) offset: (i32, i32),
    pub(crate) size: (u32, u32),
}

impl ImageBox {
    /// Ảnh không có pixel nào (khoảng trắng).
    pub(crate) fn is_empty(self) -> bool {
        self.size.0 == 0 || self.size.1 == 0
    }
}

/// Số đo (em) của face mà một [`Request`] chọn, để chặn vị trí glyph trước khi dàn.
#[derive(Debug, Clone, Copy)]
struct FaceBounds {
    id: fontdb::ID,
    weight: fontdb::Weight,
    reach: Reach,
    /// Xa nhất theo chiều dọc giữa đường cơ sở và một điểm của font: hộp bao, ascent, descent.
    rise: f32,
    /// Bước bút lớn nhất.
    advance: f32,
    /// Ký tự ASCII mà face có, mỗi ký tự một bit.
    ascii: u128,
}

type Request = (FontFamily, FontWeight, FontStyle);

/// Những gì đã đo; xem [`TextSystem::text_misses`] và [`TextSystem::image_box`].
#[derive(Default)]
pub(super) struct Measured {
    /// Xoá khi font đổi.
    faces: Vec<(Request, Option<FaceBounds>)>,
    /// Không xoá khi font đổi: id font không được dùng lại.
    boxes: HashMap<CacheKey, ImageBox>,
}

impl Measured {
    pub(super) fn forget_faces(&mut self) {
        self.faces.clear();
    }
}

impl TextSystem {
    /// Mọi glyph của `text`, khi dàn ở `scale` và vẽ với gốc `origin`, chắc chắn xa hộp `[x0, y0, x1, y1]` theo nghĩa của
    /// [`TextSystem::glyph_is_far`], nên vẽ nó không ghi quad, không có biên và không đổi bộ đếm nào. Biết được mà KHÔNG
    /// dàn. `spans` đã kiểm. `false` khi không chắc.
    ///
    /// Vị trí bút được chặn như sau, với `n` byte chữ (số glyph không vượt `n`):
    /// - dọc: số dòng nhân chiều cao dòng, cộng độ dời của dấu. Dấu chồng tính từ dấu trước nó, mỗi bậc nối hai điểm neo
    ///   trong hộp của font, nên cả chuỗi không quá `n` lần hai hộp;
    /// - ngang: `n` lần bước bút lớn nhất, gấp đôi vì trục độ đậm làm glyph rộng ra. Có `max_width` thì dòng tràn có thể
    ///   thò ra cả hai phía.
    pub(crate) fn text_misses(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
        (scale, zoom): (f32, Zoom),
        origin: (i32, i32),
        view: [i64; 4],
    ) -> bool {
        #[cfg(test)]
        if hooks::draws_hidden() {
            return false;
        }
        let Some(size) = effective_size(style.size) else {
            return false;
        };
        let [x0, y0, x1, y1] = view.map(|v| v as f64);
        let (x, y) = (f64::from(origin.0), f64::from(origin.1));
        let (left, right, above, below) = (x0 - x, x - x1, y0 - y, y - y1);
        let spans_size = spans.iter().filter_map(|s| s.size.and_then(effective_size));
        let size = spans_size.fold(size, f32::max);
        let to_px = f64::from(scale) * f64::from(zoom.factor());
        let em = f64::from(size) * to_px;
        // Chữ gần hay trong hộp chỉ tốn tới đây.
        let gap = left.max(right).max(above).max(below);
        if text.is_empty() || !em.is_finite() || gap <= f64::from(FAR_EMS) * em {
            return false;
        }

        let base = (style.family, style.weight, style.style);
        let mut requests = vec![base];
        for s in spans {
            let request = (
                s.family.unwrap_or(base.0),
                s.weight.unwrap_or(base.1),
                s.style.unwrap_or(base.2),
            );
            if !requests.contains(&request) {
                requests.push(request);
            }
        }
        let mut widest: Option<FaceBounds> = None;
        for request in requests {
            let Some(face) = self.face_bounds(request).filter(|f| self.covers(f, text)) else {
                return false;
            };
            let most = widest.get_or_insert(face);
            most.reach.x = most.reach.x.max(face.reach.x);
            most.reach.y = most.reach.y.max(face.reach.y);
            most.rise = most.rise.max(face.rise);
            most.advance = most.advance.max(face.advance);
        }
        let Some(face) = widest else {
            return false;
        };

        let n = text.len() as f64;
        let ems = |v: f32| f64::from(v) * em;
        // Thêm hai pixel cho phần làm tròn của gốc chữ và của đường cơ sở.
        let margin = |reach: f32| ems(FAR_EMS) + ems(reach) + f64::from(FAR_PX) + 2.0;
        let y_slack = margin(face.reach.y) + 2.0 * (n + 1.0) * ems(face.rise);
        if below > y_slack {
            return true;
        }
        let x_slack = margin(face.reach.x) + (n + 1.0) * ems(face.reach.x);
        let tab = if text.contains('\t') { TAB_SPACES } else { 1.0 };
        let line = 2.0 * n * tab * ems(face.advance);
        let limit = style.max_width.and_then(wrap_limit);
        let (before, after) = match limit {
            None => (0.0, line),
            Some(limit) => (line, line + f64::from(limit) * to_px),
        };
        if right > x_slack + before || left > x_slack + after {
            return true;
        }
        let breaks = text.chars().filter(|&c| is_break(c)).count() as f64;
        // Mỗi lần xuống dòng mềm tốn ít nhất một byte; gấp đôi cho dòng trống.
        let wraps = if limit.is_some() { 2.0 * n } else { 0.0 };
        above > y_slack + (breaks + wraps + 1.0) * f64::from(line_height(1.0)) * em
    }

    fn face_bounds(&mut self, request: Request) -> Option<FaceBounds> {
        if let Some((_, face)) = self.measured.faces.iter().find(|(r, _)| *r == request) {
            return *face;
        }
        let face = self.read_face_bounds(request);
        if self.measured.faces.len() >= MAX_FACES {
            self.measured.faces.clear();
        }
        self.measured.faces.push((request, face));
        face
    }

    fn read_face_bounds(&mut self, (family, weight, style): Request) -> Option<FaceBounds> {
        let chosen = self.requested_face(family, weight, style);
        let id = chosen.face?;
        let font = self.fonts.get_font(id, chosen.weight)?;
        let swash = font.as_swash();
        let table = |tag| color::table(font.data(), swash.offset as usize, tag);
        let reach = font_box_reach(table(b"head")?)?;
        let metrics = font.metrics();
        let em = f32::from(metrics.units_per_em);
        let advance = f32::from(color::u16_at(table(b"hhea")?, 10)?) / em;
        let rise = (metrics.ascent.abs() / em)
            .max(metrics.descent.abs() / em)
            .max(reach.y);
        let charmap = swash.charmap();
        let ascii = (0..128_u8)
            .filter(|&c| charmap.map(char::from(c)) != 0)
            .fold(0_u128, |bits, c| bits | (1 << c));
        Some(FaceBounds {
            id,
            weight: chosen.weight,
            reach,
            rise,
            advance,
            ascii,
        })
    }

    /// Face có mọi ký tự của `text`, nên chữ không cần font dự phòng.
    fn covers(&mut self, face: &FaceBounds, text: &str) -> bool {
        let mut font = None;
        text.chars().filter(|&c| !is_break(c)).all(|c| {
            // cosmic-text dàn tab như dấu cách.
            let c = if c == '\t' { ' ' } else { c };
            if c.is_ascii() {
                return (face.ascii >> u32::from(c)) & 1 == 1;
            }
            if font.is_none() {
                font = self.fonts.get_font(face.id, face.weight);
            }
            font.as_ref()
                .is_some_and(|font| font.as_swash().charmap().map(c) != 0)
        })
    }

    /// Hộp của ảnh mà `rasterize(key)` sẽ trả về, đo từ nét hay đã nhớ từ lần rasterize trước ([`Self::remember_box`]).
    /// `None` khi chỉ rasterize mới biết: font có glyph màu, glyph không đọc được.
    pub(crate) fn image_box(&mut self, key: CacheKey) -> Option<ImageBox> {
        #[cfg(test)]
        if hooks::draws_hidden() {
            return None;
        }
        if let Some(found) = self.measured.boxes.get(&key) {
            return Some(*found);
        }
        let commands = self.plain_outline(key)?;
        let (mut dx, mut dy) = (key.x_bin.as_float(), key.y_bin.as_float());
        if key.flags.contains(CacheKeyFlags::PIXEL_FONT) {
            (dx, dy) = (dx.round(), dy.round());
        }
        // Đúng phép tính của `zeno::Mask`, nơi swash lấy cỡ và chỗ của ảnh.
        let bounds = zeno::bounds(&commands[..], Fill::NonZero, None);
        let min = (bounds.min + Vector::new(dx, dy)).floor();
        let max = (bounds.max + Vector::new(dx, dy)).ceil();
        let size = ((max.x - min.x) as u32, (max.y - min.y) as u32);
        let offset = (min.x as i32, (min.y + size.1 as f32) as i32);
        let found = ImageBox { offset, size };
        self.remember_box(key, found);
        Some(found)
    }

    /// Nhớ hộp ảnh của `key`, đọc từ chính ảnh đã rasterize.
    pub(crate) fn remember_box(&mut self, key: CacheKey, found: ImageBox) {
        if self.measured.boxes.len() >= MAX_BOXES {
            self.measured.boxes.clear();
        }
        self.measured.boxes.insert(key, found);
    }
}

/// Móc test: vẽ như khi chưa có phép bỏ nào ở module này, để so từng pixel và từng bộ đếm.
#[cfg(test)]
pub(crate) mod hooks {
    use std::cell::Cell;

    thread_local! {
        static DRAW_HIDDEN: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn draws_hidden() -> bool {
        DRAW_HIDDEN.with(Cell::get)
    }

    /// Chạy `f` với mọi chữ được dàn, và mọi glyph không xa được rasterize và xếp vào atlas.
    pub(crate) fn drawing_hidden<T>(f: impl FnOnce() -> T) -> T {
        DRAW_HIDDEN.with(|on| on.set(true));
        let result = f();
        DRAW_HIDDEN.with(|on| on.set(false));
        result
    }

    pub(crate) fn skips_hidden() -> bool {
        !draws_hidden()
    }
}

#[cfg(test)]
mod tests;
