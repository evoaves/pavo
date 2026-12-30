//! Bố cục chữ: span, lỗi, `TextLayout` và các đường đo/dàn (có bộ nhớ đệm).

use std::fmt;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};

use cosmic_text::{Buffer, LayoutRun, Metrics, fontdb};

use super::cache::{LAYOUT_CACHE_MAX_TEXT, LayoutKey};
use super::report::{GlyphReport, report_of};
use super::shaping::{Shaped, hard_lines};
use super::style::{effective_size, line_height};
use super::{
    ExactGlyph, FontFamily, FontMode, FontStyle, FontWeight, PlacedGlyph, TextStyle, TextSystem,
    caret,
};
use crate::geometry::{Color, Size};

/// A range of the text with its own attributes. A span that changes only the size or the color does not
/// split the shaping: ligatures, kerning and clusters cross its edges. A span that changes the weight, the
/// style or the font family uses another face, so it does split. If an edge lies inside a cluster, the
/// whole cluster takes the attributes of its first character.
///
/// `#[non_exhaustive]`: outside this crate, build it with [`Span::new`] and `with_*`, not with a struct
/// literal.
///
/// ```compile_fail,E0639
/// use pavo_engine::text::Span;
///
/// let _ = Span { range: 0..1, size: None, color: None, weight: None, style: None, family: None };
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Span {
    /// UTF-8 byte range in the text. It must lie inside the text, on character boundaries, and must not be
    /// empty or overlap another span.
    pub range: Range<usize>,
    /// Font size (dp) of this range; `None` uses the size of [`TextStyle`]. Valid as [`TextStyle::size`].
    pub size: Option<f32>,
    /// Color of this range; `None` uses the color of the whole text.
    pub color: Option<Color>,
    /// Experimental: the font weight of this range; `None` uses the weight of [`TextStyle`].
    pub weight: Option<FontWeight>,
    /// Experimental: the font style of this range; `None` uses the style of [`TextStyle`].
    pub style: Option<FontStyle>,
    /// Experimental: the font family of this range; `None` uses the family of [`TextStyle`]. See
    /// [`Span::with_family`].
    pub family: Option<FontFamily>,
}

impl Span {
    /// A span over `range` that changes nothing yet.
    pub fn new(range: Range<usize>) -> Self {
        Self {
            range,
            size: None,
            color: None,
            weight: None,
            style: None,
            family: None,
        }
    }

    /// Sets the font size (dp).
    #[must_use]
    pub fn with_size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    /// Sets the color.
    #[must_use]
    pub fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// Experimental: sets the font weight (see [`FontWeight`]).
    #[must_use]
    pub fn with_weight(mut self, weight: FontWeight) -> Self {
        self.weight = Some(weight);
        self
    }

    /// Experimental: sets the font style (see [`FontStyle`]).
    #[must_use]
    pub fn with_style(mut self, style: FontStyle) -> Self {
        self.style = Some(style);
        self
    }

    /// Experimental: sets the font family, for example for inline code in a paragraph.
    ///
    /// - All spans of a line share one baseline, whatever their families. The line height follows the
    ///   font sizes, not the families.
    /// - The size, the carets, the hit test and the drawn text all use the family of the span.
    /// - The weight and the style of the span, or of the [`TextStyle`], pick a face of this family.
    /// - Text is shaped separately on each side of a family change: no kerning or ligature crosses it.
    /// - An unknown [`FontId`](super::FontId) falls back to sans-serif, or is
    ///   [`TextLayoutError::FontUnavailable`] in [`FontMode::Strict`], as for [`TextStyle::family`].
    ///
    /// ```
    /// use pavo_engine::text::{FontFamily, Span};
    ///
    /// // `Run cargo test first.` with the command in a monospace font.
    /// let code = Span::new(4..14).with_family(FontFamily::Monospace);
    /// assert_eq!(code.family, Some(FontFamily::Monospace));
    /// ```
    #[must_use]
    pub fn with_family(mut self, family: FontFamily) -> Self {
        self.family = Some(family);
        self
    }
}

/// The data for building a `TextLayout` is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum TextLayoutError {
    /// The font size of the style or of a span is not valid (NaN, infinite, ≤ 0).
    InvalidSize,
    /// A span goes past the length of the string, or `start > end`.
    SpanOutOfRange,
    /// The start or end of a span is not on a UTF-8 character boundary.
    SpanNotOnCharBoundary,
    /// A span is empty (it covers 0 bytes).
    SpanEmpty,
    /// Two spans overlap.
    SpanOverlap,
    /// The text system has no font (`deterministic()` with no font loaded).
    NoFonts,
    /// `Strict` mode: the requested font is not available (unknown id, or a generic family that is not assigned).
    FontUnavailable,
    /// `Strict` mode: there are missing glyphs, or glyphs taken from a font other than the requested one.
    StrictGlyphs {
        /// Number of glyphs that no font has.
        missing: usize,
        /// Number of glyphs taken from a fallback font.
        fallback: usize,
    },
}

impl fmt::Display for TextLayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidSize => "invalid font size",
            Self::SpanOutOfRange => "span out of range",
            Self::SpanNotOnCharBoundary => "span not on a char boundary",
            Self::SpanEmpty => "span is empty",
            Self::SpanOverlap => "spans overlap",
            Self::NoFonts => "no fonts loaded",
            Self::FontUnavailable => "requested font is not available (strict mode)",
            Self::StrictGlyphs { .. } => "missing or fallback glyphs (strict mode)",
        })
    }
}

impl std::error::Error for TextLayoutError {}

/// A text layout built ONCE: the single source for both the measurements and the drawn glyphs (the same
/// shaping), so the measured size and the drawing cannot differ.
///
/// `Clone` is cheap (the shaped layout is shared): the cache of [`TextSystem`] returns the same layout for
/// every `measure` or `layout_text` with the same text, style and spans.
#[derive(Clone)]
pub struct TextLayout {
    pub(super) buffer: Arc<Buffer>,
    /// Chuỗi đã dựng layout (chỉ số caret/chọn tính trên chuỗi này).
    pub(super) text: Arc<str>,
    /// Chiều cao dòng (dp) của chuỗi rỗng.
    pub(super) base_line: f32,
    /// Điểm dừng caret, tính lười ở lần hỏi đầu tiên (chia sẻ giữa các bản sao).
    pub(super) stops: Arc<OnceLock<Vec<caret::LineStops>>>,
    /// Span đã sắp theo `range.start`.
    pub(super) spans: Arc<[Span]>,
    /// Byte đầu của từng dòng (đoạn) trong chuỗi gốc.
    pub(super) line_starts: Arc<[usize]>,
    /// Baseline (dp) của từng dòng hiển thị.
    pub(super) baselines: Arc<[f32]>,
    /// Glyph đã dàn để vẽ, tính lười ở lần vẽ đầu tiên (chia sẻ giữa các bản sao): vẽ lại cùng
    /// bố cục ở các khung sau không dàn lại từng glyph.
    /// Bộ đếm byte của bộ nhớ đệm tính phần này khi nó được dựng: đường vẽ đặt trước byte của nó
    /// TRƯỚC khi dựng (ADR 0017 QĐ-12.3); dựng ở nơi khác thì được cộng ở lần đối chiếu mỗi khung.
    pub(super) placed: Arc<OnceLock<Arc<[PlacedGlyph]>>>,
    /// Cờ dùng chung với bộ nhớ đệm đã lưu bố cục này (`None` nếu bố cục không qua bộ nhớ đệm):
    /// bật khi một phần lười (điểm dừng caret, glyph đã dàn) vừa được dựng VÀ công bố (sau
    /// `get_or_init`, xem [`TextLayout::init_lazy`]), để bộ nhớ đệm cộng byte
    /// của nó ở thao tác kế tiếp, kể cả khi `TextSystem` dùng độc lập (không có lần đối chiếu mỗi khung).
    pub(super) lazy_built: Option<Arc<AtomicBool>>,
    pub(super) scale: f32,
    pub(super) size: Size,
    pub(super) lines: usize,
    pub(super) report: GlyphReport,
}

impl TextLayout {
    /// The number of missing and fallback glyphs of this layout, relative to the requested font.
    pub fn glyph_report(&self) -> GlyphReport {
        self.report
    }

    /// Size of the text box in dp, as wide as its longest line. With `max_width`, lines are aligned within
    /// `max_width`, so centered, right aligned and right-to-left lines can lie outside this width. Without
    /// `max_width`, every line lies inside the box.
    pub fn size(&self) -> Size {
        self.size
    }

    /// Number of laid out lines (at least 1).
    pub fn line_count(&self) -> usize {
        self.lines
    }

    /// Baseline of each displayed line, top to bottom, in dp from the top of the text box. There is one value
    /// per line, [`TextLayout::line_count`] in total, and lines made by soft wrapping count too. A blank line
    /// has the baseline of its font and size.
    ///
    /// These values are not rounded. When text is drawn, each baseline is rounded to a whole physical pixel.
    ///
    /// ```no_run
    /// use pavo_engine::text::{TextStyle, TextSystem};
    ///
    /// let mut system = TextSystem::new()?;
    /// let layout = system.layout_text("one\ntwo", &TextStyle::new(16.0), &[])?;
    /// for baseline in layout.line_baselines() {
    ///     println!("{baseline} dp");
    /// }
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn line_baselines(&self) -> &[f32] {
        &self.baselines
    }

    /// Glyph đã dàn, dựng ngoài đường đặt trước (chỉ test): cache cộng byte ở thao tác kế tiếp.
    #[cfg(test)]
    pub(crate) fn placed_glyphs(&self) -> Arc<[PlacedGlyph]> {
        Arc::clone(self.init_lazy(&self.placed, || self.place_glyphs().into()))
    }

    /// Glyph đã dàn, vị trí bút làm tròn pixel, kèm màu span. Gọi sau khi `grow_placed` đã nhận: byte của glyph đã được cộng, hoặc
    /// cache không giữ bố cục này. Không báo cache, vì mỗi lần báo làm thao tác kế tiếp quét mọi mục.
    fn placed_glyphs_counted(&self) -> Arc<[PlacedGlyph]> {
        Arc::clone(get_or_build(&self.placed, || self.place_glyphs().into()).0)
    }

    /// Giá trị của phần lười `cell`, dựng bằng `build` nếu chưa có, rồi báo bộ nhớ đệm đã lưu bố cục
    /// này (nếu có). Thứ tự công bố (bảng ở `docs/research/r0-mem.md` mục 2.1): `get_or_init` trả về
    /// (giá trị đã công bố, mọi luồng `get` thấy nó) RỒI mới bật cờ, và chỉ luồng thực sự dựng bật.
    /// Bật cờ bên trong closure (trước khi công bố) thì một lần đối chiếu xen giữa hạ cờ mà chưa thấy
    /// giá trị, và phần này bị bỏ sót.
    pub(super) fn init_lazy<'a, T>(
        &self,
        cell: &'a OnceLock<T>,
        build: impl FnOnce() -> T,
    ) -> &'a T {
        let (value, built) = get_or_build(cell, build);
        if built {
            self.mark_lazy_built();
        }
        value
    }

    /// Báo cho bộ nhớ đệm đã lưu bố cục này (nếu có) rằng một phần lười vừa được dựng VÀ đã công bố.
    /// `swap` (đọc-sửa-ghi) với `Release`: nằm trong chuỗi release của mọi lần bật trước, nên lần
    /// đối chiếu nào đọc được cờ bật (`Acquire`) cũng thấy mọi phần đã công bố trước các lần bật đó.
    fn mark_lazy_built(&self) {
        if let Some(flag) = &self.lazy_built {
            flag.swap(true, Ordering::Release);
        }
    }

    fn place_glyphs(&self) -> Vec<PlacedGlyph> {
        let mut glyphs = Vec::with_capacity(self.report.glyphs);
        for run in self.buffer.layout_runs() {
            let baseline = run.line_y.round() as i32;
            let line_start = self.line_starts.get(run.line_i).copied().unwrap_or(0);
            for glyph in run.glyphs {
                let physical = glyph.physical((0.0, 0.0), 1.0);
                #[cfg(test)]
                let physical = super::sharpness_probe::adjust(glyph, physical);
                glyphs.push(PlacedGlyph {
                    color: self.color_at(line_start + glyph.start),
                    key: physical.cache_key,
                    x: physical.x,
                    y: baseline + physical.y,
                });
            }
        }
        glyphs
    }

    /// Như [`Self::place_glyphs`] nhưng giữ vị trí bút chính xác, cho đoạn chữ có mức phóng.
    pub(crate) fn exact_glyphs(&self) -> impl Iterator<Item = ExactGlyph> + '_ {
        self.buffer.layout_runs().flat_map(move |run| {
            let line_start = self.line_starts.get(run.line_i).copied().unwrap_or(0);
            run.glyphs.iter().map(move |glyph| ExactGlyph {
                color: self.color_at(line_start + glyph.start),
                key: glyph.physical((0.0, 0.0), 1.0).cache_key,
                x: glyph.x + glyph.font_size * glyph.x_offset,
                y: run.line_y + glyph.y - glyph.font_size * glyph.y_offset,
            })
        })
    }

    pub(super) fn color_at(&self, byte: usize) -> Option<Color> {
        let i = self.spans.partition_point(|s| s.range.end <= byte);
        self.spans
            .get(i)
            .filter(|s| s.range.start <= byte)
            .and_then(|s| s.color)
    }

    /// Hệ số tỉ lệ đã dùng khi dàn (1 cho số đo dp).
    #[allow(dead_code)]
    pub(crate) fn scale(&self) -> f32 {
        self.scale
    }
}

/// Giá trị của `cell`, và lời gọi này có phải là lời gọi đã dựng nó không.
fn get_or_build<T>(cell: &OnceLock<T>, build: impl FnOnce() -> T) -> (&T, bool) {
    let mut built = false;
    let value = cell.get_or_init(|| {
        let value = build();
        #[cfg(test)]
        lazy_hook::before_publish();
        built = true;
        value
    });
    (value, built)
}

/// Kết quả của [`TextSystem::layout_extent`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) struct TextExtent {
    /// Mép trái và phải (dp) của các glyph theo bề rộng bút. Có `max_width` thì dòng RTL, dòng canh giữa
    /// hay canh phải nằm theo `max_width`, tức là có thể ngoài [`TextLayout::size`].
    pub(crate) x: (f32, f32),
    /// Chiều cao hộp chữ (dp).
    pub(crate) height: f32,
    /// Cỡ chữ hiệu lực lớn nhất của kiểu và các span (dp, đã kẹp `MAX_FONT_DP`).
    pub(crate) em: f32,
}

/// Kiểm và sắp span; trả bản đã sắp.
pub(super) fn checked_spans(text: &str, spans: &[Span]) -> Result<Vec<Span>, TextLayoutError> {
    let mut sorted = spans.to_vec();
    for span in &sorted {
        let Range { start, end } = span.range;
        if start > end || end > text.len() {
            return Err(TextLayoutError::SpanOutOfRange);
        }
        if start == end {
            return Err(TextLayoutError::SpanEmpty);
        }
        if !text.is_char_boundary(start) || !text.is_char_boundary(end) {
            return Err(TextLayoutError::SpanNotOnCharBoundary);
        }
        if span.size.is_some_and(|s| effective_size(s).is_none()) {
            return Err(TextLayoutError::InvalidSize);
        }
    }
    sorted.sort_by_key(|s| s.range.start);
    if sorted.windows(2).any(|w| w[0].range.end > w[1].range.start) {
        return Err(TextLayoutError::SpanOverlap);
    }
    Ok(sorted)
}

/// Span dùng để vẽ `text` (có thể đã bị cắt ngắn so với chuỗi gốc): cắt span vượt `text`, rồi kiểm.
/// Span sai (chỉ xảy ra khi trường `spans` bị gán trực tiếp, bỏ qua `with_spans`) bị bỏ hết: chữ
/// vẫn vẽ, không màu/cỡ riêng, không panic.
pub(crate) fn spans_for_draw(text: &str, spans: &[Span]) -> Vec<Span> {
    let clipped: Vec<Span> = spans
        .iter()
        .filter(|s| s.range.start < text.len())
        .map(|s| Span {
            range: s.range.start..s.range.end.min(text.len()),
            ..s.clone()
        })
        .collect();
    checked_spans(text, &clipped).unwrap_or_default()
}

/// Kiểm span của `text` (không đổi chúng).
pub(crate) fn validate_spans(text: &str, spans: &[Span]) -> Result<(), TextLayoutError> {
    checked_spans(text, spans).map(|_| ())
}

impl TextSystem {
    /// Số lần bố cục lấy từ bộ nhớ đệm từ khi tạo (cộng dồn; profiler đọc hiệu hai thời điểm).
    pub(crate) fn layout_cache_hits(&self) -> u64 {
        self.layout_cache_hits
    }

    /// The size (dp) of `text` laid out with `style`. Empty text is exactly one line tall. With an invalid font size (0,
    /// negative, NaN, infinite) or without any font, the size is 0 in both directions, also for empty text.
    pub fn measure(&mut self, text: &str, style: &TextStyle) -> Size {
        self.build_layout(text, style, &[], 1.0)
            .map_or(Size::new(0.0, 0.0), |layout| layout.size())
    }

    /// Biên bố cục (dp) và cỡ em lớn nhất (dp) của đoạn chữ khi đường vẽ dàn nó ở `scale`: cùng chuỗi,
    /// kiểu, span đã lọc (`spans_for_draw`) và khoá bộ nhớ đệm với đường vẽ, nên lần vẽ sau dùng lại bố cục đã lưu khi
    /// chuỗi không dài quá `LAYOUT_CACHE_MAX_TEXT` byte (16 KiB, `text/cache.rs`); chuỗi dài hơn không vào bộ nhớ đệm
    /// (`build_layout` gọi thẳng `shape_layout`), nên đường vẽ dàn lại nó. Dùng cho
    /// ước lượng biên chữ của lớp (`gpu/layer_bounds.rs`; người gọi cắt chuỗi dài theo ngân sách trước,
    /// như đường vẽ). `None` nếu cỡ chữ của kiểu không hợp lệ (chữ không được vẽ).
    pub(crate) fn layout_extent(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
        scale: f32,
    ) -> Option<TextExtent> {
        let spans = spans_for_draw(text, spans);
        let layout = self.build_layout(text, style, &spans, scale)?;
        let em = spans
            .iter()
            .filter_map(|span| span.size.and_then(effective_size))
            .fold(effective_size(style.size)?, f32::max);
        let x = layout
            .buffer
            .layout_runs()
            .flat_map(|run| run.glyphs)
            .fold((0.0_f32, 0.0_f32), |(left, right), g| {
                (left.min(g.x), right.max(g.x + g.w))
            });
        Some(TextExtent {
            x: (x.0 / scale, x.1 / scale),
            height: layout.size().height,
            em,
        })
    }

    /// Dàn `text` ở cỡ vật lý `style.size * scale`; glyph có vị trí bút làm tròn pixel. Đường vẽ dùng
    /// `layout_spans`; hàm này giữ cho test.
    #[cfg(test)]
    pub(crate) fn layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        scale: f32,
    ) -> Arc<[PlacedGlyph]> {
        self.layout_spans(text, style, &[], scale)
    }

    /// Như `layout` nhưng có span (đã kiểm). Đếm glyph thiếu/dự phòng vào `stats`.
    pub(crate) fn layout_spans(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
        scale: f32,
    ) -> Arc<[PlacedGlyph]> {
        let Some(layout) = self.layout_drawn(text, style, spans, scale) else {
            return Arc::from([]);
        };
        let report = layout.report;
        // Glyph đã dàn là phần lười của bố cục đã lưu: đặt trước byte của nó TRƯỚC khi dựng. Không đủ
        // hạn mức thì dựng tạm cho khung này mà không giữ trong bố cục đã lưu (QĐ-12.3 bước 3).
        if layout.placed.get().is_none()
            && text.len() <= LAYOUT_CACHE_MAX_TEXT
            && !self
                .cache
                .grow_placed(&LayoutKey::new(text, style, spans, scale), report.glyphs)
        {
            return layout.place_glyphs().into();
        }
        layout.placed_glyphs_counted()
    }

    /// Bố cục cho một lần vẽ, đã đếm glyph thiếu/dự phòng vào `stats`. `None` nếu cỡ chữ không hợp lệ.
    pub(crate) fn layout_drawn(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
        scale: f32,
    ) -> Option<TextLayout> {
        let layout = self.build_layout(text, style, spans, scale)?;
        // Cùng giá trị với `report_of` tính lại: bộ nhớ đệm bị xoá khi font/cấu hình đổi.
        self.stats.glyphs_missing += layout.report.missing as u64;
        self.stats.glyphs_fallback += layout.report.fallback as u64;
        Some(layout)
    }

    /// Dựng bố cục ở `scale`. `None` nếu cỡ chữ của kiểu không hợp lệ. `spans` đã qua `checked_spans`.
    pub(super) fn build_layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
        scale: f32,
    ) -> Option<TextLayout> {
        // Văn bản rất dài không vào bộ nhớ đệm: giữ khoá + bố cục của nó tốn hơn lợi.
        if text.len() > LAYOUT_CACHE_MAX_TEXT {
            return self.shape_layout(text, style, spans, scale);
        }
        let key = LayoutKey::new(text, style, spans, scale);
        if let Some(hit) = self.cache.get(&key) {
            self.layout_cache_hits += 1;
            return Some(hit);
        }
        let mut layout = self.shape_layout(text, style, spans, scale)?;
        layout.lazy_built = Some(self.cache.lazy_signal());
        self.cache.insert(&key, layout.clone());
        Some(layout)
    }

    /// Shape và dựng bố cục (không qua bộ nhớ đệm).
    pub(super) fn shape_layout(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
        scale: f32,
    ) -> Option<TextLayout> {
        #[cfg(test)]
        LONGEST_SHAPED.with(|longest| longest.set(longest.get().max(text.len())));
        let Shaped { buffer, primaries } = self.shape_spans(text, style, spans, scale)?;
        let report = report_of(&buffer, &primaries);
        let mut width = 0.0_f32;
        let mut lines = 0_usize;
        let mut runs_height = 0.0_f32;
        let mut baselines = Vec::new();
        for run in buffer.layout_runs() {
            let baseline = if run.glyphs.is_empty() {
                self.blank_baseline(&buffer, &run, &primaries)
            } else {
                run.line_y
            };
            baselines.push(baseline / scale);
            width = width.max(run.line_w);
            runs_height += run.line_height;
            lines += 1;
        }
        let base_line = line_height(effective_size(style.size).unwrap_or(0.0));
        let height = if spans.is_empty() {
            lines.max(1) as f32 * base_line
        } else if lines == 0 {
            base_line
        } else {
            runs_height / scale
        };
        let line_starts: Arc<[usize]> = hard_lines(text).iter().map(|line| line.start).collect();
        Some(TextLayout {
            buffer: Arc::new(buffer),
            text: text.into(),
            base_line,
            stops: Arc::new(OnceLock::new()),
            spans: spans.into(),
            placed: Arc::new(OnceLock::new()),
            lazy_built: None,
            line_starts,
            baselines: baselines.into(),
            scale,
            size: Size::new(width / scale, height),
            lines: lines.max(1),
            report,
        })
    }

    /// Baseline (px) của dòng trống `run`, như khi dòng đó có chữ của font và cỡ mà nó mang. cosmic-text tính
    /// baseline từ glyph, nên ở dòng trống `line_y` của nó chỉ là giữa dòng.
    fn blank_baseline(
        &mut self,
        buffer: &Buffer,
        run: &LayoutRun,
        primaries: &[Option<fontdb::ID>],
    ) -> f32 {
        let attrs = buffer.lines[run.line_i].attrs_list().defaults();
        let px = attrs
            .metrics_opt
            .map_or(buffer.metrics(), Metrics::from)
            .font_size;
        // Họ font không có face nào (generic chưa gán): lấy một face bất kỳ, vì chữ cũng sẽ dùng font dự phòng.
        let face =
            primaries[attrs.metadata].or_else(|| self.fonts.db().faces().next().map(|f| f.id));
        let font = face.and_then(|id| self.fonts.get_font(id, attrs.weight));
        // Ascent cộng descent (âm), theo em: phần baseline nằm dưới giữa dòng là một nửa tổng này.
        let below_middle = font.map_or(0.0, |font| {
            let metrics = font.metrics();
            (metrics.ascent + metrics.descent) / f32::from(metrics.units_per_em)
        });
        run.line_top + (run.line_height + below_middle * px) / 2.0
    }

    /// Builds the layout of `text` with `spans` (size, color, weight, italic style, font family by range) ONCE; the
    /// measurements and the drawn glyphs come from this same layout. Bad data is rejected at once.
    ///
    /// Hard line breaks (the same for `measure`, `layout_text` and drawing, with or without spans): `\r\n` is one
    /// break; `\n`, `\r`, U+001C, U+001D, U+001E, U+0085 and U+2029 are each one break. A string that ends with a
    /// break has one more empty line at the end. An empty line takes its height from the last span with a size that
    /// touches the end of the previous line or its break, and otherwise from the size of `style`.
    pub fn layout_text(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
    ) -> Result<TextLayout, TextLayoutError> {
        let spans = checked_spans(text, spans)?;
        if self.fonts.db().faces().next().is_none() {
            return Err(TextLayoutError::NoFonts);
        }
        let strict = self.config.mode == FontMode::Strict;
        let mut families = spans.iter().filter_map(|s| s.family).chain([style.family]);
        if strict && families.any(|family| self.primary_font(family).is_none()) {
            return Err(TextLayoutError::FontUnavailable);
        }
        let layout = self
            .build_layout(text, style, &spans, 1.0)
            .ok_or(TextLayoutError::InvalidSize)?;
        let report = layout.report;
        if strict && (report.missing > 0 || report.fallback > 0) {
            return Err(TextLayoutError::StrictGlyphs {
                missing: report.missing,
                fallback: report.fallback,
            });
        }
        Ok(layout)
    }
}

#[cfg(test)]
thread_local! {
    /// Chỉ test: số byte của chuỗi dài nhất luồng này đã dàn (`shape_layout`, kể cả khi không qua bộ nhớ đệm) từ lần
    /// đọc trước ([`take_longest_shaped`]).
    static LONGEST_SHAPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Chỉ test: số byte của chuỗi dài nhất luồng này đã dàn từ lần gọi trước, rồi đặt lại về 0. Đo tất định khối lượng
/// dàn chữ (vd. lượt tính biên của lớp phải cắt chuỗi dài theo ngân sách như đường vẽ).
#[cfg(test)]
pub(crate) fn take_longest_shaped() -> usize {
    LONGEST_SHAPED.with(|longest| longest.replace(0))
}

/// Điểm quan sát cho test xen kẽ luồng: móc chạy MỘT lần trên luồng đã đặt nó, ngay sau khi phần lười
/// được dựng và TRƯỚC khi `get_or_init` công bố giá trị (xem `TextLayout::init_lazy`).
#[cfg(test)]
pub(super) mod lazy_hook {
    use std::cell::RefCell;

    thread_local! {
        static BEFORE_PUBLISH: RefCell<Option<Box<dyn FnOnce()>>> = const { RefCell::new(None) };
    }

    /// Đặt móc cho lần dựng phần lười kế tiếp trên luồng này.
    pub(in crate::text) fn set_before_publish(hook: impl FnOnce() + 'static) {
        BEFORE_PUBLISH.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
    }

    pub(super) fn before_publish() {
        if let Some(hook) = BEFORE_PUBLISH.with(|slot| slot.borrow_mut().take()) {
            hook();
        }
    }
}
