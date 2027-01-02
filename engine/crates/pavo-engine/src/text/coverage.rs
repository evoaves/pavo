//! Tô một hình thành độ phủ khử răng cưa: mỗi pixel là phần diện tích nằm trong hình.
//!
//! Mỗi đoạn thẳng ghi vào từng hàng pixel nó đi qua phần diện tích nó chắn về bên phải; cộng dồn một hàng từ trái sang phải thì
//! được số vòng quấn trung bình trên mỗi pixel, không phải lấy mẫu. Luật tô áp lên số trung bình đó, nên ở pixel có hai mép
//! của hai đường chồng nhau kết quả chỉ gần đúng, như FreeType.

use super::outline::{Command, Point, Rule};

/// Đường cong được thay bằng dây cung cách nó không quá ngần này pixel.
const FLATNESS: f32 = 0.002;
/// Số dây cung nhiều nhất của một đường cong.
const MAX_CHORDS: f32 = 512.0;
/// Số ô nhiều nhất của vùng nhớ được giữ lại cho lần sau (1 MiB); ảnh lớn hơn là hiếm.
const MAX_KEPT: usize = 1 << 18;

/// Số dây cung để một đường cong bậc hai hay bậc ba lệch không quá `flatness`. `bend` là độ dài lớn nhất của sai phân bậc hai
/// giữa các điểm của nó, `degree` là bậc (công thức của Wang).
pub(super) fn chords(bend: f32, degree: f32, flatness: f32) -> u32 {
    let count = (degree * (degree - 1.0) / 8.0 * bend / flatness).sqrt();
    // `NaN` thành 0 rồi thành 1.
    (ceil(count.min(MAX_CHORDS)) as u32).max(1)
}

/// Làm tròn lên một số không âm. `f32::ceil` là một lời gọi hàm trên x86-64 cơ bản, quá đắt cho mỗi dây cung.
fn ceil(x: f32) -> usize {
    let whole = x as usize;
    whole + usize::from(x > whole as f32)
}

pub(super) fn quad_at([a, b, c]: [Point; 3], t: f32) -> Point {
    a.lerp(b, t).lerp(b.lerp(c, t), t)
}

pub(super) fn cubic_at([a, b, c, d]: [Point; 4], t: f32) -> Point {
    let (ab, bc, cd) = (a.lerp(b, t), b.lerp(c, t), c.lerp(d, t));
    ab.lerp(bc, t).lerp(bc.lerp(cd, t), t)
}

/// Sai phân bậc hai dài nhất của các điểm của một đường cong.
pub(super) fn bend(points: &[Point]) -> f32 {
    let differences = points.windows(3).map(|w| (w[0] - w[1]) + (w[2] - w[1]));
    differences.map(Point::length).fold(0.0, f32::max)
}

/// Bộ tô, giữ lại vùng nhớ giữa các lần gọi.
#[derive(Default)]
pub(super) struct Canvas {
    /// Mỗi hàng dài hơn ảnh một ô: đoạn ở pixel cuối còn ghi vào đó.
    cells: Vec<f32>,
    width: usize,
    height: usize,
}

impl Canvas {
    /// Độ phủ 0..=255 của hình trên ảnh `width` × `height`, từng hàng từ trên xuống. `place` đưa điểm của hình về toạ độ ảnh, y
    /// hướng xuống. Phần ngoài ảnh bị cắt; đường con để hở được đóng lại.
    pub(super) fn cover(
        &mut self,
        commands: &[Command],
        rule: Rule,
        (width, height): (usize, usize),
        place: impl Fn(Point) -> Point,
    ) -> Vec<u8> {
        if width == 0 || height == 0 {
            return Vec::new();
        }
        (self.width, self.height) = (width, height);
        self.cells.clear();
        self.cells.resize((width + 1) * height, 0.0);
        let (mut start, mut at) = (Point::ZERO, Point::ZERO);
        for command in commands {
            match command.map(&place) {
                Command::MoveTo(p) => {
                    self.line(at, start);
                    (start, at) = (p, p);
                }
                Command::LineTo(p) => {
                    self.line(at, p);
                    at = p;
                }
                Command::QuadTo(c, p) => {
                    let curve = [at, c, p];
                    self.curve(at, p, chords(bend(&curve), 2.0, FLATNESS), |t| {
                        quad_at(curve, t)
                    });
                    at = p;
                }
                Command::CurveTo(c0, c1, p) => {
                    let curve = [at, c0, c1, p];
                    self.curve(at, p, chords(bend(&curve), 3.0, FLATNESS), |t| {
                        cubic_at(curve, t)
                    });
                    at = p;
                }
                Command::Close => {
                    self.line(at, start);
                    at = start;
                }
            }
        }
        self.line(at, start);
        let image = self.resolve(rule);
        if self.cells.capacity() > MAX_KEPT {
            self.cells = Vec::new();
        }
        image
    }

    fn curve(&mut self, from: Point, to: Point, count: u32, at: impl Fn(f32) -> Point) {
        let mut last = from;
        for i in 1..count {
            let next = at(i as f32 / count as f32);
            self.line(last, next);
            last = next;
        }
        self.line(last, to);
    }

    fn line(&mut self, from: Point, to: Point) {
        // Viết xuôi để `NaN` cũng bị bỏ.
        let sign = match (from.y < to.y, from.y > to.y) {
            (true, _) => 1.0,
            (_, true) => -1.0,
            _ => return,
        };
        let (a, b) = if from.y < to.y {
            (from, to)
        } else {
            (to, from)
        };
        let bottom = self.height as f32;
        if b.y <= 0.0 || a.y >= bottom || !(a.x.is_finite() && b.x.is_finite()) {
            return;
        }
        let stride = self.width + 1;
        // Phần lớn dây cung nằm gọn trong một hàng.
        if a.y >= 0.0 && b.y <= bottom && b.y <= (a.y as usize + 1) as f32 {
            let start = a.y as usize * stride;
            cross_row(
                &mut self.cells[start..start + stride],
                a.x,
                b.x,
                (b.y - a.y) * sign,
            );
            return;
        }
        let slope = (b.x - a.x) / (b.y - a.y);
        let (least, most) = (a.x.min(b.x), a.x.max(b.x));
        // Từ đầu gần hơn: bớt sai số với đoạn dài.
        let x_at = |y: f32| {
            let x = if y - a.y < b.y - y {
                a.x + (y - a.y) * slope
            } else {
                b.x - (b.y - y) * slope
            };
            x.max(least).min(most)
        };
        let (top, end) = (a.y.max(0.0), b.y.min(bottom));
        let rows = top as usize..ceil(end).min(self.height);
        let (mut y, mut x) = (top, x_at(top));
        for (row, cells) in rows
            .clone()
            .zip(self.cells.chunks_exact_mut(stride).skip(rows.start))
        {
            let next = ((row + 1) as f32).min(end);
            let next_x = x_at(next);
            cross_row(cells, x, next_x, (next - y) * sign);
            (x, y) = (next_x, next);
        }
    }

    fn resolve(&self, rule: Rule) -> Vec<u8> {
        let byte = |winding: f32| {
            let covered = match rule {
                Rule::NonZero => winding.abs().min(1.0),
                Rule::EvenOdd => {
                    let rest = winding.abs() % 2.0;
                    rest.min(2.0 - rest)
                }
            };
            (covered * 255.0 + 0.5) as u8
        };
        let mut out = vec![0; self.width * self.height];
        let rows = self.cells.chunks_exact(self.width + 1);
        for (cells, out) in rows.zip(out.chunks_exact_mut(self.width)) {
            let mut winding = 0.0;
            let mut last = 0;
            for (cells, out) in cells[..self.width].chunks(8).zip(out.chunks_mut(8)) {
                // Không mép nào đi qua tám pixel này: chúng giống pixel ngay trước.
                if cells.iter().all(|cell| *cell == 0.0) {
                    out.fill(last);
                    continue;
                }
                for (cell, out) in cells.iter().zip(out) {
                    winding += cell;
                    last = byte(winding);
                    *out = last;
                }
            }
        }
        out
    }
}

/// Ghi vào hàng `cells` (ảnh cộng một ô) một đoạn đi từ `x0` tới `x1`, cao `dy` có dấu.
fn cross_row(cells: &mut [f32], x0: f32, x1: f32, dy: f32) {
    let edge = (cells.len() - 1) as f32;
    let (low, high) = (x0.min(x1), x0.max(x1));
    if low >= edge {
        return;
    }
    if high <= 0.0 {
        cells[0] += dy;
        return;
    }
    let (mut low, mut high, mut dy) = (low, high, dy);
    if low < 0.0 || high > edge {
        // Phần ở bên trái ảnh chắn trọn hàng, phần ở bên phải không chắn gì.
        let per = dy / (high - low);
        cells[0] += per * (-low).max(0.0);
        (low, high) = (low.max(0.0), high.min(edge));
        dy = per * (high - low);
    }
    let first = low as usize;
    let last = ceil(high).max(first + 1);
    if last == first + 1 {
        let right = dy * ((low + high) / 2.0 - first as f32);
        cells[first] += dy - right;
        cells[first + 1] += right;
        return;
    }
    // Đoạn đi qua nhiều pixel: phần chắn của mỗi pixel là tích phân của một đường thẳng, nên là hiệu của một hàm bậc hai.
    let per = dy / (high - low);
    let head = (first + 1) as f32 - low;
    let mut before = 0.5 * per * head * head;
    cells[first] += before;
    for (x, cell) in cells[first + 1..last].iter_mut().enumerate() {
        let passed = head + x as f32;
        let end = ((first + 2 + x) as f32).min(high);
        let width = end - (first + 1 + x) as f32;
        // Diện tích bên phải đoạn trong pixel này: phần đã đi qua trước nó chắn trọn, phần đi trong nó chắn một phần.
        let area = per * (passed + width * (1.0 - 0.5 * width));
        *cell += area - before;
        before = area;
    }
    cells[last] += dy - before;
}

/// Độ phủ của hình trên hình chữ nhật pixel có góc trên trái `corner`; điểm của hình ở cùng hệ toạ độ, y hướng xuống.
pub(super) fn cover(
    commands: &[Command],
    rule: Rule,
    corner: (i32, i32),
    size: (usize, usize),
) -> Vec<u8> {
    let corner = Point::new(corner.0 as f32, corner.1 as f32);
    Canvas::default().cover(commands, rule, size, |p| p - corner)
}

#[cfg(test)]
pub(super) mod tests;
