//! Viền một đường: dựng hình có bề rộng quanh nó, theo đặc tả SVG 2 (mục 13.5).
//!
//! Đường được chia thành các đoạn thẳng. Mỗi đường con cho một hình kín (đường hở) hay hai hình kín (đường kín), tô theo luật khác
//! không: số vòng quấn ở mỗi điểm là số đoạn phủ nó. Ở phía trong của một chỗ nối, hai mép được cắt ở giao điểm của chúng, nên
//! phần chồng chỉ được đếm một lần; đoạn quá ngắn để cắt thì mép đi hết đoạn, và qua chính điểm nối khi cần, để không tạo lỗ.

use super::coverage::{bend, chords, cubic_at, quad_at};
use super::outline::{Command, Point};

/// Sai số cho phép của đường đã chia, và của mép ngoài của nó (pixel).
const FLATNESS: f32 = 0.01;
/// Số đoạn nhiều nhất của một đường cong.
const MAX_PARTS: u32 = 256;
/// Hai điểm gần hơn mức này là một.
const SAME: f32 = 1e-5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Cap {
    Butt,
    Round,
    Square,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Join {
    Miter,
    Round,
    Bevel,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Stroke {
    pub(super) width: f32,
    pub(super) cap: Cap,
    pub(super) join: Join,
    pub(super) miter_limit: f32,
}

/// Một đoạn của đường đã chia.
#[derive(Clone, Copy)]
struct Part {
    from: Point,
    to: Point,
    /// Hướng, dài 1.
    along: Point,
    /// Độ dài; đoạn bị chia đôi hay đoạn dài 0 ở đầu đường cong mang độ dài của đoạn kề mép với nó.
    length: f32,
    /// Chỗ nối với đoạn trước nằm giữa một đường cong, không phải một góc của hình.
    smooth: bool,
}

/// Nét quanh `path` (toạ độ pixel), tô theo luật khác không. `None` khi cần hơn `most` lệnh.
pub(super) fn stroke(path: &[Command], style: &Stroke, most: usize) -> Option<Vec<Command>> {
    let mut pen = Pen {
        radius: style.width / 2.0,
        style: *style,
        most,
        parts: Vec::new(),
        out: Vec::new(),
        back: Vec::new(),
    };
    let (mut start, mut at) = (Point::ZERO, Point::ZERO);
    // Có lệnh vẽ nào từ lần nhấc bút gần nhất không: chỉ nhấc bút thì không có nét.
    let mut drawn = false;
    for command in path {
        match *command {
            Command::MoveTo(p) => {
                pen.finish(start, drawn, false);
                (start, at, drawn) = (p, p, false);
                continue;
            }
            Command::LineTo(p) => {
                pen.line(at, p, false);
                at = p;
            }
            Command::QuadTo(c, p) => {
                let curve = [at, c, p];
                pen.curve(&curve, 2.0, |t| quad_at(curve, t));
                at = p;
            }
            Command::CurveTo(c0, c1, p) => {
                let curve = [at, c0, c1, p];
                pen.curve(&curve, 3.0, |t| cubic_at(curve, t));
                at = p;
            }
            Command::Close => {
                pen.line(at, start, false);
                pen.finish(start, true, true);
                (at, drawn) = (start, false);
                continue;
            }
        }
        drawn = true;
        if pen.is_full() {
            return None;
        }
    }
    pen.finish(start, drawn, false);
    (!pen.is_full()).then_some(pen.out)
}

struct Pen {
    radius: f32,
    style: Stroke,
    most: usize,
    /// Các đoạn của đường con hiện tại.
    parts: Vec<Part>,
    out: Vec<Command>,
    /// Mép bên phải của đường con hiện tại, từ đầu tới cuối.
    back: Vec<Command>,
}

fn left_of(along: Point) -> Point {
    Point::new(-along.y, along.x)
}

/// Góc quay từ `a` tới `b` (radian, 0..=π).
fn angle(a: Point, b: Point) -> f32 {
    a.cross(b).abs().atan2(a.dot(b))
}

impl Pen {
    fn is_full(&self) -> bool {
        self.out.len() + self.back.len() + self.parts.len() > self.most
    }

    fn line(&mut self, from: Point, to: Point, smooth: bool) {
        let way = to - from;
        let length = way.length();
        // Viết theo chiều này để `NaN` cũng bị bỏ.
        if length > SAME {
            self.parts.push(Part {
                from,
                to,
                along: way * length.recip(),
                length,
                smooth,
            });
        }
    }

    /// Góc lớn nhất mà mép ngoài còn được nối thẳng.
    fn flat_angle(&self) -> f32 {
        (8.0 * FLATNESS / self.radius).sqrt().min(0.5)
    }

    fn curve(&mut self, points: &[Point], degree: f32, at: impl Fn(f32) -> Point) {
        let (from, to) = (points[0], points[points.len() - 1]);
        let ways = || {
            let ways = points.windows(2).map(|w| w[1] - w[0]);
            ways.filter(|way| way.length() > SAME)
        };
        let (Some(first), Some(last)) = (ways().next(), ways().next_back()) else {
            return;
        };
        let turn: f32 = ways().zip(ways().skip(1)).map(|(a, b)| angle(a, b)).sum();
        let turns = (turn / self.flat_angle()).ceil() as u32;
        let count = chords(bend(points), degree, FLATNESS)
            .max(turns)
            .min(MAX_PARTS);
        let before = self.parts.len();
        let mut here = from;
        for i in 1..=count {
            let next = if i == count {
                to
            } else {
                at(i as f32 / count as f32)
            };
            self.line(here, next, true);
            if self.parts.last().is_some_and(|part| part.to == next) {
                here = next;
            }
        }
        // Hai đầu theo đúng tiếp tuyến: đoạn đầu và đoạn cuối chỉ gần đúng hướng đó, mà đầu nét và chỗ nối lộ ra hướng.
        let Some(&tail) = self.parts.get(before..).and_then(<[Part]>::last) else {
            return;
        };
        let head = self.parts[before];
        let end = |point: Point, way: Point, beside: Part, smooth| Part {
            from: point,
            to: point,
            along: way * way.length().recip(),
            length: beside.length,
            smooth,
        };
        self.parts
            .insert(before, end(head.from, first, head, false));
        self.parts.push(end(tail.to, last, tail, true));
    }

    /// Kết thúc đường con bắt đầu ở `start`.
    fn finish(&mut self, start: Point, drawn: bool, closed: bool) {
        let mut parts = std::mem::take(&mut self.parts);
        if closed && let Some(first) = parts.first_mut() {
            // Bắt đầu từ giữa một đoạn: chỗ nối cuối cùng khi đó cũng như mọi chỗ nối khác.
            let middle = first.from.lerp(first.to, 0.5);
            let half = Part {
                to: middle,
                ..*first
            };
            (first.from, first.smooth) = (middle, true);
            parts.push(half);
        }
        let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
            if drawn {
                self.dot(start);
            }
            return;
        };
        self.back.clear();
        let radius = self.radius;
        let side = |part: &Part| left_of(part.along) * radius;
        let (left, right) = (first.from + side(first), first.from - side(first));
        self.out.push(Command::MoveTo(left));
        for pair in parts.windows(2) {
            self.join(&pair[0], &pair[1]);
            if self.is_full() {
                break;
            }
        }
        if closed {
            self.join(last, first);
            self.out.push(Command::Close);
        } else {
            self.edge(last);
            let end = last.to - side(last);
            self.cap(last.to, last.along, end);
        }
        self.turn_back(right, closed);
        if !closed {
            let back = Point::ZERO - first.along;
            self.cap(first.from, back, left);
        }
        self.out.push(Command::Close);
        self.parts = parts;
        self.parts.clear();
    }

    /// Vẽ hai mép của `part` tới cuối nó.
    fn edge(&mut self, part: &Part) {
        let side = left_of(part.along) * self.radius;
        self.out.push(Command::LineTo(part.to + side));
        self.back.push(Command::LineTo(part.to - side));
    }

    /// Thêm mép phải, đi ngược từ cuối về đầu `right`. Đường kín: thành một hình riêng; đường hở: nối tiếp sau đầu nét.
    fn turn_back(&mut self, right: Point, closed: bool) {
        let end_of = |command: &Command| command.points().last().unwrap_or(right);
        let last = self.back.last().map_or(right, end_of);
        if closed {
            self.out.push(Command::MoveTo(last));
        }
        for i in (0..self.back.len()).rev() {
            let before = match i.checked_sub(1) {
                Some(i) => end_of(&self.back[i]),
                None => right,
            };
            self.out.push(match self.back[i] {
                Command::CurveTo(c0, c1, _) => Command::CurveTo(c1, c0, before),
                _ => Command::LineTo(before),
            });
        }
    }

    /// Vẽ hai mép của `a`, rồi nối chúng sang mép của `b`.
    fn join(&mut self, a: &Part, b: &Part) {
        self.edge(a);
        let (r, pivot) = (self.radius, a.to);
        let (from, to) = (left_of(a.along) * r, left_of(b.along) * r);
        let sine = a.along.cross(b.along);
        let cosine = a.along.dot(b.along);
        let flat = self.flat_angle();
        // Quay sang trái thì mép phải ở phía ngoài.
        let (outer, inner, sign) = if sine > 0.0 {
            (&mut self.back, &mut self.out, -1.0)
        } else {
            (&mut self.out, &mut self.back, 1.0)
        };
        let shorter = a.length.min(b.length);
        // Phần của mỗi đoạn nằm sau giao điểm là r·tan(nửa góc quay); đầu kia của đoạn có thể cũng bị cắt.
        if cosine > -0.99 && 2.0 * r * sine.abs() <= shorter * (1.0 + cosine) {
            inner.pop();
            let cut = (from + to) * (sign / (1.0 + cosine));
            inner.push(Command::LineTo(pivot - cut));
        } else {
            if shorter < r * sine.abs() {
                inner.push(Command::LineTo(pivot));
            }
            inner.push(Command::LineTo(pivot - to * sign));
        }
        let (from, to) = (from * sign, to * sign);
        let join = match b.smooth {
            true if angle(a.along, b.along) <= flat => Join::Bevel,
            true => Join::Round,
            false => self.style.join,
        };
        match join {
            Join::Round => arc(outer, pivot, from, to, a.along),
            Join::Miter => {
                // Tỉ lệ giữa chiều dài mũi nhọn và bề rộng nét là 1 / cos(nửa góc quay).
                let limit = self.style.miter_limit;
                let half = (1.0 + cosine) / 2.0;
                if half > 1e-6 && limit * limit * half >= 1.0 {
                    outer.push(Command::LineTo(pivot + (from + to) * (0.5 / half)));
                }
            }
            Join::Bevel => {}
        }
        outer.push(Command::LineTo(pivot + to));
    }

    /// Đầu nét ở `at`, nhìn ra hướng `out`, từ mép trái của hướng đó tới `to`.
    fn cap(&mut self, at: Point, out: Point, to: Point) {
        let side = left_of(out) * self.radius;
        match self.style.cap {
            Cap::Butt => {}
            Cap::Square => {
                let tip = at + out * self.radius;
                self.out.push(Command::LineTo(tip + side));
                self.out.push(Command::LineTo(tip - side));
            }
            Cap::Round => arc(&mut self.out, at, side, Point::ZERO - side, out),
        }
        self.out.push(Command::LineTo(to));
    }

    /// Đường con có lệnh vẽ nhưng dài 0: chỉ hai đầu nét hiện ra, hướng theo trục x.
    fn dot(&mut self, at: Point) {
        if self.style.cap == Cap::Butt {
            return;
        }
        let (ahead, side) = (Point::new(1.0, 0.0), Point::new(0.0, self.radius));
        self.out.push(Command::MoveTo(at + side));
        self.cap(at, ahead, at - side);
        self.cap(at, Point::ZERO - ahead, at + side);
        self.out.push(Command::Close);
    }
}

/// Cung tròn quanh `center` từ `center + from` tới `center + to`, đi qua phía `ahead`; không quá nửa vòng.
fn arc(out: &mut Vec<Command>, center: Point, from: Point, to: Point, ahead: Point) {
    let turn = angle(from, to);
    let count = (turn / std::f32::consts::FRAC_PI_2).ceil().max(1.0);
    let step = turn / count;
    let arm = 4.0 / 3.0 * (step / 4.0).tan();
    // `from` và `ahead` vuông góc; `ahead` dài 1.
    let radius = from.length();
    let at = |angle: f32| {
        let (sin, cos) = angle.sin_cos();
        (
            from * cos + ahead * (radius * sin),
            ahead * (radius * cos) - from * sin,
        )
    };
    for i in 0..count as u32 {
        let (p0, d0) = at(step * i as f32);
        let (p1, d1) = at(step * (i + 1) as f32);
        out.push(Command::CurveTo(
            center + p0 + d0 * arm,
            center + p1 - d1 * arm,
            center + p1,
        ));
    }
}

#[cfg(test)]
mod tests;
