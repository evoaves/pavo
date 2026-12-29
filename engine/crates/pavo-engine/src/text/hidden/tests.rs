//! Hộp ảnh đo từ nét phải bằng hộp của ảnh rasterize, và đoạn chữ bị bỏ trước khi dàn chỉ có glyph ở xa.

use super::*;
use crate::text::{Raster, TextAlign, spans_for_draw};

const LATIN: &[u8] = include_bytes!("../../../tests/fonts/BeVietnamPro-Regular.ttf");
const VARIABLE: &[u8] = include_bytes!("../../../tests/fonts/PavoTestVariable.ttf");
const FONTS: [&[u8]; 8] = [
    LATIN,
    VARIABLE,
    include_bytes!("../../../tests/fonts/PavoTestArabic.ttf"),
    include_bytes!("../../../tests/fonts/PavoTestCjk.ttf"),
    include_bytes!("../../../tests/fonts/PavoTestDevanagari.ttf"),
    include_bytes!("../../../tests/fonts/PavoTestHebrew.ttf"),
    include_bytes!("../../../tests/fonts/PavoTestMono.ttf"),
    include_bytes!("../../../tests/fonts/PavoTestThai.ttf"),
];

fn system(font: &[u8]) -> TextSystem {
    TextSystem::with_font_data(font.to_vec()).unwrap()
}

/// Ký tự (không điều khiển) mà font có, tối đa `most`, cách đều.
fn letters(system: &mut TextSystem, most: usize) -> Vec<char> {
    let face = system.requested_face(FontFamily::SansSerif, FontWeight::NORMAL, FontStyle::Normal);
    let font = system
        .fonts
        .get_font(face.face.unwrap(), face.weight)
        .unwrap();
    let charmap = font.as_swash().charmap();
    let all: Vec<char> = (0x20..0x1_0000)
        .filter_map(char::from_u32)
        .filter(|c| !c.is_control() && charmap.map(*c) != 0)
        .collect();
    let step = all.len().div_ceil(most);
    all.into_iter().step_by(step).collect()
}

#[test]
fn a_measured_box_is_the_box_of_the_rasterized_image() {
    let mut measured = 0;
    for font in FONTS {
        let mut system = system(font);
        let text: String = letters(&mut system, 60).into_iter().collect();
        for size in [7.0_f32, 13.3, 48.0] {
            for style in [
                TextStyle::new(size),
                TextStyle::new(size).with_style(FontStyle::Italic),
                TextStyle::new(size).with_weight(FontWeight::BOLD),
            ] {
                for glyph in system.layout(&text, &style, 1.25).iter() {
                    let mut key = glyph.key;
                    // Phần lẻ dọc không có ở chữ thường, nhưng thuộc khoá.
                    key.y_bin = key.x_bin;
                    for key in [glyph.key, key] {
                        let found = system.image_box(key).expect("font không màu");
                        match system.rasterize(key) {
                            Raster::Mask(image) => {
                                let real = ImageBox {
                                    offset: (image.left, image.top),
                                    size: (image.width, image.height),
                                };
                                assert_eq!(found, real, "{key:?}");
                                measured += 1;
                            }
                            Raster::Empty => assert!(found.is_empty(), "{key:?}"),
                            Raster::Color(_) | Raster::Unsupported => panic!("{key:?}"),
                        }
                    }
                }
            }
        }
    }
    assert!(measured > 1000, "{measured}");
}

/// Mọi đoạn chữ, kiểu và chỗ dưới đây: nếu bị bỏ trước khi dàn thì dàn ra chỉ có glyph ở xa, và không có glyph thiếu hay dự phòng.
#[test]
fn text_skipped_before_layout_has_only_far_glyphs() {
    let view = [0, 0, 200, 100];
    let mut skipped = 0;
    for font in FONTS {
        let mut system = system(font);
        let letters = letters(&mut system, 24);
        let plain: String = letters.iter().collect();
        // Mọi dấu mà font có, chồng trên một chữ cái.
        let marks: String = (0x300..0xE50)
            .filter_map(char::from_u32)
            .filter(|c| unicode_mark(*c))
            .filter(|c| {
                system
                    .layout(&c.to_string(), &TextStyle::new(9.0), 1.0)
                    .iter()
                    .all(|g| g.key.glyph_id != 0)
            })
            .take(30)
            .collect();
        let texts = [
            letters.iter().take(3).collect(),
            plain.clone(),
            format!("{}{marks}", letters[letters.len() / 2]),
            letters.iter().map(|c| format!("{c}\n")).collect(),
            format!("{plain} {plain} {plain}"),
        ];
        let base = TextStyle::new(16.0);
        let styles = [
            base,
            base.with_style(FontStyle::Italic)
                .with_weight(FontWeight::BOLD),
            base.with_max_width(3.0),
            base.with_max_width(90.0).with_align(TextAlign::Right),
            base.with_max_width(90.0).with_align(TextAlign::Center),
            base.with_align(TextAlign::End),
        ];
        for text in &texts {
            let first = text.chars().next().unwrap().len_utf8();
            for style in styles {
                for spans in [vec![], vec![Span::new(0..first).with_size(40.0)]] {
                    let spans = spans_for_draw(text, &spans);
                    for zoom in [1.0, 0.3, 2.5] {
                        let zoom = Zoom::new(zoom);
                        let em = 40.0 * 1.5 * zoom.factor();
                        for step in 1..14 {
                            let far = (em * 1.7_f32.powi(step)) as i32;
                            for at in [(20, far), (20, -far), (far, 20), (-far, 20)] {
                                let at_scale = (1.5, zoom);
                                if !system.text_misses(text, &style, &spans, at_scale, at, view) {
                                    continue;
                                }
                                skipped += 1;
                                let before = system.stats();
                                let layout =
                                    system.layout_drawn(text, &style, &spans, 1.5).unwrap();
                                let after = system.stats();
                                assert_eq!(
                                    (before.glyphs_missing, before.glyphs_fallback),
                                    (after.glyphs_missing, after.glyphs_fallback)
                                );
                                let mut last = None;
                                for glyph in layout.exact_glyphs() {
                                    let mut key = glyph.key;
                                    key.font_size_bits = glyph.drawn_px(zoom).to_bits();
                                    let to = |o: i32, v: f32| {
                                        i64::from(o) + (v * zoom.factor()).round() as i64
                                    };
                                    let pen = (to(at.0, glyph.x), to(at.1, glyph.y));
                                    assert!(
                                        system.glyph_is_far(&key, pen, view, &mut last),
                                        "{text:?} {style:?} {zoom:?} {at:?} {pen:?}"
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    assert!(skipped > 1000, "{skipped}");
}

fn unicode_mark(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x591..=0x5BD | 0x64B..=0x65F | 0x93C | 0x941..=0x94D | 0xE34..=0xE3A | 0xE47..=0xE4E)
}

#[test]
fn a_plain_line_is_skipped_in_every_direction_and_an_uncovered_one_is_not() {
    let mut system = system(LATIN);
    let style = TextStyle::new(13.0);
    let mut misses = |text: &str, at| {
        let at_scale = (1.0, Zoom::ONE);
        system.text_misses(text, &style, &[], at_scale, at, [0, 0, 400, 600])
    };
    for at in [(4, 5000), (4, -5000), (5000, 4), (-5000, 4)] {
        assert!(misses("Row 12: Tiếng Việt", at), "{at:?}");
        // Font này không có chữ Hán: font dự phòng nào sẽ dùng thì chưa biết.
        assert!(!misses("Row 12: 漢", at), "{at:?}");
    }
    assert!(!misses("Row 12", (4, 4)) && !misses("Row 12", (4, 610)));
    assert_eq!(system.stats().shapes, 0);
}

/// Font khai glyph rất cao: đoạn chữ chỉ bị bỏ khi cách khung hơn chừng ấy.
#[test]
fn a_font_with_tall_glyphs_is_skipped_later() {
    let tall = |ems: u16| {
        let mut data = LATIN.to_vec();
        let head = color::table(&data, 0, b"head").unwrap();
        let em = color::u16_at(head, 18).unwrap();
        let at = head.as_ptr().addr() - data.as_ptr().addr() + 42;
        data[at..at + 2].copy_from_slice(&(em * ems).to_be_bytes());
        system(&data)
    };
    let style = TextStyle::new(10.0);
    let skips = |system: &mut TextSystem| {
        let at_scale = (1.0, Zoom::ONE);
        system.text_misses("M", &style, &[], at_scale, (4, 300), [0, 0, 100, 100])
    };
    assert!(skips(&mut tall(2)));
    assert!(!skips(&mut tall(20)));
}

#[test]
fn a_new_font_forgets_the_measured_faces() {
    let mut system = system(LATIN);
    let style = TextStyle::new(10.0);
    let at_scale = (1.0, Zoom::ONE);
    assert!(system.text_misses("M", &style, &[], at_scale, (0, 9000), [0, 0, 9, 9]));
    assert_eq!(system.measured.faces.len(), 1);
    system.load_font(VARIABLE.to_vec()).unwrap();
    assert!(system.measured.faces.is_empty());
}
