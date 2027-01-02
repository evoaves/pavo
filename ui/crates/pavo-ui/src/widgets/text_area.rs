//! `TextArea`: a controlled **multi-line** text editor, built on the editing core [`TextEditState`] in multi-line mode
//! ([`TextEditState::multiline`]) and on the same foundation as [`TextInput`](crate::widgets::text_input::TextInput).
//!
//! # Controlled model
//!
//! The app keeps the string; the widget keeps caret, selection, preedit (`WidgetState::edit`), vertical/horizontal
//! scroll offsets (`WidgetState::text_scroll_y`, `text_scroll_x`) and the field's caret state
//! (`WidgetState::area_caret`: desired column of ↑/↓, side of a soft line break, last bring-caret-into-view), by
//! `WidgetId`. As with `TextInput`: `value` is synced into state each time `view` is rebuilt (unchanged if equal), and
//! `on_change(new string)` is emitted **if and only if** a user action changes the **committed** string (typing, Enter,
//! IME commit, deletion); preedit, movement, selection, scrolling or the app changing `value` itself emit nothing.
//!
//! Text follows the core's multi-line rule: `\r\n` and `\r` become `\n`, other mandatory breaks become `\n`, tabs are
//! kept, other control characters are removed. Typing, pasting and IME cannot grow the string past
//! [`TextArea::max_bytes`] (default [`DEFAULT_MAX_BYTES`] = 1 MiB; the excess is cut at a grapheme boundary); an app
//! `value` longer than the cap is **not truncated**, it just cannot grow further.
//!
//! # Keys
//!
//! Enter (without Ctrl/Alt/Logo) inserts `\n`. Shift+Enter or Ctrl+Enter emit `on_submit` when set (not repeats);
//! without `on_submit`, Shift+Enter inserts `\n` and Ctrl+Enter does nothing. ↑/↓ move by **display line** and keep the
//! **desired column** (the first ↑/↓ takes the current x coordinate; passing a short line then a long one still returns
//! to the old column; every other command clears it); ↑ on the first line goes to the string start, ↓ on the last line
//! to the string end. Home/End: display line start/end; Ctrl+Home/End: string start/end; PageUp/PageDown: move by the
//! viewport's line count. Shift keeps the anchor (selecting across lines). Other keys follow [`command_for_key`]. Esc
//! and Tab are not kept (the Tab key moves focus; a tab character enters the field by paste or from `value`). Copy,
//! cut, paste as in `TextInput` (section "Clipboard" of [`crate::widgets::text_input`]); paste keeps line breaks per
//! the multi-line rule and `max_bytes`. Undo and redo as in `TextInput` (section "Undo" of the same module).
//! Double/triple click not yet available.
//!
//! # Painted frame: the single source
//!
//! At each paint, `UiApp` builds an immutable **painted frame** (`AreaFrame`) for each field and only **commits** it
//! when the paint succeeds. Painting, mouse hit-test and drag selection, ↑/↓, Home/End, PageUp/PageDown and the IME
//! area all read the committed frame; nowhere is geometry derived from the state's string. Events arriving before the
//! next frame: each committed string edit is recorded as a `Splice` (of `TextInput`); positions from the frame are
//! carried forward through the edits, the current caret position is carried back to the frame, so ↑/↓ go from where the
//! user currently sees. The one exception: ↑/↓ and PageUp/PageDown may reach paragraphs the frame did not need to measure
//! (next section); those are measured on the spot with the frame's style and width. Too many edits or a mismatched edit: commands needing layout are dropped until the next frame
//! (no guessing).
//!
//! # Paragraphs and soft lines
//!
//! The displayed text (the committed string with the preedit replacing the selection) is split into **paragraphs** at
//! `\n`. Each paragraph has a caret position table (`CaretStops`, one [`CaretMetrics::caret_positions`] call for the
//! whole paragraph, like `TextInput`) and a list of soft line starts computed by the pure function `wrap_lines` on that
//! table (rule at [`Wrap`]). A new frame reuses the layout of paragraphs matching (a prefix and suffix of paragraphs
//! with the same text, text style, text generation, mode and wrap width) the previously committed frame; only edited
//! paragraphs are re-measured and re-wrapped. Only paragraphs intersecting the viewport ± 3 buffer lines and the caret
//! paragraph ± 1 are measured; an unmeasured paragraph counts as **one** line (consistent within a frame; a long
//! paragraph may grow when first measured as scrolling reaches it). Only lines within the viewport ± buffer are painted
//! (one single-line `TextPrimitive` per line: exactly the measured text).
//!
//! **Tab** jumps to the next stop (a stop every 8 spaces) counted from the start of the painted **line**, so the whole
//! paragraph table is not right for the second soft line onward. A soft-wrapped paragraph with tabs additionally keeps
//! x coordinates measured separately from each line start, and breaks are computed with those same measurements
//! (`tabbed_lines`); when the field changes width this paragraph is re-measured. Paragraphs without tabs use the
//! single-table path above.
//!
//! A boundary at a soft break is both the end of the upper line and the start of the lower line: the caret is by
//! default drawn at the start of the lower line; End, ↑/↓ and mouse presses landing at the end of the upper line set an
//! "upstream" flag (stored with the caret byte) to draw it at the end of the upper line.
//!
//! # Direction
//!
//! As in `TextInput` (section "Direction" of [`crate::widgets::text_input`]), for each paragraph on its own: with
//! `TextDirection::Auto` each paragraph has the direction of its first strong letter. With a soft wrap, the lines of a
//! right-to-left paragraph start at the right edge. With [`Wrap::None`] they do so only when the direction is set to `Rtl`.
//! ← and → go on to the line that the reading direction leads to.
//!
//! # IME
//!
//! The preedit contains no paragraph breaks (the core's single-line rule), so the displayed text has exactly one
//! paragraph containing it; a long preedit is soft-wrapped like ordinary text, underlined with one box per line (the
//! smallest grapheme sequence covering the preedit, like `TextInput`). Mouse press: picks the line by `y` among the
//! painted lines, then the nearest point by `x` in **one target set**: for a paragraph without preedit, all boundaries
//! of the line; for a paragraph with preedit, the set built by `TextInput`'s definition (committed boundaries before
//! the underline start, both ends of the replaced region, committed boundaries after the underline end), each target
//! with its line. The IME area is the caret box of the current line clipped to the visible area and the window. The IME
//! path has been **tested with simulated events; not yet tested with a real IME**.
//!
//! # Scrolling and size
//!
//! The field scrolls vertically (and horizontally with [`Wrap::None`]) inside: when the caret changes (compared with
//! the last brought into view), the frame moves minimally to show the caret; otherwise it keeps the stored offset, so
//! the wheel can scroll away from the caret. A **vertical** wheel over the field scrolls it while it can still scroll
//! vertically, and at the top/bottom passes on to the ancestor `ScrollView`. A **horizontal** wheel is not taken by the
//! field (passes to ancestors), even when [`Wrap::None`] text overflows horizontally: text only scrolls horizontally
//! following the caret. Height = the number of **paragraphs** of `value` clamped to `[min_rows, max_rows]` lines (soft
//! lines do not make the field taller: layout does not measure text).

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use crate::components::{BorderRole, Element, ElementKind, SurfaceRole};
use crate::engine::display_list::{RectPrimitive, TextPrimitive};
use crate::engine::geometry::{Point, Rect, Size};
use crate::engine::input::{Key, Modifiers, NamedKey};
use crate::engine::text::{TextDirection, TextStyle};
use crate::id::WidgetId;
use crate::layout_types::intersect;
use crate::layouts::caret::{next_break, wrap_lines};
use crate::layouts::visual::{VisualLine, fixed, paragraph_rtl, turns_at};
use crate::layouts::{LayoutNode, Length, line_height, snap_to_pixel};
use crate::painter::{NodeCtx, Painter, corner_radius, has_area, scale_alpha};
use crate::runtime::UiRuntime;
use crate::text_edit::{EditCommand, TextEditState, clipboard_key, command_for_key};
use crate::widget_state::RevealKey;
use crate::widgets::text_input;
use crate::widgets::text_input::{
    Arrow, CaretMetrics, CaretStops, FrameInput, ReadLine, Response, Splice, TextEvent,
    caret_width, clipboard_request, committed_preedit_end, edit_splice, grapheme_boundaries,
    ime_area_of, ime_bounds, map_through, nearest, nearest_by, push_splice, unmap_through,
};

pub use crate::components::kinds::text_area::{
    DEFAULT_MAX_BYTES, DEFAULT_MAX_ROWS, DEFAULT_MIN_ROWS, TextArea, Wrap,
};
pub use crate::widget_state::AreaCaret;

// ---------------------------------------------------------------------------------------------
// Mô tả
// ---------------------------------------------------------------------------------------------

impl<Msg> Element<Msg> {
    /// Experimental: A multi-line text editor (see [`crate::widgets::text_area`]). Width `Fill` by default, height per
    /// [`TextArea::rows`]; focusable, mouse cursor `Text`. Editing state follows the [`WidgetId`]: the field should
    /// have `with_key`.
    pub fn text_area(t: TextArea<Msg>) -> Self {
        Self::new(ElementKind::TextArea(t)).width(Length::Fill(1.0))
    }
}

// ---------------------------------------------------------------------------------------------
// Ngắt dòng mềm
// ---------------------------------------------------------------------------------------------

/// Số grapheme của khúc đo đầu tiên của một dòng mềm có tab; chưa đủ để tìm chỗ ngắt thì gấp đôi.
const TAB_LINE_GRAPHEMES: usize = 64;

/// Đầu các dòng mềm của đoạn **có tab** `text` và hoành độ tại mọi ranh giới của mỗi dòng (hai đầu dòng kể cả), đo từ đầu
/// chính dòng đó: mốc tab của một dòng đã vẽ tính từ đầu dòng, không từ đầu đoạn. Chỗ ngắt theo [`next_break`] trên cùng số
/// đo. `stops` là bảng của cả đoạn (đúng cho dòng đầu). Mỗi dòng chỉ đo một khúc cỡ độ dài của nó, không đo tới cuối đoạn.
/// `None`: đoạn nằm trọn trên một dòng.
fn tabbed_lines(
    metrics: &mut dyn CaretMetrics,
    text: &str,
    stops: &CaretStops,
    key: &LayoutKey,
) -> Option<(Vec<usize>, Vec<Vec<f32>>)> {
    let w = key.width().filter(|w| w.is_finite() && *w > 0.0)?;
    let bytes = stops.bytes();
    let last = bytes.len() - 1;
    let mut s = next_break(text, stops, 0, key.wrap, w)?;
    let mut starts = vec![0, bytes[s]];
    let mut lines = vec![stops.xs()[..=s].to_vec()];
    loop {
        let mut n = TAB_LINE_GRAPHEMES;
        let (table, brk) = loop {
            let end = s.saturating_add(n).min(last);
            let piece = &text[bytes[s]..bytes[end]];
            let table = CaretStops::measure(metrics, piece, &key.style);
            let brk = next_break(piece, &table, 0, key.wrap, w);
            if brk.is_some() || end == last {
                break (table, brk);
            }
            n = n.saturating_mul(2);
        };
        match brk {
            Some(b) => {
                lines.push(table.xs()[..=b].to_vec());
                s += b;
                starts.push(bytes[s]);
            }
            None => {
                lines.push(table.xs().to_vec());
                return Some((starts, lines));
            }
        }
    }
}

/// Bố cục của một đoạn: bảng vị trí con trỏ (cục bộ) và đầu các dòng mềm. `tab_lines`: hoành độ của mỗi dòng đo từ đầu chính
/// nó ([`tabbed_lines`]), chỉ có khi đoạn chứa tab và bị ngắt mềm; khi đó hoành độ của `stops` chỉ đúng cho dòng đầu.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ParaLayout {
    stops: CaretStops,
    starts: Vec<usize>,
    tab_lines: Option<Vec<Vec<f32>>>,
    /// Mỗi dòng mềm một phần tử, khi đoạn có chữ đọc từ phải sang trái; rỗng khi không. Khi có, mọi hoành độ trên màn hình lấy ở
    /// đây; `stops` chỉ còn là bề rộng (chỗ ngắt dòng).
    visual: Vec<VisualLine>,
}

#[cfg(test)]
thread_local! {
    /// Số đoạn được đo (một lời gọi `caret_positions`) và số đoạn được ngắt dòng của luồng test này.
    static PARA_MEASURES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static PARA_WRAPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// Số lần tách cả chữ hiển thị thành đoạn để so với khung trước ([`reuse_paras`]).
    static PARA_SPLITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl ParaLayout {
    /// Bố cục trên bảng `stops` có sẵn, không đo. Chỉ cho đoạn không có tab (đoạn có tab: [`ParaLayout::measure`]).
    fn new(stops: CaretStops, text: &str, wrap: Wrap, width: Option<f32>) -> Self {
        #[cfg(test)]
        PARA_WRAPS.with(|n| n.set(n.get() + 1));
        let starts = wrap_lines(text, &stops, wrap, width);
        Self {
            stops,
            starts,
            tab_lines: None,
            visual: Vec::new(),
        }
    }

    /// Đặt từng dòng của đoạn `text` theo thứ tự hiển thị, nếu đoạn cần. Dòng của đoạn phải sang trái bám mép phải của bề rộng ngắt; không
    /// ngắt thì mép phải của chữ ở 0 khi hướng do ứng dụng đặt, mép trái ở 0 khi tự dò.
    fn with_visual(mut self, text: &str, key: &LayoutKey) -> Self {
        let Some(rtl) = paragraph_rtl(text, key.style.direction) else {
            return self;
        };
        self.visual = (0..self.lines())
            .map(|k| {
                let (bytes, xs, _) = self.line_stops(k);
                let line = VisualLine::new(&text[self.line_range(k)], bytes, xs, rtl);
                let left = match key.width() {
                    Some(width) if rtl => width - line.width(),
                    None if key.starts_right() => -line.width(),
                    _ => 0.0,
                };
                line.placed(left)
            })
            .collect();
        self
    }

    fn measure(metrics: &mut dyn CaretMetrics, text: &str, key: &LayoutKey) -> Self {
        Self::measure_table(metrics, text, key).with_visual(text, key)
    }

    fn measure_table(metrics: &mut dyn CaretMetrics, text: &str, key: &LayoutKey) -> Self {
        #[cfg(test)]
        PARA_MEASURES.with(|n| n.set(n.get() + 1));
        let stops = CaretStops::measure(metrics, text, &key.style);
        if text.contains('\t')
            && let Some((starts, lines)) = tabbed_lines(metrics, text, &stops, key)
        {
            #[cfg(test)]
            PARA_WRAPS.with(|n| n.set(n.get() + 1));
            return Self {
                stops,
                starts,
                tab_lines: Some(lines),
                visual: Vec::new(),
            };
        }
        Self::new(stops, text, key.wrap, key.width())
    }

    /// Ranh giới (byte cục bộ) của dòng `k`, hai đầu dòng kể cả, hoành độ tương ứng, và hoành độ của đầu dòng trong dãy đó.
    fn line_stops(&self, k: usize) -> (&[usize], &[f32], f32) {
        let r = self.line_range(k);
        let bytes = self.stops.bytes();
        let i0 = bytes.partition_point(|&b| b < r.start);
        let i1 = bytes.partition_point(|&b| b <= r.end);
        match &self.tab_lines {
            Some(lines) => (&bytes[i0..i1], &lines[k], 0.0),
            None => {
                let xs = &self.stops.xs()[i0..i1];
                (&bytes[i0..i1], xs, xs[0])
            }
        }
    }

    fn lines(&self) -> usize {
        self.starts.len()
    }

    /// Byte cục bộ của dòng `k` (đầu..cuối; cuối của dòng sau cùng là độ dài đoạn).
    fn line_range(&self, k: usize) -> Range<usize> {
        let end = self
            .starts
            .get(k + 1)
            .copied()
            .unwrap_or_else(|| *self.stops.bytes().last().unwrap_or(&0));
        self.starts[k]..end
    }

    /// Dòng chứa byte cục bộ `local`; tại chỗ ngắt mềm: dòng dưới, hay dòng trên nếu `upstream`.
    fn line_of(&self, local: usize, upstream: bool) -> usize {
        let k = self
            .starts
            .partition_point(|&s| s <= local)
            .saturating_sub(1);
        if upstream && k > 0 && self.starts[k] == local {
            k - 1
        } else {
            k
        }
    }

    /// Hoành độ trên màn hình của con trỏ ở `local` trên dòng `k`. `upstream`: cạnh cuối của chữ trước nó ([`VisualLine`]; chữ trái
    /// sang phải chỉ có một chỗ).
    fn caret_x(&self, k: usize, local: usize, upstream: bool) -> f32 {
        let visual = self.visual.get(k);
        visual.map_or_else(|| self.x_on(k, local), |line| line.x(local, upstream))
    }

    /// Các hộp (trái, phải) phủ chữ `range` (byte cục bộ, trong dòng `k`) trên màn hình; `nub`: cộng vạch rộng thế này cho ngắt dòng ở
    /// cuối dòng.
    fn boxes(&self, k: usize, range: &Range<usize>, nub: Option<f32>) -> Vec<(f32, f32)> {
        match (self.visual.get(k), nub) {
            (Some(line), Some(nub)) => line.boxes_with_break(range, nub),
            (Some(line), None) => line.boxes(range),
            (None, nub) => {
                let right = self.x_on(k, range.end) + nub.unwrap_or(0.0);
                vec![(self.x_on(k, range.start), right)]
            }
        }
    }

    /// `local` là cuối dòng `k`, và dòng đó bị ngắt mềm.
    fn is_soft_end(&self, k: usize, local: usize) -> bool {
        k + 1 < self.lines() && local == self.line_range(k).end
    }

    /// Hướng của đoạn, khi nó có [`VisualLine`].
    fn rtl(&self) -> Option<bool> {
        Some(self.visual.first()?.rtl())
    }

    /// Hoành độ của byte cục bộ `local` trên dòng `k` (tính từ đầu dòng).
    fn x_on(&self, k: usize, local: usize) -> f32 {
        if self.tab_lines.is_none() {
            return self.stops.x_at(local) - self.stops.x_at(self.starts[k]);
        }
        let (bytes, xs, _) = self.line_stops(k);
        xs[bytes.partition_point(|&b| b <= local).saturating_sub(1)]
    }

    /// Ranh giới lớn nhất `≤ local` và nhỏ nhất `≥ local`.
    fn floor(&self, local: usize) -> usize {
        let b = self.stops.bytes();
        b[b.partition_point(|&x| x <= local).saturating_sub(1)]
    }

    fn ceil(&self, local: usize) -> usize {
        let b = self.stops.bytes();
        b[b.partition_point(|&x| x < local).min(b.len() - 1)]
    }

    /// Vị trí (dòng, hoành độ, upstream) của ranh giới `local`: hai vị trí khi nó là đầu một dòng mềm không phải dòng đầu
    /// (cuối dòng trên, upstream; đầu dòng dưới), một vị trí khi không.
    fn positions(&self, local: usize) -> impl Iterator<Item = (usize, f32, bool)> + '_ {
        let k = self.line_of(local, false);
        let soft = k > 0 && self.starts[k] == local;
        let upper = soft.then(|| (k - 1, self.x_on(k - 1, local), true));
        upper
            .into_iter()
            .chain(std::iter::once((k, self.x_on(k, local), false)))
    }
}

/// Đầu vào của bố cục đoạn: dùng lại bố cục của khung trước khi bằng nhau (bề rộng so từng bit).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct LayoutKey {
    style: TextStyle,
    generation: u64,
    wrap: Wrap,
    width: Option<u32>,
}

impl LayoutKey {
    fn width(&self) -> Option<f32> {
        self.width.map(f32::from_bits)
    }

    /// Chữ không ngắt dòng bắt đầu ở mép phải của ô: độ lệch cuộn ngang là khoảng cách từ mép đó, và gốc ngang của khung là nó.
    fn starts_right(&self) -> bool {
        self.width.is_none() && self.style.direction == TextDirection::Rtl
    }

    /// Cùng bảng vị trí con trỏ (chữ đo như nhau): cùng kiểu chữ và thế hệ chữ.
    fn same_metrics(&self, other: &Self) -> bool {
        self.style == other.style && self.generation == other.generation
    }
}

/// Một đoạn của chữ hiển thị: vị trí byte, độ dài (không gồm `\n`), bố cục khi đã đo.
#[derive(Debug, Clone, PartialEq)]
struct Para {
    start: usize,
    len: usize,
    layout: Option<Arc<ParaLayout>>,
}

impl Para {
    /// Số dòng: của bố cục, đoạn chưa đo là 1.
    fn lines(&self) -> usize {
        self.layout.as_ref().map_or(1, |l| l.lines())
    }
}

/// Đoạn của `text` chứa byte `at`, và vị trí của `at` trong nó.
fn paragraph(text: &str, at: usize) -> (&str, usize) {
    let start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    let end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    (&text[start..end], at - start)
}

/// Đoạn của `text` (đầu, độ dài) theo `\n`.
fn split_paras(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(16);
    let mut start = 0;
    for (i, _) in text.match_indices('\n') {
        out.push((start, i - start));
        start = i + 1;
    }
    out.push((start, text.len() - start));
    out
}

/// Đoạn của chữ hiển thị `shown` dưới khoá `key`, dùng lại bố cục của khung trước `previous` cho các đoạn khớp tiền tố và
/// hậu tố (cùng chữ; cùng kiểu chữ và thế hệ chữ): cùng chế độ và bề rộng ngắt thì dùng chung `Arc`, khác thì ngắt lại trên
/// bảng cũ (không đo), trừ đoạn có tab (chỗ ngắt mới cần số đo mới): coi như chưa đo. Đoạn ở giữa chưa đo. Cùng khoá và
/// cùng `Arc` chữ với khung trước (ô không đổi chữ, không có preedit): chính các đoạn đó, không đọc chữ.
fn reuse_paras(previous: Option<&AreaFrame>, shown: &Arc<String>, key: &LayoutKey) -> Vec<Para> {
    if let Some(prev) = previous
        && prev.key == *key
        && Arc::ptr_eq(&prev.shown, shown)
    {
        return prev.paras.clone();
    }
    #[cfg(test)]
    PARA_SPLITS.with(|n| n.set(n.get() + 1));
    let spans = split_paras(shown);
    let mut paras: Vec<Para> = spans
        .iter()
        .map(|&(start, len)| Para {
            start,
            len,
            layout: None,
        })
        .collect();
    let Some(prev) = previous.filter(|p| p.key.same_metrics(key)) else {
        return paras;
    };
    let old = &prev.paras;
    let text_of = |p: &Para| p.start..p.start + p.len;
    let adopt = |old_para: &Para, text: &str| -> Option<Arc<ParaLayout>> {
        let layout = old_para.layout.as_ref()?;
        if prev.key == *key {
            Some(Arc::clone(layout))
        } else if text.contains('\t') {
            None
        } else {
            let wrapped = ParaLayout::new(layout.stops.clone(), text, key.wrap, key.width());
            Some(Arc::new(wrapped.with_visual(text, key)))
        }
    };
    let n = paras.len().min(old.len());
    let mut prefix = 0;
    while prefix < n {
        let (o, p) = (&old[prefix], &paras[prefix]);
        let text = &shown[text_of(p)];
        if prev.shown[text_of(o)] != *text {
            break;
        }
        paras[prefix].layout = adopt(o, text);
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < n - prefix {
        let (oi, pi) = (old.len() - 1 - suffix, paras.len() - 1 - suffix);
        let text = &shown[text_of(&paras[pi])];
        if prev.shown[text_of(&old[oi])] != *text {
            break;
        }
        paras[pi].layout = adopt(&old[oi], text);
        suffix += 1;
    }
    paras
}

// ---------------------------------------------------------------------------------------------
// Khung đã vẽ
// ---------------------------------------------------------------------------------------------

/// Cấu trúc của chữ hiển thị khi có preedit (như của `TextInput`): `shown` là vùng preedit trong chữ hiển thị, `replaced`
/// là vùng của chuỗi đã chốt (lúc vẽ) mà preedit che.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PreeditSpan {
    shown: Range<usize>,
    replaced: Range<usize>,
}

/// Một đích hit-test của đoạn có preedit: dòng (trong đoạn), hoành độ (từ đầu dòng), byte của chuỗi đã chốt lúc vẽ, cờ
/// upstream.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Target {
    line: usize,
    x: f32,
    byte: usize,
    upstream: bool,
}

/// Tập đích của đoạn có preedit (theo thứ tự dòng rồi hoành độ; byte không giảm) và khoá dùng lại giữa các khung.
#[derive(Debug, Clone, PartialEq)]
struct PreeditTargets {
    targets: Vec<Target>,
    /// Chỉ số của hai đầu vùng bị thay trong `targets`.
    ends: (usize, usize),
    /// Hộp gạch chân (byte cục bộ của đoạn): dãy grapheme nhỏ nhất phủ preedit.
    underline: Range<usize>,
    key: (usize, PreeditSpan, String),
}

/// Tập đích của đoạn có preedit (định nghĩa của `TextInput::hit_targets`, mỗi đích kèm dòng): ranh giới đã chốt **trước**
/// đầu gạch chân (theo dòng rồi hoành độ), hai đầu vùng bị thay tại hai đầu gạch chân, ranh giới đã chốt **sau** cuối gạch
/// chân. `para_text` là chữ hiển thị của đoạn (đầu tại `para_start`), `replaced_text` là phần chuỗi đã chốt bị preedit che
/// (có thể chứa `\n`: vùng chọn trải nhiều đoạn).
fn preedit_targets(
    layout: &ParaLayout,
    para_start: usize,
    para_text: &str,
    span: &PreeditSpan,
    replaced_text: &str,
) -> PreeditTargets {
    let ls = span.shown.start - para_start;
    let le = span.shown.end - para_start;
    let a = layout.floor(ls);
    let b = if le > ls {
        layout.ceil(le)
    } else {
        layout.floor(le)
    };
    let k0 = layout.line_of(a, false);
    let x0 = layout.x_on(k0, a);
    let k1 = layout.line_of(b, true);
    let x1 = layout.x_on(k1, b);
    let up1 = k1 != layout.line_of(b, false);
    let before = |k: usize, x: f32| k < k0 || (k == k0 && x < x0);
    let after = |k: usize, x: f32| k > k1 || (k == k1 && x > x1);
    let mut targets = Vec::new();
    for c in grapheme_boundaries(&para_text[..ls]) {
        for (k, x, upstream) in layout.positions(c) {
            if before(k, x) {
                targets.push(Target {
                    line: k,
                    x,
                    byte: para_start + c,
                    upstream,
                });
            }
        }
    }
    let first = targets.len();
    targets.push(Target {
        line: k0,
        x: x0,
        byte: span.replaced.start,
        upstream: false,
    });
    targets.push(Target {
        line: k1,
        x: x1,
        byte: span.replaced.end,
        upstream: up1,
    });
    // Đoạn đã chốt chứa cuối vùng bị thay: phần sau `\n` cuối của vùng bị thay (hay đầu đoạn + vùng bị thay), rồi phần
    // sau preedit của đoạn; ranh giới tính trên chính đoạn đã chốt đó.
    let head: Cow<'_, str> = match replaced_text.rfind('\n') {
        Some(i) => Cow::Borrowed(&replaced_text[i + 1..]),
        None => Cow::Owned(format!("{}{}", &para_text[..ls], replaced_text)),
    };
    let tail = &para_text[le..];
    let committed = format!("{head}{tail}");
    for c in grapheme_boundaries(&committed) {
        if c < head.len() {
            continue;
        }
        let d = layout.floor(le + (c - head.len()));
        for (k, x, upstream) in layout.positions(d) {
            if after(k, x) {
                targets.push(Target {
                    line: k,
                    x,
                    byte: span.replaced.end + (c - head.len()),
                    upstream,
                });
            }
        }
    }
    PreeditTargets {
        targets,
        ends: (first, first + 1),
        underline: a..b,
        key: (para_start, span.clone(), replaced_text.to_owned()),
    }
}

/// Số dòng đệm được đo và vẽ ở mỗi phía của vùng nhìn.
const PAD_LINES: usize = 3;

/// Trần số vòng đo của một khung: lưới an toàn (mỗi vòng chưa dừng đo ít nhất một đoạn mới, mỗi đoạn đo tối đa một lần
/// mỗi khung, nên vòng lặp luôn dừng; trần chỉ chặn chi phí).
const MAX_ROUNDS: usize = 64;

#[cfg(test)]
thread_local! {
    /// Trần vòng đo của luồng test này (test hạ nó để chạm nhánh trần) và số khung đã dừng ở trần.
    static ROUND_CAP: std::cell::Cell<usize> = const { std::cell::Cell::new(MAX_ROUNDS) };
    static ROUND_CAP_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(not(test))]
const fn max_rounds() -> usize {
    MAX_ROUNDS
}

#[cfg(test)]
fn max_rounds() -> usize {
    ROUND_CAP.with(std::cell::Cell::get)
}

/// Chữ gợi ý được vẽ.
#[derive(Debug, Clone, PartialEq)]
struct Placeholder {
    text: String,
    /// Mép trái của từng dòng, từ gốc ngang của khung; rỗng: mọi dòng ở gốc.
    lefts: Vec<f32>,
}

impl Placeholder {
    /// Chữ gợi ý `text` dưới khoá `key`; chỉ đo khi hướng do ứng dụng đặt bắt nó bám mép phải.
    fn new(text: &str, key: &LayoutKey, metrics: &mut dyn CaretMetrics) -> Self {
        let mut lefts = Vec::new();
        if key.style.direction == TextDirection::Rtl {
            let right = key.width().unwrap_or(0.0);
            lefts.extend(text.split('\n').map(|line| {
                let width = CaretStops::measure(metrics, line, &key.style).width();
                right - width
            }));
        }
        Self {
            text: text.to_owned(),
            lefts,
        }
    }
}

/// Một dòng được vẽ: dòng toàn cục, vùng byte của chữ hiển thị.
#[derive(Debug, Clone, PartialEq)]
struct PaintLine {
    line: usize,
    range: Range<usize>,
}

/// Khung đã vẽ của một ô nhiều dòng: mọi thứ vẽ, hit-test, kéo chọn, ↑/↓, Home/End, PageUp/PageDown và vùng IME cần,
/// dựng **một lần** cho một lần vẽ và **bất biến** sau đó. `UiApp` chỉ chốt nó khi lần vẽ dùng nó thành công.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AreaFrame {
    key: LayoutKey,
    /// Chữ hiển thị (chuỗi có preedit chèn vào); rỗng khi đang hiện chữ gợi ý.
    shown: Arc<String>,
    /// Chữ gợi ý được vẽ (chuỗi và preedit đều rỗng).
    placeholder: Option<Placeholder>,
    paras: Vec<Para>,
    /// `first_line[i]` = tổng số dòng của các đoạn trước `i`; phần tử cuối là tổng số dòng.
    first_line: Vec<usize>,
    preedit: Option<(PreeditSpan, usize)>,
    targets: Option<Arc<PreeditTargets>>,
    committed_len: usize,
    /// Gốc ngang của dòng (đã tính độ lệch cuộn, làm tròn pixel; xem [`LayoutKey::starts_right`]) và gốc dọc chưa làm tròn của dòng 0.
    left: f32,
    top: f32,
    line_h: f32,
    scale: f32,
    scroll_x: f32,
    scroll_y: f32,
    max_scroll_y: f32,
    page_lines: usize,
    painted: Vec<PaintLine>,
    clip: Rect,
    bounds: Rect,
    selection: Vec<Rect>,
    underline: Vec<Rect>,
    caret: Option<Rect>,
    caret_visible: bool,
    /// Khoá con trỏ đã được đưa vào tầm nhìn ở khung này (ô đang focus): ghi vào runtime khi chốt.
    reveal: Option<RevealKey>,
}

/// Dữ kiện của chính ô mà [`frame_of`] cần.
pub(crate) struct AreaSpec<'a> {
    pub(crate) style: TextStyle,
    pub(crate) placeholder: &'a str,
    pub(crate) disabled: bool,
    pub(crate) wrap: Wrap,
}

impl AreaFrame {
    /// Tổng số dòng.
    fn total_lines(&self) -> usize {
        self.first_line.last().copied().unwrap_or(1)
    }

    /// Đoạn chứa dòng toàn cục `line`.
    fn para_of_line(&self, line: usize) -> usize {
        self.first_line
            .partition_point(|&f| f <= line)
            .saturating_sub(1)
            .min(self.paras.len() - 1)
    }

    /// Byte hiển thị của byte `c` của chuỗi đã chốt lúc vẽ.
    fn display_of(&self, c: usize) -> usize {
        match &self.preedit {
            None => c,
            Some((span, _)) if c <= span.replaced.start => c,
            Some((span, _)) if c >= span.replaced.end => c - span.replaced.end + span.shown.end,
            Some((span, _)) => span.shown.start,
        }
    }

    /// Byte của chuỗi đã chốt lúc vẽ của byte hiển thị `d` (trong preedit: đầu hay cuối vùng bị thay theo `end`).
    fn committed_of(&self, d: usize, end: bool) -> usize {
        match &self.preedit {
            None => d,
            Some((span, _)) if d <= span.shown.start => d.min(span.replaced.start),
            Some((span, _)) if d >= span.shown.end => d - span.shown.end + span.replaced.end,
            Some((span, _)) => {
                if end {
                    span.replaced.end
                } else {
                    span.replaced.start
                }
            }
        }
    }

    /// Chỗ của từng chữ cái trên dòng `line`, khi đoạn của nó có chữ đọc từ phải sang trái.
    fn visual(&self, line: usize) -> Option<&VisualLine> {
        let p = self.para_of_line(line);
        let layout = self.paras[p].layout.as_ref()?;
        layout.visual.get(line - self.first_line[p])
    }

    /// Dòng toàn cục và hoành độ (từ gốc ngang của khung) của byte hiển thị `d` ([`Probe::locate`]).
    fn locate(&self, d: usize, upstream: bool) -> (usize, f32) {
        Probe {
            paras: &self.paras,
            first_line: &self.first_line,
            preedit: self.preedit.as_ref(),
        }
        .locate(d, upstream)
    }

    /// Byte hiển thị đầu và cuối của dòng `line`, và dòng có ngắt mềm ở cuối không. `None`: đoạn chưa đo.
    fn line_bounds(&self, line: usize) -> Option<(usize, usize, bool)> {
        let p = self.para_of_line(line);
        let para = &self.paras[p];
        let layout = para.layout.as_ref()?;
        let k = line - self.first_line[p];
        let r = layout.line_range(k);
        Some((
            para.start + r.start,
            para.start + r.end,
            k + 1 < layout.lines(),
        ))
    }

    /// Chữ mà trình đọc màn hình đọc: chữ đã vẽ, không gồm chữ gợi ý.
    pub(crate) fn read_text(&self) -> &str {
        &self.shown
    }

    /// Số dòng của [`AreaFrame::read_line`].
    pub(crate) fn read_lines(&self) -> usize {
        self.total_lines()
    }

    /// Dòng chứa byte `byte` của chữ đã vẽ.
    pub(crate) fn read_line_of(&self, byte: usize, upstream: bool) -> usize {
        self.locate(byte, upstream).0
    }

    /// Vùng byte của dòng `line`, gồm `\n` ở cuối nếu có. Đoạn chưa đo là một dòng.
    pub(crate) fn read_range(&self, line: usize) -> Range<usize> {
        let para = &self.paras[self.para_of_line(line)];
        let whole = (para.start, para.start + para.len, false);
        let (start, end, soft) = self.line_bounds(line).unwrap_or(whole);
        let hard = !soft && end < self.shown.len();
        start..end + usize::from(hard)
    }

    /// Dòng `line` cho trình đọc màn hình. Đoạn chưa đo (ngoài vùng nhìn) thì mọi ký tự ở đầu dòng.
    pub(crate) fn read_line(&self, line: usize) -> ReadLine {
        let p = self.para_of_line(line);
        let para = &self.paras[p];
        let range = self.read_range(line);
        let mut visual = None;
        let (bytes, xs) = match &para.layout {
            Some(layout) => {
                let k = line - self.first_line[p];
                let placed = layout.visual.get(k).cloned();
                visual = placed.map(|line| line.shifted(para.start));
                let (bytes, xs, left) = layout.line_stops(k);
                (bytes.to_vec(), xs.iter().map(|x| x - left).collect())
            }
            None => {
                let bytes = grapheme_boundaries(&self.shown[para.start..para.start + para.len]);
                let xs = vec![0.0; bytes.len()];
                (bytes, xs)
            }
        };
        let bytes: Vec<_> = bytes.into_iter().map(|byte| para.start + byte).collect();
        ReadLine {
            hard: bytes.last().is_some_and(|&end| end < range.end),
            bytes,
            xs,
            origin: Point::new(self.left, self.line_y(line)),
            height: self.line_h,
            visual,
        }
    }

    /// Đích gần `x` nhất trên dòng `line` của đoạn có preedit: chỉ số trong [`PreeditTargets::targets`] và cờ upstream.
    /// Dòng nằm trọn dưới gạch chân: đầu gần hơn theo số dòng. `None`: đoạn không có preedit.
    fn preedit_target(&self, line: usize, x: f32) -> Option<(usize, bool)> {
        let p = self.para_of_line(line);
        let k = line - self.first_line[p];
        let ((_, pp), t) = self.preedit.as_ref().zip(self.targets.as_ref())?;
        if *pp != p {
            return None;
        }
        let lo = t.targets.partition_point(|e| e.line < k);
        let hi = t.targets.partition_point(|e| e.line <= k);
        if lo < hi {
            // Tìm thẳng trên lát đích của dòng (không dựng dãy hoành độ theo số đích).
            let index = lo + nearest_by(&t.targets[lo..hi], |e| e.x, x);
            return Some((index, t.targets[index].upstream));
        }
        let (start, end) = t.ends;
        let (s, e) = (t.targets[start], t.targets[end]);
        Some(if k.abs_diff(s.line) <= k.abs_diff(e.line) {
            (start, false)
        } else {
            (end, e.upstream)
        })
    }

    /// Như [`preedit_target`](Self::preedit_target) cho đoạn có chữ đọc từ phải sang trái: đầu (`false`) hay cuối gạch chân. `None`: `x`
    /// không ở trên gạch chân của dòng `line`.
    fn visual_preedit(&self, line: usize, x: f32) -> Option<bool> {
        let p = self.para_of_line(line);
        let k = line - self.first_line[p];
        let ((_, pp), t) = self.preedit.as_ref().zip(self.targets.as_ref())?;
        let layout = self.paras[p].layout.as_ref().filter(|_| *pp == p)?;
        let visual = layout.visual.get(k)?;
        let over = &t.underline;
        if !over.contains(&visual.letter_at(x)) {
            return None;
        }
        // Gạch chân trải nhiều dòng: so cạnh nào có trên dòng này, không có cả hai thì đầu gần hơn theo số dòng.
        let (first, last) = (
            layout.line_of(over.start, false),
            layout.line_of(over.end, true),
        );
        Some(match (first == k, last == k) {
            (true, true) => visual.nearer_end(over, x),
            (true, false) => false,
            (false, true) => true,
            (false, false) => k.abs_diff(last) < k.abs_diff(first),
        })
    }

    /// `at` trúng **cuối** gạch chân của preedit đã vẽ: vùng chuỗi mà preedit che và chữ của nó.
    fn hit_preedit_end(&self, at: Point) -> Option<(&Range<usize>, &str)> {
        let (line, x) = (self.line_at(at.y)?, at.x - self.left);
        let (span, p) = self.preedit.as_ref()?;
        let visual = self.paras[*p].layout.as_ref().and_then(|l| l.rtl());
        let over_end = if visual.is_some() {
            self.visual_preedit(line, x)?
        } else {
            self.preedit_target(line, x)?.0 == self.targets.as_ref()?.ends.1
        };
        over_end.then_some((&span.replaced, self.shown.get(span.shown.clone())?))
    }

    /// Đích gần hoành độ `x` (từ đầu dòng) nhất trên dòng toàn cục `line`: byte của chuỗi đã chốt lúc vẽ và cờ upstream.
    /// Đoạn chưa đo: đầu đoạn.
    fn target_on_line(&self, line: usize, x: f32) -> (usize, bool) {
        let p = self.para_of_line(line);
        let Some(layout) = &self.paras[p].layout else {
            return (self.committed_of(self.paras[p].start, false), false);
        };
        if layout.rtl().is_some() {
            if let Some(end) = self.visual_preedit(line, x)
                && let Some((span, _)) = &self.preedit
            {
                let Range { start, end: after } = span.replaced;
                return if end { (after, true) } else { (start, false) };
            }
        } else if let Some((index, upstream)) = self.preedit_target(line, x)
            && let Some(t) = &self.targets
        {
            return (t.targets[index].byte, upstream);
        }
        self.target_in(p, layout, line - self.first_line[p], x)
    }

    /// Như [`target_on_line`](Self::target_on_line) cho dòng `k` của đoạn `p` không có preedit, theo bố cục `layout` của nó.
    fn target_in(&self, p: usize, layout: &ParaLayout, k: usize, x: f32) -> (usize, bool) {
        let para = &self.paras[p];
        let (local, upstream) = match layout.visual.get(k) {
            Some(visual) => visual.hit(x),
            None => {
                let (bytes, xs, base) = layout.line_stops(k);
                (bytes[nearest(xs, x + base)], false)
            }
        };
        (
            self.committed_of(para.start + local, false),
            upstream || layout.is_soft_end(k, local),
        )
    }

    /// Chỗ của con trỏ khi phím ← hay → (`right`) đưa nó từ byte hiển thị `d` qua một chữ cái: byte hiển thị và cờ upstream. Hết
    /// dòng thì sang dòng mà hướng của đoạn dẫn tới; hết chữ thì đứng yên. `None`: đoạn cần tới chưa được đo.
    fn step(&self, (d, upstream): (usize, bool), right: bool) -> Option<(usize, bool)> {
        let (line, _) = self.locate(d, upstream);
        let p = self.para_of_line(line);
        let (para, k) = (&self.paras[p], line - self.first_line[p]);
        let layout = para.layout.as_ref()?;
        let visual = layout.visual.get(k)?;
        let forward = right != visual.rtl();
        // Cuối dòng trên và đầu dòng dưới của một chỗ ngắt mềm là một chỗ trong chữ: đi tới thì dừng ở dòng dưới.
        if let Some((at, side)) = visual.step(d - para.start, upstream, right)
            && !(forward && layout.is_soft_end(k, at))
        {
            return Some((para.start + at, side || layout.is_soft_end(k, at)));
        }
        let next = if forward {
            Some(line + 1).filter(|&next| next < self.total_lines())
        } else {
            line.checked_sub(1)
        };
        let Some(next) = next else {
            return Some((d, upstream));
        };
        let q = self.para_of_line(next);
        let (to, n) = (&self.paras[q], next - self.first_line[q]);
        let target = to.layout.as_ref()?;
        let Some(line) = target.visual.get(n) else {
            // Đoạn chỉ có chữ trái sang phải.
            let range = target.line_range(n);
            let at = if forward { range.start } else { range.end };
            return Some((to.start + at, false));
        };
        let (mut at, mut side) = line.edge(line.rtl() == forward);
        // Con trỏ rời chính chỗ ngắt mềm đó: qua luôn chữ cái kế tiếp, không dừng hai lần ở một chỗ.
        if to.start + at == d
            && let Some(inward) = line.step(at, side, right)
        {
            (at, side) = inward;
        }
        Some((to.start + at, side || target.is_soft_end(n, at)))
    }

    /// Lệnh của phím ← hay → khi đoạn có con trỏ có chữ đọc từ phải sang trái, và cờ upstream sau nó (như `TextInput`).
    fn arrow(
        &self,
        key: &Key,
        modifiers: Modifiers,
        edit: &TextEditState,
        view: &AreaCaret,
    ) -> Option<(EditCommand, bool)> {
        let arrow = Arrow::of(key, modifiers)?;
        let at = edit.caret();
        let text = edit.text();
        let side = view.upstream(at);
        if edit.preedit().is_none() && text == self.shown.as_str() {
            let (line, _) = self.locate(at, side);
            let layout = self.paras[self.para_of_line(line)].layout.as_ref()?;
            let rtl = layout.rtl()?;
            return Some(arrow.command(rtl, edit, |right| self.step((at, side), right)));
        }
        // Chữ đã đổi từ lần vẽ, hay đang soạn bằng IME: chưa có chỗ của chữ cái, chỉ cần hướng của đoạn.
        let rtl = paragraph_rtl(paragraph(text, at).0, self.key.style.direction)?;
        Some(arrow.command(rtl, edit, |_| None))
    }

    /// Bố cục của đoạn `p`: của khung, chưa có thì đo bằng `metrics` (khung không đổi).
    fn layout_of(&self, p: usize, metrics: &mut dyn CaretMetrics) -> Arc<ParaLayout> {
        let para = &self.paras[p];
        para.layout.clone().unwrap_or_else(|| {
            let text = &self.shown[para.start..para.start + para.len];
            Arc::new(ParaLayout::measure(metrics, text, &self.key))
        })
    }

    /// Đi `step` dòng hiển thị (âm: lên) từ byte hiển thị `d`, tới chỗ gần cột `goal` nhất (`None`: cột của `d`): byte của
    /// chuỗi đã chốt lúc vẽ, cờ upstream và cột đã dùng. Quá đầu hay cuối chữ thì về đầu hay cuối chuỗi.
    ///
    /// Đi theo từng đoạn chứ không theo bảng dòng của khung: đoạn khung chưa đo được bảng đó tính là một dòng và không có
    /// hoành độ nào.
    fn walk_lines(
        &self,
        (d, upstream): (usize, bool),
        goal: Option<f32>,
        step: isize,
        metrics: &mut dyn CaretMetrics,
    ) -> (usize, bool, f32) {
        let (line, x) = self.locate(d, upstream);
        let mut p = self.para_of_line(line);
        let mut layout = self.layout_of(p, metrics);
        let (k, x) = if self.paras[p].layout.is_some() {
            (line - self.first_line[p], x)
        } else {
            let local = d - self.paras[p].start;
            let k = layout.line_of(local, upstream);
            (k, layout.caret_x(k, local, upstream))
        };
        let goal = goal.unwrap_or(x);
        let mut k = k as isize + step;
        while k < 0 {
            if p == 0 {
                return (0, false, goal);
            }
            p -= 1;
            layout = self.layout_of(p, metrics);
            k += layout.lines() as isize;
        }
        while k >= layout.lines() as isize {
            k -= layout.lines() as isize;
            p += 1;
            if p == self.paras.len() {
                return (self.committed_len, false, goal);
            }
            layout = self.layout_of(p, metrics);
        }
        let k = k as usize;
        let (byte, upstream) = if self.paras[p].layout.is_some() {
            self.target_on_line(self.first_line[p] + k, goal)
        } else {
            self.target_in(p, &layout, k, goal)
        };
        (byte, upstream, goal)
    }

    /// Dòng đã vẽ dưới tung độ `y` (kẹp vào các dòng đã vẽ; `y` NaN: dòng đầu đã vẽ).
    fn line_at(&self, y: f32) -> Option<usize> {
        let first = self.painted.first()?.line;
        let last = self.painted.last()?.line;
        let rel = (y - self.top) / self.line_h;
        if rel.is_nan() {
            return Some(first);
        }
        let line = rel.floor().clamp(first as f32, last as f32);
        Some(line as usize)
    }

    /// Hit-test tại `at`: byte của chuỗi đã chốt lúc vẽ và cờ upstream (xem tài liệu module).
    fn hit(&self, at: Point) -> Option<(usize, bool)> {
        let line = self.line_at(at.y)?;
        Some(self.target_on_line(line, at.x - self.left))
    }

    /// Tung độ (đã làm tròn pixel) của dòng toàn cục `line`.
    fn line_y(&self, line: usize) -> f32 {
        snap_to_pixel(self.top + line as f32 * self.line_h, self.scale)
    }

    /// Hộp con trỏ (cao bằng dòng, chưa cắt); `None` khi ô không focus.
    pub(crate) fn caret(&self) -> Option<Rect> {
        self.caret
    }

    /// Vùng IME (như `TextInput`): hộp con trỏ cắt vào vùng thấy được và cửa sổ.
    pub(crate) fn ime_area(&self) -> Option<Rect> {
        ime_area_of(self.caret?, self.clip, self.bounds)
    }

    /// Độ lệch cuộn dọc và ngang đã chọn.
    pub(crate) fn scroll(&self) -> (f32, f32) {
        (self.scroll_x, self.scroll_y)
    }

    /// Độ lệch cuộn dọc lớn nhất (nội dung - vùng nhìn, ≥ 0).
    pub(crate) fn max_scroll_y(&self) -> f32 {
        self.max_scroll_y
    }

    /// Khoá con trỏ đã đưa vào tầm nhìn (ô đang focus), để ghi vào runtime khi chốt.
    pub(crate) fn reveal(&self) -> Option<RevealKey> {
        self.reveal
    }

    /// Lần vẽ ô theo khung này khác lần vẽ theo `painted` (khung đã vẽ lần trước của cùng ô) ở một đầu vào **không** đến
    /// từ `WidgetState`, layout hay môi trường (như `TextFrame::differs_outside_state`): độ lệch cuộn ngang hay dọc mà
    /// khung này chọn (đưa con trỏ vào tầm nhìn, kẹp theo nội dung; chỉ được ghi vào state **sau** khi vẽ,
    /// `UiApp::commit_text_frames`) hoặc pha nhấp nháy của con trỏ (`caret_visible`). Chữ, preedit, con trỏ và vùng chọn đến
    /// từ `WidgetState::edit`; khoá đưa vào tầm nhìn (`reveal`) không được vẽ. `UiApp::seal_invalidation` cho ô bit `PAINT`
    /// ở **chính** khung vẽ giá trị mới. Độ lệch so theo bit, như `UiRuntime::set_text_scroll_y`.
    pub(crate) fn differs_outside_state(&self, painted: &AreaFrame) -> bool {
        self.scroll_x.to_bits() != painted.scroll_x.to_bits()
            || self.scroll_y.to_bits() != painted.scroll_y.to_bits()
            || self.caret_visible != painted.caret_visible
    }
}

/// Dựng khung đã vẽ của ô `id` (node `node`), **không** đổi runtime (độ lệch cuộn và khoá đưa vào tầm nhìn nằm trong
/// khung, `UiApp` ghi khi chốt). Bố cục của đoạn khớp được dùng lại từ `previous` (khung đã chốt của ô); đoạn cần mà chưa
/// có được đo bằng `metrics` (một lời gọi mỗi đoạn). `None` nếu vùng nội dung rỗng hay cỡ chữ không hợp lệ.
pub(crate) fn frame_of(
    id: &WidgetId,
    spec: &AreaSpec<'_>,
    node: &LayoutNode,
    runtime: &UiRuntime,
    previous: Option<&AreaFrame>,
    metrics: &mut dyn CaretMetrics,
    input: &FrameInput<'_>,
) -> Option<AreaFrame> {
    let content = node.content;
    let mut style = spec.style;
    style.max_width = None;
    let line_h = line_height(&style);
    if !has_area(content) || line_h <= 0.0 {
        return None;
    }
    let snap = |v: f32| snap_to_pixel(v, input.scale);
    let caret_w = caret_width(input.scale);
    let focused = runtime.focused() == Some(id) && !spec.disabled;
    let state = runtime.state(id);
    let edit = state.and_then(|s| s.edit.as_ref());
    let view = state.map(|s| s.area_caret).unwrap_or_default();
    let (shown, preedit_range) = edit.map_or_else(Default::default, TextEditState::display_shared);
    let committed_len = edit.map_or(0, |e| e.text().len());
    let width = match spec.wrap {
        Wrap::None => None,
        Wrap::Word | Wrap::Anywhere => {
            Some(content.size.width - caret_w).filter(|w| w.is_finite() && *w > 0.0)
        }
    };
    let key = LayoutKey {
        style,
        generation: input.generation,
        wrap: spec.wrap,
        width: width.map(f32::to_bits),
    };
    let placeholder = (shown.is_empty() && !spec.placeholder.is_empty()).then(|| {
        let same = previous.filter(|prev| prev.key == key);
        let old = same.and_then(|prev| prev.placeholder.as_ref());
        match old.filter(|old| old.text == spec.placeholder) {
            Some(old) => old.clone(),
            None => Placeholder::new(spec.placeholder, &key, metrics),
        }
    });
    let mut paras = reuse_paras(previous, &shown, &key);
    let preedit = match (preedit_range, edit) {
        (Some(range), Some(edit)) => {
            let span = PreeditSpan {
                shown: range,
                replaced: edit.selection(),
            };
            let p = paras
                .partition_point(|q| q.start <= span.shown.start)
                .saturating_sub(1);
            Some((span, p))
        }
        _ => None,
    };
    // Vị trí con trỏ vẽ (byte hiển thị): trong preedit theo `cursor` của IME, không thì con trỏ đã chốt.
    let caret_d = edit.map(|e| match (&preedit, e.preedit()) {
        (Some((span, _)), Some(p)) => {
            span.shown.start + p.cursor.map_or(p.text.len(), |(_, end)| end)
        }
        _ => e.caret(),
    });
    let measure = |paras: &mut Vec<Para>, i: usize, metrics: &mut dyn CaretMetrics| -> bool {
        if paras[i].layout.is_some() {
            return false;
        }
        let text = &shown[paras[i].start..paras[i].start + paras[i].len];
        paras[i].layout = Some(Arc::new(ParaLayout::measure(metrics, text, &key)));
        true
    };
    let caret_para = caret_d.map(|d| paras.partition_point(|q| q.start <= d).saturating_sub(1));
    if focused && let Some(cp) = caret_para {
        for i in cp.saturating_sub(1)..=(cp + 1).min(paras.len() - 1) {
            measure(&mut paras, i, metrics);
        }
    }
    if let Some((_, pp)) = &preedit {
        measure(&mut paras, *pp, metrics);
    }
    let view_h = content.size.height;
    let view_w = content.size.width;
    let reveal_key = edit.map(RevealKey::of);
    let reveal = focused && reveal_key.is_some() && view.revealed != reveal_key;
    let stored = |v: Option<f32>| v.filter(|v| v.is_finite()).unwrap_or(0.0).max(0.0);
    let stored_y = stored(state.map(|s| s.text_scroll_y));
    let stored_x = stored(state.map(|s| s.text_scroll_x));
    let upstream = edit.is_some_and(|e| view.upstream(e.caret())) && preedit.is_none();
    // Hình học của khung suy từ **một** bảng đoạn (một thế hệ): bảng dòng, tổng, vị trí con trỏ, độ lệch cuộn, vùng nhìn.
    let settle = |paras: &[Para]| -> Settled {
        let mut first_line = Vec::with_capacity(paras.len() + 1);
        let mut total = 0;
        for p in paras {
            first_line.push(total);
            total += p.lines();
        }
        first_line.push(total);
        let caret_pos = caret_d.filter(|_| focused).map(|d| {
            Probe {
                paras,
                first_line: &first_line,
                preedit: preedit.as_ref(),
            }
            .locate(d, upstream)
        });
        let max_scroll_y = (total as f32 * line_h - view_h).max(0.0);
        let max_x = if spec.wrap == Wrap::None {
            let content_w = paras
                .iter()
                .filter_map(|p| p.layout.as_ref().map(|l| l.stops.width()))
                .fold(0.0_f32, f32::max);
            (content_w + caret_w - view_w).max(0.0)
        } else {
            0.0
        };
        let mut sy = stored_y;
        let mut sx = stored_x;
        if reveal && let Some((line, x)) = caret_pos {
            let top = line as f32 * line_h;
            if top + line_h - sy > view_h {
                sy = top + line_h - view_h;
            }
            if top < sy {
                sy = top;
            }
            if spec.wrap == Wrap::None {
                let x = if key.starts_right() { -x } else { x };
                if x - sx > view_w - caret_w {
                    sx = x - view_w + caret_w;
                }
                if x < sx {
                    sx = x;
                }
            }
        }
        let scroll_y = sy.clamp(0.0, max_scroll_y);
        let scroll_x = sx.clamp(0.0, max_x);
        let lo = ((scroll_y / line_h).floor() as usize).saturating_sub(PAD_LINES);
        let hi = (((scroll_y + view_h) / line_h).ceil() as usize + PAD_LINES).min(total);
        Settled {
            first_line,
            caret_pos,
            scroll_x,
            scroll_y,
            max_scroll_y,
            visible: lo..hi.max(lo),
        }
    };
    // Đo các đoạn giao vùng nhìn (± đệm) còn chưa đo rồi suy lại hình học, tới khi không còn đoạn nào phải đo (đo một đoạn
    // có thể đổi số dòng của nó và dời vùng nhìn) hay tới trần vòng. Mọi đường ra đều trả hình học suy **sau** lần đo cuối,
    // nên khung không thể ghép bảng dòng cũ với bảng đoạn vừa đổi.
    let mut rounds = 0;
    let settled = loop {
        let s = settle(&paras);
        let range = s.paras_in_view(paras.len());
        if rounds == max_rounds() {
            #[cfg(test)]
            if paras[range].iter().any(|p| p.layout.is_none()) {
                ROUND_CAP_HITS.with(|n| n.set(n.get() + 1));
            }
            break s;
        }
        rounds += 1;
        let mut grew = false;
        for i in range {
            grew |= measure(&mut paras, i, metrics);
        }
        if !grew {
            break s;
        }
    };
    let Settled {
        first_line,
        caret_pos,
        scroll_x: sx,
        scroll_y: sy,
        max_scroll_y,
        visible,
    } = settled;
    let targets = match &preedit {
        Some((span, p)) => {
            let para = &paras[*p];
            let layout = para.layout.as_ref().expect("đoạn có preedit đã được đo");
            let replaced_text = edit
                .and_then(|e| e.text().get(span.replaced.clone()))
                .unwrap_or_default();
            let tkey = (para.start, span.clone(), replaced_text.to_owned());
            let reused = previous.and_then(|prev| {
                let (_, pp) = prev.preedit.as_ref()?;
                let t = prev.targets.as_ref()?;
                let same_layout = prev
                    .paras
                    .get(*pp)?
                    .layout
                    .as_ref()
                    .is_some_and(|l| Arc::ptr_eq(l, layout));
                (same_layout && t.key == tkey).then(|| Arc::clone(t))
            });
            Some(reused.unwrap_or_else(|| {
                Arc::new(preedit_targets(
                    layout,
                    para.start,
                    &shown[para.start..para.start + para.len],
                    span,
                    replaced_text,
                ))
            }))
        }
        None => None,
    };
    let left = snap(if key.starts_right() {
        content.origin.x + view_w - caret_w + sx
    } else {
        content.origin.x - sx
    });
    let top = content.origin.y - sy;
    let mut frame = AreaFrame {
        key,
        shown: Arc::clone(&shown),
        placeholder,
        paras,
        first_line,
        preedit,
        targets,
        committed_len,
        left,
        top,
        line_h,
        scale: input.scale,
        scroll_x: sx,
        scroll_y: sy,
        max_scroll_y,
        page_lines: ((view_h / line_h).floor() as usize).max(1),
        painted: Vec::new(),
        clip: node.clip.map_or(content, |c| intersect(c, content)),
        bounds: ime_bounds(node.clip.unwrap_or(content), input.window),
        selection: Vec::new(),
        underline: Vec::new(),
        caret: None,
        caret_visible: false,
        reveal: if focused { reveal_key } else { None },
    };
    for line in visible.clone() {
        if let Some((s, e, _)) = frame.line_bounds(line) {
            frame.painted.push(PaintLine { line, range: s..e });
        }
    }
    if focused && let (Some(edit), Some((line, x))) = (edit, caret_pos) {
        frame.caret = Some(Rect::new(
            Point::new(snap(left + x), frame.line_y(line)),
            Size::new(caret_w, line_h),
        ));
        frame.caret_visible = input.caret_on;
        match (&frame.preedit, &frame.targets) {
            (Some((_, p)), Some(t)) => {
                frame.underline = underline_rects(&frame, *p, &t.underline, caret_w)
            }
            _ => {
                let sel = edit.selection();
                if !sel.is_empty() {
                    frame.selection = selection_rects(&frame, &sel);
                }
            }
        }
    }
    Some(frame)
}

/// Hình học của một khung suy **một lần** từ một bảng đoạn (một thế hệ): bảng dòng, vị trí con trỏ, độ lệch cuộn và vùng
/// nhìn (dòng toàn cục, ± đệm). Khung lấy mọi giá trị này từ cùng một `Settled`.
struct Settled {
    first_line: Vec<usize>,
    caret_pos: Option<(usize, f32)>,
    scroll_x: f32,
    scroll_y: f32,
    max_scroll_y: f32,
    visible: Range<usize>,
}

impl Settled {
    /// Chỉ số các đoạn giao vùng nhìn (rỗng khi vùng nhìn rỗng); `n` là số đoạn.
    fn paras_in_view(&self, n: usize) -> Range<usize> {
        if self.visible.is_empty() {
            return 0..0;
        }
        let lo = self
            .first_line
            .partition_point(|&f| f <= self.visible.start)
            .saturating_sub(1);
        let hi = self
            .first_line
            .partition_point(|&f| f < self.visible.end)
            .saturating_sub(1)
            .min(n - 1);
        lo..hi + 1
    }
}

/// Phần của khung đủ để tìm vị trí trong lúc dựng (trước khi khung có đủ trường).
struct Probe<'a> {
    paras: &'a [Para],
    first_line: &'a [usize],
    preedit: Option<&'a (PreeditSpan, usize)>,
}

impl Probe<'_> {
    /// Dòng toàn cục và hoành độ (từ đầu dòng) của byte hiển thị `d`, kẹp lùi về ranh giới của bảng. Điểm cuối của preedit
    /// (không rỗng) là cuối dãy grapheme phủ nó (quy tắc `CaretStops::x_in`); tại chỗ ngắt mềm: dòng dưới, hay dòng trên
    /// nếu `upstream`. Đoạn chưa đo: đầu đoạn.
    fn locate(&self, d: usize, upstream: bool) -> (usize, f32) {
        let p = self
            .paras
            .partition_point(|q| q.start <= d)
            .saturating_sub(1);
        let para = &self.paras[p];
        let Some(layout) = &para.layout else {
            return (self.first_line[p], 0.0);
        };
        let local = d.saturating_sub(para.start).min(para.len);
        // Con trỏ trong preedit thuộc về preedit: bám chữ của nó, không bám chữ sau nó.
        let (local, side) = match self.preedit {
            Some((span, pp))
                if *pp == p && d == span.shown.end && span.shown.start < span.shown.end =>
            {
                (layout.ceil(local), true)
            }
            Some((span, _)) => {
                let inside = span.shown.start < d && d < span.shown.end;
                (layout.floor(local), inside)
            }
            None => (layout.floor(local), upstream),
        };
        let k = layout.line_of(local, upstream);
        (self.first_line[p] + k, layout.caret_x(k, local, side))
    }
}

/// Hộp chọn của các dòng đã vẽ cho vùng chọn `sel` (byte hiển thị, không có preedit). Vùng chọn chứa `\n` cuối đoạn thì
/// hộp của dòng cuối đoạn dài thêm một phần tư chiều cao dòng (dòng trống được chọn vẫn thấy).
fn selection_rects(frame: &AreaFrame, sel: &Range<usize>) -> Vec<Rect> {
    let nub = frame.line_h / 4.0;
    let mut out = Vec::new();
    for pl in &frame.painted {
        let p = frame.para_of_line(pl.line);
        let para = &frame.paras[p];
        let Some(layout) = &para.layout else { continue };
        let k = pl.line - frame.first_line[p];
        let (s, e) = (pl.range.start, pl.range.end);
        let last_of_para = k + 1 == layout.lines();
        let has_break = p + 1 < frame.paras.len();
        let end_excl = if last_of_para && has_break { e + 1 } else { e };
        if !(sel.start < end_excl && sel.end > s) {
            continue;
        }
        let a = sel.start.max(s) - para.start;
        let b = sel.end.min(e) - para.start;
        let breaks = last_of_para && has_break && sel.end > e;
        for (x0, x1) in layout.boxes(k, &(a..b), breaks.then_some(nub)) {
            if x1 > x0 {
                out.push(Rect::new(
                    Point::new(frame.left + x0, frame.line_y(pl.line)),
                    Size::new(x1 - x0, frame.line_h),
                ));
            }
        }
    }
    out
}

/// Gạch chân preedit: mỗi dòng đã vẽ của đoạn `p` giao dãy grapheme `span` (byte cục bộ) một hộp, nhiều hộp khi preedit trộn hai
/// hướng.
fn underline_rects(frame: &AreaFrame, p: usize, span: &Range<usize>, thickness: f32) -> Vec<Rect> {
    let para = &frame.paras[p];
    let Some(layout) = &para.layout else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for pl in &frame.painted {
        if frame.para_of_line(pl.line) != p {
            continue;
        }
        let k = pl.line - frame.first_line[p];
        let r = layout.line_range(k);
        let (lo, hi) = (span.start.max(r.start), span.end.min(r.end));
        if lo >= hi {
            continue;
        }
        let y = frame.line_y(pl.line) + frame.line_h - thickness;
        for (x0, x1) in layout.boxes(k, &(lo..hi), None) {
            out.push(Rect::new(
                Point::new(frame.left + x0, y),
                Size::new((x1 - x0).max(0.0), thickness),
            ));
        }
    }
    out
}

/// Khung đã vẽ của mọi ô nhiều dòng ở lần vẽ **thành công** cuối, cùng các lần sửa chuỗi đã chốt của mỗi ô từ sau lần vẽ
/// đó (như `TextFrames` của `TextInput`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct AreaFrames {
    frames: HashMap<WidgetId, AreaFrame>,
    edits: HashMap<WidgetId, Option<Vec<Splice>>>,
}

impl AreaFrames {
    pub(crate) fn get(&self, id: &WidgetId) -> Option<&AreaFrame> {
        self.frames.get(id)
    }

    pub(crate) fn insert(&mut self, id: WidgetId, frame: AreaFrame) {
        self.frames.insert(id, frame);
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = (&WidgetId, &AreaFrame)> {
        self.frames.iter()
    }

    /// Ghi một lần sửa chuỗi đã chốt của ô `id` (quy tắc của `TextInput`).
    pub(crate) fn record(&mut self, id: &WidgetId, splice: Option<Splice>) {
        let entry = self
            .edits
            .entry(id.clone())
            .or_insert_with(|| Some(Vec::new()));
        push_splice(entry, splice);
    }

    /// Byte `byte` của chuỗi đã chốt lúc vẽ của ô `id` trên chuỗi hiện tại `current`.
    fn to_current(&self, id: &WidgetId, byte: usize, current: &str) -> Option<usize> {
        let frame = self.frames.get(id)?;
        map_through(self.edits.get(id), frame.committed_len, byte, current)
    }

    /// Byte `byte` của chuỗi hiện tại `current` trên chuỗi đã chốt lúc vẽ của ô `id`.
    fn to_frame(&self, id: &WidgetId, byte: usize, current: &str) -> Option<usize> {
        let frame = self.frames.get(id)?;
        unmap_through(self.edits.get(id), frame.committed_len, byte, current)
    }

    /// Hit-test của ô `id` tại `at` trên chuỗi hiện tại: byte và cờ upstream. `None`: chưa có khung đã chốt, quá nhiều lần
    /// sửa, hay độ dài không khớp (sự kiện bị bỏ, không đoán).
    pub(crate) fn hit(&self, id: &WidgetId, current: &str, at: Point) -> Option<(usize, bool)> {
        let frame = self.frames.get(id)?;
        let (byte, upstream) = frame.hit(at)?;
        if let Some((replaced, preedit)) = frame.hit_preedit_end(at)
            && let Some(byte) = committed_preedit_end(
                self.edits.get(id),
                frame.committed_len,
                replaced,
                preedit,
                current,
            )
        {
            return Some((byte, upstream));
        }
        Some((self.to_current(id, byte, current)?, upstream))
    }
}

// ---------------------------------------------------------------------------------------------
// Sự kiện
// ---------------------------------------------------------------------------------------------

/// Cột mong muốn và cờ upstream sau một lệnh.
enum Placement {
    /// Lệnh thường: xoá cột mong muốn và cờ upstream.
    Plain,
    /// Home/End, chuột: xoá cột mong muốn, đặt cờ upstream.
    Edge { upstream: bool },
    /// ↑/↓, PageUp/PageDown: giữ cột mong muốn, đặt cờ upstream.
    Vertical { upstream: bool, goal: f32 },
}

/// Bước dọc: số dòng (âm: lên), đi trên khung đã chốt; đoạn khung chưa đo được đo bằng `metrics`.
fn vertical(
    frames: &AreaFrames,
    id: &WidgetId,
    edit: &TextEditState,
    view: &AreaCaret,
    lines: impl FnOnce(&AreaFrame) -> isize,
    metrics: &mut dyn CaretMetrics,
) -> Option<(usize, bool, f32)> {
    let frame = frames.get(id)?;
    let caret = frames.to_frame(id, edit.caret(), edit.text())?;
    let from = (frame.display_of(caret), view.upstream(edit.caret()));
    let goal = view.goal(edit.caret());
    let (byte, upstream, goal) = frame.walk_lines(from, goal, lines(frame), metrics);
    Some((frames.to_current(id, byte, edit.text())?, upstream, goal))
}

/// Đầu (`home`) hay cuối dòng hiển thị của con trỏ.
fn line_edge(
    frames: &AreaFrames,
    id: &WidgetId,
    edit: &TextEditState,
    view: &AreaCaret,
    home: bool,
) -> Option<(usize, bool)> {
    let frame = frames.get(id)?;
    let caret = frames.to_frame(id, edit.caret(), edit.text())?;
    let (line, _) = frame.locate(frame.display_of(caret), view.upstream(edit.caret()));
    let (start, end, soft) = frame.line_bounds(line)?;
    let (d, upstream) = if home { (start, false) } else { (end, soft) };
    let byte = frame.committed_of(d, !home);
    Some((frames.to_current(id, byte, edit.text())?, upstream))
}

/// Như [`uses_key`](crate::widgets::text_input::uses_key) của `TextInput`, cho ô nhiều dòng.
pub(crate) fn uses_key(key: &Key, modifiers: Modifiers) -> bool {
    let plain = !modifiers.ctrl && !modifiers.alt && !modifiers.logo;
    match key {
        Key::Named(NamedKey::Enter) => !modifiers.alt && !modifiers.logo,
        Key::Named(
            NamedKey::ArrowUp | NamedKey::ArrowDown | NamedKey::PageUp | NamedKey::PageDown,
        ) => plain,
        _ => clipboard_key(key, modifiers).is_some() || command_for_key(key, modifiers).is_some(),
    }
}

/// Áp một đầu vào lên ô nhiều dòng `id`: đổi state qua setter, trả thông điệp. Chỗ **duy nhất** gọi `on_change` của ô, và
/// chỉ khi chuỗi đã chốt đổi. Lệnh cần bố cục (chuột, ↑/↓, Home/End, PageUp/PageDown) đọc khung đã chốt
/// ([`AreaFrames`]); chỉ bước dọc tới đoạn khung chưa đo mới đo chữ, bằng `metrics`. Mỗi lần chuỗi đã chốt đổi được ghi vào `frames`. `drag`: như `TextInput` (chỉ lần nhấn trúng khung
/// bật kéo chọn).
pub(crate) fn respond<Msg: Clone>(
    spec: &TextArea<Msg>,
    id: &WidgetId,
    runtime: &mut UiRuntime,
    frames: &mut AreaFrames,
    drag: &mut Option<WidgetId>,
    metrics: &mut dyn CaretMetrics,
    event: TextEvent,
) -> Response<Msg> {
    let nothing = Response::nothing;
    let Some(state) = runtime.state(id) else {
        return nothing();
    };
    let Some(mut edit) = state.edit.clone() else {
        return nothing();
    };
    let view = state.area_caret;
    let (command, placement) = match event {
        TextEvent::Key {
            key,
            modifiers,
            repeat,
        } => {
            let plain = !modifiers.ctrl && !modifiers.alt && !modifiers.logo;
            let select = modifiers.shift;
            match key {
                Key::Named(NamedKey::Enter) => {
                    if modifiers.alt || modifiers.logo {
                        return nothing();
                    }
                    if (modifiers.shift || modifiers.ctrl) && spec.on_submit.is_some() {
                        return Response {
                            messages: if repeat {
                                Vec::new()
                            } else {
                                spec.on_submit.iter().cloned().collect()
                            },
                            ..nothing()
                        };
                    }
                    if modifiers.ctrl {
                        return nothing();
                    }
                    (Some(EditCommand::Insert("\n".to_owned())), Placement::Plain)
                }
                Key::Named(
                    named @ (NamedKey::ArrowUp
                    | NamedKey::ArrowDown
                    | NamedKey::PageUp
                    | NamedKey::PageDown),
                ) if plain => {
                    let step = move |f: &AreaFrame| {
                        let page = f.page_lines as isize;
                        match named {
                            NamedKey::ArrowUp => -1,
                            NamedKey::ArrowDown => 1,
                            NamedKey::PageUp => -page,
                            _ => page,
                        }
                    };
                    match vertical(frames, id, &edit, &view, step, metrics) {
                        Some((byte, upstream, goal)) => (
                            Some(EditCommand::SetCaret { byte, select }),
                            Placement::Vertical { upstream, goal },
                        ),
                        None => return nothing(),
                    }
                }
                Key::Named(named @ (NamedKey::Home | NamedKey::End)) if plain => {
                    match line_edge(frames, id, &edit, &view, named == NamedKey::Home) {
                        Some((byte, upstream)) => (
                            Some(EditCommand::SetCaret { byte, select }),
                            Placement::Edge { upstream },
                        ),
                        None => return nothing(),
                    }
                }
                key => {
                    if let Some(action) = clipboard_key(&key, modifiers) {
                        return Response::clipboard(clipboard_request(&edit, action));
                    }
                    let frame = frames.get(id);
                    match frame.and_then(|f| f.arrow(&key, modifiers, &edit, &view)) {
                        Some((command, upstream)) => (Some(command), Placement::Edge { upstream }),
                        None => (command_for_key(&key, modifiers), Placement::Plain),
                    }
                }
            }
        }
        TextEvent::Commit(text) => (Some(EditCommand::Insert(text)), Placement::Plain),
        TextEvent::Paste(text) => (Some(EditCommand::Paste(text)), Placement::Plain),
        TextEvent::CutAccepted => (
            (!edit.selection().is_empty()).then_some(EditCommand::Delete),
            Placement::Plain,
        ),
        TextEvent::Preedit(preedit) => (Some(EditCommand::SetPreedit(preedit)), Placement::Plain),
        TextEvent::ImeEnded => (Some(EditCommand::ClearPreedit), Placement::Plain),
        TextEvent::Press { at, extend } => {
            let hit = frames.hit(id, edit.text(), at);
            *drag = hit.map(|_| id.clone());
            match hit {
                Some((byte, upstream)) => (
                    Some(EditCommand::SetCaret {
                        byte,
                        select: extend,
                    }),
                    Placement::Edge { upstream },
                ),
                None => (None, Placement::Plain),
            }
        }
        TextEvent::Drag { at } => match drag {
            Some(armed) if armed == id => match frames.hit(id, edit.text(), at) {
                Some((byte, upstream)) => (
                    Some(EditCommand::SetCaret { byte, select: true }),
                    Placement::Edge { upstream },
                ),
                None => (None, Placement::Plain),
            },
            _ => (None, Placement::Plain),
        },
        TextEvent::Select { anchor, caret } => {
            let command = text_input::select(&mut edit, anchor, caret);
            (Some(command), Placement::Plain)
        }
    };
    let Some(command) = command else {
        return nothing();
    };
    let applied = command.clone();
    let outcome = edit.apply(command);
    let committed = outcome.text_changed.then(|| edit.text().to_owned());
    if outcome.text_changed
        && let Some(before) = runtime.state(id).and_then(|s| s.edit.as_ref())
    {
        frames.record(id, edit_splice(&applied, before, &edit));
    }
    let at = edit.caret();
    let next = match placement {
        Placement::Plain => AreaCaret {
            at,
            goal_x: None,
            // Gõ hay xoá ở chỗ hai hướng gặp nhau: con trỏ ở lại bên chữ trước nó (như `TextInput`).
            upstream: outcome.text_changed && {
                let frame = frames.get(id);
                let direction = frame.map_or(TextDirection::Auto, |f| f.key.style.direction);
                let (text, at) = paragraph(edit.text(), at);
                turns_at(text, at, direction)
            },
            ..view
        },
        Placement::Edge { upstream } => AreaCaret {
            at,
            goal_x: None,
            upstream,
            ..view
        },
        Placement::Vertical { upstream, goal } => AreaCaret {
            at,
            goal_x: Some(goal),
            upstream,
            ..view
        },
    };
    let mut repaint = runtime.set_edit(id, Some(edit));
    repaint |= runtime.set_area_caret(id, next);
    Response {
        messages: committed
            .map(|text| spec.on_change.call(text))
            .into_iter()
            .collect(),
        repaint,
        edited: outcome.text_changed || outcome.caret_moved || outcome.preedit_changed,
        clipboard: None,
    }
}

// ---------------------------------------------------------------------------------------------
// Vẽ
// ---------------------------------------------------------------------------------------------

/// Vẽ ô: nền và viền như `TextInput`, rồi (cắt theo vùng nội dung) hộp chọn, mỗi dòng đã vẽ một `TextPrimitive` (hoặc chữ
/// gợi ý), gạch chân preedit, con trỏ. Không có khung (gọi `paint` không qua `UiApp`): vẽ [`TextArea::display_value`]
/// (hay chữ gợi ý) mỗi đoạn một dòng từ đầu vùng nội dung, không con trỏ, không ngắt mềm. Màu theo cùng quy tắc với
/// `TextInput`; vô hiệu thì mờ đi.
pub(crate) fn paint<Msg>(
    painter: &mut Painter<'_>,
    ctx: &NodeCtx<'_>,
    spec: &TextArea<Msg>,
    frame: Option<&AreaFrame>,
) {
    let theme = painter.theme;
    let colors = &theme.colors;
    let disabled = ctx.style.disabled;
    let radius = corner_radius(ctx.style, theme.radius.small);
    let own = match painter.surface_of(ctx.style) {
        SurfaceRole::None => SurfaceRole::Surface,
        role => role,
    };
    let backdrop = painter.backdrop_over(own, ctx.backdrop);
    let fill = painter.surface_color(own).unwrap_or(colors.surface);
    let plain_ground = matches!(
        backdrop,
        SurfaceRole::Background | SurfaceRole::Surface | SurfaceRole::SurfaceVariant
    );
    let on_color = painter.on_color_over(backdrop);
    let text_color = painter.text_color_over(backdrop, ctx.style);
    let placeholder_color = painter.fade(
        if plain_ground {
            colors.text_secondary
        } else {
            on_color
        },
        disabled,
    );
    let border = painter
        .border_of(BorderRole::Outline)
        .map(|(w, c)| (w, if plain_ground { c } else { on_color }));
    let (border_w, border_c) = border.unwrap_or((1.0, colors.outline));
    let base = RectPrimitive::new(ctx.node.rect, painter.fade(fill, disabled))
        .rounded(radius)
        .bordered(border_w, painter.fade(border_c, disabled));
    painter.frame(ctx, base);
    let content = ctx.node.content;
    let clip = frame.map_or_else(
        || ctx.node.clip.map_or(content, |c| intersect(c, content)),
        |f| f.clip,
    );
    if !has_area(clip) {
        return;
    }
    painter.set_clip(Some(clip));
    let selection_color = if plain_ground {
        colors.selection
    } else {
        scale_alpha(on_color, colors.state_layers.pressed)
    };
    let Some(frame) = frame else {
        let mut style = ctx.style.text_style(&theme.typography);
        style.max_width = None;
        let line_h = line_height(&style);
        let value = spec.display_value();
        let (shown, color) = if value.is_empty() {
            (spec.placeholder.as_str(), placeholder_color)
        } else {
            (value.as_ref(), text_color)
        };
        for (i, line) in shown.split('\n').enumerate() {
            let y = content.origin.y + i as f32 * line_h;
            if y > content.origin.y + content.size.height {
                break;
            }
            if !line.is_empty() {
                painter.text(TextPrimitive::new(
                    Point::new(content.origin.x, painter.snap(y)),
                    line,
                    color,
                    style,
                ));
            }
        }
        return;
    };
    for rect in &frame.selection {
        painter.rect(RectPrimitive::new(*rect, selection_color));
    }
    let style = frame.key.style;
    match &frame.placeholder {
        Some(placeholder) => {
            for (i, line) in placeholder.text.split('\n').enumerate() {
                let y = frame.line_y(i);
                if y > content.origin.y + content.size.height {
                    break;
                }
                if !line.is_empty() {
                    let left = placeholder.lefts.get(i).copied().unwrap_or(0.0);
                    painter.text(TextPrimitive::new(
                        Point::new(frame.left + left, y),
                        line,
                        placeholder_color,
                        style,
                    ));
                }
            }
        }
        None => {
            for pl in &frame.painted {
                let text = &frame.shown[pl.range.clone()];
                if !text.is_empty() {
                    let (left, style) = match frame.visual(pl.line) {
                        Some(line) => (line.left(), style.with_direction(fixed(line.rtl()))),
                        None => (0.0, style),
                    };
                    painter.text(TextPrimitive::new(
                        Point::new(frame.left + left, frame.line_y(pl.line)),
                        text,
                        text_color,
                        style,
                    ));
                }
            }
        }
    }
    for rect in &frame.underline {
        painter.rect(RectPrimitive::new(*rect, text_color));
    }
    if frame.caret_visible
        && let Some(caret) = frame.caret
    {
        painter.rect(RectPrimitive::new(caret, text_color));
    }
}

#[cfg(test)]
mod tests;
