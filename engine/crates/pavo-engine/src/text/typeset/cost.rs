//! Đo giá của phần chữ: quét font của máy, những gì cửa sổ đầu tiên cần, và thời gian dàn.
//!
//! Không phải test hồi quy: `#[ignore]`, chạy tay, mỗi bên trong một tiến trình riêng vì có đo bộ nhớ:
//! `TEXT_SIDE=old cargo test -p pavo-engine --release --lib text::typeset::cost -- --ignored --nocapture`, rồi `TEXT_SIDE=new`.
//! `old` là bộ dàn `cosmic-text`, lấy font từ cùng kho.
//!
//! `TEXT_FONTS=<thư mục>`: ghi vào đó một bộ font lớn giả lập, cho máy có ít font; rồi trỏ `FONTCONFIG_FILE` tới `fonts.conf`
//! trong thư mục ấy khi đo.

use std::fs;
use std::time::Instant;

use crate::text::face::Family;
use crate::text::fonts::{Fonts, LOCALE};
use crate::text::store::tests::utf16;
use crate::text::{FontWeight, TextStyle, TextSystem};

const LATIN: &str = "Open file, Save, Cancel. Chữ Việt có dấu.";
const HAN: &str = "打开文件，保存，取消。";
const EMOJI: &str = "😀👍🏽🇻🇳";

/// Bộ nhớ của tiến trình (KiB): phần riêng, và phần ánh xạ từ tệp. 0 ngoài Linux.
fn memory() -> [i64; 2] {
    let status = fs::read_to_string("/proc/self/status").unwrap_or_default();
    ["RssAnon:", "RssFile:"].map(|name| {
        let line = status.lines().find_map(|line| line.strip_prefix(name));
        let number = line.and_then(|line| line.split_whitespace().next());
        number.and_then(|number| number.parse().ok()).unwrap_or(0)
    })
}

/// Dàn và tô `text`.
fn draw(system: &mut TextSystem, text: &str) {
    for glyph in system.layout(text, &TextStyle::new(14.0), 1.5).iter() {
        system.rasterize(glyph.key);
    }
}

fn is_new() -> bool {
    !std::env::var("TEXT_SIDE").is_ok_and(|side| side == "old")
}

/// Font `font` với bảng `tag` dài thêm cho tệp nặng `size` byte: như font thật, phần nặng nằm trong bảng nét hay bảng ảnh.
fn grown(mut font: Vec<u8>, tag: &[u8; 4], size: usize) -> Vec<u8> {
    let number = |font: &[u8], at: usize| {
        let bytes = font[at..at + 4].try_into().unwrap();
        u32::from_be_bytes(bytes) as usize
    };
    let tables = usize::from(u16::from_be_bytes([font[4], font[5]]));
    let records = (0..tables).map(|i| 12 + 16 * i);
    let record = { records }.find(|at| font[*at..].starts_with(tag)).unwrap();
    let old = number(&font, record + 8);
    let old = old..old + number(&font, record + 12);
    font.resize(font.len().next_multiple_of(4), 0);
    let start = font.len();
    font.extend_from_within(old);
    font.resize(size, 0xA5);
    for (at, value) in [(8, start), (12, size - start)] {
        let value = u32::try_from(value).unwrap().to_be_bytes();
        font[record + at..][..4].copy_from_slice(&value);
    }
    font
}

/// 600 họ font chữ Latin, và font chữ Latin, chữ Hán, emoji của bộ test được nối dài tới cỡ của font thật. `TEXT_HAN=plain`:
/// font chữ Hán không có chương trình hinting, như các font phát hành không kèm hinting.
#[test]
#[ignore = "ghi bộ font để đo"]
fn write_many_fonts() {
    let Ok(dir) = std::env::var("TEXT_FONTS") else {
        return;
    };
    let latin = include_bytes!("../../../tests/fonts/BeVietnamPro-Regular.ttf");
    let han = include_bytes!("../../../tests/fonts/PavoTestCjk.ttf");
    let emoji = include_bytes!("../../../tests/fonts/PavoTestEmoji.ttf");
    fs::create_dir_all(&dir).unwrap();
    for (name, font, tag, mib) in [
        ("latin", &latin[..], b"glyf", 1),
        ("han", han, b"glyf", 20),
        ("emoji", emoji, b"CBDT", 13),
    ] {
        let mut font = grown(font.to_vec(), tag, mib << 20);
        if name == "han" && std::env::var("TEXT_HAN").is_ok_and(|han| han == "plain") {
            let tables = usize::from(u16::from_be_bytes([font[4], font[5]]));
            for record in font[12..12 + 16 * tables].chunks_mut(16) {
                if [b"prep", b"fpgm"]
                    .iter()
                    .any(|tag| record.starts_with(*tag))
                {
                    // Tên mới vẫn đúng chỗ trong thứ tự của thư mục bảng.
                    record[3] += 1;
                }
            }
        }
        fs::write(format!("{dir}/{name}.ttf"), font).unwrap();
    }
    let old = utf16("Be Vietnam Pro");
    for i in 0..600 {
        // Tên mới dài đúng bằng tên cũ, nên không phải sửa bảng nào.
        let new = utf16(&format!("Filler Font{i:03}"));
        let mut font = latin.to_vec();
        for at in 0..font.len() - old.len() {
            if font[at..].starts_with(&old) {
                font[at..at + old.len()].copy_from_slice(&new);
            }
        }
        fs::write(format!("{dir}/filler-{i:03}.ttf"), font).unwrap();
    }
    let config = format!("<fontconfig><dir>{dir}</dir></fontconfig>");
    fs::write(format!("{dir}/fonts.conf"), config).unwrap();
}

#[test]
#[ignore = "đo tay, in số"]
fn first_window_cost() {
    let new = is_new();
    let start = memory();
    let report = |what: &str, ms: f64| {
        let [anon, file] = memory();
        println!(
            "| {} | {what} | {ms:.2} ms | {} KiB | {} KiB |",
            if new { "new" } else { "old" },
            anon - start[0],
            file - start[1]
        );
    };
    let ms = |from: Instant| from.elapsed().as_secs_f64() * 1e3;
    let t = Instant::now();
    let mut fonts = Fonts::of_system();
    report("scan", ms(t));
    println!("faces: {}", fonts.faces().count());
    fonts.set_generic(Family::SansSerif, "Be Vietnam Pro".into());
    if !new {
        fonts.use_legacy(LOCALE);
    }
    let mut system = TextSystem::from_fonts(fonts);
    for (what, text) in [("Latin", LATIN), ("Han", HAN), ("emoji", EMOJI)] {
        let t = Instant::now();
        draw(&mut system, text);
        report(what, ms(t));
        println!("held: {} KiB", system.fonts.store.held_bytes() / 1024);
    }
}

/// Thời gian dàn một đoạn chưa có trong bộ nhớ đệm, µs: trung vị của nhiều lượt.
#[test]
#[ignore = "đo tay, in số"]
fn layout_cost() {
    let mut fonts = Fonts::empty();
    for font in [
        &include_bytes!("../../../tests/fonts/BeVietnamPro-Regular.ttf")[..],
        include_bytes!("../../../tests/fonts/PavoTestCjk.ttf"),
        include_bytes!("../../../tests/fonts/PavoTestArabic.ttf"),
        include_bytes!("../../../tests/fonts/PavoTestEmoji.ttf"),
    ] {
        fonts.load_data(font.to_vec());
    }
    fonts.set_generic(Family::SansSerif, "Be Vietnam Pro".into());
    if !is_new() {
        fonts.use_legacy(LOCALE);
    }
    let mut system = TextSystem::from_fonts(fonts);
    let plain = TextStyle::new(14.0).with_max_width(300.0);
    let bold = plain.with_weight(FontWeight::BOLD);
    let vietnamese = "Chữ Việt có dấu: những người bạn ở Huế đã kể chuyện xưa. ".repeat(8);
    let arabic = "السَّلامُ عليكم ورحمة الله وبركاته ".repeat(8);
    let mixed = "abc 打开文件 😀 عليكم việt ".repeat(8);
    for (name, text, style) in [
        ("button", "Lưu tệp", &plain),
        ("Vietnamese", &*vietnamese, &plain),
        ("Arabic", &arabic, &plain),
        ("mixed", &mixed, &plain),
        ("mixed, bold", &mixed, &bold),
    ] {
        let mut times: Vec<f64> = (0..400)
            .map(|_| {
                let t = Instant::now();
                std::hint::black_box(system.shape_spans(text, style, &[], 1.25));
                t.elapsed().as_secs_f64() * 1e6
            })
            .collect();
        times.sort_by(f64::total_cmp);
        let bytes = system.shape(text, style, 1.25).unwrap().heap_bytes();
        let side = if is_new() { "new" } else { "old" };
        println!("| {side} | {name} | {:.1} µs | {bytes} B |", times[200]);
    }
}
