//! Geometry types in logical units (dp).

/// A point in logical space (dp).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// The x coordinate (dp).
    pub x: f32,
    /// The y coordinate (dp).
    pub y: f32,
}

/// A size in logical space (dp).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    /// The width (dp).
    pub width: f32,
    /// The height (dp).
    pub height: f32,
}

/// A rectangle given by its top-left corner and its size (dp).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// The top-left corner.
    pub origin: Point,
    /// The size.
    pub size: Size,
}

/// Insets on the four sides (dp).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EdgeInsets {
    /// The left inset (dp).
    pub left: f32,
    /// The top inset (dp).
    pub top: f32,
    /// The right inset (dp).
    pub right: f32,
    /// The bottom inset (dp).
    pub bottom: f32,
}

impl Point {
    /// Creates a point.
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl Size {
    /// Creates a size.
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

impl Rect {
    /// Creates a rectangle.
    pub const fn new(origin: Point, size: Size) -> Self {
        Self { origin, size }
    }

    /// Whether the point is inside the rectangle (the top and left edges count, the bottom and right edges do not).
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.origin.x
            && p.y >= self.origin.y
            && p.x < self.origin.x + self.size.width
            && p.y < self.origin.y + self.size.height
    }
}

impl EdgeInsets {
    /// No insets.
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    /// Creates insets in the order left, top, right, bottom.
    pub const fn new(left: f32, top: f32, right: f32, bottom: f32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }
}

/// How far text or a path is zoomed when it is drawn, apart from the scale of the window.
///
/// The zoom is applied after text is laid out and after a path is turned into triangles, so changing it alone
/// repeats neither. It has two parts:
///
/// - [`factor`](Self::factor): the size on screen. 1 is the size as written, 8 is 800 %.
/// - [`detail`](Self::detail): the factor for which glyph images and triangles are made. When it equals the
///   factor the result is sharp. When it differs, the images and triangles made for it are stretched.
///
/// While the user is zooming, keep the detail of the last sharp frame and change only the factor. When the
/// zoom stops, draw once with [`Zoom::new`]:
///
/// ```
/// use pavo_engine::geometry::Zoom;
///
/// // Zooming from 100 % to 250 %: nothing is rebuilt.
/// let moving = Zoom::new(2.5).with_detail(1.0);
/// assert_eq!((moving.factor(), moving.detail()), (2.5, 1.0));
/// // The zoom stopped: sharp again.
/// assert_eq!(Zoom::new(2.5).detail(), 2.5);
/// ```
///
/// Both parts must be finite and greater than 0. Otherwise the primitive is not drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    factor: f32,
    detail: f32,
}

impl Zoom {
    /// No zoom.
    pub const ONE: Self = Self::new(1.0);

    /// Sharp at `factor`: the detail equals the factor.
    pub const fn new(factor: f32) -> Self {
        Self {
            factor,
            detail: factor,
        }
    }

    /// Stretches what was made for the factor `detail` instead of making it again.
    #[must_use]
    pub const fn with_detail(mut self, detail: f32) -> Self {
        self.detail = detail;
        self
    }

    /// The size on screen relative to the size as written.
    pub const fn factor(self) -> f32 {
        self.factor
    }

    /// The factor for which glyph images and triangles are made.
    pub const fn detail(self) -> f32 {
        self.detail
    }

    /// Lưới dựng ở `detail` phải kéo giãn bao nhiêu lần để ra `factor` (đúng 1 khi hai số bằng nhau). `None`: mức phóng
    /// không dùng được, hình không được vẽ.
    pub(crate) fn stretch(self) -> Option<f64> {
        let usable = |v: f32| v.is_finite() && v > 0.0;
        (usable(self.factor) && usable(self.detail))
            .then(|| f64::from(self.factor) / f64::from(self.detail))
    }
}

impl Default for Zoom {
    fn default() -> Self {
        Self::ONE
    }
}

/// An RGBA colour, each channel in [0, 1], in the sRGB space (the renderer converts to linear by itself).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    /// Red.
    pub r: f32,
    /// Green.
    pub g: f32,
    /// Blue.
    pub b: f32,
    /// Opacity (1 = fully opaque).
    pub a: f32,
}

impl Color {
    /// Opaque black.
    pub const BLACK: Self = Self::rgb(0.0, 0.0, 0.0);
    /// Opaque white.
    pub const WHITE: Self = Self::rgb(1.0, 1.0, 1.0);

    /// Creates a colour with alpha.
    pub const fn new(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { r, g, b, a }
    }

    /// Creates an opaque colour (alpha = 1).
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { r, g, b, a: 1.0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_edges() {
        let r = Rect::new(Point::new(10.0, 10.0), Size::new(20.0, 10.0));
        assert!(r.contains(Point::new(10.0, 10.0)));
        assert!(r.contains(Point::new(29.9, 19.9)));
        assert!(!r.contains(Point::new(30.0, 15.0)));
        assert!(!r.contains(Point::new(9.9, 15.0)));
    }

    #[test]
    fn rgb_is_opaque() {
        assert_eq!(Color::rgb(0.1, 0.2, 0.3).a, 1.0);
    }
}
