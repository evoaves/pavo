//! Dàn chữ: chọn face cho từng khoảng của văn bản theo kiểu và span, rồi giao cho `typeset` dàn.

use std::ops::Range;

use super::face::FaceId;
#[cfg(any(test, feature = "legacy-text"))]
use super::face::Family;
use super::font::{FaceAttrs, family_in};
use super::laid::{Laid, Look, Source};
use super::style::{effective_size, wrap_limit};
use super::{FontFamily, FontStyle, FontWeight, Span, TextStyle, TextSystem};

/// Ký tự ngắt dòng cứng: mọi ký tự ngắt đoạn BiDi (lớp B). Phải gồm đủ lớp B, vì bộ dàn coi
/// mỗi dòng là một đoạn, có một hướng.
pub(super) fn is_break(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{1c}'..='\u{1e}' | '\u{85}' | '\u{2029}')
}

/// Các dòng cứng của `text` (khoảng byte, không gồm dấu ngắt): quy tắc tách dòng DUY NHẤT của engine.
/// Mỗi [`is_break`] là một ngắt, riêng CRLF là một ngắt. Luôn có ít nhất một dòng; chuỗi kết thúc
/// bằng dấu ngắt có thêm một dòng trống cuối.
pub(super) fn hard_lines(text: &str) -> Vec<Range<usize>> {
    let mut lines = Vec::new();
    let mut start = 0;
    while let Some(len) = text[start..].find(is_break) {
        let end = start + len;
        lines.push(start..end);
        let rest = &text[end..];
        start = end
            + if rest.starts_with("\r\n") {
                2
            } else {
                rest.chars().next().map_or(0, char::len_utf8)
            };
    }
    lines.push(start..text.len());
    lines
}

/// Kết quả dàn chữ: `request` của mỗi glyph là chỉ số vào `primaries`, face mà glyph đó yêu cầu.
pub(super) struct Shaped {
    pub(super) laid: Laid,
    pub(super) primaries: Vec<Option<FaceId>>,
}

/// Đoạn chữ cần dàn.
pub(super) struct Paragraph<'a> {
    pub(super) text: &'a str,
    pub(super) style: &'a TextStyle,
    /// Cỡ chữ (px vật lý).
    size: f32,
    scale: f32,
}

/// Một tổ hợp họ font, độ đậm và kiểu nghiêng có trong đoạn chữ, với face đã chọn cho nó.
pub(super) struct Request {
    pub(super) family: FontFamily,
    pub(super) weight: FontWeight,
    pub(super) style: FontStyle,
    pub(super) face: FaceAttrs,
    /// Kiểu để chọn mặt font của một họ dự phòng.
    wanted: FaceAttrs,
}

/// Khoảng chữ có cỡ (px vật lý), độ đậm, kiểu nghiêng hoặc họ font riêng.
pub(super) struct Piece {
    pub(super) range: Range<usize>,
    pub(super) px: Option<f32>,
    /// Chỉ số trong danh sách [`Request`].
    pub(super) request: usize,
}

/// Cụm ký tự mà face yêu cầu không có, và face của họ dự phòng dùng cho nó. Chỉ bộ dàn cũ cần.
#[cfg(any(test, feature = "legacy-text"))]
pub(super) struct Fallback {
    pub(super) range: Range<usize>,
    pub(super) px: Option<f32>,
    pub(super) request: usize,
    pub(super) family: String,
    pub(super) face: FaceAttrs,
}

impl TextSystem {
    /// `None` nếu cỡ chữ không hợp lệ (NaN, vô cực, ≤ 0): không dàn, không vẽ gì. Cỡ quá lớn bị
    /// kẹp ở `MAX_FONT_DP` (dp, trước khi nhân scale).
    #[cfg(test)]
    pub(super) fn shape(&mut self, text: &str, style: &TextStyle, scale: f32) -> Option<Laid> {
        self.shape_spans(text, style, &[], scale)
            .map(|shaped| shaped.laid)
    }

    /// Dàn `text` với span (đã kiểm và sắp theo `checked_spans`). Engine tự tách dòng
    /// theo [`hard_lines`].
    pub(super) fn shape_spans(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
        scale: f32,
    ) -> Option<Shaped> {
        let size = effective_size(style.size)? * scale;
        if !size.is_finite() {
            return None;
        }
        // Không font thì không có gì để dàn.
        if self.fonts.is_empty() {
            return None;
        }
        let mut requests = vec![self.request(style.family, style.weight, style.style)];
        let mut pieces = Vec::new();
        for span in spans {
            let px = span.size.and_then(effective_size).map(|s| s * scale);
            if px.is_none()
                && span.weight.is_none()
                && span.style.is_none()
                && span.family.is_none()
            {
                continue;
            }
            let family = span.family.unwrap_or(style.family);
            let weight = span.weight.unwrap_or(style.weight);
            let slant = span.style.unwrap_or(style.style);
            let known = requests
                .iter()
                .position(|r| r.family == family && r.weight == weight && r.style == slant);
            let request = known.unwrap_or(requests.len());
            if known.is_none() {
                requests.push(self.request(family, weight, slant));
            }
            pieces.push(Piece {
                range: span.range.clone(),
                px,
                request,
            });
        }
        let paragraph = Paragraph {
            text,
            style,
            size,
            scale,
        };
        #[cfg(not(any(test, feature = "legacy-text")))]
        let laid = self.shape_once(&paragraph, &requests, &pieces);
        #[cfg(any(test, feature = "legacy-text"))]
        let laid = if self.fonts.legacy.is_some() {
            self.shape_legacy(&paragraph, &requests, &pieces)
        } else {
            self.shape_once(&paragraph, &requests, &pieces, &[])
        };
        Some(Shaped {
            laid,
            primaries: requests.iter().map(|r| r.face.face).collect(),
        })
    }

    pub(super) fn request(
        &self,
        family: FontFamily,
        weight: FontWeight,
        style: FontStyle,
    ) -> Request {
        let own = self.requested_face(family, FontWeight::NORMAL, FontStyle::Normal);
        Request {
            family,
            weight,
            style,
            face: self.nearest_face(self.family_of(family), own, weight, style),
            wanted: own.asked_for(weight, style),
        }
    }

    /// Một lần shaping thật. `requests[0]` là của cả đoạn.
    pub(super) fn shape_once(
        &mut self,
        paragraph: &Paragraph,
        requests: &[Request],
        pieces: &[Piece],
        #[cfg(any(test, feature = "legacy-text"))] fallbacks: &[Fallback],
    ) -> Laid {
        let &Paragraph {
            text,
            style,
            size,
            scale,
        } = paragraph;
        self.stats.shapes += 1;
        let max_width = style
            .max_width
            .and_then(wrap_limit)
            .map(|w| w * scale)
            .filter(|w| w.is_finite());
        let requested = |request: usize, size| {
            let Request {
                family,
                face,
                wanted,
                ..
            } = &requests[request];
            Look {
                family: family_in(&self.loaded, self.owner, *family),
                face: *face,
                wanted: *wanted,
                request,
                size,
            }
        };
        let pieces = pieces
            .iter()
            .map(|p| (p.range.clone(), requested(p.request, p.px)));
        #[cfg(any(test, feature = "legacy-text"))]
        let fallbacks = fallbacks.iter().map(|f| {
            let look = Look {
                family: Family::Name(&f.family),
                face: f.face,
                wanted: f.face,
                request: f.request,
                size: f.px,
            };
            (f.range.clone(), look)
        });
        self.fonts.lay_out(&Source {
            text,
            size,
            max_width,
            align: style.align,
            direction: style.direction,
            base: requested(0, None),
            pieces: pieces.collect(),
            #[cfg(any(test, feature = "legacy-text"))]
            fallbacks: fallbacks.collect(),
        })
    }
}
