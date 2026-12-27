//! Dừng phóng đúng lúc atlas glyph đầy ở cửa sổ (offscreen vẽ lại ngay trong một lời gọi nên không thấy khung này): chữ vẫn
//! hiện bằng ảnh cỡ cũ kéo giãn, khung sau mới nét.

use super::*;
use crate::display_list::TextPrimitive;
use crate::geometry::Zoom;
use crate::text::TextStyle;

/// Dừng phóng với tập glyph không vừa atlas ở cỡ nét: không glyph nào biến mất ở bất kỳ khung nào, không chỉ khung đầu.
#[test]
fn glyphs_too_large_for_the_atlas_together_never_disappear() {
    let _gpu = test_gpu();
    let Some(gpu) = software_device() else {
        return;
    };
    let font = include_bytes!("../../../tests/fonts/PavoTestColrV1Paint.ttf");
    let mut text = TextSystem::with_font_data(font.to_vec()).expect("font thử");
    let scene = |zoom: Zoom| {
        let mut list = DisplayList::new();
        for (i, emoji) in ('\u{E000}'..='\u{E007}').enumerate() {
            let origin = Point::new(80.0 * i as f32, 0.0);
            let style = TextStyle::new(64.0);
            list.push_text(
                TextPrimitive::new(origin, emoji.to_string(), Color::WHITE, style).with_zoom(zoom),
            );
        }
        list
    };
    let mut window = Side::new(&gpu, false, KINDS[0], FORMATS[0]);
    let sharp = Zoom::new(1.0).with_detail(8.0);
    for (frame, zoom) in [Zoom::ONE, sharp, sharp, sharp, sharp, sharp]
        .into_iter()
        .enumerate()
    {
        let shot = Shot {
            list: &scene(zoom),
            size: (640, 100),
            scale: 1.0,
            clear: Color::BLACK,
        };
        let shown = window.frame(Turn::Draw, shot, Some(&mut text));
        assert_eq!(shown.error, None);
        let image = shown.image.expect("ảnh");
        for i in 0..8 {
            let cell = (0..100).flat_map(|y| (0..80).map(move |x| 4 * (640 * y + 80 * i + x)));
            let drawn = cell.filter(|at| image[*at..at + 3] != [0; 3]).count();
            assert!(drawn > 100, "khung {frame}: mất glyph {i} ({drawn} pixel)");
        }
    }
}

#[test]
fn a_full_atlas_shows_the_old_glyphs_stretched_until_the_next_frame() {
    let _gpu = test_gpu();
    let Some(gpu) = software_device() else {
        return;
    };
    let mut text =
        TextSystem::with_font_data(crate::gpu::damage_tests::FONT.to_vec()).expect("font thử");
    let scene = |zoom: Zoom| {
        let mut list = DisplayList::new();
        let origin = Point::new(6.0, 4.0);
        list.push_text(
            TextPrimitive::new(origin, "Việt", Color::WHITE, TextStyle::new(20.0)).with_zoom(zoom),
        );
        list
    };
    let side = |retained| Side::new(&gpu, retained, KINDS[0], FORMATS[0]);
    let (mut window, mut fresh) = (side(false), side(false));
    let mut show = |side: &mut Side, zoom: Zoom| {
        let shot = Shot {
            list: &scene(zoom),
            size: (200, 120),
            scale: 1.0,
            clear: Color::BLACK,
        };
        let shown = side.frame(Turn::Draw, shot, Some(&mut text));
        assert_eq!(shown.error, None);
        shown.image.expect("ảnh")
    };
    let sharp = show(&mut fresh, Zoom::new(3.0));
    let stretched = show(&mut fresh, Zoom::new(3.0).with_detail(1.0));
    assert!(sharp != stretched, "tiền đề: hai bản khác nhau");
    show(&mut window, Zoom::ONE);
    window.gpu.fill_glyph_atlas();
    let full = show(&mut window, Zoom::new(3.0));
    // Ảnh nằm ở ô khác của atlas nên phép lấy mẫu làm tròn khác nhau: lệch vài mã, không phải thiếu nét.
    let off = full.iter().zip(&stretched).map(|(a, b)| a.abs_diff(*b));
    let worst = off.max().expect("ảnh có byte");
    assert!(
        worst <= 2,
        "atlas đầy: phải thấy bản cũ kéo giãn, lệch {worst}"
    );
    assert!(show(&mut window, Zoom::new(3.0)) == sharp, "khung sau nét");
}
