//! Xuống dòng theo bề rộng, thứ tự hiển thị, canh lề và vị trí của glyph.

use std::ops::Range;

use super::shape::{Glyph, clusters};
use super::words::ShapedLine;
use crate::text::TextAlign;
use crate::text::glyph::LaidGlyph;
use crate::text::laid::{Laid, RowHeights};
use crate::unicode::bidi::{Level, is_blank};

/// Phần của một đoạn cùng mức nằm trong một dòng hiển thị: các chỉ số glyph liền nhau, theo thứ tự chữ.
#[derive(Clone)]
struct Part {
    glyphs: Range<usize>,
    level: Level,
}

/// Các dòng hiển thị của một dòng cứng.
pub(super) struct Rows {
    parts: Vec<Part>,
    /// Chỗ kết thúc trong `parts` và bề rộng (px) của từng dòng.
    rows: Vec<(usize, f32)>,
}

/// Dòng đang được lấp.
struct Filling {
    done: Rows,
    limit: f32,
    width: f32,
}

impl Filling {
    fn fits(&self, width: f32) -> bool {
        self.width + width <= self.limit
    }

    fn add(&mut self, glyphs: Range<usize>, level: Level, width: f32) {
        if !glyphs.is_empty() {
            self.done.parts.push(Part { glyphs, level });
            self.width += width;
        }
    }

    /// Kết thúc dòng, trừ khi nó chưa có gì.
    fn end_row(&mut self) {
        let end = self.done.parts.len();
        if end > self.done.rows.last().map_or(0, |(end, _)| *end) {
            self.done.rows.push((end, self.width));
        }
        self.width = 0.0;
    }
}

/// Bề rộng (px) của `range`. Cộng đúng thứ tự mà dòng được cộng khi đặt glyph, để kết quả không lệch vì làm tròn.
fn width_of(glyphs: &[Glyph], range: Range<usize>, forward: bool) -> f32 {
    let widths = glyphs[range].iter().map(Glyph::width);
    let add = |sum: f32, width: f32| sum + width;
    if forward {
        widths.fold(0.0, add)
    } else {
        widths.rev().fold(0.0, add)
    }
}

/// Với mỗi đoạn của `line`: bề rộng của phần từ cuối nằm ở các đoạn sau, 0 khi từ đó không còn tiếp.
fn widths_after(line: &ShapedLine, glyphs: &[Glyph]) -> Vec<f32> {
    let mut after = vec![0.0; line.runs.len()];
    for (i, two) in line.runs.windows(2).enumerate().rev() {
        let (run, next) = (&two[0], &two[1]);
        let word = line.words[next.words.clone()].first();
        if let Some(word) = word.filter(|word| run.glued && !word.blank) {
            let forward = next.level.is_rtl() == line.rtl;
            let rest = if next.words.len() == 1 {
                after[i + 1]
            } else {
                0.0
            };
            after[i] = width_of(glyphs, word.glyphs.clone(), forward) + rest;
        }
    }
    after
}

impl Rows {
    /// Chia `line` thành các dòng rộng tối đa `limit`. Xuống dòng ở cuối từ; từ dài hơn cả dòng thì bị cắt giữa hai cụm. Một
    /// khoảng trắng ở chỗ xuống dòng không thuộc dòng nào.
    pub(super) fn fill(line: &ShapedLine, glyphs: &[Glyph], limit: f32) -> Self {
        let rows = Self {
            parts: Vec::new(),
            rows: Vec::new(),
        };
        let mut row = Filling {
            done: rows,
            limit,
            width: 0.0,
        };
        for (run, after) in line.runs.iter().zip(widths_after(line, glyphs)) {
            let words = &line.words[run.words.clone()];
            let (Some(first), Some(last)) = (words.first(), words.last()) else {
                continue;
            };
            let (level, forward) = (run.level, run.level.is_rtl() == line.rtl);
            // Phần đã vừa dòng nhưng chưa thêm vào: bắt đầu ở glyph `start`, rộng `width`.
            let (mut start, mut width) = (first.glyphs.start, 0.0);
            let mut before_blank = 0.0;
            for (i, word) in words.iter().enumerate() {
                let own = width_of(glyphs, word.glyphs.clone(), forward);
                // Từ còn tiếp ở đoạn sau thì cả từ phải vừa, trừ khi nó dài hơn cả dòng.
                let whole = if i + 1 == words.len() {
                    own + after
                } else {
                    own
                };
                let needed = if whole > limit { own } else { whole };
                if row.fits(width + needed) || (word.blank && row.fits(width)) {
                    if word.blank {
                        before_blank = width;
                    }
                    width += own;
                } else if own > limit {
                    if width > 0.0 {
                        row.add(start..word.glyphs.start, level, width);
                        row.end_row();
                        (start, width) = (word.glyphs.start, 0.0);
                    }
                    for cluster in clusters(&glyphs[word.glyphs.clone()]) {
                        let at = word.glyphs.start + cluster.start;
                        let widths = &glyphs[at..word.glyphs.start + cluster.end];
                        let with = widths.iter().fold(width, |sum, glyph| sum + glyph.width());
                        if row.fits(with) {
                            width = with;
                        } else {
                            row.add(start..at, level, width);
                            row.end_row();
                            start = at;
                            width = widths.iter().map(Glyph::width).sum();
                        }
                    }
                } else {
                    if width > 0.0 {
                        match i.checked_sub(1).map(|i| &words[i]) {
                            Some(blank) if blank.blank => {
                                row.add(start..blank.glyphs.start, level, before_blank);
                            }
                            _ => row.add(start..word.glyphs.start, level, width),
                        }
                    }
                    row.end_row();
                    (start, width) = if word.blank {
                        (word.glyphs.end, 0.0)
                    } else {
                        (word.glyphs.start, own)
                    };
                }
            }
            row.add(start..last.glyphs.end, level, width);
        }
        row.end_row();
        row.done
    }

    pub(super) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    pub(super) fn widths(&self) -> impl Iterator<Item = f32> + Clone {
        self.rows.iter().map(|(_, width)| *width)
    }
}

/// Sắp `parts`, đang theo thứ tự chữ, theo thứ tự hiển thị từ trái sang phải (UAX #9, luật L2).
fn to_visual_order(parts: &mut [Part]) {
    let levels = || parts.iter().map(|part| part.level.number());
    let highest = levels().max().unwrap_or(0);
    let lowest = levels().min().unwrap_or(0);
    // Dừng ở mức lẻ thấp nhất.
    for level in (lowest | 1..=highest).rev() {
        for part in
            parts.chunk_by_mut(|a, b| (a.level.number() >= level) == (b.level.number() >= level))
        {
            if part[0].level.number() >= level {
                part.reverse();
            }
        }
    }
}

/// Đưa khoảng trắng ở cuối một dòng hiển thị về mức `base` của dòng (UAX #9, luật L1). `parts` theo thứ tự chữ.
fn reset_last_blanks(parts: &mut Vec<Part>, base: Level, is_blank: impl Fn(usize) -> bool) {
    let mut blanks = Vec::new();
    while let Some(mut part) = parts.pop() {
        let Range { start, end } = part.glyphs;
        let ink = (start..end).rev().find(|i| !is_blank(*i));
        let ink_end = ink.map_or(start, |i| i + 1);
        if ink_end < end {
            blanks.push(Part {
                glyphs: ink_end..end,
                level: base,
            });
        }
        if start < ink_end {
            part.glyphs = start..ink_end;
            parts.push(part);
            break;
        }
    }
    parts.extend(blanks.into_iter().rev());
}

/// Đặt glyph của `rows` vào dòng cứng cuối của `laid`; `text` là chữ của dòng đó.
pub(super) fn place(laid: &mut Laid, rows: &Rows, glyphs: &[Glyph], text: &str, rtl: bool) {
    if rows.is_empty() {
        return laid.push_row(0.0, RowHeights::default());
    }
    let line_width = (laid.box_width()).unwrap_or_else(|| rows.widths().fold(0.0, f32::max));
    let mut first = 0;
    for &(end, width) in &rows.rows {
        let mut parts = rows.parts[first..end].to_vec();
        first = end;
        let base = if rtl { Level::rtl() } else { Level::ltr() };
        reset_last_blanks(&mut parts, base, |i| {
            let cluster = &text[glyphs[i].start..glyphs[i].end];
            cluster.chars().all(is_blank)
        });
        to_visual_order(&mut parts);
        // Dòng phải sang trái được đặt từ mép phải.
        if rtl {
            parts.reverse();
        }
        let free = (line_width - width).max(0.0);
        let indent = match (laid.align(), rtl) {
            (TextAlign::Start, _) | (TextAlign::Left, false) | (TextAlign::Right, true) => 0.0,
            (TextAlign::Left, true) | (TextAlign::Right, false) | (TextAlign::End, _) => free,
            (TextAlign::Center, _) => free / 2.0,
        };
        let mut x = if rtl { line_width - indent } else { indent };
        let mut y = 0.0;
        let mut heights = RowHeights::default();
        for part in parts {
            let range = part.glyphs;
            let forward = part.level.is_rtl() == rtl;
            for i in range.clone() {
                let i = if forward {
                    i
                } else {
                    range.start + range.end - 1 - i
                };
                let glyph = &glyphs[i];
                let width = glyph.width();
                if rtl {
                    x -= width;
                }
                laid.push_glyph(LaidGlyph {
                    start: glyph.start,
                    end: glyph.end,
                    font_id: glyph.face,
                    font_weight: glyph.weight,
                    glyph_id: glyph.id,
                    flags: glyph.flags,
                    font_size: glyph.px,
                    x,
                    w: width,
                    y,
                    x_offset: glyph.x_offset,
                    y_offset: glyph.y_offset,
                    rtl: part.level.is_rtl(),
                    request: glyph.request,
                });
                if !rtl {
                    x += width;
                }
                y += glyph.px * glyph.y_advance;
                heights.add(glyph.px, glyph.ascent, glyph.descent, glyph.own_size);
            }
        }
        laid.push_row(width, heights);
    }
}
