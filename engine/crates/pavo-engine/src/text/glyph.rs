//! Kiểu của engine cho glyph: khoá của ảnh glyph và glyph đã dàn. Không theo thư viện dàn chữ nào (ADR 0034).

use super::face::FaceId;

/// Cách dựng ảnh của một glyph, mỗi cờ một bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GlyphFlags(u32);

impl GlyphFlags {
    /// Nghiêng giả 14°, cho font không có bản nghiêng.
    pub(crate) const FAKE_ITALIC: Self = Self(1);
    pub(crate) const DISABLE_HINTING: Self = Self(2);
    /// Font điểm ảnh: phần lẻ của vị trí bút được làm tròn.
    pub(crate) const PIXEL_FONT: Self = Self(4);

    pub(crate) const fn from_bits(bits: u32) -> Self {
        Self(bits)
    }

    #[cfg(any(test, feature = "legacy-text"))]
    pub(crate) const fn bits(self) -> u32 {
        self.0
    }

    pub(crate) const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    #[must_use]
    pub(crate) const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

/// Phần lẻ của vị trí bút, gom về bốn mức để glyph ở nhiều vị trí dùng chung ảnh.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum SubpixelBin {
    Zero,
    One,
    Two,
    Three,
}

impl SubpixelBin {
    /// Pixel nguyên và phần lẻ của `pos`, làm tròn tới phần tư gần nhất.
    fn new(pos: f32) -> (i32, Self) {
        let whole = pos as i32;
        let part = pos - whole as f32;
        if pos.is_sign_negative() {
            if part > -0.125 {
                (whole, Self::Zero)
            } else if part > -0.375 {
                (whole - 1, Self::Three)
            } else if part > -0.625 {
                (whole - 1, Self::Two)
            } else if part > -0.875 {
                (whole - 1, Self::One)
            } else {
                (whole - 1, Self::Zero)
            }
        } else if part < 0.125 {
            (whole, Self::Zero)
        } else if part < 0.375 {
            (whole, Self::One)
        } else if part < 0.625 {
            (whole, Self::Two)
        } else if part < 0.875 {
            (whole, Self::Three)
        } else {
            (whole + 1, Self::Zero)
        }
    }

    pub(crate) const fn as_float(self) -> f32 {
        match self {
            Self::Zero => 0.0,
            Self::One => 0.25,
            Self::Two => 0.5,
            Self::Three => 0.75,
        }
    }
}

/// Khoá của ảnh một glyph: hai glyph cùng khoá thì cùng ảnh. `font_id` chỉ có nghĩa trong `TextSystem` đã cấp nó.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    pub(crate) font_id: FaceId,
    pub(crate) glyph_id: u16,
    /// Các bit `f32` của cỡ chữ (pixel vật lý).
    pub(crate) font_size_bits: u32,
    pub(crate) x_bin: SubpixelBin,
    pub(crate) y_bin: SubpixelBin,
    /// Độ đậm đã xin, cho trục `wght` của font biến thiên.
    pub(crate) font_weight: u16,
    pub(crate) flags: GlyphFlags,
}

impl GlyphKey {
    /// Cùng glyph ở cỡ `size` với bút ở `(x, y)`: khoá, và pixel nguyên của bút.
    pub(crate) fn at(self, size: f32, (x, y): (f32, f32)) -> (Self, i32, i32) {
        let (x, x_bin) = SubpixelBin::new(x);
        let (y, y_bin) = SubpixelBin::new(y);
        let key = Self {
            font_size_bits: size.to_bits(),
            x_bin,
            y_bin,
            ..self
        };
        (key, x, y)
    }
}

/// Một glyph trong một dòng đã dàn. Độ dài tính bằng pixel vật lý, `start..end` là khoảng byte của cụm trong dòng cứng.
#[derive(Debug, Clone, Copy)]
pub(super) struct LaidGlyph {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) font_id: FaceId,
    pub(super) font_weight: u16,
    pub(super) glyph_id: u16,
    pub(super) flags: GlyphFlags,
    pub(super) font_size: f32,
    /// Mép trái của bước bút, và bề rộng của nó.
    pub(super) x: f32,
    pub(super) w: f32,
    pub(super) y: f32,
    /// Độ dời của nét so với bút (em), `y_offset` dương là lên trên.
    pub(super) x_offset: f32,
    pub(super) y_offset: f32,
    /// Cụm đọc từ phải sang trái.
    pub(super) rtl: bool,
    /// Chỉ số của kiểu chữ đã xin glyph này (`Look::request`).
    pub(super) request: usize,
}

impl LaidGlyph {
    /// Khoá ảnh và pixel nguyên của bút, so với đầu dòng và đường cơ sở. Bút dọc luôn ở pixel nguyên.
    pub(super) fn on_pixels(&self) -> (GlyphKey, i32, i32) {
        let x = self.x + self.font_size * self.x_offset;
        let y = self.y - self.font_size * self.y_offset;
        let key = GlyphKey {
            font_id: self.font_id,
            glyph_id: self.glyph_id,
            font_size_bits: 0,
            x_bin: SubpixelBin::Zero,
            y_bin: SubpixelBin::Zero,
            font_weight: self.font_weight,
            flags: self.flags,
        };
        key.at(self.font_size, (x, y.trunc()))
    }
}
