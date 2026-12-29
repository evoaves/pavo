//! Luật tô, kiểu nét và [`PathStyle`].

use crate::error::Error;

use super::dash::Dash;

/// The fill rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum FillRule {
    /// The area with a winding number other than 0.
    NonZero,
    /// The area that is crossed an odd number of times.
    EvenOdd,
}

/// How two segments of a stroke are joined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineJoin {
    /// Sharp (beyond `miter_limit` it becomes `Bevel`).
    Miter,
    /// Round.
    Round,
    /// Bevelled.
    Bevel,
}

/// How the ends of an open subpath of a stroke look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum LineCap {
    /// Cut flat exactly at the end point.
    Butt,
    /// A half circle.
    Round,
    /// A half square that extends by half of the width.
    Square,
}

/// The stroke style: width (dp), join, cap, miter limit.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct StrokeStyle {
    /// Width (dp), finite and `> 0`.
    pub width: f32,
    /// The join style.
    pub join: LineJoin,
    /// The cap style.
    pub cap: LineCap,
    /// The maximum ratio of miter to half width before it becomes `Bevel`; finite and `>= 1`.
    pub miter_limit: f32,
    /// Dash pattern, `None` for a solid stroke (**Experimental**).
    pub dash: Option<Dash>,
}

impl StrokeStyle {
    /// A solid stroke of width `width` dp, `Miter` join, `Butt` cap, miter limit 4.
    ///
    /// Error ([`Error::InvalidPath`]) if `width` is not finite or is `<= 0`.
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

    /// Sets the join style.
    #[must_use]
    pub const fn with_join(mut self, join: LineJoin) -> Self {
        self.join = join;
        self
    }

    /// Sets the cap style.
    #[must_use]
    pub const fn with_cap(mut self, cap: LineCap) -> Self {
        self.cap = cap;
        self
    }

    /// Sets the miter limit. Error if it is not finite or is `< 1`.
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

/// How to draw a [`Path`](super::Path): fill by a rule, or stroke with a style.
///
/// The enum is `#[non_exhaustive]`: outside the crate a `match` must have a `_` arm.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum PathStyle {
    /// Fills the inside by the fill rule.
    Fill(FillRule),
    /// Strokes with the stroke style.
    Stroke(StrokeStyle),
}

/// Tên nội bộ cũ của [`PathStyle`] (cache và bộ dựng lưới dùng).
pub(crate) type MeshStyle = PathStyle;
