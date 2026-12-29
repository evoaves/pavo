//! Đặt glyph của đoạn chữ có mức phóng (`geometry::Zoom`): bố cục ở cỡ gốc, ảnh glyph ở cỡ của `detail`, vị trí và cỡ trên
//! màn theo `factor`.

use cosmic_text::{CacheKey, SubpixelBin};

use super::{PlacedGlyph, TextSystem, color};
use crate::geometry::{Color, Zoom};

/// Cỡ em (pixel) lớn nhất của ảnh glyph có mức phóng, trừ khi cỡ gốc đã lớn hơn. Quá cỡ này thì kéo giãn.
const LARGEST_PX: f32 = 512.0;

/// Cỡ em nhỏ nhất: font đọc cỡ 0 là "không scale", và ảnh nhỏ hơn một pixel không còn gì để thu.
const SMALLEST_PX: f32 = 1.0;

/// Từ cỡ em này, ảnh glyph không tách theo phần lẻ của vị trí bút: lệch nửa pixel không thấy được, còn mỗi ảnh thì lớn.
const WHOLE_PIXEL_PX: f32 = 128.0;

/// Trần |vị trí| (pixel) của glyph so với gốc chữ, để cộng với gốc không tràn `i32`.
const REACH_LIMIT: f64 = 1.0e9;

/// Một glyph đã dàn ở cỡ gốc, vị trí bút chưa làm tròn (pixel vật lý, so với gốc hộp chữ).
#[derive(Debug, Clone, Copy)]
pub(crate) struct ExactGlyph {
    pub(crate) color: Option<Color>,
    /// Khoá ở cỡ gốc; phần lẻ của vị trí bút không dùng.
    pub(crate) key: CacheKey,
    pub(crate) x: f32,
    pub(crate) y: f32,
}

/// Chỗ của ảnh glyph bị kéo giãn: vị trí bút của ảnh trên khung và số pixel khung mỗi pixel ảnh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stretch {
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) by: f64,
}

impl Stretch {
    /// Số pixel ảnh mỗi pixel khung.
    pub(crate) fn texels(self) -> f64 {
        1.0 / self.by
    }

    /// Phần nới quanh ảnh (pixel ảnh) để mép mờ dần thay vì bị cắt: một pixel ảnh hoặc một pixel khung, lấy số lớn.
    /// `glyph_stretch.wgsl` tính lại đúng số này.
    pub(crate) fn pad(self) -> f64 {
        self.texels().max(1.0)
    }

    /// Quad `[x, y, rộng, cao]` (pixel khung) của ảnh có lệch `(left, top)` và cỡ `(width, height)`, đã nới.
    pub(crate) fn quad(self, (left, top): (i32, i32), (width, height): (u32, u32)) -> [f32; 4] {
        let pad = self.pad();
        [
            self.x + (f64::from(left) - pad) * self.by,
            self.y - (f64::from(top) + pad) * self.by,
            (f64::from(width) + 2.0 * pad) * self.by,
            (f64::from(height) + 2.0 * pad) * self.by,
        ]
        .map(|v| v as f32)
    }
}

impl ExactGlyph {
    fn base_px(&self) -> f32 {
        f32::from_bits(self.key.font_size_bits)
    }

    /// Cỡ em (pixel) của glyph trên khung.
    pub(crate) fn drawn_px(&self, zoom: Zoom) -> f32 {
        self.base_px() * zoom.factor()
    }

    /// Cỡ em (pixel) để dựng ảnh glyph.
    pub(crate) fn image_px(&self, zoom: Zoom) -> f32 {
        let base = self.base_px();
        (base * zoom.detail()).clamp(SMALLEST_PX, base.max(LARGEST_PX))
    }

    /// Khoá và chỗ của ảnh cỡ `image_px`, gốc chữ ở `origin` (pixel khung). `None` ở phần kéo giãn: ảnh đúng cỡ trên khung, đặt
    /// ở pixel nguyên như chữ không phóng.
    pub(crate) fn placed(
        &self,
        image_px: f32,
        zoom: Zoom,
        origin: (f64, f64),
    ) -> (PlacedGlyph, Option<Stretch>) {
        // Cỡ ảnh không bị kẹp thì lấy tỉ lệ thẳng từ mức phóng: đúng 1 khi `factor` bằng `detail`.
        let by = if image_px == self.base_px() * zoom.detail() {
            zoom.stretch().unwrap_or(1.0)
        } else {
            self.stretch_by(image_px, zoom)
        };
        let at = |v: f32| {
            let v = f64::from(v) * f64::from(zoom.factor()) / by;
            v.clamp(-REACH_LIMIT, REACH_LIMIT) as f32
        };
        let (mut x, y) = (at(self.x), at(self.y).round());
        if image_px >= WHOLE_PIXEL_PX {
            x = x.round();
        }
        let CacheKey {
            font_id,
            glyph_id,
            font_weight,
            flags,
            ..
        } = self.key;
        let (key, x, y) = CacheKey::new(font_id, glyph_id, image_px, (x, y), font_weight, flags);
        let placed = PlacedGlyph {
            color: self.color,
            key,
            x,
            y,
        };
        let stretch = (by != 1.0).then(|| self.stretched(&key, by, zoom, origin));
        (placed, stretch)
    }

    /// Chỗ của ảnh `key` (cùng glyph, cỡ bất kỳ) khi kéo giãn cho vừa mức phóng.
    pub(crate) fn stretch_of(&self, key: &CacheKey, zoom: Zoom, origin: (f64, f64)) -> Stretch {
        let by = self.stretch_by(f32::from_bits(key.font_size_bits), zoom);
        self.stretched(key, by, zoom, origin)
    }

    fn stretch_by(&self, image_px: f32, zoom: Zoom) -> f64 {
        f64::from(self.base_px()) * f64::from(zoom.factor()) / f64::from(image_px)
    }

    /// Vị trí bút chính xác, trừ phần lẻ đã dựng sẵn trong ảnh.
    fn stretched(&self, key: &CacheKey, by: f64, zoom: Zoom, (ox, oy): (f64, f64)) -> Stretch {
        let at = |origin: f64, v: f32, bin: SubpixelBin| {
            origin + f64::from(v) * f64::from(zoom.factor()) - f64::from(bin.as_float()) * by
        };
        Stretch {
            x: at(ox, self.x, key.x_bin),
            y: at(oy, self.y, key.y_bin),
            by,
        }
    }
}

/// Khoá chung của mọi cỡ và mọi phần lẻ vị trí của cùng glyph.
pub(crate) fn any_size(key: &CacheKey) -> CacheKey {
    CacheKey {
        font_size_bits: 0,
        x_bin: SubpixelBin::Zero,
        y_bin: SubpixelBin::Zero,
        ..*key
    }
}

impl TextSystem {
    /// Nét của glyph `key` như lúc rasterize (chưa dời theo phần lẻ của vị trí bút). `None` với font có glyph màu và glyph không
    /// đọc được.
    pub(super) fn plain_outline(&mut self, key: CacheKey) -> Option<Box<[swash::zeno::Command]>> {
        let font = self.fonts.get_font(key.font_id, key.font_weight)?;
        let offset = font.as_swash().offset as usize;
        let coloured = [b"COLR", b"CBDT", b"sbix", b"SVG "]
            .iter()
            .any(|tag| color::table(font.data(), offset, tag).is_some());
        if coloured {
            return None;
        }
        let key = self.admit_nesting(key)?;
        self.swash
            .get_outline_commands_uncached(&mut self.fonts, key)
    }

    /// Nét của glyph `key`, bút ở `(x, y)` và mỗi pixel ảnh rộng `by` pixel, chắc chắn nằm ngoài hộp `[x0, y0, x1, y1]`. Đo từ
    /// nét, không rasterize: chữ phóng lớn có nhiều glyph sát ngoài khung, nạp ảnh của chúng thì đầy atlas. Chỉ hỏi font
    /// không có glyph màu; `false` khi không biết.
    pub(crate) fn outline_misses(
        &mut self,
        key: &CacheKey,
        (x, y, by): (f64, f64, f64),
        view: [i64; 4],
    ) -> bool {
        use swash::zeno::Command;
        let [x0, y0, x1, y1] = view.map(|v| v as f64);
        // Gần hết glyph nhìn thấy có bút trong hộp: khỏi đo.
        if x >= x0 && x <= x1 && y >= y0 && y <= y1 {
            return false;
        }
        let Some(commands) = self.plain_outline(*key) else {
            return false;
        };
        let mut found: Option<[f32; 4]> = None;
        let mut add = |points: &[swash::zeno::Point]| {
            for p in points {
                let [l, b, r, t] = found.unwrap_or([p.x, p.y, p.x, p.y]);
                found = Some([l.min(p.x), b.min(p.y), r.max(p.x), t.max(p.y)]);
            }
        };
        for command in &commands {
            match command {
                Command::MoveTo(p) | Command::LineTo(p) => add(&[*p]),
                Command::QuadTo(c, p) => add(&[*c, *p]),
                Command::CurveTo(c, d, p) => add(&[*c, *d, *p]),
                Command::Close => {}
            }
        }
        // Lề: phần lẻ vị trí và khử răng cưa ở pixel ảnh, phần nới của ảnh kéo giãn, rồi lề của damage ở pixel khung.
        let margin = 3.0 * by + 3.0;
        found.is_some_and(|[l, b, r, t]| {
            let [l, b, r, t] = [l, b, r, t].map(|v| f64::from(v) * by);
            x + r + margin < x0 || x + l - margin > x1 || y - b + margin < y0 || y - t - margin > y1
        })
    }
}
