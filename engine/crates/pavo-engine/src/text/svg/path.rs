//! Các cú pháp số của SVG: dữ liệu đường (`d`), danh sách số, biến đổi. Sai cú pháp thì cả chuỗi bị từ chối.
//!
//! `zeno` có bộ đọc `d` riêng, nhưng nó không nhận số mũ và phản chiếu sai điểm điều khiển của `S`/`T` khi lệnh trước
//! không phải đường cong hay khi lệnh được lặp ngầm.

use cosmic_text::skrifa::color::Transform;
use swash::zeno::{Angle, ArcSize, ArcSweep, Command, PathBuilder, Vector};

struct Scanner<'a> {
    text: &'a str,
}

impl<'a> Scanner<'a> {
    /// Bỏ khoảng trắng và dấu phẩy.
    fn skip(&mut self) {
        let separator = |c: char| c == ',' || c.is_ascii_whitespace();
        self.text = self.text.trim_start_matches(separator);
    }

    fn is_done(&mut self) -> bool {
        self.skip();
        self.text.is_empty()
    }

    fn letter(&mut self) -> Option<u8> {
        self.skip();
        let letter = *self.text.as_bytes().first()?;
        if !letter.is_ascii_alphabetic() {
            return None;
        }
        self.text = &self.text[1..];
        Some(letter)
    }

    /// Ký tự kế tiếp bắt đầu một số.
    fn at_number(&mut self) -> bool {
        self.skip();
        self.text
            .starts_with(|c: char| c.is_ascii_digit() || matches!(c, '+' | '-' | '.'))
    }

    fn number(&mut self) -> Option<f32> {
        self.skip();
        let bytes = self.text.as_bytes();
        let digits = |from: usize| {
            let run = bytes.get(from..).unwrap_or_default();
            from + run.iter().take_while(|b| b.is_ascii_digit()).count()
        };
        let sign = |at: usize| usize::from(matches!(bytes.get(at), Some(b'+' | b'-')));
        let mut end = digits(sign(0));
        if bytes.get(end) == Some(&b'.') {
            end = digits(end + 1);
        }
        if matches!(bytes.get(end), Some(b'e' | b'E')) {
            let from = end + 1 + sign(end + 1);
            let exponent = digits(from);
            if exponent > from {
                end = exponent;
            }
        }
        let (number, rest) = self.text.split_at(end);
        self.text = rest;
        number.parse().ok().filter(|n: &f32| n.is_finite())
    }

    /// Cờ của cung: đúng một chữ số, có thể viết liền số sau.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let flag = match self.text.as_bytes().first()? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.text = &self.text[1..];
        Some(flag)
    }

    fn point(&mut self, base: Vector) -> Option<Vector> {
        Some(base + Vector::new(self.number()?, self.number()?))
    }

    /// Phần trước `end`, bỏ qua `end`.
    fn until(&mut self, end: char) -> Option<&'a str> {
        let (before, after) = self.text.split_once(end)?;
        self.text = after;
        Some(before)
    }
}

/// Mọi số trong `text`.
pub(super) fn numbers(text: &str) -> Option<Vec<f32>> {
    let mut scanner = Scanner { text };
    let mut numbers = Vec::new();
    while !scanner.is_done() {
        numbers.push(scanner.number()?);
    }
    Some(numbers)
}

/// Điểm điều khiển cuối của đường cong vừa vẽ, để `S` và `T` phản chiếu.
#[derive(Clone, Copy)]
enum Control {
    None,
    Cubic(Vector),
    Quadratic(Vector),
}

/// Đường của thuộc tính `d`.
pub(super) fn path(data: &str) -> Option<Vec<Command>> {
    let mut s = Scanner { text: data };
    let mut out: Vec<Command> = Vec::new();
    let (mut at, mut start) = (Vector::ZERO, Vector::ZERO);
    let mut control = Control::None;
    while let Some(letter) = s.letter() {
        let relative = letter.is_ascii_lowercase();
        let command = letter.to_ascii_uppercase();
        if command == b'Z' {
            if out.is_empty() {
                return None;
            }
            out.push(Command::Close);
            (at, control) = (start, Control::None);
            continue;
        }
        if command != b'M' {
            match out.last() {
                None => return None,
                // Vẽ tiếp sau khi đóng: đường con mới bắt đầu ở điểm đầu của đường con vừa đóng.
                Some(Command::Close) => out.push(Command::MoveTo(start)),
                Some(_) => {}
            }
        }
        let mut first = true;
        while first || s.at_number() {
            let base = if relative { at } else { Vector::ZERO };
            let mut next = Control::None;
            match command {
                b'M' if first => {
                    at = s.point(base)?;
                    start = at;
                    out.push(Command::MoveTo(at));
                }
                b'M' | b'L' => {
                    at = s.point(base)?;
                    out.push(Command::LineTo(at));
                }
                b'H' => {
                    at.x = base.x + s.number()?;
                    out.push(Command::LineTo(at));
                }
                b'V' => {
                    at.y = base.y + s.number()?;
                    out.push(Command::LineTo(at));
                }
                b'C' | b'S' => {
                    let c0 = match control {
                        _ if command == b'C' => s.point(base)?,
                        Control::Cubic(c) => at + at - c,
                        _ => at,
                    };
                    let c1 = s.point(base)?;
                    at = s.point(base)?;
                    next = Control::Cubic(c1);
                    out.push(Command::CurveTo(c0, c1, at));
                }
                b'Q' | b'T' => {
                    let c = match control {
                        _ if command == b'Q' => s.point(base)?,
                        Control::Quadratic(c) => at + at - c,
                        _ => at,
                    };
                    at = s.point(base)?;
                    next = Control::Quadratic(c);
                    out.push(Command::QuadTo(c, at));
                }
                b'A' => {
                    let (rx, ry) = (s.number()?.abs(), s.number()?.abs());
                    let angle = Angle::from_degrees(s.number()?);
                    let size = if s.flag()? {
                        ArcSize::Large
                    } else {
                        ArcSize::Small
                    };
                    let sweep = if s.flag()? {
                        ArcSweep::Positive
                    } else {
                        ArcSweep::Negative
                    };
                    let from = at;
                    at = s.point(base)?;
                    if rx == 0.0 || ry == 0.0 {
                        out.push(Command::LineTo(at));
                    } else if from != at {
                        out.arc_to(rx, ry, angle, size, sweep, at);
                    }
                }
                _ => return None,
            }
            control = next;
            first = false;
        }
    }
    s.is_done().then_some(out)
}

/// Danh sách biến đổi của thuộc tính `transform`.
pub(super) fn transform(text: &str) -> Option<Transform> {
    let mut s = Scanner { text };
    let mut total = Transform::default();
    while !s.is_done() {
        let name = s.until('(')?.trim();
        let args = numbers(s.until(')')?)?;
        let matrix = |xx, yx, xy, yy, dx, dy| Transform {
            xx,
            yx,
            xy,
            yy,
            dx,
            dy,
        };
        let rotation = |angle: f32| {
            let (sin, cos) = angle.to_radians().sin_cos();
            matrix(cos, sin, -sin, cos, 0.0, 0.0)
        };
        let shift = |x, y| matrix(1.0, 0.0, 0.0, 1.0, x, y);
        let step = match (name, &args[..]) {
            ("matrix", &[a, b, c, d, e, f]) => matrix(a, b, c, d, e, f),
            ("translate", &[x]) => shift(x, 0.0),
            ("translate", &[x, y]) => shift(x, y),
            ("scale", &[k]) => matrix(k, 0.0, 0.0, k, 0.0, 0.0),
            ("scale", &[x, y]) => matrix(x, 0.0, 0.0, y, 0.0, 0.0),
            ("rotate", &[angle]) => rotation(angle),
            ("rotate", &[angle, x, y]) => shift(x, y) * rotation(angle) * shift(-x, -y),
            ("skewX", &[angle]) => matrix(1.0, 0.0, angle.to_radians().tan(), 1.0, 0.0, 0.0),
            ("skewY", &[angle]) => matrix(1.0, angle.to_radians().tan(), 0.0, 1.0, 0.0, 0.0),
            _ => return None,
        };
        total *= step;
    }
    Some(total)
}
