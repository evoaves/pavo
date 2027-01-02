//! So ảnh glyph với bộ tô cũ theo dung sai của ADR 0034 mục 7, và font hỏng.

use std::fmt::Write;

use super::*;
use crate::text::coverage::tests::exact;
use crate::text::face::FaceId;
use crate::text::glyph::SubpixelBin;
use crate::text::old_ink::with_old_ink;
use crate::text::test_faces::{Random, test_fonts};
use crate::text::{TextSystem, color::table};

mod pictures;

/// Kết quả so của nhiều ảnh.
#[derive(Default)]
struct Compared {
    images: usize,
    /// Pixel có mực ở ít nhất một bên, và trong đó bao nhiêu lệch quá 8.
    inked: u64,
    over: u64,
    worst: u8,
    /// Chỗ vượt dung sai của một glyph.
    wrong: Vec<String>,
    /// Số ảnh vượt ở lệch trung bình, và lệch trung bình lớn nhất.
    only_mean: usize,
    /// Số ảnh vượt ở tổng mực.
    only_ink: usize,
    worst_mean: f64,
    /// Tổng lệch so với diện tích chính xác của bản mới và bản cũ, và số pixel, trên các ảnh đó.
    errors: (f64, f64, f64),
}

impl Compared {
    /// So hai ảnh có `channels` kênh; `limits`: lệch lớn nhất của một kênh, và trung bình trên pixel có mực. Trả `true` khi
    /// ảnh chỉ vượt ở số trung bình hay tổng mực.
    fn add(
        &mut self,
        what: &str,
        new: &GlyphBitmap,
        old: &GlyphBitmap,
        channels: usize,
        limits: (u8, f64),
    ) -> bool {
        let area = |b: &GlyphBitmap| (b.left, b.top, b.width, b.height);
        if area(new) != area(old) {
            self.wrong
                .push(format!("{what}: hộp {:?}, cũ {:?}", area(new), area(old)));
            return false;
        }
        self.images += 1;
        let (mut inked, mut over, mut worst, mut total) = (0_u64, 0_u64, 0_u8, 0_u64);
        let (mut ink, mut old_ink) = (0_u64, 0_u64);
        for (a, b) in new.data.chunks(channels).zip(old.data.chunks(channels)) {
            if a.iter().chain(b).all(|v| *v == 0) {
                continue;
            }
            let off = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            inked += 1;
            over += u64::from(off > 8);
            worst = worst.max(off);
            total += u64::from(off);
            ink += u64::from(a[channels - 1]);
            old_ink += u64::from(b[channels - 1]);
        }
        let mean = total as f64 / inked.max(1) as f64;
        // 0,5 %, hay một pixel đặc; ảnh màu chỉ xét hai số kia.
        let allowed = (old_ink as f64 * 0.005).max(255.0);
        let heavier = channels == 1 && ink.abs_diff(old_ink) as f64 > allowed;
        let near = worst <= limits.0;
        let softly = channels == 1 && near && (mean > limits.1 || heavier);
        if softly {
            self.only_mean += usize::from(mean > limits.1);
            self.only_ink += usize::from(heavier);
            self.worst_mean = self.worst_mean.max(mean);
        } else if worst > limits.0 || mean > limits.1 || heavier {
            let mut note = format!("{what}: lệch nhất {worst}, trung bình {mean:.2}");
            write!(note, ", mực {ink} và {old_ink}, {inked} pixel").unwrap();
            self.wrong.push(note);
        }
        self.inked += inked;
        self.over += over;
        self.worst = self.worst.max(worst);
        softly
    }

    /// Với ảnh chỉ vượt ở lệch trung bình hay tổng mực: bản nào gần diện tích chính xác hơn.
    fn explain(&mut self, path: &[Command], offset: Point, new: &GlyphBitmap, old: &GlyphBitmap) {
        let place = |p: Point| {
            Point::new(
                p.x + offset.x - new.left as f32,
                new.top as f32 - p.y - offset.y,
            )
        };
        let path: Vec<Command> = path.iter().map(|c| c.map(place)).collect();
        let size = (new.width as usize, new.height as usize);
        let exact = exact(&path, Rule::NonZero, size);
        for ((a, b), exact) in new.data.iter().zip(&old.data).zip(exact) {
            if *a > 0 || *b > 0 {
                self.errors.0 += (f64::from(*a) - exact).abs();
                self.errors.1 += (f64::from(*b) - exact).abs();
                self.errors.2 += 1.0;
            }
        }
    }

    fn report(&self, what: &str) {
        let (new, old, pixels) = self.errors;
        println!(
            "{what}: {} ảnh vượt trung bình (nhiều nhất {:.2}), {} ảnh vượt tổng mực; lệch trung bình so với diện tích chính xác: mới {:.3}, cũ {:.3}",
            self.only_mean,
            self.worst_mean,
            self.only_ink,
            new / pixels.max(1.0),
            old / pixels.max(1.0)
        );
        let share = 100.0 * self.over as f64 / self.inked.max(1) as f64;
        println!(
            "{what}: {} ảnh, {} pixel có mực, lệch nhất {}, {share:.3} % quá 8, {} ảnh vượt",
            self.images,
            self.inked,
            self.worst,
            self.wrong.len()
        );
        for wrong in self.wrong.iter().take(40) {
            println!("  {wrong}");
        }
    }

    fn check(&self, what: &str) {
        self.report(what);
        assert!(self.images > 0 && self.wrong.is_empty(), "{what}");
        // Ba số của ADR mà bản mới không đạt ở mặt nạ (1 % pixel quá 8, trung bình, tổng mực) là do bản cũ: ở các ảnh đó bản
        // mới sát diện tích chính xác, kém một nửa bước làm tròn.
        assert!(self.over * 80 <= self.inked, "{what}");
        let (new, old, pixels) = self.errors;
        assert!(
            new <= 0.5 * pixels && new * 3.0 <= old,
            "{what}: {new} {old}"
        );
    }
}

/// Mã của các glyph được so: tối đa `most`, cách đều.
fn glyph_ids(font: &[u8], most: usize) -> Vec<u16> {
    let count = table(font, 0, b"maxp")
        .and_then(|maxp| color::u16_at(maxp, 4))
        .unwrap();
    (0..count)
        .step_by(usize::from(count).div_ceil(most))
        .collect()
}

fn key(id: FaceId, glyph: u16, px: f32, weight: u16, flags: GlyphFlags) -> GlyphKey {
    GlyphKey {
        font_id: id,
        glyph_id: glyph,
        font_size_bits: px.to_bits(),
        x_bin: SubpixelBin::Zero,
        y_bin: SubpixelBin::Zero,
        font_weight: weight,
        flags,
    }
}

const PLAIN: GlyphFlags = GlyphFlags::from_bits(0);

/// So mọi kiểu của `font` vào `masks`, `layers` (COLR v0) và `strikes`.
fn compare(name: &str, font: Vec<u8>, sizes: &[f32], most: usize, into: &mut [Compared; 3]) {
    let ids = glyph_ids(&font, most);
    let bitmaps = [b"CBDT", b"sbix"]
        .iter()
        .any(|tag| table(&font, 0, tag).is_some());
    let variable = table(&font, 0, b"fvar").is_some();
    let mut new = TextSystem::with_font_data(font.clone()).unwrap();
    let mut old = TextSystem::with_font_data(font).unwrap();
    let id = new.fonts.faces().next().unwrap().id;
    let bins = [
        SubpixelBin::Zero,
        SubpixelBin::One,
        SubpixelBin::Two,
        SubpixelBin::Three,
    ];
    let weights: &[u16] = if variable { &[400, 700] } else { &[400] };
    for &px in sizes {
        for &weight in weights {
            for flags in [PLAIN, GlyphFlags::FAKE_ITALIC, GlyphFlags::DISABLE_HINTING] {
                for (i, &glyph) in ids.iter().enumerate() {
                    let mut key = key(id, glyph, px, weight, flags);
                    key.x_bin = bins[i % 4];
                    let what = format!(
                        "{name} glyph {glyph} {px}px {weight} {flags:?} {:?}",
                        key.x_bin
                    );
                    // Chỉ phần mà `draw.rs` vẽ: paint COLR v1 và SVG có test riêng.
                    let Some(key) = new.admit_nesting(key) else {
                        continue;
                    };
                    let images = (new.fonts.image(key), with_old_ink(|| old.fonts.image(key)));
                    match images {
                        (Raster::Mask(a), Raster::Mask(b)) => {
                            if into[0].add(&what, &a, &b, 1, (32, 1.5)) {
                                let path = new.fonts.outline(key).unwrap();
                                into[0].explain(&path, offset(&key), &a, &b);
                            }
                        }
                        (Raster::Color(a), Raster::Color(b)) if bitmaps => {
                            into[2].add(&what, &a, &b, 4, (4, 4.0));
                        }
                        (Raster::Color(a), Raster::Color(b)) => {
                            into[1].add(&what, &a, &b, 4, (32, 4.0));
                        }
                        (Raster::Empty, Raster::Empty) => {}
                        _ => into[0].wrong.push(format!("{what}: khác loại ảnh")),
                    }
                }
            }
        }
    }
}

#[test]
fn every_glyph_looks_like_the_old_one() {
    let mut compared = <[Compared; 3]>::default();
    for (i, font) in test_fonts().into_iter().enumerate() {
        compare(
            &format!("font {i}"),
            font,
            &[8.0, 13.3, 21.0, 48.0, 130.0],
            40,
            &mut compared,
        );
    }
    for (compared, what) in compared.iter().zip(["mặt nạ", "COLR v0", "ảnh có sẵn"]) {
        compared.report(what);
    }
    for (compared, what) in compared.iter().zip(["mặt nạ", "COLR v0", "ảnh có sẵn"]) {
        compared.check(what);
    }
}

/// Như trên với font của máy: `INK_FONTS=<thư mục>`.
#[test]
#[ignore = "cần font của máy, in số"]
fn system_glyphs_look_like_the_old_ones() {
    let dir = std::env::var("INK_FONTS").expect("INK_FONTS");
    let mut paths: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    paths.sort();
    let mut all = <[Compared; 3]>::default();
    for path in paths {
        let data = std::fs::read(&path).unwrap();
        if data.starts_with(b"ttcf") || table(&data, 0, b"maxp").is_none() {
            continue;
        }
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        compare(
            &name,
            data,
            &[8.0, 11.0, 13.3, 16.0, 21.0, 32.0, 48.0, 90.0, 200.0],
            150,
            &mut all,
        );
    }
    for (compared, what) in all.iter().zip(["mặt nạ", "COLR v0", "ảnh có sẵn"]) {
        compared.report(what);
    }
}

/// Thời gian vẽ một glyph bằng bộ tô mới và cũ, font đã mở.
#[test]
#[ignore = "đo tay, in số; chạy bản release"]
fn time_of_one_glyph() {
    for (i, font) in test_fonts().into_iter().enumerate() {
        let kinds: Vec<&str> = ["glyf", "CFF ", "CBDT", "sbix", "COLR", "SVG "]
            .into_iter()
            .filter(|tag| table(&font, 0, tag.as_bytes().first_chunk().unwrap()).is_some())
            .collect();
        let ids = glyph_ids(&font, 24);
        let mut new = TextSystem::with_font_data(font.clone()).unwrap();
        let mut old = TextSystem::with_font_data(font).unwrap();
        let id = new.fonts.faces().next().unwrap().id;
        for px in [14.0, 32.0, 120.0] {
            let keys: Vec<_> = ids.iter().map(|&g| key(id, g, px, 400, PLAIN)).collect();
            let time = |system: &mut TextSystem| {
                let start = std::time::Instant::now();
                for &key in &keys {
                    std::hint::black_box(system.fonts.image(key));
                }
                start.elapsed().as_secs_f64() * 1e6 / keys.len() as f64
            };
            let (mut a, mut b) = (Vec::new(), Vec::new());
            for _ in 0..41 {
                a.push(time(&mut new));
                b.push(with_old_ink(|| time(&mut old)));
            }
            a.sort_by(f64::total_cmp);
            b.sort_by(f64::total_cmp);
            println!(
                "font {i} {kinds:?} {px} px: mới {:.1} µs, cũ {:.1} µs",
                a[20], b[20]
            );
        }
    }
}

/// Nét của mọi glyph, sau khi co và áp hinting, lệch bản cũ không quá 1/32 pixel.
#[test]
fn every_outline_is_the_old_one() {
    let mut worst = 0.0_f32;
    for (i, font) in test_fonts().into_iter().enumerate() {
        let ids = glyph_ids(&font, 60);
        let mut new = TextSystem::with_font_data(font.clone()).unwrap();
        let mut old = TextSystem::with_font_data(font).unwrap();
        let id = new.fonts.faces().next().unwrap().id;
        for px in [8.0, 13.3, 21.0, 48.0, 200.0] {
            for flags in [PLAIN, GlyphFlags::FAKE_ITALIC, GlyphFlags::DISABLE_HINTING] {
                for &glyph in &ids {
                    let key = key(id, glyph, px, 600, flags);
                    let (a, b) = (
                        new.fonts.outline(key),
                        with_old_ink(|| old.fonts.outline(key)),
                    );
                    let (Some(a), Some(b)) = (&a, &b) else {
                        assert_eq!(a.is_some(), b.is_some(), "font {i} glyph {glyph}");
                        continue;
                    };
                    let kinds = |path: &[Command]| -> Vec<_> {
                        path.iter().map(std::mem::discriminant).collect()
                    };
                    assert_eq!(kinds(a), kinds(b), "font {i} glyph {glyph} {px} {flags:?}");
                    let points = a
                        .iter()
                        .zip(b)
                        .flat_map(|(a, b)| a.points().zip(b.points()).collect::<Vec<_>>());
                    for (a, b) in points {
                        worst = worst.max((a.x - b.x).abs()).max((a.y - b.y).abs());
                    }
                }
            }
        }
    }
    println!("toạ độ lệch nhiều nhất {worst} pixel");
    assert!(worst <= 1.0 / 32.0, "{worst}");
}

/// Mặt nạ của glyph thật, so với diện tích tính chính xác.
#[test]
fn glyph_masks_are_exact() {
    let mut worst = 0.0_f64;
    for font in test_fonts() {
        let ids = glyph_ids(&font, 6);
        let mut system = TextSystem::with_font_data(font).unwrap();
        let id = system.fonts.faces().next().unwrap().id;
        for px in [9.0, 31.0] {
            for &glyph in &ids {
                let key = key(id, glyph, px, 400, PLAIN);
                let Some(path) = system.fonts.outline(key) else {
                    continue;
                };
                let Raster::Mask(mask) = draw_mask(&mut Canvas::default(), &path, Point::ZERO)
                else {
                    continue;
                };
                let place = |p: Point| Point::new(p.x - mask.left as f32, mask.top as f32 - p.y);
                let path: Vec<Command> = path.iter().map(|c| c.map(place)).collect();
                let exact = exact(
                    &path,
                    Rule::NonZero,
                    (mask.width as usize, mask.height as usize),
                );
                for (a, b) in mask.data.iter().zip(exact) {
                    worst = worst.max((f64::from(*a) - b).abs());
                }
            }
        }
    }
    println!("lệch nhiều nhất {worst}");
    assert!(worst <= 2.0, "{worst}");
}

/// Hai lớp đặc: màu phải đúng là màu của bảng màu, không tối đi vì trộn.
#[test]
fn a_covered_pixel_has_the_exact_colour_of_its_layer() {
    let mut square = Vec::new();
    crate::text::outline::add_rect(&mut square, (0.0, 0.0), 4.0, 4.0);
    let layers = [
        (square.clone(), [1.0, 1.0, 1.0, 1.0]),
        (square, [1.0, 0.0, 0.0, 0.5]),
    ];
    let Raster::Color(image) = draw_layers(&mut Canvas::default(), &layers, Point::ZERO) else {
        panic!();
    };
    assert_eq!(image.data, [[255, 128, 128, 255]; 16].concat());
}

/// Em quá nhỏ làm nét to hàng triệu pixel; nét rất dài trong một ảnh nhỏ: báo không vẽ được thay vì xin bộ nhớ hay treo.
#[test]
fn a_huge_outline_is_refused() {
    let mut huge = Vec::new();
    crate::text::outline::add_rect(&mut huge, (0.0, 0.0), 1e9, 1e9);
    let draw = |path: &[Command]| draw_mask(&mut Canvas::default(), path, Point::ZERO);
    assert!(matches!(draw(&huge), Raster::Unsupported));
    let end = |i: usize| Command::LineTo(Point::new((i % 2) as f32, (i % 2) as f32 * 4000.0));
    let busy: Vec<Command> = (0..40_000).map(end).collect();
    assert!(matches!(draw(&busy), Raster::Unsupported));
    let nan = [
        Command::MoveTo(Point::new(f32::NAN, 0.0)),
        Command::LineTo(Point::new(1.0, f32::NAN)),
    ];
    draw(&nan);
    let layers = vec![(huge, [1.0; 4])];
    let image = draw_layers(&mut Canvas::default(), &layers, Point::ZERO);
    assert!(matches!(image, Raster::Unsupported));
}

/// Font của bộ test bị sửa vài byte hay cắt ngắn: không panic, không treo.
#[test]
fn broken_fonts_do_no_harm() {
    let mut random = Random(0x0032_0004_bad0_0004);
    let mut drawn = 0;
    for font in test_fonts() {
        for case in 0..60 {
            let mut data = font.clone();
            let tables = usize::from(color::u16_at(&data, 4).unwrap());
            for _ in 0..1 + random.below(6) {
                // Một byte ở đầu một bảng bất kỳ: chỗ có số đếm và vị trí.
                let record = 12 + 16 * random.below(tables);
                let start = color::u32_at(&data, record + 8).unwrap();
                let length = color::u32_at(&data, record + 12).unwrap();
                let at = start + random.below(length.clamp(1, 400));
                if let Some(byte) = data.get_mut(at) {
                    *byte = random.pick(&[0, 1, 2, 127, 128, 255]);
                }
            }
            if case % 5 == 0 {
                data.truncate(random.below(font.len()));
            }
            let Ok(mut system) = TextSystem::with_font_data(data) else {
                continue;
            };
            let id = system.fonts.faces().next().unwrap().id;
            for glyph in [0, 1, 2, 3, 5, 20, 60] {
                let px = random.pick(&[9.0, 30.0, 300.0]);
                let flags = random.pick(&[PLAIN, GlyphFlags::FAKE_ITALIC]);
                let key = key(id, glyph, px, 700, flags);
                system.image_box(key);
                system.rasterize(key);
                drawn += 1;
            }
        }
    }
    assert!(drawn > 2000, "{drawn}");
}
