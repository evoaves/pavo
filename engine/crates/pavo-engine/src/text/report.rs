//! Báo cáo glyph (thiếu/dự phòng) và bộ đếm của hệ thống chữ.

use cosmic_text::{Buffer, fontdb};

use super::{FontMode, TextStyle, TextSystem};
use crate::error::Error;

/// Glyph counts by source for one text layout.
///
/// `#[non_exhaustive]`: outside this crate, build it with `GlyphReport::default()` and then assign the fields, not
/// with a struct literal; a pattern must have `..`.
///
/// ```compile_fail,E0639
/// use pavo_engine::text::GlyphReport;
///
/// let _ = GlyphReport {
///     glyphs: 3,
///     missing: 0,
///     fallback: 0,
/// };
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct GlyphReport {
    /// Total number of glyphs.
    pub glyphs: usize,
    /// Glyphs that are in no font (drawn as `.notdef`).
    pub missing: usize,
    /// Glyphs taken from a font other than the requested one (fallback).
    pub fallback: usize,
}

/// Cumulative counters from the drawing path (`layout`); read them with [`TextSystem::stats`].
///
/// `#[non_exhaustive]`: outside this crate, build it with `TextStats::default()` and then assign the fields, not
/// with a struct literal; a pattern must have `..`.
///
/// ```compile_fail,E0639
/// use pavo_engine::text::TextStats;
///
/// let _ = TextStats {
///     glyphs_missing: 0,
///     glyphs_fallback: 0,
///     font_bytes: 0,
///     system_font_bytes: 0,
///     shapes: 0,
/// };
/// ```
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct TextStats {
    /// Missing glyphs laid out for drawing.
    pub glyphs_missing: u64,
    /// Glyphs laid out from a fallback font.
    pub glyphs_fallback: u64,
    /// Total bytes of the application fonts loaded with `load_font` (counted in the budget).
    pub font_bytes: u64,
    /// Estimated bytes of the system fonts (file sizes, each file once); not counted in the budget because
    /// the operating system owns them. 0 with `deterministic()`.
    pub system_font_bytes: u64,
    /// Number of real shaping runs (the most expensive part of the text path); a layout taken from the cache does not
    /// count.
    pub shapes: u64,
}

/// Đếm glyph thiếu (`glyph_id == 0`) và glyph lấy từ font khác font yêu cầu. `metadata` của glyph là chỉ
/// số của font yêu cầu trong `primaries` (xem `shape_spans`).
pub(super) fn report_of(buffer: &Buffer, primaries: &[Option<fontdb::ID>]) -> GlyphReport {
    let mut report = GlyphReport::default();
    for run in buffer.layout_runs() {
        for glyph in run.glyphs {
            report.glyphs += 1;
            if glyph.glyph_id == 0 {
                report.missing += 1;
            } else if primaries[glyph.metadata].is_some_and(|p| p != glyph.font_id) {
                report.fallback += 1;
            }
        }
    }
    report
}

impl TextSystem {
    /// Cumulative counters from the drawing path (missing glyphs, fallback glyphs).
    pub fn stats(&self) -> TextStats {
        TextStats {
            font_bytes: self.font_bytes,
            ..self.stats
        }
    }

    /// Lays out `text` and reports the number of missing and fallback glyphs. It follows [`FontMode`]: `Fallback`
    /// returns the report; `Strict` returns `Error::Font` if the requested font is not available, or there is a missing
    /// glyph or a glyph taken from another font. A system with no font at all returns `Error::Font` in both modes. Only
    /// after these checks of the font, an invalid font size (nothing can be laid out) returns an empty report.
    pub fn validate(&mut self, text: &str, style: &TextStyle) -> Result<GlyphReport, Error> {
        if self.fonts.db().faces().next().is_none() {
            return Err(Error::Font("no fonts loaded".into()));
        }
        if self.primary_font(style.family).is_none() && self.config.mode == FontMode::Strict {
            return Err(Error::Font("requested font is not available".into()));
        }
        let Some(shaped) = self.shape_spans(text, style, &[], 1.0) else {
            return Ok(GlyphReport::default());
        };
        let report = report_of(&shaped.buffer, &shaped.primaries);
        if self.config.mode == FontMode::Strict && (report.missing > 0 || report.fallback > 0) {
            return Err(Error::Font(format!(
                "strict font mode: {} missing and {} fallback glyph(s) of {}",
                report.missing, report.fallback, report.glyphs
            )));
        }
        Ok(report)
    }
}
