//! Parameters of drawing effects (ADR 0019 section 4): for now there is the analytic shadow of a rectangle
//! ([`BoxShadow`]), attached to a shape with `RectPrimitive::with_shadow` (outer shadow, CSS `box-shadow`) and
//! `RectPrimitive::with_inner_shadow` (inner shadow, CSS `inset`). The content filters of a layer (`Effect`: `Blur`,
//! `DropShadow`) are not public yet: there are only the data type and the rules of the list.
//!
//! # Units and clamping
//! All lengths are in dp; the renderer multiplies by `scale` to get physical pixels, without rounding (σ in pixels = σ in
//! dp × scale, so a shadow grows with DPI as in CSS). Values are clamped in the constructors **and** again at draw time
//! (public fields can be assigned directly): σ to `[0, MAX_EFFECT_SIGMA_DP]` (NaN ⇒ 0), a non-finite `offset`/`spread`
//! ⇒ 0. At draw time, after multiplying by `scale`, `offset`, `spread` and σ are also clamped to `±2^14` physical px (the
//! numeric domain, see [`BoxShadow`]). Clamping is not an error and is not counted.

use crate::geometry::{Color, Point};

/// The maximum σ (dp) of every blurring effect. An initial proposal, to be settled by measurement; a larger σ is clamped
/// to this value.
pub const MAX_EFFECT_SIGMA_DP: f32 = 64.0;

/// Ngưỡng σ (pixel vật lý) dưới đó bước làm mờ là phép đồng nhất: bóng vẽ như bóng **sắc** (mặt nạ SDF khử
/// răng cưa 1 px, cùng công thức với cạnh của hình). Hằng nội bộ (ADR 0019 QĐ-1), blur có thể đổi.
///
/// Ở ngưỡng, ảnh **nhảy**: dưới ngưỡng là mặt nạ hộp 1 px `clamp(0,5 − d)`, từ ngưỡng trở lên là Gaussian
/// của mặt nạ liên tục. Ở pixel có tâm cách mép `0,25` px về phía trong, mặt nạ cho `0,75` còn Gaussian
/// σ = 0,25 px cho `Φ(1) ≈ 0,841` (ước lượng tay ≈ 23/255). Kết quả của MÔ HÌNH CPU của shader (test
/// `sigma_threshold_jump_is_measured` của `gpu::shadow`, σ 0,24 → 0,26 px, bóng đen đặc, độ phủ tuyến tính):
/// `0,750 → 0,832`, lệch `0,082` (≈ 21/255) ở pixel mép. Trên GPU, test chỉ kiểm mỗi bên khớp tham chiếu CPU và
/// pixel mép có đổi; chưa đo độ lớn bước nhảy trên GPU.
pub(crate) const SIGMA_IDENTITY_PX: f32 = 0.25;

/// The analytic shadow of a rectangle (with rounded corners) with the semantics of CSS `box-shadow`: computed in the
/// shader, without a texture and without an intermediate target. The same type serves the outer shadow
/// (`RectPrimitive::with_shadow`) and the inner shadow (`RectPrimitive::with_inner_shadow`).
///
/// # Semantics (physical pixels, after clamping)
/// - **Outer shadow:** the shadow shape is the shape moved by `offset`, grown by `spread` on each side (shrunk if
///   negative), with corner radius `max(0, r + spread)`, where `r` is the clamped radius of the shape. The shadow is the σ
///   Gaussian of the shadow shape, multiplied by the colour, and then **cut inside the area of the shape itself**
///   (multiplied by `1 − coverage of the shape`): a transparent shape that only carries a shadow does not show the shadow
///   under itself.
/// - **Inner shadow:** the "hole" is the shape shrunk by `spread` on each side, with radius `max(0, r − spread)`, moved by
///   `offset`; the shadow is `colour × (1 − Gaussian of the hole)` in the area inside the **border** of the shape (without
///   a border: the whole shape). An empty hole ⇒ that whole area is filled with the shadow colour.
/// - Unlike CSS: the shadow radius is always `r ± spread` (CSS uses another formula when `r < |spread|`; for example, for
///   a sharp shape with `spread > 0` the shadow corner here is rounded with radius `spread`, while CSS keeps a sharp
///   corner).
/// - σ below 0.25 physical px: a sharp shadow (the edge is anti-aliased over 1 px like a shape). The image jumps by one
///   small step at edge pixels when σ crosses this threshold.
///
/// # Numeric domain (physical pixels, after multiplying by `scale`)
/// - `offset` (each component), `spread` and σ are **clamped** to `[−2^14, 2^14]` px (σ to `[0, 2^14]`) before any
///   geometry; the shadow that is drawn is the correct shadow of the clamped parameters. For example, a `spread` of `10^6`
///   px around a 20 px shape draws like a `spread` of 16,384 px; an `offset` of `f32::MAX` moves the shadow 16,384 px.
/// - The shape (`x`, `y`, `x + width`, `y + height` of the shape times `scale`) must lie in `[−2^15, 2^15]` px (32,768 px,
///   about 8 4K screens), the width and height must be at most `2^15` px, and all must be finite (also radius and border).
///   For a shape outside the domain **the shadow is skipped and counted** in `Diagnostics::effects_skipped` (the shape
///   still goes its normal way).
/// - Inside the domain, the geometric input is quantised to a grid of `2^-32` px (at most `2^-33` px off), then the shadow
///   shape is computed exactly on integers and only then rounded to `f32` for the GPU; the quad of an outer shadow is also
///   limited by `⌈3σ⌉` (the Gaussian tail outside it is not drawn); every number of the shadow shape has magnitude
///   `<= 2^16` px, so it differs from the exact value by `<= 2^-9` px (coverage differs by `<= 0.8/255` per number). Apart
///   from the input quantisation and the `⌈3σ⌉` limit, there is no other cut or approximation.
///
/// # When a shadow is not drawn
/// The renderer **skips** a shadow (does not draw it, does not count it in `FrameStats::shadows`, does not count it in
/// `effects_skipped`) when: the alpha of the colour is 0 (NaN counts as 0); an outer shadow has an empty shadow shape
/// (width or height `<= 0` after the clamped `spread`); a sharp shadow (σ below the threshold) has `offset` 0 and
/// `spread <= 0`; or the quad of the shadow lies outside the clip (as for every primitive, for example a shadow shape
/// moved outside the target). For a shape outside the numeric domain (section above), the shadow is skipped and **is
/// counted** in `effects_skipped` (the shadow could be visible but is not drawn). Otherwise the shadow is drawn and counted
/// in `shadows`, also when the hole of an inner shadow is empty or moved far away (it fills the whole area inside the
/// border) and when the hole covers everything (it leaves nothing).
///
/// When the instance budget is not enough for a shape together with its shadows, ALL shadows of the shape are skipped, and
/// each adds to `Diagnostics::effects_skipped`; after that the shape goes exactly the way of a shape without shadows: the
/// shape is drawn only if the budget still has room for its quad (a gradient can fall back further to `fill`). If there is
/// not even room for the quad, the shape is dropped too (`rects_dropped`, `over_budget`; `OffscreenRenderer::render`
/// returns `Error::Budget`), and the shadows already added to `effects_skipped` still count.
///
/// ```
/// use pavo_engine::geometry::{Color, Point};
/// use pavo_engine::graphics::effect::BoxShadow;
///
/// let soft = BoxShadow::css(0.0, 8.0, 24.0, 0.0, Color::new(0.0, 0.0, 0.0, 0.3));
/// assert_eq!(soft.sigma, 12.0); // σ = blur / 2
/// assert_eq!(soft, BoxShadow::new(Point::new(0.0, 8.0), 12.0, soft.color));
/// let wide = soft.with_spread(4.0);
/// assert_eq!(wide.spread, 4.0);
/// // Clamped in the constructor: σ to [0, MAX_EFFECT_SIGMA_DP], NaN ⇒ 0.
/// assert_eq!(BoxShadow::new(Point::new(0.0, 0.0), f32::NAN, Color::BLACK).sigma, 0.0);
/// assert_eq!(BoxShadow::new(Point::new(0.0, 0.0), 1e9, Color::BLACK).sigma, 64.0);
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct BoxShadow {
    /// The offset vector `(dx, dy)` (dp). Not finite ⇒ 0; clamped to `±2^14` physical px at draw time.
    pub offset: Point,
    /// The standard deviation of the Gaussian (dp), clamped to `[0, MAX_EFFECT_SIGMA_DP]`, NaN ⇒ 0; clamped to `2^14`
    /// physical px at draw time.
    pub sigma: f32,
    /// Grows (positive) or shrinks (negative) each side (dp). Not finite ⇒ 0; clamped to `±2^14` physical px at draw time.
    pub spread: f32,
    /// The colour (sRGB, straight alpha). Alpha 0 (or NaN) ⇒ the shadow is not drawn.
    pub color: Color,
}

impl BoxShadow {
    /// A shadow moved by `offset`, with blur `sigma` (dp), `spread` 0 and colour `color`.
    pub fn new(offset: Point, sigma: f32, color: Color) -> Self {
        Self {
            offset,
            sigma,
            spread: 0.0,
            color,
        }
        .effective()
    }

    /// Parameters as in CSS `box-shadow`: `blur` is the "blur radius", σ = `blur / 2`.
    pub fn css(offset_x: f32, offset_y: f32, blur: f32, spread: f32, color: Color) -> Self {
        Self {
            offset: Point::new(offset_x, offset_y),
            sigma: blur / 2.0,
            spread,
            color,
        }
        .effective()
    }

    /// Sets `spread` (dp, can be negative; not finite ⇒ 0).
    #[must_use]
    pub fn with_spread(mut self, spread: f32) -> Self {
        self.spread = spread;
        self.effective()
    }

    /// Bản đã kẹp (dùng ở hàm dựng và lúc vẽ): σ vào `[0, MAX_EFFECT_SIGMA_DP]` (NaN ⇒ 0), `offset`/`spread`
    /// không hữu hạn ⇒ 0. Màu giữ nguyên.
    pub(crate) fn effective(self) -> Self {
        Self {
            offset: Point::new(finite_or_zero(self.offset.x), finite_or_zero(self.offset.y)),
            sigma: clamp_sigma(self.sigma),
            spread: finite_or_zero(self.spread),
            color: self.color,
        }
    }
}

mod color_matrix;
mod entry;

#[cfg(test)]
pub(crate) use color_matrix::ColorMatrix;
pub(crate) use color_matrix::LUMA;
#[cfg(test)]
pub(crate) use entry::Noise;
pub(crate) use entry::{BackdropFilter, EffectEntry, EffectList};

/// Số bộ lọc nội dung tối đa trong danh sách hiệu ứng của một lớp (ADR 0019 QĐ-6, đề xuất Q17). `Backdrop` và
/// `Refraction` không tính vào trần này.
pub(crate) const MAX_EFFECTS_PER_LAYER: usize = 4;

/// Độ dài lớn nhất của một danh sách hợp lệ: đủ bộ lọc nội dung, một `Backdrop` và một `Refraction`. Danh sách dài hơn
/// luôn trái một luật đếm của [`check_chain`].
const MAX_CHAIN_LEN: usize = MAX_EFFECTS_PER_LAYER + 2;

/// σ (dp) vào `[0, MAX_EFFECT_SIGMA_DP]`; NaN và số âm (kể cả −∞) thành 0.
fn clamp_sigma(sigma: f32) -> f32 {
    // NaN và số âm không qua phép so sánh.
    if sigma >= 0.0 {
        sigma.min(MAX_EFFECT_SIGMA_DP)
    } else {
        0.0
    }
}

/// `v` nếu hữu hạn, ngược lại 0.
fn finite_or_zero(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

/// Một bộ lọc nội dung của lớp (ADR 0019 4.4, QĐ-6), áp theo thứ tự trong danh sách lên ảnh của lớp:
/// `LayerPrimitive::with_effects`.
///
/// Chưa công khai: cả kiểu, `Blur`, `DropShadow` và `with_effects` mở một đợt khi bộ vẽ chạy được chúng cùng
/// mọi phương án lùi. Tới đó chỉ là dữ liệu.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub(crate) enum Effect {
    /// Làm mờ ảnh.
    Blur(Blur),
    /// Bóng của ảnh, vẽ dưới ảnh.
    DropShadow(DropShadow),
}

impl Effect {
    /// Bản đã kẹp ([`Blur::effective`], [`DropShadow::effective`]).
    pub(crate) fn effective(self) -> Self {
        match self {
            Self::Blur(blur) => Self::Blur(blur.effective()),
            Self::DropShadow(shadow) => Self::DropShadow(shadow.effective()),
        }
    }

    /// Thẻ loại cho [`check_chain`].
    pub(crate) fn kind(&self) -> EffectKind {
        match self {
            Self::Blur(_) => EffectKind::Blur,
            Self::DropShadow(_) => EffectKind::DropShadow,
        }
    }

    /// Mọi kênh màu hữu hạn (bước không có màu: luôn đúng). Màu không có giá trị trung tính để kẹp, nên
    /// `with_effects` từ chối thay vì sửa (Q-B15).
    pub(crate) fn has_finite_color(&self) -> bool {
        match self {
            Self::Blur(_) => true,
            Self::DropShadow(DropShadow { color, .. }) => [color.r, color.g, color.b, color.a]
                .iter()
                .all(|v| v.is_finite()),
        }
    }
}

impl From<Blur> for Effect {
    fn from(blur: Blur) -> Self {
        Self::Blur(blur)
    }
}

impl From<DropShadow> for Effect {
    fn from(shadow: DropShadow) -> Self {
        Self::DropShadow(shadow)
    }
}

/// Làm mờ Gaussian ảnh của lớp (CSS `filter: blur()`).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub(crate) struct Blur {
    /// Độ lệch chuẩn (dp), kẹp vào `[0, MAX_EFFECT_SIGMA_DP]`, NaN ⇒ 0.
    pub(crate) sigma: f32,
}

// Hiện chỉ test dựng hiệu ứng.
#[cfg_attr(not(test), allow(dead_code))]
impl Blur {
    /// Làm mờ với độ lệch chuẩn `sigma` (dp).
    pub(crate) fn new(sigma: f32) -> Self {
        Self { sigma }.effective()
    }

    /// Tham số như CSS `blur(radius)`: σ = `radius`, **không** chia đôi (khác [`DropShadow::css`]).
    pub(crate) fn css(radius: f32) -> Self {
        Self::new(radius)
    }
}

impl Blur {
    /// Bản đã kẹp σ (dùng ở hàm dựng và lúc `with_effects` lưu: trường gán thẳng được).
    fn effective(self) -> Self {
        Self {
            sigma: clamp_sigma(self.sigma),
        }
    }
}

/// Bóng đổ của ảnh của lớp (CSS `filter: drop-shadow()`): kênh alpha làm mờ, dịch, tô màu, ghép dưới ảnh.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub(crate) struct DropShadow {
    /// Vectơ dịch (dp). Thành phần không hữu hạn ⇒ 0.
    pub(crate) offset: Point,
    /// Độ lệch chuẩn (dp), kẹp vào `[0, MAX_EFFECT_SIGMA_DP]`, NaN ⇒ 0.
    pub(crate) sigma: f32,
    /// Màu (sRGB, alpha thẳng). Hàm dựng giữ nguyên; kênh không hữu hạn bị `with_effects` từ chối.
    pub(crate) color: Color,
}

// Hiện chỉ test dựng hiệu ứng.
#[cfg_attr(not(test), allow(dead_code))]
impl DropShadow {
    /// Bóng dịch `offset`, độ lệch chuẩn `sigma` (dp), màu `color`.
    pub(crate) fn new(offset: Point, sigma: f32, color: Color) -> Self {
        Self {
            offset,
            sigma,
            color,
        }
        .effective()
    }

    /// Tham số như CSS `drop-shadow()`: σ = `blur / 2`.
    pub(crate) fn css(offset_x: f32, offset_y: f32, blur: f32, color: Color) -> Self {
        Self::new(Point::new(offset_x, offset_y), blur / 2.0, color)
    }
}

impl DropShadow {
    /// Bản đã kẹp σ và `offset`, màu giữ nguyên (dùng ở hàm dựng và lúc `with_effects` lưu).
    fn effective(self) -> Self {
        Self {
            offset: Point::new(finite_or_zero(self.offset.x), finite_or_zero(self.offset.y)),
            sigma: clamp_sigma(self.sigma),
            color: self.color,
        }
    }
}

/// Thẻ loại hiệu ứng của ADR 0019, gồm cả loại chưa có biến thể ở [`Effect`]: luật cấu trúc của danh sách viết một
/// lần ở [`check_chain`] (Q-B1); thêm loại mới thì chỉ thêm biến thể và `kind()`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EffectKind {
    /// [`Blur`].
    Blur,
    /// [`DropShadow`].
    DropShadow,
    /// [`BackdropFilter`], chưa ở [`Effect`].
    Backdrop,
    /// [`color_matrix::ColorMatrix`], chưa ở [`Effect`].
    ColorMatrix,
    /// [`entry::Noise`], chưa ở [`Effect`].
    Noise,
    /// Khúc xạ.
    #[cfg_attr(not(test), allow(dead_code))]
    Refraction,
}

impl EffectKind {
    /// Bộ lọc nội dung, tức loại tính vào [`MAX_EFFECTS_PER_LAYER`].
    pub(crate) fn is_content_filter(self) -> bool {
        match self {
            Self::Blur | Self::DropShadow | Self::ColorMatrix | Self::Noise => true,
            Self::Backdrop | Self::Refraction => false,
        }
    }
}

/// Luật cấu trúc của danh sách hiệu ứng (ADR 0019 QĐ-9 bảng 1); `has_shape`: lớp đã có hình. Lỗi là lý do.
pub(crate) fn check_chain(kinds: &[EffectKind], has_shape: bool) -> Result<(), &'static str> {
    let count = |kind| kinds.iter().filter(|k| **k == kind).count();
    let backdrops = count(EffectKind::Backdrop);
    let refractions = count(EffectKind::Refraction);
    if kinds.iter().filter(|k| k.is_content_filter()).count() > MAX_EFFECTS_PER_LAYER {
        Err("more than 4 content filters")
    } else if backdrops > 1 {
        Err("more than one Backdrop")
    } else if refractions > 1 {
        Err("more than one Refraction")
    } else if refractions > backdrops {
        Err("Refraction without Backdrop")
    } else if backdrops > 0 && !has_shape {
        Err("Backdrop needs a layer shape (call with_shape first)")
    } else {
        Ok(())
    }
}

/// Đọc danh sách hiệu ứng rồi kiểm bằng [`check_chain`]; `kind` là thẻ của một phần tử. Đọc tối đa
/// `MAX_CHAIN_LEN + 1` phần tử: đủ để từ chối mọi danh sách quá dài, nên không cắt im lặng danh sách nào, và iterator
/// vô hạn trả lỗi chứ không treo.
pub(crate) fn collect_chain<T>(
    items: impl IntoIterator<Item = T>,
    kind: impl Fn(&T) -> EffectKind,
    has_shape: bool,
) -> Result<Vec<T>, &'static str> {
    let items: Vec<T> = items.into_iter().take(MAX_CHAIN_LEN + 1).collect();
    let kinds: Vec<EffectKind> = items.iter().map(kind).collect();
    check_chain(&kinds, has_shape)?;
    Ok(items)
}

const _: () = assert!(
    MAX_EFFECTS_PER_LAYER == 4,
    "thông điệp của check_chain ghi số 4"
);

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color::new(1.0, 0.0, 0.0, 0.5);

    /// X3 (phần bóng): `css` có σ = blur / 2 và bằng `new` + `with_spread`.
    #[test]
    fn css_halves_the_blur_and_matches_new() {
        let css = BoxShadow::css(3.0, -5.0, 9.0, 2.0, RED);
        assert_eq!(css.sigma, 4.5);
        assert_eq!(css.offset, Point::new(3.0, -5.0));
        assert_eq!(
            css,
            BoxShadow::new(Point::new(3.0, -5.0), 4.5, RED).with_spread(2.0)
        );
        assert_eq!(BoxShadow::new(Point::new(0.0, 0.0), 1.0, RED).spread, 0.0);
    }

    #[test]
    fn constructors_clamp_sigma() {
        let at = |sigma| BoxShadow::new(Point::new(0.0, 0.0), sigma, RED).sigma;
        assert_eq!(at(f32::NAN), 0.0);
        assert_eq!(at(-3.0), 0.0);
        assert_eq!(at(f32::NEG_INFINITY), 0.0);
        assert_eq!(at(f32::INFINITY), MAX_EFFECT_SIGMA_DP);
        assert_eq!(at(64.5), MAX_EFFECT_SIGMA_DP);
        assert_eq!(at(64.0), 64.0);
        assert_eq!(at(0.3), 0.3);
        assert_eq!(BoxShadow::css(0.0, 0.0, 200.0, 0.0, RED).sigma, 64.0);
        assert_eq!(BoxShadow::css(0.0, 0.0, f32::NAN, 0.0, RED).sigma, 0.0);
    }

    #[test]
    fn non_finite_offset_and_spread_become_zero() {
        let s = BoxShadow::css(f32::NAN, f32::INFINITY, 2.0, f32::NEG_INFINITY, RED);
        assert_eq!((s.offset, s.spread), (Point::new(0.0, 0.0), 0.0));
        let s = BoxShadow::new(Point::new(f32::NEG_INFINITY, 7.0), 1.0, RED).with_spread(f32::NAN);
        assert_eq!((s.offset, s.spread), (Point::new(0.0, 7.0), 0.0));
        // Hữu hạn (kể cả rất lớn, âm) giữ nguyên.
        let s = BoxShadow::new(Point::new(-1e30, 1e30), 1.0, RED).with_spread(-1e30);
        assert_eq!((s.offset, s.spread), (Point::new(-1e30, 1e30), -1e30));
    }

    /// Kẹp lúc vẽ: trường công khai gán thẳng (trong crate, như bên ngoài gán sau khi dựng) vẫn được kẹp.
    #[test]
    fn effective_clamps_fields_assigned_directly() {
        let mut s = BoxShadow::new(Point::new(1.0, 2.0), 1.0, RED);
        s.sigma = f32::NAN;
        s.offset = Point::new(f32::NAN, 2.0);
        s.spread = f32::INFINITY;
        let e = s.effective();
        assert_eq!(
            (e.sigma, e.offset, e.spread),
            (0.0, Point::new(0.0, 2.0), 0.0)
        );
        s.sigma = 1e6;
        assert_eq!(s.effective().sigma, MAX_EFFECT_SIGMA_DP);
        // Màu không bị kẹp.
        s.color = Color::new(2.0, -1.0, 0.5, 0.25);
        assert_eq!(s.effective().color, s.color);
    }

    /// X1 (phần `Blur`, `DropShadow`): hàm dựng kẹp σ và offset như `BoxShadow`, giữ nguyên màu.
    #[test]
    fn effect_ctor_clamps() {
        for (raw, want) in [
            (f32::NAN, 0.0),
            (-3.0, 0.0),
            (f32::NEG_INFINITY, 0.0),
            (f32::INFINITY, MAX_EFFECT_SIGMA_DP),
            (64.5, MAX_EFFECT_SIGMA_DP),
            (64.0, 64.0),
            (0.3, 0.3),
        ] {
            assert_eq!(Blur::new(raw).sigma, want, "Blur::new({raw})");
            let shadow = DropShadow::new(Point::new(1.0, 2.0), raw, RED);
            assert_eq!(shadow.sigma, want, "DropShadow::new σ {raw}");
        }
        for (raw, want) in [
            (f32::NAN, 0.0),
            (f32::INFINITY, 0.0),
            (f32::NEG_INFINITY, 0.0),
            (-1e30, -1e30),
            (3e38, 3e38),
        ] {
            let x = DropShadow::new(Point::new(raw, 7.0), 1.0, RED).offset;
            let y = DropShadow::new(Point::new(7.0, raw), 1.0, RED).offset;
            assert_eq!((x, y), (Point::new(want, 7.0), Point::new(7.0, want)));
        }
        let odd = Color::new(2.0, -1.0, f32::INFINITY, 0.25);
        assert_eq!(DropShadow::new(Point::new(0.0, 0.0), 1.0, odd).color, odd);
    }

    /// X3 (phần `Blur`, `DropShadow`): `Blur::css(r)` có σ = r, `DropShadow::css` có σ = blur / 2; cả hai vẫn kẹp.
    #[test]
    fn effect_css_matches_new() {
        assert_eq!(Blur::css(9.0), Blur::new(9.0));
        assert_eq!(Blur::css(1e9).sigma, MAX_EFFECT_SIGMA_DP);
        assert_eq!(Blur::css(f32::NAN).sigma, 0.0);
        assert_eq!(
            DropShadow::css(3.0, -5.0, 9.0, RED),
            DropShadow::new(Point::new(3.0, -5.0), 4.5, RED)
        );
        let clamped = DropShadow::css(f32::NAN, 1.0, 200.0, RED);
        assert_eq!(
            (clamped.offset, clamped.sigma),
            (Point::new(0.0, 1.0), MAX_EFFECT_SIGMA_DP)
        );
    }

    /// X2 ở mức thẻ (Q-B1): mọi luật cấu trúc của ADR 0019 QĐ-9 bảng 1, kể cả luật chưa dựng được từ `Effect`.
    #[test]
    fn check_chain_rejects_every_structural_error() {
        use EffectKind::{Backdrop, Blur, ColorMatrix, DropShadow, Noise, Refraction};
        for (kinds, has_shape) in [
            (&[][..], false),
            (&[Blur, DropShadow, ColorMatrix, Noise], false),
            (&[Backdrop], true),
            (&[Refraction, Backdrop], true),
            (
                &[Blur, Backdrop, DropShadow, Refraction, ColorMatrix, Noise],
                true,
            ),
        ] {
            assert_eq!(check_chain(kinds, has_shape), Ok(()), "{kinds:?}");
        }
        for (kinds, has_shape, reason) in [
            (&[Blur; 5][..], true, "content filters"),
            (
                &[Blur, DropShadow, ColorMatrix, Noise, Blur],
                false,
                "content filters",
            ),
            (&[Backdrop, Backdrop], true, "more than one Backdrop"),
            (
                &[Backdrop, Refraction, Refraction],
                true,
                "more than one Refraction",
            ),
            (&[Refraction], true, "Refraction without Backdrop"),
            (&[Backdrop], false, "needs a layer shape"),
            (&[Backdrop, Refraction], false, "needs a layer shape"),
        ] {
            let error = check_chain(kinds, has_shape).expect_err("phải lỗi");
            assert!(error.contains(reason), "{kinds:?}: {error}");
        }
    }

    /// Danh sách hợp lệ dài nhất (bốn bộ lọc, `Backdrop`, `Refraction`) được giữ đủ, ở mọi vị trí của hai loại
    /// không phải bộ lọc; thêm một phần tử bất kỳ là lỗi, không phải bị cắt im lặng. Iterator vô hạn trả lỗi.
    #[test]
    fn collect_chain_never_drops_entries_silently() {
        use EffectKind::{Backdrop, Blur, ColorMatrix, DropShadow, Noise, Refraction};
        let collect = |kinds: &[EffectKind]| collect_chain(kinds.iter().copied(), |k| *k, true);
        for longest in [
            [Blur, DropShadow, ColorMatrix, Noise, Backdrop, Refraction],
            [Backdrop, Refraction, Blur, DropShadow, ColorMatrix, Noise],
            [Blur, Backdrop, DropShadow, ColorMatrix, Refraction, Noise],
        ] {
            assert_eq!(collect(&longest), Ok(longest.to_vec()));
            for extra in [Blur, DropShadow, ColorMatrix, Noise, Backdrop, Refraction] {
                let mut kinds = longest.to_vec();
                kinds.push(extra);
                assert!(collect(&kinds).is_err(), "{kinds:?}");
            }
        }
        for kind in [Blur, Backdrop, Refraction] {
            let endless = collect_chain(std::iter::repeat(kind), |k| *k, true);
            assert!(endless.is_err(), "{kind:?}");
        }
    }

    /// Trần `MAX_EFFECTS_PER_LAYER` chỉ tính bộ lọc nội dung (ADR 0019 QĐ-6), không tính `Backdrop`, `Refraction`.
    #[test]
    fn effects_kind_counts_content_filters() {
        use EffectKind::{Backdrop, Blur, ColorMatrix, DropShadow, Noise, Refraction};
        for kind in [Blur, DropShadow, ColorMatrix, Noise] {
            assert!(kind.is_content_filter(), "{kind:?}");
        }
        for kind in [Backdrop, Refraction] {
            assert!(!kind.is_content_filter(), "{kind:?}");
        }
    }
}
