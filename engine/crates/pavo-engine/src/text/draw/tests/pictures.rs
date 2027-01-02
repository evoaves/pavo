//! Ảnh so bộ tô cũ và mới để người đọc xem: `INK_OUT=<thư mục>`, thêm `INK_FONTS=<thư mục có font của máy>` nếu muốn.

use std::path::Path;

use crate::text::old_ink::with_old_ink;
use crate::text::svg::tests::font as svg_font;
use crate::text::{FontStyle, FontWeight, Raster, TextStyle, TextSystem};

/// Ảnh RGB nền trắng, chữ đen.
struct Page {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

impl Page {
    fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![255; width * height * 3],
        }
    }

    /// Trộn một pixel RGBA đã nhân alpha.
    fn blend(&mut self, x: i32, y: i32, color: [u8; 4]) {
        let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else {
            return;
        };
        if x < self.width && y < self.height {
            let pixel = &mut self.data[(y * self.width + x) * 3..][..3];
            for (below, over) in pixel.iter_mut().zip(color) {
                let kept = u16::from(*below) * u16::from(255 - color[3]) / 255;
                *below = (kept + u16::from(over)).min(255) as u8;
            }
        }
    }

    fn text(&mut self, system: &mut TextSystem, text: &str, style: &TextStyle, top: i32) {
        for glyph in system.layout(text, style, 1.0).iter() {
            let (image, mask) = match system.rasterize(glyph.key) {
                Raster::Mask(image) => (image, true),
                Raster::Color(image) => (image, false),
                _ => continue,
            };
            let width = image.width as usize;
            for i in 0..width * image.height as usize {
                let x = glyph.x + image.left + (i % width) as i32;
                let y = top + glyph.y - image.top + (i / width) as i32;
                let color = if mask {
                    [0, 0, 0, image.data[i]]
                } else {
                    *image.data.as_chunks().0.get(i).unwrap()
                };
                self.blend(x, y, color);
            }
        }
    }

    fn copy(&mut self, from: &Self, left: usize) {
        for y in 0..from.height {
            let row = &from.data[y * from.width * 3..][..from.width * 3];
            self.data[(y * self.width + left) * 3..][..row.len()].copy_from_slice(row);
        }
    }

    fn write(&self, path: &Path) {
        let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        let mut encoder = png::Encoder::new(file, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&self.data).unwrap();
    }
}

/// Ba cột: cũ, mới, và phần lệch phóng lên tám lần. Mỗi hàng một cỡ chữ.
fn compare(dir: &Path, name: &str, font: Vec<u8>, text: &str, style: &TextStyle, sizes: &[f32]) {
    const COLUMN: usize = 620;
    let rows = sizes.iter().map(|size| (size * 1.6).ceil() as usize);
    let height = rows.clone().sum::<usize>() + 8 + (sizes[sizes.len() - 1] * 0.4) as usize;
    let pages = [true, false].map(|old| {
        let mut system = TextSystem::with_font_data(font.clone()).unwrap();
        let mut page = Page::new(COLUMN, height);
        let mut top = 4;
        for (size, row) in sizes.iter().zip(rows.clone()) {
            let style = TextStyle {
                size: *size,
                ..*style
            };
            let mut draw = || page.text(&mut system, text, &style, top);
            if old {
                with_old_ink(draw)
            } else {
                draw()
            }
            top += row as i32;
        }
        page
    });
    let [old, new] = &pages;
    let mut apart = Page::new(COLUMN, height);
    let (mut worst, mut changed) = (0, 0);
    for ((out, a), b) in apart.data.iter_mut().zip(&old.data).zip(&new.data) {
        let off = a.abs_diff(*b);
        worst = worst.max(off);
        changed += usize::from(off > 8);
        *out = 255 - off.saturating_mul(8);
    }
    assert!(new.data.iter().any(|v| *v < 128), "{name}: không có chữ");
    println!("{name}: lệch nhất {worst}, {changed} kênh quá 8");
    let mut page = Page::new(COLUMN * 3, height);
    for (i, part) in [old, new, &apart].into_iter().enumerate() {
        page.copy(part, i * COLUMN);
    }
    page.write(&dir.join(format!("{name}.png")));
}

#[test]
#[ignore = "ghi ảnh ra đĩa"]
fn write_comparison_pictures() {
    let dir = std::env::var("INK_OUT").expect("INK_OUT");
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).unwrap();
    let bundled = |name: &str| {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fonts");
        std::fs::read(format!("{root}/{name}.ttf")).unwrap()
    };
    let plain = TextStyle::new(16.0);
    let bold = plain.with_weight(FontWeight::BOLD);
    let italic = plain.with_style(FontStyle::Italic);
    let sizes = [9.0, 11.0, 13.0, 16.0, 20.0, 28.0, 44.0, 72.0];
    let viet = "Việt Nam: Ặ Ữ Ế ọ ỹ, 0123 &@%";
    let letters = "Hamburgefonstiv 0123";
    let arabic = "السلام عليكم";
    let hebrew = "שלום עולם";
    for (name, font, text, style) in [
        ("viet", "BeVietnamPro-Regular", viet, &plain),
        ("viet-nghieng-gia", "BeVietnamPro-Regular", viet, &italic),
        ("bien-thien-400", "PavoTestVariable", "AB", &plain),
        ("bien-thien-700", "PavoTestVariable", "AB", &bold),
        ("a-rap", "PavoTestArabic", arabic, &plain),
        ("a-rap-nghieng-gia", "PavoTestArabic", arabic, &italic),
        ("do-thai", "PavoTestHebrew", hebrew, &plain),
        ("han", "PavoTestCjk", "中文你好世界", &plain),
        ("emoji", "PavoTestEmoji", "😀👍\u{1F1FB}\u{1F1F3}", &plain),
        ("colr-v0", "PavoTestColrV0", "\u{E000}", &plain),
    ] {
        compare(dir, name, bundled(font), text, style, &sizes);
    }
    let drawing = r##"<svg xmlns="http://www.w3.org/2000/svg" id="glyph1" viewBox="0 0 100 100">
<g fill="none" stroke="#1060c0" stroke-width="7">
<path d="M10 40 L30 10 L50 40 L40 14" stroke-linejoin="miter"/>
<path d="M60 40 C60 5 90 5 90 40" stroke="#c03010" stroke-linecap="round"/>
<path d="M10 90 L25 60 L40 90" stroke="#208040" stroke-linejoin="round" stroke-linecap="round"/>
<circle cx="72" cy="72" r="16" stroke="#802080" stroke-width="5"/></g></svg>"##;
    let svg = svg_font(drawing.as_bytes());
    compare(
        dir,
        "svg-net",
        svg,
        "\u{E000}\u{E000}\u{E000}",
        &plain,
        &[16.0, 28.0, 44.0, 72.0, 130.0],
    );
    // Font của máy có kiểu đậm và nghiêng thật.
    if let Ok(fonts) = std::env::var("INK_FONTS") {
        let mut paths: Vec<_> = std::fs::read_dir(fonts)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        paths.sort();
        for path in paths {
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let mut text = letters.to_owned();
            text.push_str(" Việt Ặ");
            compare(
                dir,
                &name,
                std::fs::read(&path).unwrap(),
                &text,
                &plain,
                &sizes,
            );
        }
    }
}
