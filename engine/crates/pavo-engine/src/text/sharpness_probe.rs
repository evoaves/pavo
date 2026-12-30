//! Tách các nguyên nhân làm chữ mềm ở tỉ lệ 100 %: trộn tuyến tính, phần lẻ của vị trí ngang, hinting. Mỗi lần chỉ đổi một
//! thứ, bằng công tắc chỉ có trong test.
//!
//! In bảng số, và ảnh nếu có `TEXT_PROBE_DIR`:
//! `TEXT_PROBE_DIR=<thư mục> cargo test -p pavo-engine --lib text::sharpness_probe -- --ignored --nocapture`.

use std::cell::Cell;

use cosmic_text::{CacheKeyFlags, LayoutGlyph, PhysicalGlyph, SubpixelBin};

use super::*;
use crate::display_list::{DisplayList, TextPrimitive};
use crate::geometry::{Color, Point, Size};
use crate::offscreen::{Image, OffscreenConfig, OffscreenRenderer};

const LATIN: &[u8] = include_bytes!("../../tests/fonts/BeVietnamPro-Regular.ttf");

#[derive(Clone, Copy, PartialEq)]
enum Change {
    None,
    /// Bút ngang làm tròn về pixel nguyên; bố cục giữ nguyên.
    WholePixel,
    NoHinting,
}

thread_local! {
    static CHANGE: Cell<Change> = const { Cell::new(Change::None) };
}

/// Gọi ở `TextLayout::place_glyphs`: glyph như bộ vẽ sẽ nhận, sau khi đổi theo công tắc của luồng này.
pub(super) fn adjust(glyph: &LayoutGlyph, mut physical: PhysicalGlyph) -> PhysicalGlyph {
    match CHANGE.get() {
        Change::None => {}
        Change::WholePixel => {
            physical.x = (glyph.x + glyph.font_size * glyph.x_offset).round() as i32;
            physical.cache_key.x_bin = SubpixelBin::Zero;
        }
        Change::NoHinting => physical.cache_key.flags |= CacheKeyFlags::DISABLE_HINTING,
    }
    physical
}

fn draw(
    renderer: &mut OffscreenRenderer,
    (ink, paper): (Color, Color),
    contrast: TextContrast,
    change: Change,
) -> Image {
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    let config = FontConfig::default().with_contrast(contrast);
    system.set_font_config(config).unwrap();
    let mut list = DisplayList::new();
    let mut y = 8.0;
    for size in [12.0, 14.0, 16.0, 20.0] {
        for text in ["The quick brown fox, illicit 0123", "Tiếng Việt: Ặ ữ Đ đ"] {
            let at = Point::new(8.0, y);
            list.push_text(TextPrimitive::new(at, text, ink, TextStyle::new(size)));
            y += size * 1.5;
        }
    }
    CHANGE.set(change);
    let image = renderer.render(
        &list,
        Size::new(340.0, 204.0),
        1.0,
        paper,
        Some(&mut system),
    );
    CHANGE.set(Change::None);
    image.unwrap()
}

/// Bút dọc luôn ở pixel nguyên, nên đường cơ sở không làm chữ mềm; bút ngang thì có phần lẻ.
#[test]
fn pens_are_fractional_only_across() {
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    let style = TextStyle::new(13.3).with_max_width(60.0);
    for scale in [1.0, 1.25, 1.5] {
        let glyphs = system.layout_spans("Tiếng Việt: Ặ ữ, the quick fox", &style, &[], scale);
        assert!(glyphs.iter().all(|g| g.key.y_bin == SubpixelBin::Zero));
        assert!(glyphs.iter().any(|g| g.key.x_bin != SubpixelBin::Zero));
    }
}

/// Ba số của chữ đen trên trắng hay trắng trên tối, tính bằng tương phản nhìn thấy (sRGB, 0..=1) của từng pixel: tổng (độ đậm),
/// phần pixel có mực đạt trên 0,9 (lõi nét đặc), và tổng chênh lệch ngang chia cho tổng (mép dọc càng gọn càng lớn).
fn sharpness(image: &Image) -> [f32; 3] {
    let red: Vec<f32> = (image.rgba.iter().step_by(4).map(|v| f32::from(*v))).collect();
    let paper = red[0];
    let ink = if paper > 128.0 { 0.0 } else { 255.0 };
    let seen: Vec<f32> = (red.iter().map(|v| (v - paper).abs() / (ink - paper).abs())).collect();
    let total: f32 = seen.iter().sum();
    let inked = seen.iter().filter(|c| **c > 0.02).count() as f32;
    let solid = seen.iter().filter(|c| **c > 0.9).count() as f32;
    let rows = seen.chunks_exact(image.width as usize);
    let steps: f32 = rows
        .flat_map(|row| row.windows(2).map(|w| (w[0] - w[1]).abs()))
        .sum();
    [total, solid / inked, steps / total]
}

#[test]
#[ignore = "đo tay, in bảng; TEXT_PROBE_DIR để có thêm ảnh"]
fn compare_the_causes() {
    let _watchdog = crate::gpu::test_watchdog();
    let dir = std::env::var_os("TEXT_PROBE_DIR").map(std::path::PathBuf::from);
    let config = OffscreenConfig::new().with_prefer_software(true);
    let mut renderer = OffscreenRenderer::new(config).unwrap();
    let dark = Color::rgb(0.12, 0.12, 0.12);
    println!("| nền | cách vẽ | độ đậm | lõi đặc | mép dọc |\n|---|---|---:|---:|---:|");
    for (paper, colors) in [
        ("light", (Color::BLACK, Color::WHITE)),
        ("dark", (Color::WHITE, dark)),
    ] {
        for (name, contrast, change) in [
            ("linear", TextContrast::Linear, Change::None),
            ("enhanced", TextContrast::Enhanced, Change::None),
            (
                "enhanced-whole-pixel",
                TextContrast::Enhanced,
                Change::WholePixel,
            ),
            (
                "enhanced-no-hinting",
                TextContrast::Enhanced,
                Change::NoHinting,
            ),
        ] {
            let image = draw(&mut renderer, colors, contrast, change);
            let [total, solid, steps] = sharpness(&image);
            println!("| {paper} | {name} | {total:.0} | {solid:.3} | {steps:.3} |");
            if let Some(dir) = &dir {
                std::fs::create_dir_all(dir).unwrap();
                image
                    .write_png(dir.join(format!("{paper}-{name}.png")))
                    .unwrap();
            }
        }
    }
}
