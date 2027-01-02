//! Font dự phòng cho chữ đậm và nghiêng khi dàn bằng `cosmic-text`: phải dàn thử, tìm cụm sai font, rồi dàn lại.

use std::collections::HashMap;
use std::ops::Range;

use crate::text::face::{FaceId, Family};
use crate::text::font::FaceAttrs;
use crate::text::laid::Laid;
use crate::text::shaping::{Fallback, Paragraph, Piece, Request, hard_lines};
use crate::text::{FontStyle, FontWeight, TextSystem};

impl Request {
    /// Độ đậm và kiểu nghiêng mặc định: cosmic-text tự chọn font dự phòng đúng thứ tự, với mọi họ font.
    fn is_default(&self) -> bool {
        self.weight == FontWeight::NORMAL && self.style == FontStyle::Normal
    }
}

/// Họ dự phòng của một face mà chữ thường dùng.
#[derive(Clone)]
struct FallbackFaces {
    family: String,
    /// Face mà chữ thường dùng.
    plain: FaceAttrs,
    /// Face gần nhất với độ đậm và kiểu nghiêng đã xin.
    near: FaceAttrs,
}

impl TextSystem {
    /// Dàn bằng bộ dàn cũ. `requests[0]` là của cả đoạn.
    pub(in crate::text) fn shape_legacy(
        &mut self,
        paragraph: &Paragraph,
        requests: &[Request],
        pieces: &[Piece],
    ) -> Laid {
        let laid = self.shape_once(paragraph, requests, pieces, &[]);
        if requests.iter().all(Request::is_default) {
            return laid;
        }
        let fallbacks = self.styled_fallbacks(paragraph, &laid, requests, pieces);
        if fallbacks.is_empty() {
            return laid;
        }
        self.shape_once(paragraph, requests, pieces, &fallbacks)
    }

    /// Font cho các cụm đậm/nghiêng của `laid` mà face yêu cầu không có: họ mà chữ thường dùng ở đúng
    /// chỗ đó, rồi face gần nhất của họ ấy, hoặc face mà chữ thường dùng nếu face gần nhất thiếu ký tự của
    /// cụm. Rỗng khi không có cụm nào như vậy (trường hợp thường gặp).
    ///
    /// Không để cosmic-text tự chọn: nó bỏ qua mọi font trong danh sách dự phòng không có đúng độ đậm đang
    /// xin, nên chữ đậm sẽ lấy font ngoài danh sách của ứng dụng.
    fn styled_fallbacks(
        &mut self,
        paragraph: &Paragraph,
        laid: &Laid,
        requests: &[Request],
        pieces: &[Piece],
    ) -> Vec<Fallback> {
        let Paragraph { text, style, .. } = paragraph;
        let starts: Vec<usize> = hard_lines(text).iter().map(|line| line.start).collect();
        let mut clusters: Vec<(Range<usize>, usize)> = Vec::new();
        for line in laid.lines() {
            let start = starts[line.hard_line];
            for g in line.glyphs.iter() {
                let request = &requests[g.request];
                if !request.is_default() && request.face.face != Some(g.font_id) {
                    clusters.push((start + g.start..start + g.end, g.request));
                }
            }
        }
        if clusters.is_empty() {
            return Vec::new();
        }
        clusters.sort_by_key(|(range, _)| range.start);
        clusters.dedup_by_key(|(range, _)| range.start);

        // Chữ thường của từng khoảng, theo đúng họ font của khoảng đó.
        let plain_of = |family| self.request(family, FontWeight::NORMAL, FontStyle::Normal);
        let mut plain_requests = vec![plain_of(style.family)];
        let mut plain_pieces = Vec::new();
        for piece in pieces {
            let family = requests[piece.request].family;
            if family == style.family {
                continue;
            }
            let known = plain_requests.iter().position(|r| r.family == family);
            let request = known.unwrap_or(plain_requests.len());
            if known.is_none() {
                plain_requests.push(plain_of(family));
            }
            plain_pieces.push(Piece {
                range: piece.range.clone(),
                px: None,
                request,
            });
        }
        let plain = self.shape_once(paragraph, &plain_requests, &plain_pieces, &[]);
        let mut plain_fonts: Vec<(usize, FaceId, bool)> = Vec::new();
        for line in plain.lines() {
            let start = starts[line.hard_line];
            let fonts = line
                .glyphs
                .iter()
                .map(|g| (start + g.start, g.font_id, g.glyph_id == 0));
            plain_fonts.extend(fonts);
        }
        plain_fonts.sort_by_key(|(start, ..)| *start);

        let mut faces: HashMap<(FaceId, usize), Option<FallbackFaces>> = HashMap::new();
        let mut fallbacks = Vec::new();
        for (range, request) in clusters {
            let after = plain_fonts.partition_point(|(start, ..)| *start <= range.start);
            let Some(&(_, font, missing)) = after.checked_sub(1).map(|i| &plain_fonts[i]) else {
                continue;
            };
            if missing {
                continue;
            }
            let Request { weight, style, .. } = requests[request];
            let face = faces.entry((font, request)).or_insert_with(|| {
                let info = self.fonts.face(font)?;
                let family = info.family()?.to_owned();
                let plain = FaceAttrs::of(Some(info), Some(font));
                let near = self.nearest_face(Family::Name(&family), plain, weight, style);
                // Face gần nhất lại là chính face đang thiếu ký tự (chữ thường lấy từ face khác của
                // cùng họ): giữ face của chữ thường.
                let lacking = near.face == requests[request].face.face;
                let near = if lacking { plain } else { near };
                Some(FallbackFaces {
                    family,
                    plain,
                    near,
                })
            });
            let Some(FallbackFaces {
                family,
                plain,
                near,
            }) = face.clone()
            else {
                continue;
            };
            // Face đậm/nghiêng của họ dự phòng có thể thiếu ký tự mà face thường của họ đó có; khi đó
            // cosmic-text sẽ nhảy sang họ khác, nên giữ face thường cho cụm này.
            let cluster = &text[range.clone()];
            let covers_less = self.covered(near, cluster) < self.covered(plain, cluster);
            let face = if covers_less { plain } else { near };
            let piece = pieces.partition_point(|p| p.range.end <= range.start);
            let px = pieces
                .get(piece)
                .filter(|p| p.range.start <= range.start)
                .and_then(|p| p.px);
            fallbacks.push(Fallback {
                range,
                px,
                request,
                family,
                face,
            });
        }
        fallbacks
    }

    /// Số ký tự của `text` mà `face` có.
    fn covered(&mut self, face: FaceAttrs, text: &str) -> usize {
        let font = face.face.and_then(|id| self.fonts.open(id, face.weight));
        font.map_or(0, |font| {
            text.chars().filter(|&c| font.glyph_of(c) != 0).count()
        })
    }
}
