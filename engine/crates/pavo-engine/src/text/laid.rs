//! Đoạn chữ cần dàn ([`Source`]) và chữ đã dàn ([`Laid`]): kiểu chung của mọi bộ dàn chữ.

use std::ops::Range;

use super::TextAlign;
use super::face::Family;
use super::font::FaceAttrs;
use super::footprint::heap;
use super::glyph::LaidGlyph;
use super::style::{line_height, wrap_limit};

/// Kiểu của một khoảng chữ: họ font và mặt font đã chọn.
#[derive(Clone, Copy)]
pub(super) struct Look<'a> {
    pub(super) family: Family<'a>,
    /// Mặt font mà họ đó cho kiểu đã xin.
    pub(super) face: FaceAttrs,
    /// Kiểu đã xin, để chọn mặt font của một họ dự phòng.
    pub(super) wanted: FaceAttrs,
    /// Số mà bên gọi đặt; mỗi glyph của khoảng này mang lại nó.
    pub(super) request: usize,
    /// Cỡ riêng (px vật lý).
    pub(super) size: Option<f32>,
}

/// Đoạn chữ cần dàn. Cỡ và bề rộng tính bằng pixel vật lý.
pub(super) struct Source<'a> {
    pub(super) text: &'a str,
    pub(super) size: f32,
    pub(super) max_width: Option<f32>,
    pub(super) align: TextAlign,
    /// Kiểu của cả đoạn.
    pub(super) base: Look<'a>,
    /// Các khoảng có kiểu riêng, đã sắp và không chồng nhau. Span chỉ đổi màu không ở đây, nên không đổi được hình học.
    pub(super) pieces: Vec<(Range<usize>, Look<'a>)>,
    /// Ghi đè lên `pieces`; cũng đã sắp và không chồng nhau. Chỉ bộ dàn cũ dùng.
    #[cfg(any(test, feature = "legacy-text"))]
    pub(super) fallbacks: Vec<(Range<usize>, Look<'a>)>,
}

impl<'a> Source<'a> {
    /// Kiểu mà dòng cứng trống `line` mang: của span có cỡ cuối cùng chạm cuối dòng trước (`before`) hoặc dấu ngắt của nó; ở
    /// dòng đầu là span phủ byte 0.
    pub(super) fn blank_look(&self, line: &Range<usize>, before: usize) -> Look<'a> {
        let first_after = |(r, _): &(Range<usize>, Look<'_>)| r.start < line.start.max(1);
        let touching = self.pieces[..self.pieces.partition_point(first_after)]
            .iter()
            .rev()
            .take_while(|(r, _)| r.end >= before);
        let sized = touching.map(|(_, look)| look).find(|l| l.size.is_some());
        *sized.unwrap_or(&self.base)
    }
}

/// Kiểu của một dòng cứng trống có cỡ riêng.
struct Blank {
    hard_line: usize,
    request: usize,
    weight: u16,
    px: f32,
}

/// Một dòng hiển thị trong [`Laid`]. Glyph của nó bắt đầu ở chỗ glyph của dòng trước kết thúc.
struct Row {
    hard_line: usize,
    glyphs_end: usize,
    top: f32,
    baseline: f32,
    height: f32,
    width: f32,
}

struct HardLine {
    range: Range<usize>,
    rtl: bool,
}

/// Một đoạn chữ đã dàn thành dòng.
pub(super) struct Laid {
    text: String,
    hard_lines: Vec<HardLine>,
    rows: Vec<Row>,
    glyphs: Vec<LaidGlyph>,
    blanks: Vec<Blank>,
    /// Kiểu của dòng trống không có trong `blanks`: `(Look::request, độ đậm, cỡ px)`.
    base: (usize, u16, f32),
    box_width: Option<f32>,
    align: TextAlign,
}

/// Số đo dọc của một dòng hiển thị.
#[derive(Clone, Copy, Default)]
pub(super) struct RowHeights {
    /// Phần cao nhất trên đường cơ sở và phần thấp nhất dưới nó.
    pub(super) ascent: f32,
    pub(super) descent: f32,
    /// Chiều cao dòng lớn nhất trong các cỡ riêng; không có thì theo cỡ của đoạn.
    pub(super) own_height: Option<f32>,
}

impl RowHeights {
    /// Tính thêm một glyph cỡ `px` mà font cao `ascent` trên đường cơ sở và `descent` dưới nó (em).
    pub(super) fn add(&mut self, px: f32, ascent: f32, descent: f32, own_size: bool) {
        self.ascent = self.ascent.max(px * ascent);
        self.descent = self.descent.max(px * descent);
        if own_size {
            let height = line_height(px);
            self.own_height = Some(self.own_height.map_or(height, |own| own.max(height)));
        }
    }
}

impl Laid {
    /// Chưa có dòng nào; `box_width` là bề rộng mà các dòng được canh trong đó.
    pub(super) fn new(source: &Source<'_>, box_width: Option<f32>) -> Self {
        Self {
            text: source.text.to_owned(),
            hard_lines: Vec::new(),
            rows: Vec::new(),
            glyphs: Vec::new(),
            blanks: Vec::new(),
            base: (source.base.request, source.base.face.weight, source.size),
            box_width,
            align: source.align,
        }
    }

    /// Thêm dòng cứng kế tiếp; các dòng hiển thị của nó theo sau bằng [`Self::push_row`].
    pub(super) fn push_hard_line(&mut self, source: &Source<'_>, range: Range<usize>, rtl: bool) {
        if range.is_empty() {
            let before = self.hard_lines.last().map_or(0, |line| line.range.end);
            let look = source.blank_look(&range, before);
            if let Some(px) = look.size {
                self.blanks.push(Blank {
                    hard_line: self.hard_lines.len(),
                    request: look.request,
                    weight: look.face.weight,
                    px,
                });
            }
        }
        self.hard_lines.push(HardLine { range, rtl });
    }

    /// Thêm một dòng hiển thị của dòng cứng cuối, gồm các glyph đã thêm bằng [`Self::push_glyph`] từ dòng trước.
    pub(super) fn push_row(&mut self, width: f32, heights: RowHeights) {
        let RowHeights {
            ascent,
            descent,
            own_height,
        } = heights;
        let hard_line = self.hard_lines.len() - 1;
        let height = own_height.unwrap_or_else(|| {
            let blank = self.blanks.last().filter(|b| b.hard_line == hard_line);
            line_height(blank.map_or(self.base.2, |blank| blank.px))
        });
        let top = self.rows.last().map_or(0.0, |row| row.top + row.height);
        self.rows.push(Row {
            hard_line,
            glyphs_end: self.glyphs.len(),
            top,
            baseline: top + (height - (ascent + descent)) / 2.0 + ascent,
            height,
            width,
        });
    }

    pub(super) fn push_glyph(&mut self, glyph: LaidGlyph) {
        self.glyphs.push(glyph);
    }

    /// Trả lại phần bộ nhớ cấp dư: bố cục được giữ lâu trong bộ nhớ đệm.
    pub(super) fn finish(mut self) -> Self {
        self.hard_lines.shrink_to_fit();
        self.rows.shrink_to_fit();
        self.glyphs.shrink_to_fit();
        self.blanks.shrink_to_fit();
        self
    }

    /// Các dòng hiển thị, từ trên xuống.
    pub(super) fn lines(&self) -> impl Iterator<Item = LaidLine<'_>> {
        let mut first = 0;
        self.rows.iter().map(move |row| {
            let glyphs = &self.glyphs[first..row.glyphs_end];
            first = row.glyphs_end;
            let line = &self.hard_lines[row.hard_line];
            LaidLine {
                hard_line: row.hard_line,
                text: &self.text[line.range.clone()],
                rtl: line.rtl,
                glyphs: LaidGlyphs(glyphs),
                top: row.top,
                baseline: row.baseline,
                height: row.height,
                width: row.width,
            }
        })
    }

    /// Bề rộng (px) mà các dòng được canh trong đó; `None` khi không có giới hạn và không cần canh.
    pub(super) fn box_width(&self) -> Option<f32> {
        self.box_width
    }

    pub(super) fn align(&self) -> TextAlign {
        self.align
    }

    /// Kiểu mà dòng cứng `line` mang khi nó trống: `(Look::request, độ đậm, cỡ px)`.
    pub(super) fn blank_look(&self, line: usize) -> (usize, u16, f32) {
        let found = self.blanks.binary_search_by_key(&line, |b| b.hard_line);
        found.map_or(self.base, |i| {
            let blank = &self.blanks[i];
            (blank.request, blank.weight, blank.px)
        })
    }

    /// Byte heap mà chữ đã dàn giữ, không kể chính `Laid`.
    pub(super) fn heap_bytes(&self) -> usize {
        heap::<u8>(self.text.capacity())
            + heap::<HardLine>(self.hard_lines.capacity())
            + heap::<Row>(self.rows.capacity())
            + heap::<LaidGlyph>(self.glyphs.capacity())
            + heap::<Blank>(self.blanks.capacity())
    }
}

/// Bề rộng (px) để canh chữ không giới hạn chiều rộng, khi có dòng hẹp hơn dòng dài nhất mà không nằm ở mép trái. `lines` là
/// `(hướng phải sang trái, bề rộng)` của từng dòng. `None` khi mọi dòng canh trái, hoặc dài bằng nhau.
pub(super) fn align_box_width(
    lines: impl Iterator<Item = (bool, f32)> + Clone,
    align: TextAlign,
) -> Option<f32> {
    let widest = lines.clone().map(|(_, width)| width).fold(0.0, f32::max);
    let leaves_left = |rtl: bool| match align {
        TextAlign::Start => rtl,
        TextAlign::Left => false,
        TextAlign::Center | TextAlign::Right => true,
        TextAlign::End => !rtl,
    };
    let mut lines = lines;
    let short = lines.any(|(rtl, width)| leaves_left(rtl) && width < widest);
    short.then(|| wrap_limit(widest)).flatten()
}

/// Một dòng hiển thị. Độ dài tính bằng pixel vật lý, từ góc trên trái của hộp chữ.
pub(super) struct LaidLine<'a> {
    /// Dòng cứng chứa nó (chỉ số trong `hard_lines`); dòng xuống mềm có cùng số.
    pub(super) hard_line: usize,
    /// Chữ của cả dòng cứng.
    pub(super) text: &'a str,
    /// Hướng của dòng cứng.
    #[cfg_attr(not(test), expect(dead_code, reason = "chỉ test đọc"))]
    pub(super) rtl: bool,
    pub(super) glyphs: LaidGlyphs<'a>,
    pub(super) top: f32,
    /// Đường cơ sở; ở dòng trống chỉ là giữa dòng.
    pub(super) baseline: f32,
    pub(super) height: f32,
    pub(super) width: f32,
}

/// Các glyph của một dòng, theo thứ tự hiển thị.
#[derive(Clone, Copy)]
pub(super) struct LaidGlyphs<'a>(&'a [LaidGlyph]);

impl<'a> LaidGlyphs<'a> {
    pub(super) fn iter(self) -> impl Iterator<Item = LaidGlyph> + use<'a> {
        self.0.iter().copied()
    }

    pub(super) fn first(self) -> Option<LaidGlyph> {
        self.0.first().copied()
    }

    pub(super) fn last(self) -> Option<LaidGlyph> {
        self.0.last().copied()
    }

    pub(super) fn is_empty(self) -> bool {
        self.0.is_empty()
    }
}
