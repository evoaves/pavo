//! Đọc từng phần phải cho đúng kết quả của đọc trọn. Font của bộ test đều nhỏ nên được đặt vào kho bằng đường đọc từng phần.

use super::*;
use crate::text::color::u16_at;
use crate::text::face::FaceId;
use crate::text::fonts::Fonts;
use crate::text::glyph::{GlyphFlags, SubpixelBin};
use crate::text::store::tests::Folder;
use crate::text::test_faces::{Random, test_fonts};
use crate::text::{Raster, TextStyle, TextSystem};

/// Hệ thống chỉ có font `data`, đọc từng phần từ đĩa, và một hệ thống có cùng font trong bộ nhớ.
fn systems(folder: &Folder, data: &[u8]) -> Option<[TextSystem; 2]> {
    folder.write("font.ttf", data);
    let mut fonts = Fonts::empty();
    fonts.store.read_in_parts();
    fonts.store.load_dirs([folder.path().to_owned()]);
    let whole = TextSystem::with_font_data(data.to_vec()).ok();
    assert_eq!(whole.is_none(), fonts.is_empty());
    Some([TextSystem::from_fonts(fonts), whole?])
}

fn key(glyph: u16, px: f32, weight: u16, flags: GlyphFlags) -> GlyphKey {
    GlyphKey {
        font_id: FaceId(0),
        glyph_id: glyph,
        font_size_bits: px.to_bits(),
        x_bin: SubpixelBin::One,
        y_bin: SubpixelBin::Zero,
        font_weight: weight,
        flags,
    }
}

/// Loại ảnh, hộp, và các pixel.
fn seen(raster: Raster) -> (u8, [i64; 4], Vec<u8>) {
    let (kind, image) = match raster {
        Raster::Mask(image) => (0, image),
        Raster::Color(image) => (1, image),
        Raster::Empty => return (2, [0; 4], Vec::new()),
        Raster::Unsupported => return (3, [0; 4], Vec::new()),
    };
    let area = [
        image.left.into(),
        image.top.into(),
        image.width.into(),
        image.height.into(),
    ];
    (kind, area, image.data)
}

#[test]
fn every_glyph_is_the_same_as_from_the_whole_file() {
    let folder = Folder::new("parts-same");
    let mut in_parts = 0;
    for (i, data) in test_fonts().into_iter().enumerate() {
        let count = table(&data, 0, b"maxp")
            .and_then(|maxp| u16_at(maxp, 4))
            .unwrap();
        for glyph in (0..count).step_by(usize::from(count).div_ceil(25)) {
            // Kho mới cho mỗi glyph: không glyph nào nhờ phần mà glyph trước đã đọc.
            let [mut parts, mut whole] = systems(&folder, &data).unwrap();
            for (px, weight, flags) in [
                (20.0, 400, GlyphFlags::from_bits(0)),
                (33.0, 700, GlyphFlags::FAKE_ITALIC),
                (90.0, 400, GlyphFlags::DISABLE_HINTING),
            ] {
                let key = key(glyph, px, weight, flags);
                let what = format!("font {i} glyph {glyph} {px}px");
                let images = [&mut parts, &mut whole].map(|system| seen(system.rasterize(key)));
                assert!(images[0] == images[1], "{what}");
                assert_eq!(parts.image_box(key), whole.image_box(key), "{what}");
            }
            in_parts += usize::from(parts.fonts.store.held_bytes() < data.len());
        }
    }
    assert!(in_parts > 100, "{in_parts}");
}

#[test]
fn text_is_laid_out_the_same_as_from_the_whole_file() {
    let folder = Folder::new("parts-text");
    let texts = [
        "Chữ Việt: Ặ ữ ế",
        "e\u{302}\u{301} a\u{323}\u{306} x\u{336}",
        "السَّلامُ عليكم",
        "שָׁלוֹם",
        "打开文件 한국어",
        "😀👍🏽🇻🇳",
        "नमस्ते ที่นี่",
    ];
    for (i, data) in test_fonts().into_iter().enumerate() {
        // Cả font mất bảng đặt dấu: bộ dàn đo dấu bằng hộp của glyph.
        let mut bare = data.clone();
        let tables = usize::from(u16_at(&bare, 4).unwrap());
        for record in bare[12..12 + 16 * tables].chunks_mut(16) {
            if record.starts_with(b"GPOS") || record.starts_with(b"HVAR") {
                // Tên mới vẫn đúng chỗ trong thứ tự của thư mục bảng.
                record[3] += 1;
            }
        }
        for data in [data, bare] {
            for text in texts {
                let [mut parts, mut whole] = systems(&folder, &data).unwrap();
                let style = TextStyle::new(19.0).with_weight(crate::text::FontWeight::BOLD);
                let laid = [&mut parts, &mut whole].map(|system| {
                    let glyphs = system.layout(text, &style, 1.25);
                    let glyphs = glyphs.iter().map(|g| (g.key, g.x, g.y));
                    (glyphs.collect::<Vec<_>>(), system.measure(text, &style))
                });
                assert!(laid[0] == laid[1], "font {i} {text:?}");
            }
        }
    }
}

/// Bảng `tag` của `font` được nối thêm `more` byte không ai trỏ tới, và chuyển ra cuối tệp.
fn padded(mut font: Vec<u8>, tag: &[u8; 4], more: usize) -> Vec<u8> {
    let old = table_range(&font, 0, tag).unwrap();
    let tables = usize::from(u16_at(&font, 4).unwrap());
    let record = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|at| font[*at..].starts_with(tag))
        .unwrap();
    font.resize(font.len().next_multiple_of(4), 0);
    let start = font.len();
    font.extend_from_within(old.clone());
    font.resize(start + old.len() + more, 0xA5);
    font[record + 8..][..4].copy_from_slice(&u32::try_from(start).unwrap().to_be_bytes());
    font[record + 12..][..4]
        .copy_from_slice(&u32::try_from(old.len() + more).unwrap().to_be_bytes());
    font
}

#[test]
fn a_few_glyphs_of_a_large_font_read_a_small_part_of_it() {
    const MORE: usize = 8 << 20;
    let bundled = |name: &str| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fonts");
        std::fs::read(format!("{root}/{name}.ttf")).unwrap()
    };
    let folder = Folder::new("parts-large");
    for (name, tag, text) in [
        ("PavoTestEmoji", b"CBDT", "😀"),
        ("PavoTestSbix", b"sbix", "\u{E000}"),
        ("PavoTestSvg", b"SVG ", "\u{E000}"),
        ("BeVietnamPro-Regular", b"glyf", "Việt"),
    ] {
        let data = padded(bundled(name), tag, MORE);
        folder.write("font.ttf", &data);
        let mut fonts = Fonts::empty();
        fonts.store.load_dirs([folder.path().to_owned()]);
        let mut system = TextSystem::from_fonts(fonts);
        let mut whole = TextSystem::with_font_data(data).unwrap();
        for glyph in system.layout(text, &TextStyle::new(20.0), 1.0).iter() {
            assert!(seen(system.rasterize(glyph.key)) == seen(whole.rasterize(glyph.key)));
        }
        let held = system.fonts.store.held_bytes();
        println!("{name}: đọc {held} byte");
        assert!(held < 80 << 10, "{name}: {held}");
    }
}

/// Tệp bị sửa hay cắt giữa chừng: glyph sau đó lấy từ tệp mới, không trộn hai tệp, không panic.
#[test]
fn a_font_that_changes_on_disk_is_opened_again() {
    let fonts = test_fonts();
    let folder = Folder::new("parts-changed");
    let [mut parts, _] = systems(&folder, &fonts[0]).unwrap();
    let first = key(5, 40.0, 400, GlyphFlags::DISABLE_HINTING);
    parts.rasterize(first);
    std::thread::sleep(std::time::Duration::from_millis(20));
    folder.write("font.ttf", &fonts[1]);
    let mut other = TextSystem::with_font_data(fonts[1].clone()).unwrap();
    for glyph in [300, 150, 9] {
        let key = key(glyph, 40.0, 400, GlyphFlags::DISABLE_HINTING);
        assert!(
            seen(parts.rasterize(key)) == seen(other.rasterize(key)),
            "{glyph}"
        );
    }
    std::thread::sleep(std::time::Duration::from_millis(20));
    folder.write("font.ttf", &fonts[1][..3000]);
    let key = key(77, 40.0, 400, GlyphFlags::DISABLE_HINTING);
    parts.rasterize(key);
}

/// Ghi `data` đè lên tệp font của `system`, và cho kho thấy tệp đã đổi. Cả hai tệp có phần đuôi chưa ai đọc ([`tailed`]).
fn replace(system: &mut TextSystem, folder: &Folder, data: &[u8]) {
    std::thread::sleep(std::time::Duration::from_millis(20));
    let old = system.fonts.store.data(FaceId(0)).unwrap();
    folder.write("font.ttf", data);
    let end = old.bytes().len();
    assert!(!old.load(std::iter::once(end - 1..end)), "tệp đã đổi");
}

/// `font` và 9000 byte mà không bảng nào trỏ tới.
fn tailed(font: &[u8]) -> Vec<u8> {
    [font, &[0; 9000]].concat()
}

/// Hinting đã chuẩn bị cho tệp cũ không được áp lên tệp mới.
#[test]
fn a_changed_font_is_hinted_anew() {
    let fonts = test_fonts();
    let folder = Folder::new("parts-hinting");
    for (i, pair) in fonts.windows(2).enumerate() {
        let [mut parts, _] = systems(&folder, &tailed(&pair[0])).unwrap();
        let mut other = TextSystem::with_font_data(pair[1].clone()).unwrap();
        let keys = [1, 3, 5, 9].map(|glyph| key(glyph, 21.0, 400, GlyphFlags::from_bits(0)));
        for key in keys {
            parts.rasterize(key);
        }
        replace(&mut parts, &folder, &tailed(&pair[1]));
        for key in keys {
            let same = seen(parts.rasterize(key)) == seen(other.rasterize(key));
            assert!(same, "font {i} glyph {}", key.glyph_id);
        }
    }
}

/// Mỗi độ đậm của một font biến thiên là một lần mở; tệp đổi thì không lần mở cũ nào được giữ lại.
#[test]
fn a_changed_font_is_let_go() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fonts");
    let data = std::fs::read(format!("{root}/PavoTestVariable.ttf")).unwrap();
    let folder = Folder::new("parts-let-go");
    let [mut parts, _] = systems(&folder, &tailed(&data)).unwrap();
    for weight in [300, 400, 700] {
        parts.fonts.open(FaceId(0), weight).unwrap();
    }
    let old = std::sync::Arc::downgrade(&parts.fonts.store.data(FaceId(0)).unwrap());
    replace(&mut parts, &folder, &tailed(&data));
    parts.fonts.open(FaceId(0), 400).unwrap();
    assert!(old.upgrade().is_none());
}

/// Font chỉ có các bảng `tables`.
fn sfnt(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0, 1, 0, 0, 0, tables.len() as u8, 0, 0, 0, 0, 0, 0];
    let mut at = out.len() + 16 * tables.len();
    for (tag, table) in tables {
        out.extend(*tag);
        out.extend([0; 4]);
        out.extend((at as u32).to_be_bytes());
        out.extend((table.len() as u32).to_be_bytes());
        at += table.len();
    }
    out.extend(tables.iter().flat_map(|(_, table)| table));
    out
}

/// Bốn nghìn glyph ghép cùng trỏ vào một danh sách thành phần rất dài: số thành phần nhân lên tới hàng trăm triệu.
#[test]
fn glyphs_that_share_a_long_list_of_parts_are_read_in_time() {
    const GLYPHS: u16 = 4000;
    const PARTS: usize = 170_000;
    let mut glyph = vec![0; 10];
    glyph[..2].fill(0xFF);
    for i in 0..PARTS {
        let part = if i < usize::from(GLYPHS) { i as u16 } else { 1 };
        glyph.extend([0x0020, part, 0].map(u16::to_be_bytes).concat());
    }
    // Vị trí chẵn là đầu danh sách, lẻ là cuối: glyph chẵn có cả danh sách.
    let loca = (0..=u32::from(GLYPHS)).flat_map(|i| (i % 2 * glyph.len() as u32).to_be_bytes());
    let mut head = vec![0; 54];
    head[51] = 1;
    let mut maxp = vec![0, 1, 0, 0];
    maxp.extend(GLYPHS.to_be_bytes());
    maxp.resize(32, 0);
    // `prep`: không dùng bộ hinting tự động.
    let font = sfnt(&[
        (b"glyf", glyph.clone()),
        (b"head", head),
        (b"loca", loca.collect()),
        (b"maxp", maxp),
        (b"prep", vec![0xB0, 0, 0x21]),
    ]);
    let folder = Folder::new("parts-shared-list");
    let bytes = FontBytes::open_with(&folder.write("font.ttf", font), 0).unwrap();
    let parts = Parts::of(&bytes, 0).unwrap();
    let start = std::time::Instant::now();
    assert!(parts.load_glyph(&bytes, &key(0, 16.0, 400, GlyphFlags::from_bits(0))));
    assert!(start.elapsed().as_secs_f32() < 2.0, "{:?}", start.elapsed());
}

/// Danh sách tài liệu của `SVG ` khai nhiều mục hơn số mục có thật: mục bị cắt giữa chừng không có vị trí.
#[test]
fn an_svg_list_that_is_cut_short_does_no_harm() {
    let mut svg = vec![0, 0, 0, 0, 0, 10, 0, 0, 0, 0];
    // Một mục cho glyph 0 tới 9, hết bảng ngay sau hai mã glyph.
    svg.extend([0, 1, 0, 0, 0, 9]);
    let font = sfnt(&[(b"head", vec![0; 54]), (b"SVG ", svg)]);
    let folder = Folder::new("parts-svg-cut");
    let bytes = FontBytes::open_with(&folder.write("font.ttf", font), 0).unwrap();
    let parts = Parts::of(&bytes, 0).unwrap();
    assert!(parts.load_glyph(&bytes, &key(5, 16.0, 400, GlyphFlags::from_bits(0))));
}

/// Thư mục khai 65 535 bảng, bảng nào cũng dài bằng cả tệp.
#[test]
fn tables_that_overlap_are_read_once() {
    let mut font = vec![0, 1, 0, 0, 255, 255, 0, 0, 0, 0, 0, 0];
    for _ in 0..u16::MAX {
        font.extend(b"junk\0\0\0\0\0\0\0\0");
        font.extend((64_u32 << 20).to_be_bytes());
    }
    let folder = Folder::new("parts-overlap");
    let path = folder.write("font.ttf", font);
    let file = std::fs::File::options().write(true).open(&path).unwrap();
    file.set_len(64 << 20).unwrap();
    let bytes = FontBytes::open_with(&path, 0).unwrap();
    let start = std::time::Instant::now();
    Parts::of(&bytes, 0);
    assert!(start.elapsed().as_secs_f32() < 2.0, "{:?}", start.elapsed());
}

/// Font hỏng đọc từng phần: không panic, không treo, và cho đúng kết quả của đọc trọn.
#[test]
fn broken_fonts_read_in_parts_do_no_harm() {
    let mut random = Random(0x0032_0004_bad0_0005);
    let folder = Folder::new("parts-broken");
    for (i, font) in test_fonts().into_iter().enumerate() {
        for case in 0..25 {
            let mut data = font.clone();
            let tables = usize::from(u16_at(&data, 4).unwrap());
            for _ in 0..1 + random.below(4) {
                let record = 12 + 16 * random.below(tables);
                let start = u32_at(&data, record + 8).unwrap();
                let length = u32_at(&data, record + 12).unwrap();
                let at = if random.below(4) == 0 {
                    record + random.below(16)
                } else {
                    start + random.below(length.clamp(1, 300))
                };
                if let Some(byte) = data.get_mut(at) {
                    *byte = random.pick(&[0, 1, 2, 127, 128, 255]);
                }
            }
            let Some([mut parts, mut whole]) = systems(&folder, &data) else {
                continue;
            };
            for glyph in [0, 1, 2, 5, 40] {
                let key = key(glyph, 24.0, 600, GlyphFlags::from_bits(0));
                let same = seen(parts.rasterize(key)) == seen(whole.rasterize(key));
                assert!(same, "font {i} lượt {case} glyph {glyph}");
            }
        }
    }
}

#[test]
fn a_cid_font_keeps_its_charstrings_apart() {
    // Header, tên "T", Top DICT (ROS, CharStrings), không chuỗi, không chương trình con.
    let build = |cid: bool, at: u16| {
        let [high, low] = at.to_be_bytes();
        let mut top = Vec::new();
        if cid {
            top.extend([139, 139, 139, 12, 30]);
        }
        top.extend([28, high, low, 17]);
        let mut cff = vec![
            1,
            0,
            4,
            1,
            0,
            1,
            1,
            1,
            2,
            b'T',
            0,
            1,
            1,
            1,
            top.len() as u8 + 1,
        ];
        cff.extend(top);
        cff.extend([0, 0, 0, 0]);
        cff
    };
    let at = build(true, 0).len() as u16;
    let mut cff = build(true, at);
    assert_eq!(cid_charstrings(&cff), Some(at.into()));
    // Hai charstring dài 5000 và 3 byte, rồi phần khác của bảng.
    cff.extend([0, 2, 2, 0, 1]);
    cff.extend(5001_u16.to_be_bytes());
    cff.extend(5004_u16.to_be_bytes());
    let first = cff.len();
    cff.extend([7; 5003]);
    cff.extend([9; 9000]);
    let folder = Folder::new("parts-cid");
    let bytes = FontBytes::open_with(&folder.write("cff", &cff), 0).unwrap();
    let found = load_cff(&bytes, &(0..cff.len())).unwrap().unwrap();
    let data = bytes.bytes();
    assert_eq!(found.range(&data, 0), Some(first..first + 5000));
    assert_eq!(found.range(&data, 1), Some(first + 5000..first + 5003));
    assert_eq!(found.range(&data, 2), None);
    assert_eq!(found.end(&data), first + 5003);
    assert_eq!(data[first + 5003..], cff[first + 5003..]);
    drop(data);

    let at = build(false, 0).len() as u16;
    assert_eq!(cid_charstrings(&build(false, at)), None);
    let bytes = FontBytes::open_with(&folder.write("cff", &cff[..40]), 0).unwrap();
    assert!(load_cff(&bytes, &(0..40)).is_some());
}
