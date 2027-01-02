//! Font chỉ có thư mục bảng và các bảng ảnh, dựng cho từng dạng mục lục và dạng ảnh.

use super::*;
use crate::text::test_faces::{Random, test_fonts};

const GLYPH: u16 = 7;

fn font(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut out = [
        &[0, 1, 0, 0][..],
        &(tables.len() as u16).to_be_bytes(),
        &[0; 6],
    ]
    .concat();
    let mut at = 12 + 16 * tables.len();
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

fn head() -> Vec<u8> {
    let mut head = vec![0; 54];
    head[18..20].copy_from_slice(&1000_u16.to_be_bytes());
    head
}

/// Một bộ ảnh `CBLC` cỡ `ppem` có một khối mục lục cho glyph 5..=9.
fn cblc(ppem: u8, depth: u8, format: u16, index: u16, body: &[u8]) -> Vec<u8> {
    let array = 8 + 48;
    let mut out = [3_u16, 0, 0, 1].map(u16::to_be_bytes).concat();
    out.extend(u32::to_be_bytes(array));
    out.extend([0; 4]);
    out.extend(1_u32.to_be_bytes());
    out.extend([0; 28]);
    out.extend([5_u16, 9].map(u16::to_be_bytes).concat());
    out.extend([ppem, ppem, depth, 1]);
    assert_eq!(out.len(), array as usize);
    out.extend([5_u16, 9].map(u16::to_be_bytes).concat());
    out.extend(8_u32.to_be_bytes());
    out.extend([index, format].map(u16::to_be_bytes).concat());
    // Ảnh bắt đầu sau bốn byte đầu của `CBDT`.
    out.extend(4_u32.to_be_bytes());
    out.extend(body);
    out
}

/// Số đo lớn: cao 2, rộng 3, lệch (-1, 5).
const METRICS: [u8; 8] = [2, 3, 255, 5, 4, 0, 0, 0];
/// 3 × 2 pixel, một bit mỗi pixel: `101` rồi `011`.
const PACKED: u8 = 0b1010_1100;
const ROWS: [u8; 2] = [0b1010_0000, 0b0110_0000];

/// Mục lục dạng `index` chỉ tới ảnh ở byte 10 dài `size` của phần ảnh.
fn index_body(index: u16, size: usize) -> Vec<u8> {
    let (start, end) = (10_u32, 10 + size as u32);
    let wide = |values: &[u32]| values.iter().flat_map(|v| v.to_be_bytes()).collect();
    let narrow = |values: &[u32]| {
        values
            .iter()
            .flat_map(|v| (*v as u16).to_be_bytes())
            .collect()
    };
    match index {
        1 => wide(&[0, 10, start, end, end, end]),
        3 => narrow(&[0, 10, start, end, end, end]),
        4 => [
            wide(&[3]),
            narrow(&[5, 0, u32::from(GLYPH), start, 9, end, 0, end]),
        ]
        .concat(),
        _ => unreachable!(),
    }
}

fn png() -> Vec<u8> {
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&[255, 0, 0, 255, 0, 255, 0, 128])
        .unwrap();
    png
}

fn draw(tables: &[(&[u8; 4], Vec<u8>)], px: f32) -> Option<Raster> {
    image(&font(tables), 0, GLYPH, px, false)
}

fn placed(bitmap: &GlyphBitmap) -> (i32, i32, u32, u32) {
    (bitmap.left, bitmap.top, bitmap.width, bitmap.height)
}

#[test]
fn every_index_format_finds_the_image() {
    let image = [&METRICS[..], &ROWS].concat();
    let data = [&[3, 0, 0, 0][..], &[0xAA; 10], &image, &[0xBB; 9]].concat();
    for index in [1, 3, 4] {
        let cblc = cblc(16, 1, 6, index, &index_body(index, image.len()));
        let tables = [(b"CBLC", cblc), (b"CBDT", data.clone())];
        let Some(Raster::Mask(bitmap)) = draw(&tables, 16.0) else {
            panic!("{index}");
        };
        assert_eq!(placed(&bitmap), (-1, 5, 3, 2), "{index}");
        assert_eq!(bitmap.data, [255, 0, 255, 0, 255, 255], "{index}");
        // Glyph 8 có trong khoảng của mục lục nhưng không có ảnh.
        assert!(find(&font(&tables), 0, 8, 16.0).is_none(), "{index}");
        assert!(find(&font(&tables), 0, 10, 16.0).is_none(), "{index}");
    }
    // Ảnh bằng cỡ, số đo nằm trong mục lục: dạng 2 đánh số liền, dạng 5 có danh sách mã.
    let listed = [&2_u32.to_be_bytes()[..], &[0, 5, 0, 7]].concat();
    for (index, tail, skipped) in [(2, Vec::new(), 2), (5, listed, 1)] {
        let body = [&1_u32.to_be_bytes()[..], &METRICS, &tail].concat();
        let mut data = vec![3, 0, 0, 0];
        data.extend([0; 2][..skipped].iter());
        data.push(PACKED);
        let tables = [(b"CBLC", cblc(16, 1, 5, index, &body)), (b"CBDT", data)];
        let Some(Raster::Mask(bitmap)) = draw(&tables, 16.0) else {
            panic!("{index}");
        };
        assert_eq!(bitmap.data, [255, 0, 255, 0, 255, 255], "{index}");
    }
}

#[test]
fn every_image_format_is_read() {
    let small = &METRICS[..5];
    let png = png();
    let length = (png.len() as u32).to_be_bytes();
    let bits = [255, 0, 255, 0, 255, 255];
    let run = |format: u16, depth: u8, image: Vec<u8>| {
        let data = [&[3, 0, 0, 0][..], &[0; 10], &image].concat();
        let cblc = cblc(16, depth, format, 1, &index_body(1, image.len()));
        draw(&[(b"CBLC", cblc), (b"CBDT", data)], 16.0)
    };
    for (format, image) in [
        (1, [small, &ROWS].concat()),
        (2, [small, &[PACKED]].concat()),
        (6, [&METRICS[..], &ROWS].concat()),
        (7, [&METRICS[..], &[PACKED]].concat()),
    ] {
        let Some(Raster::Mask(bitmap)) = run(format, 1, image) else {
            panic!("{format}");
        };
        assert_eq!(placed(&bitmap), (-1, 5, 3, 2), "{format}");
        assert_eq!(bitmap.data, bits, "{format}");
    }
    for (format, metrics) in [(17, small), (18, &METRICS[..])] {
        let image = [metrics, &length, &png].concat();
        let Some(Raster::Color(bitmap)) = run(format, 32, image) else {
            panic!("{format}");
        };
        // Cỡ là của tệp PNG, không phải của số đo.
        assert_eq!(placed(&bitmap), (-1, 5, 2, 1), "{format}");
        assert_eq!(bitmap.data, [255, 0, 0, 255, 0, 128, 0, 128], "{format}");
    }
    // Hai, bốn và tám bit mỗi pixel.
    for (depth, rows, expected) in [
        (2, vec![0b0001_1000, 0b1100_0100], [0, 85, 170, 255, 0, 85]),
        (4, vec![0x0F, 0x10, 0xF0, 0x20], [0, 255, 17, 255, 0, 34]),
        (8, vec![0, 9, 255, 7, 8, 1], [0, 9, 255, 7, 8, 1]),
    ] {
        let Some(Raster::Mask(bitmap)) = run(1, depth, [small, &rows].concat()) else {
            panic!("{depth}");
        };
        assert_eq!(bitmap.data, expected, "{depth}");
    }
    // 32 bit: lam, lục, đỏ, alpha, đã nhân alpha.
    let raw = [[10, 20, 30, 40]; 6].concat();
    let Some(Raster::Color(bitmap)) = run(1, 32, [small, &raw].concat()) else {
        panic!();
    };
    assert_eq!(bitmap.data, [[30, 20, 10, 40]; 6].concat());
}

/// Bảng `sbix` có các bộ ảnh cỡ `sizes`; glyph 7 có ảnh, glyph 8 trỏ tới glyph 7, glyph 9 trỏ tới glyph 8.
fn sbix(sizes: &[u16]) -> Vec<u8> {
    let offset = [3_i16, -2].map(i16::to_be_bytes).concat();
    let dupe = |to: u16| [&offset[..], b"dupe", &to.to_be_bytes()].concat();
    let images = [[&offset[..], b"png ", &png()].concat(), dupe(7), dupe(8)];
    let mut out = [1_u16, 1].map(u16::to_be_bytes).concat();
    out.extend((sizes.len() as u32).to_be_bytes());
    let mut strikes = Vec::new();
    for size in sizes {
        out.extend(((8 + 4 * sizes.len() + strikes.len()) as u32).to_be_bytes());
        let mut at = 4 + 4 * 11;
        let mut strike = [*size, 72].map(u16::to_be_bytes).concat();
        for id in 0..11 {
            strike.extend((at as u32).to_be_bytes());
            at += match id {
                7..=9 => images[id - 7].len(),
                _ => 0,
            };
        }
        strikes.extend(strike);
        strikes.extend(images.concat());
    }
    out.extend(strikes);
    out
}

#[test]
fn an_sbix_image_hangs_from_its_lower_left_corner() {
    let tables = [(b"head", head()), (b"sbix", sbix(&[16]))];
    let Some(Raster::Color(bitmap)) = draw(&tables, 16.0) else {
        panic!();
    };
    assert_eq!(placed(&bitmap), (3, -1, 2, 1));
    let data = font(&tables);
    // `dupe` chỉ được theo một lần.
    assert!(matches!(
        image(&data, 0, 8, 16.0, false),
        Some(Raster::Color(_))
    ));
    assert!(image(&data, 0, 9, 16.0, false).is_none());
    assert!(image(&data, 0, 6, 16.0, false).is_none());
    assert!(image(&data, 0, 600, 16.0, false).is_none());
}

#[test]
fn the_first_strike_that_is_large_enough_is_used() {
    let data = font(&[(b"sbix", sbix(&[16, 32, 64]))]);
    let chosen = |px| find(&data, 0, GLYPH, px).map(|found| found.ppem);
    assert_eq!(chosen(8.0), Some(16));
    assert_eq!(chosen(16.9), Some(16));
    assert_eq!(chosen(17.0), Some(32));
    assert_eq!(chosen(200.0), Some(64));
    assert_eq!(chosen(0.0), None);
}

#[test]
fn a_flat_image_stays_flat_when_it_is_resized() {
    let color = [0.5, 0.25, 0.0, 0.75];
    for (from, to) in [((7, 5), (3, 9)), ((136, 128), (20, 19)), ((1, 1), (6, 4))] {
        let image = vec![color; from.0 * from.1];
        let resized = resize(&image, from, to);
        assert_eq!(resized.len(), to.0 * to.1);
        for pixel in resized {
            let off = pixel.iter().zip(color).map(|(a, b)| (a - b).abs());
            assert!(off.fold(0.0, f32::max) < 1e-5, "{from:?} {to:?}: {pixel:?}");
        }
    }
    // Hàng và cột không bị đổi chỗ.
    let mut image = vec![[0.0; 4]; 8 * 4];
    for row in image.chunks_mut(8) {
        row[..4].fill([1.0; 4]);
    }
    let resized = resize(&image, (8, 4), (4, 8));
    for row in resized.chunks(4) {
        assert!(row[0][3] > 0.95 && row[3][3] < 0.05, "{row:?}");
    }
}

/// Mọi bộ ảnh dùng chung một danh sách khối rất dài, và không khối nào có glyph: tìm phải dừng sớm.
#[test]
fn a_very_long_index_is_given_up() {
    const BLOCKS: usize = 1 << 18;
    let array = 8 + 48 * MAX_STRIKES;
    let mut cblc = [3_u16, 0].map(u16::to_be_bytes).concat();
    cblc.extend((MAX_STRIKES as u32).to_be_bytes());
    for _ in 0..MAX_STRIKES {
        cblc.extend((array as u32).to_be_bytes());
        cblc.extend([0; 4]);
        cblc.extend((BLOCKS as u32).to_be_bytes());
        cblc.extend([0; 28]);
        cblc.extend([0, 0, 255, 255, 16, 16, 32, 1]);
    }
    cblc.resize(array + 8 * BLOCKS, 0);
    let font = font(&[(b"head", head()), (b"CBLC", cblc), (b"CBDT", vec![0; 8])]);
    let start = std::time::Instant::now();
    assert!(find(&font, 0, GLYPH, 16.0).is_none());
    assert!(start.elapsed().as_secs_f32() < 1.0, "{:?}", start.elapsed());
}

/// Bảng ảnh bị sửa hay cắt ngẫu nhiên: không panic.
#[test]
fn broken_tables_do_no_harm() {
    let mut fonts: Vec<Vec<u8>> = test_fonts()
        .into_iter()
        .filter(|font| table(font, 0, b"CBLC").is_some() || table(font, 0, b"sbix").is_some())
        .collect();
    assert!(fonts.len() >= 2, "{}", fonts.len());
    fonts.push(font(&[(b"head", head()), (b"sbix", sbix(&[16, 32]))]));
    let mut random = Random(0x0032_0004_bad0_0003);
    for mut font in fonts {
        let index = table_range(&font, 0, b"CBLC").or_else(|| table_range(&font, 0, b"sbix"));
        let index = index.unwrap();
        for case in 0..800 {
            let at = index.start + random.below(index.len().min(600));
            let old = font[at];
            font[at] = random.pick(&[0, 1, 127, 255]);
            let end = if case % 4 == 0 {
                random.below(font.len())
            } else {
                font.len()
            };
            for glyph in [1, 2, GLYPH] {
                image(&font[..end], 0, glyph, 20.0, case % 2 == 0);
            }
            if case % 3 != 0 {
                font[at] = old;
            }
        }
    }
}
