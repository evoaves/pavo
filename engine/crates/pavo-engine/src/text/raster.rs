//! Glyph đã dàn và rasterize glyph (swash; COLR v1 ở `colr.rs`, SVG ở `svg.rs`).

use cosmic_text::{CacheKey, CacheKeyFlags, fontdb};

use super::{TextSystem, color, colr, svg};
use crate::geometry::Color;

/// Một glyph đã dàn: vị trí bút (pixel vật lý, so với gốc hộp chữ).
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlacedGlyph {
    /// Màu của span chứa glyph; `None` dùng màu của đoạn chữ.
    pub(crate) color: Option<Color>,
    pub(crate) key: CacheKey,
    pub(crate) x: i32,
    pub(crate) y: i32,
}

/// Lề của [`TextSystem::glyph_is_far`] tính theo cỡ chữ, cộng thêm vào hộp bao mà font khai: phòng font khai thiếu, trục
/// biến thiên và bitmap lớn hơn nét.
pub(super) const FAR_EMS: f32 = 4.0;

/// Lề thêm (pixel) cho phần lẻ của vị trí bút, làm tròn ảnh và khử răng cưa.
pub(super) const FAR_PX: f32 = 2.0;

/// Tầm của một font (em): xa nhất mà ảnh glyph vươn ra khỏi vị trí bút theo mỗi chiều.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Reach {
    pub(super) x: f32,
    pub(super) y: f32,
}

/// Tầm của font hỏi gần nhất trong một đoạn chữ; `None` bên trong: font không cho biết.
pub(crate) type LastReach = Option<(fontdb::ID, Option<Reach>)>;

/// Tầm theo hộp bao mọi glyph của bảng `head`. Chiều ngang lấy gấp đôi, vì trục độ đậm làm glyph rộng ra theo tỉ lệ và có
/// chữ ghép rộng hàng chục em, cộng một phần tư chiều dọc cho nghiêng giả (tan 14° < 1/4).
pub(super) fn font_box_reach(head: &[u8]) -> Option<Reach> {
    let em = color::u16_at(head, 18).filter(|em| *em > 0)?;
    let edge = |at| Some(color::u16_at(head, at)?.cast_signed().unsigned_abs());
    let ems = |low, high| Some(f32::from(edge(low)?.max(edge(high)?)) / f32::from(em));
    let y = ems(38, 42)?;
    let x = 2.0 * ems(36, 40)? + y / 4.0;
    Some(Reach { x, y })
}

/// Ảnh của một glyph: mặt nạ alpha (1 byte/pixel) hoặc, trong `Raster::Color`, RGBA8 alpha thẳng
/// (4 byte/pixel, ĐÃ nhân alpha).
pub(crate) struct GlyphBitmap {
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Lệch ngang từ vị trí bút tới cạnh trái ảnh.
    pub(crate) left: i32,
    /// Lệch dọc từ đường cơ sở lên cạnh trên ảnh.
    pub(crate) top: i32,
    /// Vẽ bằng CPU từ paint COLR v1 hay tài liệu SVG: đắt hơn nhiều so với giải mã bitmap, nên đáng giữ lại khi atlas đầy.
    pub(crate) painted: bool,
    pub(crate) data: Vec<u8>,
}

/// Kết quả rasterize một glyph.
pub(crate) enum Raster {
    Mask(GlyphBitmap),
    /// Glyph màu dạng bitmap (CBDT, sbix), COLR (v0, v1) hoặc SVG: RGBA8 đã nhân alpha.
    Color(GlyphBitmap),
    Empty,
    /// Glyph màu không vẽ được (COLR v1 hay SVG hỏng, vượt trần, SVG có thứ engine không vẽ, nội dung lạ), hoặc glyph ghép
    /// lồng nhau quá giới hạn
    /// (`nesting.rs`): không vẽ, phải được đếm.
    Unsupported,
}

/// Ảnh màu từ nguồn `source` có cần nhân alpha không. `match` đủ mọi biến thể (không `_ =>`): thêm biến
/// thể mới ở swash sẽ làm biên dịch lỗi để người sửa quyết định, thay vì sai alpha âm thầm.
fn premultiply_needed(source: swash::scale::Source) -> bool {
    use swash::scale::Source;
    match source {
        // COLR v0: swash trả sẵn ĐÃ nhân alpha.
        Source::ColorOutline(_) => false,
        // Bitmap (CBDT, sbix) và các nguồn còn lại: alpha thẳng.
        Source::ColorBitmap(_) | Source::Bitmap(_) | Source::Outline => true,
    }
}

impl TextSystem {
    /// Glyph `key` có vị trí bút ở `(x, y)` chắc chắn nằm hẳn ngoài hộp `[x0, y0, x1, y1]` (pixel, cùng hệ toạ độ), biết
    /// được mà KHÔNG rasterize: theo một chiều, cách hộp hơn tầm của font ([`font_box_reach`]) cộng [`FAR_EMS`]. Kết quả chỉ
    /// theo font và vị trí, không theo cache nào. `last`: xem [`LastReach`].
    ///
    /// Glyph gần hay trong hộp chỉ tốn phép so đầu, không đọc font.
    #[inline]
    pub(crate) fn glyph_is_far(
        &mut self,
        key: &CacheKey,
        (x, y): (i64, i64),
        [x0, y0, x1, y1]: [i64; 4],
        last: &mut LastReach,
    ) -> bool {
        let gap_x = (x0 - x).max(x - x1);
        let gap_y = (y0 - y).max(y - y1);
        let size = f32::from_bits(key.font_size_bits);
        let beyond = |gap: i64, reach: f32| gap as f32 > (FAR_EMS + reach) * size + FAR_PX;
        beyond(gap_x.max(gap_y), 0.0)
            && self
                .font_reach(key, last)
                .is_some_and(|reach| beyond(gap_x, reach.x) || beyond(gap_y, reach.y))
    }

    fn font_reach(&mut self, key: &CacheKey, last: &mut LastReach) -> Option<Reach> {
        if let Some((font, reach)) = *last
            && font == key.font_id
        {
            return reach;
        }
        let reach = self
            .fonts
            .get_font(key.font_id, key.font_weight)
            .and_then(|font| {
                let offset = font.as_swash().offset as usize;
                font_box_reach(color::table(font.data(), offset, b"head")?)
            });
        *last = Some((key.font_id, reach));
        reach
    }

    /// Glyph `key` thuộc định dạng màu mà swash không vẽ được (COLR v1, SVG): tự vẽ, hoặc báo
    /// `Unsupported`. `None` với glyph khác. Với hai định dạng này swash trả hình đơn sắc của glyph
    /// nền (hoặc rỗng) mà KHÔNG báo lỗi, nên phải tự đọc bảng.
    fn rasterize_beyond_swash(&mut self, key: CacheKey) -> Option<Raster> {
        let index = self.fonts.db().face(key.font_id)?.index;
        let font = self.fonts.get_font(key.font_id, key.font_weight)?;
        let (data, offset) = (font.data(), font.as_swash().offset as usize);
        let table = |tag: &[u8; 4]| color::table(data, offset, tag);
        // Cùng cỡ, độ lệch và góc nghiêng giả mà cosmic-text đưa cho swash.
        let placement = colr::Placement {
            size: f32::from_bits(key.font_size_bits),
            weight: key.font_weight.0,
            offset: (key.x_bin.as_float(), key.y_bin.as_float()),
            skew: if key.flags.contains(CacheKeyFlags::FAKE_ITALIC) {
                14.0_f32.to_radians().tan()
            } else {
                0.0
            },
        };
        let painted = if table(b"COLR").is_some_and(|t| color::colr_v1_has_glyph(t, key.glyph_id)) {
            #[cfg(test)]
            {
                self.colr_rendered += 1;
            }
            colr::render(data, index, key.glyph_id, &placement)
        } else {
            let document = color::svg_document(table(b"SVG ")?, key.glyph_id)?;
            svg::render(data, index, key.glyph_id, document, &placement)
        };
        Some(match painted {
            Some(bitmap) if bitmap.data.is_empty() => Raster::Empty,
            Some(bitmap) => Raster::Color(bitmap),
            None => Raster::Unsupported,
        })
    }

    /// Rasterize một glyph: ảnh mặt nạ, ảnh màu RGBA, rỗng (khoảng trắng...), hoặc glyph màu mà
    /// engine KHÔNG vẽ được (xem [`Raster::Unsupported`]). Glyph có cả lớp COLR v0 và paint v1 dùng lớp v0.
    pub(crate) fn rasterize(&mut self, key: CacheKey) -> Raster {
        #[cfg(test)]
        {
            self.rasterized += 1;
        }
        let Some(key) = self.admit_nesting(key) else {
            return Raster::Unsupported;
        };
        let image = self.swash.get_image_uncached(&mut self.fonts, key);
        let colored = image
            .as_ref()
            .is_some_and(|i| i.content == cosmic_text::SwashContent::Color);
        if !colored && let Some(raster) = self.rasterize_beyond_swash(key) {
            return raster;
        }
        let Some(image) = image else {
            return Raster::Empty;
        };
        // Lấy quyền sở hữu buffer (không clone): chỉ cần các trường còn lại để dựng bitmap.
        let cosmic_text::SwashImage {
            source,
            content,
            placement,
            data,
        } = image;
        let bitmap = |data: Vec<u8>| GlyphBitmap {
            width: placement.width,
            height: placement.height,
            left: placement.left,
            top: placement.top,
            painted: false,
            data,
        };
        let pixels = u64::from(placement.width) * u64::from(placement.height);
        match content {
            cosmic_text::SwashContent::Mask if data.is_empty() => Raster::Empty,
            cosmic_text::SwashContent::Mask => Raster::Mask(bitmap(data)),
            cosmic_text::SwashContent::Color if data.len() as u64 == pixels * 4 => {
                let mut data = data;
                // Swash (0.2) trả COLR v0 (`Source::ColorOutline`) ĐÃ nhân alpha, nhưng bitmap (CBDT,
                // sbix: `Source::ColorBitmap`) với alpha thẳng; đưa về một quy ước (đã nhân alpha) để
                // backend vẽ dùng một công thức trộn. Quyết định theo NGUỒN thực tế của glyph, không theo
                // việc font có bảng COLR (font đa định dạng có cả hai).
                if premultiply_needed(source) {
                    for p in data.as_chunks_mut::<4>().0 {
                        let a = u16::from(p[3]);
                        for c in &mut p[..3] {
                            *c = ((u16::from(*c) * a + 127) / 255) as u8;
                        }
                    }
                }
                Raster::Color(bitmap(data))
            }
            _ => Raster::Unsupported,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::TextStyle;

    const LATIN: &[u8] = include_bytes!("../../tests/fonts/BeVietnamPro-Regular.ttf");

    /// Font có hộp bao của bảng `head` là `[0, x] × [0, y]` em.
    fn font_with_box(x: u16, y: u16) -> Vec<u8> {
        let mut data = LATIN.to_vec();
        let head = color::table(&data, 0, b"head").unwrap();
        let em = color::u16_at(head, 18).unwrap();
        let at = head.as_ptr().addr() - data.as_ptr().addr() + 36;
        for (i, ems) in [0, 0, x, y].into_iter().enumerate() {
            data[at + 2 * i..][..2].copy_from_slice(&(em * ems).to_be_bytes());
        }
        data
    }

    #[test]
    fn a_glyph_is_far_only_beyond_the_box_its_font_declares() {
        for ems in [10_u16, 20] {
            let mut system = TextSystem::with_font_data(font_with_box(1, ems)).unwrap();
            let key = system.layout_spans("M", &TextStyle::new(10.0), &[], 1.0)[0].key;
            // Hộp cao 100: xa nhất là (hộp bao + 4 em) * 10 px + 2 px.
            let reach = (i64::from(ems) + 4) * 10 + 2;
            let mut last = None;
            let mut far = |y| system.glyph_is_far(&key, (50, y), [0, 0, 100, 100], &mut last);
            assert!(!far(50));
            assert!(!far(-reach) && !far(100 + reach), "{ems}");
            assert!(far(-reach - 1) && far(100 + reach + 1), "{ems}");
        }
    }

    #[test]
    fn a_glyph_beside_the_view_is_far_beyond_twice_the_box_its_font_declares() {
        for ems in [1_u16, 10] {
            let mut system = TextSystem::with_font_data(font_with_box(ems, 4)).unwrap();
            let key = system.layout_spans("M", &TextStyle::new(10.0), &[], 1.0)[0].key;
            // (hai lần hộp bao + 4/4 em cho nghiêng giả + 4 em) * 10 px + 2 px.
            let reach = (2 * i64::from(ems) + 1 + 4) * 10 + 2;
            let mut last = None;
            let mut far = |x| system.glyph_is_far(&key, (x, 50), [0, 0, 100, 100], &mut last);
            assert!(!far(50));
            assert!(!far(-reach) && !far(100 + reach), "{ems}");
            assert!(far(-reach - 1) && far(100 + reach + 1), "{ems}");
        }
    }

    #[test]
    fn a_font_without_a_usable_box_has_no_reach() {
        let mut head = [0_u8; 54];
        assert_eq!(font_box_reach(&head), None);
        head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
        head[36..38].copy_from_slice(&(-2000_i16).to_be_bytes());
        head[38..40].copy_from_slice(&(-3000_i16).to_be_bytes());
        head[42..44].copy_from_slice(&1000_i16.to_be_bytes());
        assert_eq!(font_box_reach(&head), Some(Reach { x: 4.75, y: 3.0 }));
        assert_eq!(font_box_reach(&head[..43]), None);
    }
}
