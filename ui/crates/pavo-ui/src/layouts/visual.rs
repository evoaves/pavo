//! Chỗ của từng chữ cái trên một dòng có chữ phải sang trái ([`VisualLine`]), cho ô nhập và chữ nhiều kiểu.
//!
//! Bảng [`CaretStops`](super::caret::CaretStops) cho **bề rộng** theo thứ tự đọc, và dòng được ngắt trên bảng đó. Khi mọi chữ đọc từ
//! trái sang phải, bảng cũng là hoành độ trên màn hình và không cần gì thêm ([`paragraph_rtl`] trả `None`). Không thì mỗi dòng có
//! một `VisualLine`: thứ tự hiển thị do engine cho (`visual_order`), đúng thứ tự mà nó vẽ dòng đó.
//!
//! Một chỗ của con trỏ là (ranh giới, `upstream`). Giữa hai chữ cái khác hướng, một ranh giới có hai hoành độ: cạnh đầu của chữ
//! sau (mặc định) và cạnh cuối của chữ trước (`upstream`). Ở cuối dòng chỉ có cạnh cuối của chữ trước, ở đầu dòng chỉ có cạnh đầu
//! của chữ sau.

use std::ops::Range;

use pavo_engine::text::visual_order;

use crate::engine::text::TextDirection;

/// Hai hộp cách nhau không quá thế này là một.
const TOUCHING: f32 = 0.01;

/// Hướng của đoạn văn `text` khi có chữ trong nó, hay chính nó, đọc từ phải sang trái; `None`: bảng con trỏ là đủ.
pub(crate) fn paragraph_rtl(text: &str, direction: TextDirection) -> Option<bool> {
    let order = visual_order(text, direction);
    (order.rtl || order.runs.iter().any(|run| run.rtl)).then_some(order.rtl)
}

/// Chữ trước và chữ sau byte `at` của đoạn văn `text` thuộc hai phần khác hướng: con trỏ ở đó có hai chỗ.
pub(crate) fn turns_at(text: &str, at: usize, direction: TextDirection) -> bool {
    let inside = at > 0 && at < text.len();
    inside
        && visual_order(text, direction)
            .runs
            .iter()
            .any(|run| run.range.start == at)
}

/// Hướng để vẽ một dòng của đoạn văn đã biết hướng: không để dòng tự dò lại.
pub(crate) const fn fixed(rtl: bool) -> TextDirection {
    if rtl {
        TextDirection::Rtl
    } else {
        TextDirection::Ltr
    }
}

/// LRO và RLO: chữ sau chúng đọc theo hướng của chúng, không theo hướng của chính nó.
pub(crate) const FORCES_DIRECTION: [char; 2] = ['\u{202d}', '\u{202e}'];

/// Chữ `text`, tách khỏi dòng của nó và vẽ theo hướng `rtl` ([`fixed`]), vẫn đọc trọn theo hướng đó.
pub(crate) fn reads_alone(text: &str, rtl: bool) -> bool {
    let order = visual_order(text, fixed(rtl));
    order.runs.iter().all(|run| run.rtl == rtl)
}

/// Một chữ cái: hai cạnh của nó trên màn hình.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Cell {
    left: f32,
    right: f32,
    rtl: bool,
    /// Chỗ của nó trong [`VisualLine::order`].
    place: usize,
}

/// Một dòng đã đặt. Byte theo hệ của người gọi.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct VisualLine {
    /// Hướng của đoạn văn.
    rtl: bool,
    left: f32,
    width: f32,
    /// Ranh giới của các chữ cái, kể cả hai đầu dòng.
    bytes: Vec<usize>,
    /// Theo thứ tự đọc.
    cells: Vec<Cell>,
    /// Chỉ số trong `cells`, từ trái sang phải.
    order: Vec<usize>,
    /// Các phần cùng hướng, từ trái sang phải.
    runs: Vec<(Range<usize>, bool)>,
}

impl VisualLine {
    /// Đặt dòng `text` của một đoạn văn hướng `rtl`. `bytes` là các ranh giới chữ cái của nó, phần tử đầu là đầu dòng; `xs` là
    /// khoảng cách theo thứ tự đọc tại từng ranh giới. Mép trái của dòng ở 0 ([`VisualLine::placed`]).
    pub(crate) fn new(text: &str, bytes: &[usize], xs: &[f32], rtl: bool) -> Self {
        let start = bytes[0];
        let order = visual_order(text, fixed(rtl));
        let mut line = Self {
            rtl,
            left: 0.0,
            width: xs[xs.len() - 1] - xs[0],
            bytes: bytes.to_vec(),
            cells: vec![
                Cell {
                    left: 0.0,
                    right: 0.0,
                    rtl: false,
                    place: 0,
                };
                bytes.len() - 1
            ],
            order: Vec::with_capacity(bytes.len() - 1),
            runs: Vec::with_capacity(order.runs.len()),
        };
        let mut x = 0.0;
        for run in order.runs {
            // Ranh giới hướng có thể nằm giữa một chữ cái: nó theo ký tự đầu của nó.
            let first = bytes.partition_point(|&b| b < start + run.range.start);
            let end = bytes.partition_point(|&b| b < start + run.range.end);
            let letters = first..end.min(line.cells.len());
            if letters.is_empty() {
                continue;
            }
            line.runs
                .push((bytes[letters.start]..bytes[letters.end], run.rtl));
            let count = letters.len();
            for k in 0..count {
                let at = if run.rtl {
                    letters.end - 1 - k
                } else {
                    letters.start + k
                };
                let right = x + (xs[at + 1] - xs[at]);
                line.cells[at] = Cell {
                    left: x,
                    right,
                    rtl: run.rtl,
                    place: line.order.len(),
                };
                line.order.push(at);
                x = right;
            }
        }
        line
    }

    /// Dời mép trái của dòng tới `left`.
    pub(crate) fn placed(mut self, left: f32) -> Self {
        self.left = left;
        self
    }

    pub(crate) fn rtl(&self) -> bool {
        self.rtl
    }

    pub(crate) fn left(&self) -> f32 {
        self.left
    }

    pub(crate) fn width(&self) -> f32 {
        self.width
    }

    /// Các phần cùng hướng, từ trái sang phải.
    pub(crate) fn runs(&self) -> &[(Range<usize>, bool)] {
        &self.runs
    }

    /// Chỉ số của ranh giới lớn nhất `≤ byte`.
    fn index(&self, byte: usize) -> usize {
        let after = self.bytes.partition_point(|&b| b <= byte);
        after.saturating_sub(1)
    }

    /// Chữ cái mà con trỏ ở ranh giới `at` dựa vào, và con trỏ ở cạnh cuối của nó. `None`: dòng rỗng.
    fn beside(&self, at: usize, upstream: bool) -> Option<(usize, bool)> {
        let last = self.cells.len().checked_sub(1)?;
        Some(if at > last || (upstream && at > 0) {
            (at - 1, true)
        } else {
            (at, false)
        })
    }

    /// Số chữ cái nằm bên trái con trỏ.
    fn gap(&self, at: usize, upstream: bool) -> usize {
        let Some((cell, after)) = self.beside(at, upstream) else {
            return 0;
        };
        let cell = self.cells[cell];
        // Cạnh phải là cạnh cuối của chữ trái sang phải và cạnh đầu của chữ phải sang trái.
        cell.place + usize::from(after != cell.rtl)
    }

    /// Hai chỗ của ranh giới `at` khác nhau.
    fn is_split(&self, at: usize) -> bool {
        self.gap(at, true) != self.gap(at, false)
    }

    /// Hoành độ của con trỏ ở ranh giới lớn nhất `≤ byte`.
    pub(crate) fn x(&self, byte: usize, upstream: bool) -> f32 {
        let Some((cell, after)) = self.beside(self.index(byte), upstream) else {
            return self.left;
        };
        let cell = self.cells[cell];
        self.left
            + if after == cell.rtl {
                cell.left
            } else {
                cell.right
            }
    }

    /// Dãy chữ cái nhỏ nhất phủ vùng preedit `range`, mà hai đầu có thể nằm giữa một chữ cái.
    pub(crate) fn cover(&self, range: &Range<usize>) -> Range<usize> {
        let end = self.bytes.partition_point(|&b| b < range.end);
        self.bytes[self.index(range.start)]..self.bytes[end.min(self.bytes.len() - 1)]
    }

    /// `x` gần cạnh cuối của vùng `range` (hai đầu là ranh giới) hơn cạnh đầu của nó.
    pub(crate) fn nearer_end(&self, range: &Range<usize>, x: f32) -> bool {
        (x - self.x(range.end, true)).abs() < (x - self.x(range.start, false)).abs()
    }

    /// Cùng dòng này với byte tính từ chỗ khác: mỗi byte cộng `by`.
    pub(crate) fn shifted(mut self, by: usize) -> Self {
        for byte in &mut self.bytes {
            *byte += by;
        }
        for (range, _) in &mut self.runs {
            *range = range.start + by..range.end + by;
        }
        self
    }

    /// Chỗ của con trỏ ở cạnh trái hay phải của chữ cái `cell`.
    fn side(&self, cell: usize, right: bool) -> (usize, bool) {
        let after = right != self.cells[cell].rtl;
        let at = cell + usize::from(after);
        (self.bytes[at], after && self.is_split(at))
    }

    /// Chỉ số của chữ cái dưới `x`, gần nhất khi `x` ở ngoài dòng; `None`: dòng rỗng.
    fn cell_under(&self, x: f32) -> Option<usize> {
        let x = x - self.left;
        let last = self.order.len().checked_sub(1)?;
        // NaN: chữ cái ngoài cùng bên trái. Chữ rộng 0 không nằm dưới điểm nào, trừ khi ở mép.
        let at = self
            .order
            .partition_point(|&cell| self.cells[cell].right <= x);
        Some(self.order[at.min(last)])
    }

    /// Đầu của chữ cái dưới `x`.
    pub(crate) fn letter_at(&self, x: f32) -> usize {
        self.bytes[self.cell_under(x).unwrap_or(0)]
    }

    /// Chỗ của con trỏ gần `x` nhất: cạnh gần hơn của chữ cái dưới nó, đúng giữa thì là cạnh đầu.
    pub(crate) fn hit(&self, x: f32) -> (usize, bool) {
        let Some(at) = self.cell_under(x) else {
            return (self.bytes[0], false);
        };
        let cell = self.cells[at];
        let (to_left, to_right) = (x - self.left - cell.left, cell.right + self.left - x);
        let right = if cell.rtl {
            to_right <= to_left
        } else {
            to_right < to_left
        };
        self.side(at, right)
    }

    /// Chỗ của con trỏ khi nó đi qua một chữ cái về phía `right`; `None`: nó đã ở mép đó.
    pub(crate) fn step(&self, byte: usize, upstream: bool, right: bool) -> Option<(usize, bool)> {
        let gap = self.gap(self.index(byte), upstream);
        let place = if right { gap } else { gap.checked_sub(1)? };
        let cell = *self.order.get(place)?;
        Some(self.side(cell, right))
    }

    /// Chỗ của con trỏ ở mép trái hay phải của dòng.
    pub(crate) fn edge(&self, right: bool) -> (usize, bool) {
        let cell = if right {
            self.order.last()
        } else {
            self.order.first()
        };
        cell.map_or((self.bytes[0], false), |&cell| self.side(cell, right))
    }

    /// Các hộp (trái, phải) phủ những chữ cái bắt đầu trong `range`, từ trái sang phải; hộp chạm nhau là một.
    pub(crate) fn boxes(&self, range: &Range<usize>) -> Vec<(f32, f32)> {
        let mut out: Vec<(f32, f32)> = Vec::new();
        for &at in &self.order {
            let cell = self.cells[at];
            if !range.contains(&self.bytes[at]) || cell.right <= cell.left {
                continue;
            }
            let (left, right) = (self.left + cell.left, self.left + cell.right);
            match out.last_mut() {
                Some(last) if left <= last.1 + TOUCHING => last.1 = right,
                _ => out.push((left, right)),
            }
        }
        out
    }

    /// Như [`VisualLine::boxes`], cộng một vạch rộng `nub` ở cạnh cuối của dòng: ngắt dòng được chọn.
    pub(crate) fn boxes_with_break(&self, range: &Range<usize>, nub: f32) -> Vec<(f32, f32)> {
        let mut out = self.boxes(range);
        let right = self.left + self.width;
        if self.rtl {
            match out.first_mut() {
                Some(first) if first.0 <= self.left + TOUCHING => first.0 = self.left - nub,
                _ => out.insert(0, (self.left - nub, self.left)),
            }
        } else {
            match out.last_mut() {
                Some(last) if right <= last.1 + TOUCHING => last.1 = right + nub,
                _ => out.push((right, right + nub)),
            }
        }
        out
    }

    /// Hai cạnh (trái, phải) của từng chữ cái bắt đầu trong `range`, theo thứ tự đọc.
    pub(crate) fn letters(&self, range: &Range<usize>) -> impl Iterator<Item = (f32, f32)> {
        let first = self.bytes.partition_point(|&b| b < range.start);
        let end = self.bytes.partition_point(|&b| b < range.end);
        let cells = &self.cells[first.min(self.cells.len())..end.min(self.cells.len())];
        cells
            .iter()
            .map(|cell| (self.left + cell.left, self.left + cell.right))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layouts::caret::grapheme_boundaries;

    /// Mỗi chữ cái rộng 10, dòng bắt đầu ở byte 100.
    fn line(text: &str, rtl: bool) -> VisualLine {
        let bytes: Vec<_> = grapheme_boundaries(text).iter().map(|b| b + 100).collect();
        let xs: Vec<_> = (0..bytes.len()).map(|i| 50.0 + i as f32 * 10.0).collect();
        VisualLine::new(text, &bytes, &xs, rtl)
    }

    #[test]
    fn only_right_to_left_text_needs_more_than_the_table() {
        use TextDirection::{Auto, Ltr, Rtl};
        for (text, direction, expected) in [
            ("Tiếng Việt 12", Auto, None),
            ("漢字 abc", Auto, None),
            ("", Auto, None),
            ("", Rtl, Some(true)),
            ("abc", Rtl, Some(true)),
            ("אב", Auto, Some(true)),
            ("אב", Ltr, Some(false)),
            ("a אב", Auto, Some(false)),
        ] {
            assert_eq!(paragraph_rtl(text, direction), expected, "{text:?}");
        }
    }

    /// "abאבגcd" trái sang phải: hai bên của từ Do Thái là hai chỗ của hai ranh giới.
    #[test]
    fn a_border_between_directions_has_two_places() {
        let l = line("abאבגcd", false);
        let x = |at: usize, upstream| l.x(100 + at, upstream);
        assert_eq!((x(2, true), x(2, false)), (20.0, 50.0));
        assert_eq!((x(8, true), x(8, false)), (20.0, 50.0));
        assert_eq!((x(4, true), x(4, false)), (40.0, 40.0));
        assert_eq!(x(10, false), 70.0);
        let turns = |at| turns_at("abאבגcd", at, TextDirection::Auto);
        assert_eq!(
            [0, 2, 4, 8, 10].map(turns),
            [false, true, false, true, false]
        );
        // Chọn "b" và "א".
        assert_eq!(l.boxes(&(101..104)), [(10.0, 20.0), (40.0, 50.0)]);
    }

    #[test]
    fn a_point_takes_the_side_of_the_letter_under_it() {
        let l = line("abאבגcd", false).placed(5.0);
        assert_eq!(l.hit(5.0 + 18.0), (102, true));
        assert_eq!(l.hit(5.0 + 22.0), (108, true));
        assert_eq!(l.hit(5.0 + 48.0), (102, false));
        assert_eq!(l.hit(5.0 + 52.0), (108, false));
        // Đúng giữa: cạnh đầu của chữ.
        assert_eq!(l.hit(5.0 + 5.0), (100, false));
        assert_eq!(l.hit(5.0 + 45.0), (102, false));
        assert_eq!(l.hit(-99.0), (100, false));
        assert_eq!(l.hit(999.0), (110, false));
        assert_eq!(l.hit(f32::NAN).0, 100);
        assert_eq!(l.letter_at(5.0 + 22.0), 106);
    }

    #[test]
    fn a_step_always_passes_one_letter() {
        for rtl in [false, true] {
            let l = line("abאבגcd", rtl);
            let (mut at, mut up) = l.edge(false);
            let mut x = l.x(at, up);
            assert_eq!(x, 0.0);
            while let Some(next) = l.step(at, up, true) {
                (at, up) = next;
                assert_eq!(l.x(at, up), x + 10.0);
                x += 10.0;
            }
            assert_eq!((x, (at, up)), (70.0, l.edge(true)));
        }
    }

    #[test]
    fn an_empty_line_has_one_place() {
        let l = line("", true).placed(30.0);
        assert_eq!((l.x(100, false), l.x(100, true)), (30.0, 30.0));
        assert_eq!((l.hit(3.0), l.edge(true)), ((100, false), (100, false)));
        assert_eq!(l.step(100, false, true), None);
        assert_eq!(l.boxes_with_break(&(100..100), 4.0), [(26.0, 30.0)]);
    }
}
