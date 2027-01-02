//! Nét của một hình: điểm, lệnh, hộp bao, và các hình cơ bản.

use std::ops::{Add, Mul, Sub};

/// Tay đòn của đường cong bậc ba thay cho một phần tư đường tròn bán kính 1.
const QUARTER: f32 = 0.551_915;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(super) struct Point {
    pub(super) x: f32,
    pub(super) y: f32,
}

impl Point {
    pub(super) const ZERO: Self = Self::new(0.0, 0.0);

    pub(super) const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub(super) fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y
    }

    /// Dương khi `other` ở phía bên trái của `self`, trục y hướng lên.
    pub(super) fn cross(self, other: Self) -> f32 {
        self.x * other.y - self.y * other.x
    }

    pub(super) fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    /// Điểm ở phần `t` của đoạn từ `self` tới `to`.
    pub(super) fn lerp(self, to: Self, t: f32) -> Self {
        self + (to - self) * t
    }
}

impl From<(f32, f32)> for Point {
    fn from((x, y): (f32, f32)) -> Self {
        Self { x, y }
    }
}

impl Add for Point {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self::new(self.x + other.x, self.y + other.y)
    }
}

impl Sub for Point {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self::new(self.x - other.x, self.y - other.y)
    }
}

impl Mul<f32> for Point {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Command {
    MoveTo(Point),
    LineTo(Point),
    QuadTo(Point, Point),
    CurveTo(Point, Point, Point),
    Close,
}

impl Command {
    /// Mọi điểm của lệnh, kể cả điểm điều khiển.
    pub(super) fn points(&self) -> impl Iterator<Item = Point> {
        let points = match *self {
            Self::MoveTo(p) | Self::LineTo(p) => [Some(p), None, None],
            Self::QuadTo(c, p) => [Some(c), Some(p), None],
            Self::CurveTo(c0, c1, p) => [Some(c0), Some(c1), Some(p)],
            Self::Close => [None; 3],
        };
        points.into_iter().flatten()
    }

    pub(super) fn map(self, to: impl Fn(Point) -> Point) -> Self {
        match self {
            Self::MoveTo(p) => Self::MoveTo(to(p)),
            Self::LineTo(p) => Self::LineTo(to(p)),
            Self::QuadTo(c, p) => Self::QuadTo(to(c), to(p)),
            Self::CurveTo(c0, c1, p) => Self::CurveTo(to(c0), to(c1), to(p)),
            Self::Close => Self::Close,
        }
    }
}

/// Luật biết điểm nào nằm trong hình.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Rule {
    NonZero,
    EvenOdd,
}

/// Hộp bao của mọi điểm, kể cả điểm điều khiển: góc nhỏ nhất và lớn nhất. Hình không có điểm nào: cả hai là gốc toạ độ.
pub(super) fn bounds<'a>(commands: impl IntoIterator<Item = &'a Command>) -> (Point, Point) {
    let mut points = commands.into_iter().flat_map(Command::points);
    let Some(first) = points.next() else {
        return (Point::ZERO, Point::ZERO);
    };
    points.fold((first, first), |(min, max), p| {
        (
            Point::new(min.x.min(p.x), min.y.min(p.y)),
            Point::new(max.x.max(p.x), max.y.max(p.y)),
        )
    })
}

/// Hộp pixel của ảnh một glyph, trục y hướng lên: `top` là cạnh trên so với đường cơ sở.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PixelBox {
    pub(super) left: i32,
    pub(super) top: i32,
    pub(super) width: u32,
    pub(super) height: u32,
}

impl PixelBox {
    /// Hộp của ảnh mặt nạ: hộp bao dời theo phần lẻ `offset` của vị trí bút, rồi nới ra pixel nguyên.
    pub(super) fn of_mask(commands: &[Command], offset: Point) -> Self {
        let (min, max) = bounds(commands);
        let (min, max) = (min + offset, max + offset);
        let (left, bottom) = (min.x.floor(), min.y.floor());
        let (width, height) = ((max.x.ceil() - left) as u32, (max.y.ceil() - bottom) as u32);
        Self {
            left: left as i32,
            top: (bottom + height as f32) as i32,
            width,
            height,
        }
    }
}

pub(super) fn add_rect(out: &mut Vec<Command>, (x, y): (f32, f32), width: f32, height: f32) {
    out.extend([
        Command::MoveTo(Point::new(x, y)),
        Command::LineTo(Point::new(x + width, y)),
        Command::LineTo(Point::new(x + width, y + height)),
        Command::LineTo(Point::new(x, y + height)),
        Command::Close,
    ]);
}

/// Hình chữ nhật có góc là một phần tư ellipse; bán kính không vượt nửa cạnh.
pub(super) fn add_round_rect(
    out: &mut Vec<Command>,
    (x, y): (f32, f32),
    width: f32,
    height: f32,
    (rx, ry): (f32, f32),
) {
    let (rx, ry) = (rx.min(width / 2.0), ry.min(height / 2.0));
    let (hx, hy) = (rx - rx * QUARTER, ry - ry * QUARTER);
    let (right, bottom) = (x + width, y + height);
    let p = Point::new;
    out.extend([
        Command::MoveTo(p(x + rx, y)),
        Command::LineTo(p(right - rx, y)),
        Command::CurveTo(p(right - hx, y), p(right, y + hy), p(right, y + ry)),
        Command::LineTo(p(right, bottom - ry)),
        Command::CurveTo(
            p(right, bottom - hy),
            p(right - hx, bottom),
            p(right - rx, bottom),
        ),
        Command::LineTo(p(x + rx, bottom)),
        Command::CurveTo(p(x + hx, bottom), p(x, bottom - hy), p(x, bottom - ry)),
        Command::LineTo(p(x, y + ry)),
        Command::CurveTo(p(x, y + hy), p(x + hx, y), p(x + rx, y)),
        Command::Close,
    ]);
}

pub(super) fn add_ellipse(out: &mut Vec<Command>, (x, y): (f32, f32), rx: f32, ry: f32) {
    let (kx, ky) = (rx * QUARTER, ry * QUARTER);
    let p = |dx: f32, dy: f32| Point::new(x + dx, y + dy);
    out.extend([
        Command::MoveTo(p(rx, 0.0)),
        Command::CurveTo(p(rx, ky), p(kx, ry), p(0.0, ry)),
        Command::CurveTo(p(-kx, ry), p(-rx, ky), p(-rx, 0.0)),
        Command::CurveTo(p(-rx, -ky), p(-kx, -ry), p(0.0, -ry)),
        Command::CurveTo(p(kx, -ry), p(rx, -ky), p(rx, 0.0)),
        Command::Close,
    ]);
}

/// Cung ellipse từ `from` tới `to` của lệnh `A` trong SVG (đặc tả SVG 2, phụ lục B.2.4): hai điểm khác nhau, bán kính dương,
/// trục x của ellipse quay `degrees` độ. Bán kính quá nhỏ thì được phóng vừa đủ.
pub(super) fn add_arc(
    out: &mut Vec<Command>,
    from: Point,
    (rx, ry): (f32, f32),
    degrees: f32,
    (large, sweep): (bool, bool),
    to: Point,
) {
    use std::f64::consts::{FRAC_PI_2, TAU};
    // `f64`: cung rất phẳng có tâm rất xa.
    let wide = |p: Point| (f64::from(p.x), f64::from(p.y));
    let ((x0, y0), (x1, y1)) = (wide(from), wide(to));
    let (mut rx, mut ry) = (f64::from(rx), f64::from(ry));
    let (sin, cos) = f64::from(degrees).to_radians().sin_cos();
    let (hx, hy) = ((x0 - x1) / 2.0, (y0 - y1) / 2.0);
    let (px, py) = (cos * hx + sin * hy, cos * hy - sin * hx);
    let reach = (px / rx).powi(2) + (py / ry).powi(2);
    if reach > 1.0 {
        (rx, ry) = (rx * reach.sqrt(), ry * reach.sqrt());
    }
    let (ux, uy) = (px / rx, py / ry);
    let square = ux * ux + uy * uy;
    let side = if large == sweep { -1.0 } else { 1.0 };
    let k = side * ((1.0 - square) / square).max(0.0).sqrt();
    // Tâm trong hệ mà ellipse là đường tròn đơn vị, gốc ở giữa hai điểm.
    let (cx, cy) = (k * uy, -k * ux);
    let start = (uy - cy).atan2(ux - cx);
    let mut turn = (-uy - cy).atan2(-ux - cx) - start;
    if sweep && turn < 0.0 {
        turn += TAU;
    } else if !sweep && turn > 0.0 {
        turn -= TAU;
    }
    let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let at = |x: f64, y: f64| {
        let (x, y) = ((x + cx) * rx, (y + cy) * ry);
        Point::new(
            (mx + cos * x - sin * y) as f32,
            (my + sin * x + cos * y) as f32,
        )
    };
    if !(start.is_finite() && turn.is_finite()) {
        out.push(Command::LineTo(to));
        return;
    }
    let count = ((turn.abs() / FRAC_PI_2 - 1e-6).ceil()).clamp(1.0, 4.0) as u32;
    let step = turn / f64::from(count);
    let arm = 4.0 / 3.0 * (step / 4.0).tan();
    let (mut s0, mut c0) = start.sin_cos();
    for i in 1..=count {
        let (s1, c1) = (start + step * f64::from(i)).sin_cos();
        let end = if i == count { to } else { at(c1, s1) };
        out.push(Command::CurveTo(
            at(c0 - arm * s0, s0 + arm * c0),
            at(c1 + arm * s1, s1 - arm * c1),
            end,
        ));
        (s0, c0) = (s1, c1);
    }
}

#[cfg(test)]
mod tests;
