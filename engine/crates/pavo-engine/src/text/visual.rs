//! Thứ tự hiển thị của một dòng chữ, cho người tự đặt con trỏ và vùng chọn trên số đo của mình (`pavo-ui`).

use std::ops::Range;

use super::TextDirection;
use super::typeset::level_runs;
use crate::unicode::bidi::to_visual_order;

/// Experimental: a part of a line whose characters all follow each other in the same direction. See [`visual_order`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct VisualRun {
    /// The bytes of the line in this part.
    pub range: Range<usize>,
    /// The first character of the part stands at its right edge.
    pub rtl: bool,
}

/// Experimental: how the parts of a line stand on the screen. See [`visual_order`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct VisualOrder {
    /// The line is read from right to left: it starts at its right edge.
    pub rtl: bool,
    /// The parts of the line from left to right. Together they have every byte of the line once.
    pub runs: Vec<VisualRun>,
}

/// Experimental: the order in which the parts of `line` are drawn, from left to right, in a paragraph with this
/// `direction`.
///
/// It is the order that the engine uses to draw the same text on one line, and it needs no font. Use it to place a caret
/// or a selection on widths that you measured yourself; a [`TextLayout`](super::TextLayout) already knows all of this.
///
/// Give it one line without a line break. For a line that you cut from a longer paragraph, find the direction of the
/// whole paragraph first ([`VisualOrder::rtl`]), then pass it here and in the style of the line: with
/// [`TextDirection::Auto`] the line would choose for itself.
///
/// ```
/// use pavo_engine::text::{TextDirection, visual_order};
///
/// let order = visual_order("abc שלום", TextDirection::Auto);
/// assert!(!order.rtl);
/// let parts: Vec<_> = order.runs.iter().map(|run| (run.range.clone(), run.rtl)).collect();
/// assert_eq!(parts, [(0..4, false), (4..12, true)]);
///
/// // In a right-to-left paragraph the line starts on the right, so the last word is the leftmost one.
/// let order = visual_order("abc שלום", TextDirection::Rtl);
/// let parts: Vec<_> = order.runs.iter().map(|run| (run.range.clone(), run.rtl)).collect();
/// assert_eq!(parts, [(3..12, true), (0..3, false)]);
/// ```
#[must_use]
pub fn visual_order(line: &str, direction: TextDirection) -> VisualOrder {
    let (rtl, mut runs) = level_runs(line, direction);
    to_visual_order(&mut runs, |(_, level)| *level);
    let runs = runs.into_iter().map(|(range, level)| VisualRun {
        range,
        rtl: level.is_rtl(),
    });
    VisualOrder {
        rtl,
        runs: runs.collect(),
    }
}
