//! Bộ dàn chữ của engine (ADR 0034, bước T2).
//!
//! Mỗi dòng cứng đi qua bốn bước:
//!
//! 1. `words.rs`: BiDi chia dòng thành đoạn cùng mức, UAX #14 chia đoạn thành từ, rồi hệ chữ và kiểu chia từ thành khúc mà không
//!    cắt đôi một ký tự người đọc thấy.
//! 2. `choose.rs` và `shape.rs`: chọn font cho khúc, gọi `harfrust`, lấy cụm còn thiếu từ font dự phòng.
//! 3. `rows.rs`: xuống dòng theo bề rộng.
//! 4. `rows.rs`: thứ tự hiển thị, canh lề và vị trí.

use std::ops::Range;

use super::fonts::Fonts;
use super::laid::{Laid, Look, Source, align_box_width};
use super::shaping::hard_lines;

mod choose;
#[cfg(test)]
mod cost;
mod platform;
mod rows;
mod shape;
#[cfg(test)]
mod tests;
mod words;

use choose::Chooser;
use rows::{Rows, place};
use shape::Shaper;
pub(super) use words::level_runs;
use words::shape_line;

/// Họ font mà máy này thường có cho `script`, và cho mọi hệ chữ.
#[cfg(test)]
pub(super) fn listed_families(
    script: crate::unicode::Script,
    locale: &str,
) -> (&'static [&'static str], &'static [&'static str]) {
    let os = super::store::Os::current();
    (
        platform::script_families(os, script, locale),
        platform::common_families(os),
    )
}

/// Những gì bộ dàn giữ lại giữa các lần dàn.
pub(super) struct Typesetter {
    chooser: Chooser,
    shaper: Shaper,
}

impl Typesetter {
    pub(super) fn new(locale: String) -> Self {
        Self {
            chooser: Chooser::new(locale),
            shaper: Shaper::default(),
        }
    }

    /// Bộ font hay thứ tự chọn font đã đổi.
    pub(super) fn forget(&mut self) {
        self.chooser.forget();
        self.shaper.forget();
    }

    pub(super) fn set_fallback(&mut self, families: Vec<&'static str>) {
        self.chooser.app_families = families;
    }

    /// Dàn `source` bằng font của `fonts`.
    pub(super) fn lay_out(&mut self, fonts: &mut Fonts, source: &Source<'_>) -> Laid {
        let mut glyphs = Vec::new();
        let lines: Vec<_> = hard_lines(source.text)
            .into_iter()
            .map(|range| {
                let line = Line {
                    text: &source.text[range.clone()],
                    start: range.start,
                    source,
                };
                let shaped = shape_line(self, fonts, &line, &mut glyphs);
                let limit = source.max_width.unwrap_or(f32::INFINITY);
                let rows = Rows::fill(&shaped, &glyphs, limit);
                (range, shaped.rtl, rows)
            })
            .collect();
        let box_width = source.max_width.or_else(|| {
            let widths = lines.iter().flat_map(|(_, rtl, rows)| {
                let widths = rows.widths();
                // Dòng trống cũng là một dòng, rộng 0.
                let blank = (rows.is_empty()).then_some(0.0);
                widths.chain(blank).map(|width| (*rtl, width))
            });
            align_box_width(widths, source.align)
        });
        let mut laid = Laid::new(source, box_width);
        for (range, rtl, rows) in lines {
            let text = &source.text[range.clone()];
            laid.push_hard_line(source, range, rtl);
            place(&mut laid, &rows, &glyphs, text, rtl);
        }
        laid.finish()
    }
}

/// Một dòng cứng cần dàn. Mọi chỉ số byte trong các bước sau tính từ đầu dòng.
struct Line<'a> {
    text: &'a str,
    /// Chỗ của dòng trong đoạn.
    start: usize,
    source: &'a Source<'a>,
}

impl<'a> Line<'a> {
    /// Kiểu của byte thứ `at`.
    fn look(&self, at: usize) -> &'a Look<'a> {
        let at = self.start + at;
        let pieces = &self.source.pieces;
        let after = pieces.partition_point(|(range, _)| range.end <= at);
        let piece = pieces.get(after).filter(|(range, _)| range.start <= at);
        piece.map_or(&self.source.base, |(_, look)| look)
    }

    /// Cả `range` mang một kiểu.
    fn is_uniform(&self, range: &Range<usize>) -> bool {
        let pieces = &self.source.pieces;
        let after = pieces.partition_point(|(piece, _)| piece.end <= self.start + range.start);
        pieces.get(after).is_none_or(|(piece, _)| {
            piece.start >= self.start + range.end
                || (piece.start <= self.start + range.start && piece.end >= self.start + range.end)
        })
    }
}
