//! Kiểu chữ và quy đổi cỡ chữ (dp).

use super::FontFamily;

/// Hệ số chiều cao dòng so với cỡ chữ.
const LINE_HEIGHT_FACTOR: f32 = 1.25;

/// Text style.
///
/// `#[non_exhaustive]`: outside this crate, build it with [`TextStyle::new`] and `with_*`, not with a struct literal.
///
/// ```compile_fail,E0639
/// use pavo_engine::text::{
///     FontFamily, FontStyle, FontWeight, TextAlign, TextDirection, TextStyle,
/// };
///
/// let _ = TextStyle {
///     size: 16.0,
///     family: FontFamily::SansSerif,
///     max_width: None,
///     weight: FontWeight::BOLD,
///     style: FontStyle::Normal,
///     align: TextAlign::Start,
///     direction: TextDirection::Auto,
/// };
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TextStyle {
    /// Font size (dp). If it is not valid (NaN, infinite, ≤ 0), no text is drawn; a size above `MAX_FONT_DP` is
    /// clamped to it (for both `measure` and drawing).
    pub size: f32,
    /// Font family.
    pub family: FontFamily,
    /// Maximum width before wrapping (dp); `None` means no wrapping. Setting it to exactly the width that `measure`
    /// returned does not wrap anything more, at any scale: the limit is widened by 1/16384 to make up for rounding
    /// error, so a line can be longer than `max_width` by at most that much. A negative value, NaN or a value above
    /// 1,000,000 dp is treated as `None`.
    pub max_width: Option<f32>,
    /// Experimental: the font weight; defaults to [`FontWeight::NORMAL`]. See [`FontWeight`] for how a face is chosen.
    pub weight: FontWeight,
    /// Experimental: the font style; defaults to [`FontStyle::Normal`]. See [`FontStyle`] for how a face is chosen.
    pub style: FontStyle,
    /// Experimental: horizontal alignment of every line; defaults to [`TextAlign::Start`]. See
    /// [`TextAlign`].
    pub align: TextAlign,
    /// Experimental: the direction of every paragraph; defaults to [`TextDirection::Auto`]. See [`TextDirection`].
    pub direction: TextDirection,
}

impl TextStyle {
    /// Sans-serif of size `size` dp, without wrapping.
    pub const fn new(size: f32) -> Self {
        Self {
            size,
            family: FontFamily::SansSerif,
            max_width: None,
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
            align: TextAlign::Start,
            direction: TextDirection::Auto,
        }
    }

    /// Sets the maximum width (dp) before wrapping.
    #[must_use]
    pub const fn with_max_width(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self
    }

    /// Sets the font family.
    #[must_use]
    pub const fn with_family(mut self, family: FontFamily) -> Self {
        self.family = family;
        self
    }

    /// Experimental: sets the font weight (see [`FontWeight`]).
    #[must_use]
    pub const fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = weight;
        self
    }

    /// Experimental: sets the font style (see [`FontStyle`]).
    #[must_use]
    pub const fn with_style(mut self, style: FontStyle) -> Self {
        self.style = style;
        self
    }

    /// Experimental: sets the horizontal alignment of the whole text (see [`TextAlign`]).
    #[must_use]
    pub const fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Experimental: sets the direction of every paragraph of the text (see [`TextDirection`]).
    #[must_use]
    pub const fn with_direction(mut self, direction: TextDirection) -> Self {
        self.direction = direction;
        self
    }

    /// Sets the maximum width (dp). The old name of [`TextStyle::with_max_width`]: it still works and is only removed in
    /// 2.0 (ADR 0016, decision 12).
    #[deprecated(since = "1.2.0", note = "use `with_max_width` instead")]
    #[must_use]
    pub const fn wrapped(self, max_width: f32) -> Self {
        self.with_max_width(max_width)
    }

    /// Sets the font family. The old name of [`TextStyle::with_family`]: it still works and is only removed in 2.0
    /// (ADR 0016, decision 12).
    #[deprecated(since = "1.2.0", note = "use `with_family` instead")]
    #[must_use]
    pub const fn family(self, family: FontFamily) -> Self {
        self.with_family(family)
    }
}

/// The weight of text on the OpenType `wght` scale (1..=1000; 400 is normal, 700 is bold).
///
/// A type of the engine; it does not expose a type of `fontdb`. Used by [`TextStyle::weight`] and
/// [`Span::weight`](super::Span::weight) (ADR 0016, decision 10).
///
/// A face is chosen within the SAME family that the style asks for:
/// - `NORMAL` means "no change": use the face that [`FontFamily`] chose, even if that face is bold itself (for
///   example `Font(id)` of a Bold file).
/// - Any other value: the face of that weight; if there is none, the closest face by the CSS rule (above 500 the
///   bolder side is searched first, below 400 the lighter side first). A variable font with a `wght` axis uses
///   exactly that value, clamped to the range of the axis.
/// - There is NO synthetic bold: if a family only has Regular, bold text is drawn like Regular, with no error, even
///   in `FontMode::Strict`, and it is not counted as a fallback glyph.
/// - A character that the face lacks is taken from a fallback font in the same order as for normal text; if the
///   fallback family has a bold face, that bold face is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FontWeight(u16);

impl FontWeight {
    /// Giá trị nhỏ nhất hợp lệ.
    const MIN: u16 = 1;
    /// Giá trị lớn nhất hợp lệ.
    const MAX: u16 = 1000;

    /// Thin (100).
    pub const THIN: Self = Self(100);
    /// Extra light (200).
    pub const EXTRA_LIGHT: Self = Self(200);
    /// Light (300).
    pub const LIGHT: Self = Self(300);
    /// Normal (400).
    pub const NORMAL: Self = Self(400);
    /// Medium (500).
    pub const MEDIUM: Self = Self(500);
    /// Semibold (600).
    pub const SEMIBOLD: Self = Self(600);
    /// Bold (700).
    pub const BOLD: Self = Self(700);
    /// Extra bold (800).
    pub const EXTRA_BOLD: Self = Self(800);
    /// Black (900).
    pub const BLACK: Self = Self(900);

    /// The weight `value`, clamped to 1..=1000.
    pub const fn new(value: u16) -> Self {
        if value < Self::MIN {
            Self(Self::MIN)
        } else if value > Self::MAX {
            Self(Self::MAX)
        } else {
            Self(value)
        }
    }

    /// The numeric value (1..=1000).
    pub const fn value(self) -> u16 {
        self.0
    }
}

/// The slant style of text.
///
/// Used by [`TextStyle::style`] and [`Span::style`](super::Span::style) (ADR 0016, decision 11). `Normal` means
/// "no change": use the face that [`FontFamily`] chose. `Italic` and `Oblique` choose a slanted face in the same
/// family (if one kind is missing, the other is used); if the family has no slanted face, the upright face is
/// skewed by 14° when drawn (synthetic italic: measurements, carets and selections do not change).
///
/// `#[non_exhaustive]`: outside this crate, `match` needs a `_` arm.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum FontStyle {
    /// Upright.
    #[default]
    Normal,
    /// Slanted, with the italic face of the family.
    Italic,
    /// Mechanically slanted (skewed) from the upright face.
    Oblique,
}

/// Experimental: horizontal alignment of text, set with [`TextStyle::with_align`]. It applies to the
/// whole text, not to a span.
///
/// The direction of a line is the direction of the hard line it belongs to, which [`TextDirection`]
/// decides; every soft-wrapped part keeps it.
///
/// | Value | Left-to-right line | Right-to-left line |
/// |---|---|---|
/// | `Start` (default) | left | right |
/// | `Left` | left | left |
/// | `Center` | center | center |
/// | `Right` | right | right |
/// | `End` | right | left |
///
/// - **Alignment box:** [`TextStyle::max_width`] when it is set and valid, otherwise the longest line
///   of the whole text.
/// - **Measuring does not change:** [`TextLayout::size`](super::TextLayout::size), `measure`, the line
///   breaks and the height are the same for every value. With `max_width`, aligned text can therefore
///   lie outside `0..size().width`: reserve `max_width`.
/// - **A line wider than the box** is not moved: a left-to-right line keeps to the left edge and a
///   right-to-left line keeps to the right edge, for every value.
/// - **Trailing spaces** before a hard break or the end of the text count as part of the line, as they
///   do in `measure`, so `Right` puts the last space at the edge, not the last letter. The space at
///   which a line wraps does not count; further spaces there count as far as they fit.
/// - **An empty line** has no character that could decide its direction, so with
///   [`TextDirection::Auto`] it is left-to-right. Its caret is where a line without width would be: at
///   the left edge for `Start`, at the right edge for `End`, and the other way around when the
///   direction is [`TextDirection::Rtl`].
///
/// `#[non_exhaustive]`: outside this crate, `match` needs a `_` arm.
///
/// ```
/// use pavo_engine::text::{TextAlign, TextStyle};
///
/// let style = TextStyle::new(16.0)
///     .with_max_width(200.0)
///     .with_align(TextAlign::Center);
/// assert_eq!(style.align, TextAlign::Center);
/// assert_eq!(TextStyle::new(16.0).align, TextAlign::Start);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TextAlign {
    /// The edge where reading starts: left for left-to-right lines, right for right-to-left lines.
    #[default]
    Start,
    /// The left edge, whatever the direction.
    Left,
    /// The middle.
    Center,
    /// The right edge, whatever the direction.
    Right,
    /// The edge where reading ends: right for left-to-right lines, left for right-to-left lines.
    End,
}

/// Experimental: the direction of the paragraphs of a text, set with [`TextStyle::with_direction`]. Every hard
/// line is one paragraph.
///
/// The direction decides the order in which words of different directions follow each other, on which side
/// punctuation at the end of a line stands, and which edge [`TextAlign::Start`] and [`TextAlign::End`] mean. It does
/// not turn letters around: an English word in a right-to-left paragraph still reads from left to right.
///
/// Set it when the application knows the language and the text may begin with something else, such as an Arabic
/// sentence that starts with a product name or a number. The text itself does not change: no control character is
/// added, so byte offsets for carets, selections and spans are those of the string.
///
/// `#[non_exhaustive]`: outside this crate, `match` needs a `_` arm.
///
/// ```
/// use pavo_engine::text::{TextDirection, TextStyle};
///
/// let style = TextStyle::new(16.0).with_direction(TextDirection::Rtl);
/// assert_eq!(style.direction, TextDirection::Rtl);
/// assert_eq!(TextStyle::new(16.0).direction, TextDirection::Auto);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TextDirection {
    /// Every hard line for itself: the first character with a strong direction decides, and a line without one is
    /// left-to-right.
    #[default]
    Auto,
    /// Left-to-right, as in English and Vietnamese.
    Ltr,
    /// Right-to-left, as in Arabic and Hebrew.
    Rtl,
}

/// Maximum font size (dp). It is clamped in dp BEFORE multiplying by the scale, so that `measure` (scale 1) and
/// drawing (any scale) always match. At scale 8, a glyph no wider and no taller than 1 em still fits the 2048 px
/// mask atlas. A glyph larger than its atlas (several em wide, a scale above that, or a color glyph above 1024 px)
/// is not drawn and is counted in `Diagnostics::glyphs_unsupported`.
pub const MAX_FONT_DP: f32 = 256.0;

/// Cỡ chữ (dp) thực sự dùng: `None` nếu không hợp lệ (NaN, vô cực, ≤ 0), ngược lại kẹp ở
/// `MAX_FONT_DP`.
pub(super) fn effective_size(size: f32) -> Option<f32> {
    (size.is_finite() && size > 0.0).then(|| size.min(MAX_FONT_DP))
}

pub(super) fn line_height(size: f32) -> f32 {
    size * LINE_HEIGHT_FACTOR
}

/// `max_width` lớn nhất còn có nghĩa (dp). Trên mức này coi như không giới hạn: chữ RTL neo theo mép
/// phải, nên giá trị cực lớn làm tràn toạ độ glyph (`i32`).
const MAX_WRAP_DP: f32 = 1_000_000.0;

/// Phần nới tương đối của giới hạn xuống dòng. Bộ dàn cộng dồn bề rộng bằng `f32` ở cỡ đã nhân
/// scale, nên tổng ở scale lẻ lệch vài ulp so với `scale` nhân tổng ở scale 1. 2^-14 lớn hơn sai số
/// tích luỹ của dòng cỡ một nghìn glyph mà vẫn dưới 1/16 px trên dòng rộng 1000 px.
const WRAP_SLACK: f32 = 1.0 / 16384.0;

/// Giới hạn xuống dòng (dp) thực sự dùng: `None` nếu không giới hạn (âm, NaN, quá lớn). Phần nới áp ở
/// mọi scale, kể cả scale 1, để `measure` và vẽ ngắt dòng như nhau.
pub(super) fn wrap_limit(max_width: f32) -> Option<f32> {
    (0.0..=MAX_WRAP_DP)
        .contains(&max_width)
        .then_some(max_width * (1.0 + WRAP_SLACK))
}
