//! Luật tô, kiểu nét và [`PathStyle`].

use crate::error::Error;

use super::dash::Dash;

/// Quy tắc tô.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FillRule {
    /// Vùng có số vòng quấn khác 0.
    NonZero,
    /// Vùng bị cắt qua số lần lẻ.
    EvenOdd,
}

/// Kiểu nối hai đoạn của nét.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineJoin {
    /// Nhọn (vượt `miter_limit` thì thành `Bevel`).
    Miter,
    /// Tròn.
    Round,
    /// Cắt vát.
    Bevel,
}

/// Kiểu đầu nét của đường con mở.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineCap {
    /// Cắt phẳng đúng tại đầu mút.
    Butt,
    /// Nửa tròn.
    Round,
    /// Nửa hình vuông kéo dài nửa độ rộng.
    Square,
}

/// Kiểu nét: độ rộng (dp), nối, đầu nét, giới hạn miter.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct StrokeStyle {
    /// Độ rộng (dp), hữu hạn và `> 0`.
    pub width: f32,
    /// Kiểu nối.
    pub join: LineJoin,
    /// Kiểu đầu nét.
    pub cap: LineCap,
    /// Tỉ lệ miter/nửa-độ-rộng tối đa trước khi chuyển sang `Bevel`; hữu hạn và `>= 1`.
    pub miter_limit: f32,
    /// Dash pattern, `None` for a solid stroke (**Experimental**).
    pub dash: Option<Dash>,
}

impl StrokeStyle {
    /// Nét liền độ rộng `width` dp, nối `Miter`, đầu `Butt`, miter limit 4.
    ///
    /// Lỗi ([`Error::InvalidPath`]) nếu `width` không hữu hạn hoặc `<= 0`.
    pub fn new(width: f32) -> Result<Self, Error> {
        if !width.is_finite() || width <= 0.0 {
            return Err(Error::InvalidPath(format!(
                "stroke width {width} must be finite and positive"
            )));
        }
        Ok(Self {
            width,
            join: LineJoin::Miter,
            cap: LineCap::Butt,
            miter_limit: 4.0,
            dash: None,
        })
    }

    /// Draws the stroke as dashes (**Experimental**).
    #[must_use]
    pub const fn with_dash(mut self, dash: Dash) -> Self {
        self.dash = Some(dash);
        self
    }

    /// Đặt kiểu nối.
    #[must_use]
    pub const fn with_join(mut self, join: LineJoin) -> Self {
        self.join = join;
        self
    }

    /// Đặt kiểu đầu nét.
    #[must_use]
    pub const fn with_cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }

    /// Đặt giới hạn miter. Lỗi nếu không hữu hạn hoặc `< 1`.
    pub fn with_miter_limit(mut self, miter_limit: f32) -> Result<Self, Error> {
        if !miter_limit.is_finite() || miter_limit < 1.0 {
            return Err(Error::InvalidPath(format!(
                "miter limit {miter_limit} must be finite and at least 1"
            )));
        }
        self.miter_limit = miter_limit;
        Ok(self)
    }
}

/// Cách vẽ một [`Path`](super::Path): tô theo luật, hay vẽ nét theo kiểu.
///
/// Enum `#[non_exhaustive]`: bên ngoài crate `match` phải có nhánh `_`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum PathStyle {
    /// Tô vùng trong theo luật tô.
    Fill(FillRule),
    /// Vẽ nét theo kiểu nét.
    Stroke(StrokeStyle),
}

/// Tên nội bộ cũ của [`PathStyle`] (cache và bộ dựng lưới dùng).
pub(crate) type MeshStyle = PathStyle;
