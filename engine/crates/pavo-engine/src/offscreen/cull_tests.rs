//! Hình và chữ nằm hẳn ngoài vùng cắt: không ghi instance, không chiếm ngân sách hay trần stop của phần nhìn thấy, và ảnh
//! không đổi một pixel nào ở mép.

use super::*;
use crate::display_list::layer::LayerPrimitive;
use crate::display_list::{ClipGroup, ClipShape, RectPrimitive, TextPrimitive};
use crate::geometry::{Point, Rect, Zoom};
use crate::gpu::layer_hooks;
use crate::graphics::gradient::{GradientStop, LinearGradient, Paint, Spread};
use crate::resource::{BYTES_PER_QUAD, ResourceBudget};
use crate::text::{FontStyle, Span, TextAlign, TextStyle, hidden_hooks::drawing_hidden};

const LATIN: &[u8] = include_bytes!("../../tests/fonts/BeVietnamPro-Regular.ttf");
const SIDE: f32 = 32.0;
const SIZE: Size = Size::new(SIDE, SIDE);
const INK: Color = Color::rgb(0.9, 0.2, 0.1);
const QUAD: u64 = BYTES_PER_QUAD as u64;
/// Trần stop của một khung (`gpu/paint.rs`).
const FRAME_STOPS: usize = 65_536;

fn renderer() -> Option<OffscreenRenderer> {
    let config = OffscreenConfig::new()
        .with_prefer_software(true)
        .with_profile_level(ProfileLevel::Counters);
    match OffscreenRenderer::new(config) {
        Ok(renderer) => Some(renderer),
        Err(e @ Error::NoAdapter(_)) if std::env::var_os("PAVO_REQUIRE_GPU").is_none() => {
            eprintln!("SKIPPED: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

fn square(x: f32, y: f32) -> RectPrimitive {
    RectPrimitive::new(Rect::new(Point::new(x, y), Size::new(8.0, 8.0)), INK)
}

fn gradient(seed: usize, stops: usize) -> Paint {
    // Điểm cuối theo `seed`: mỗi gradient một bản ghi riêng, không dùng chung.
    let end = Point::new(60.0 + seed as f32, 0.0);
    gradient_between(Point::default(), end, stops)
}

fn gradient_between(start: Point, end: Point, stops: usize) -> Paint {
    let stops = (0..stops)
        .map(|s| {
            let f = s as f32 / (stops - 1) as f32;
            GradientStop::new(f, Color::rgb(f, 0.5, 1.0 - f))
        })
        .collect();
    Paint::Linear(LinearGradient::new(start, end, stops, Spread::Clamp).unwrap())
}

/// Tám chỗ quanh khung, cách mép ít nhất 10 px.
const AROUND: [(f32, f32); 8] = [
    (-20.0, 4.0),
    (SIDE + 10.0, 4.0),
    (4.0, -20.0),
    (4.0, SIDE + 10.0),
    (-20.0, -20.0),
    (SIDE + 10.0, SIDE + 10.0),
    (-1.0e9, 4.0),
    (4.0, 1.0e9),
];

#[test]
fn shapes_outside_the_view_write_no_instance() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut list = DisplayList::new();
    for (i, (x, y)) in AROUND.into_iter().enumerate() {
        list.push_rect(square(x, y));
        list.push_rect(square(x, y).with_paint(gradient(i, 4)));
    }
    // Trong khung nhưng ngoài nhóm clip.
    let mut inner = DisplayList::new();
    inner.push_rect(square(20.0, 20.0));
    let clip = ClipShape::Rect(Rect::new(Point::default(), Size::new(10.0, 10.0)));
    list.push_clip(ClipGroup::new(clip, inner).unwrap());
    list.push_rect(square(4.0, 4.0));
    r.render(&list, SIZE, 1.0, Color::WHITE, None).unwrap();
    let stats = r.last_frame_stats();
    assert_eq!(stats.instance_bytes, QUAD);
    assert_eq!(stats.primitives, 2 * AROUND.len() as u64 + 3);
    let d = r.resource_stats().diagnostics;
    assert_eq!(
        (d.rects_dropped, d.effects_skipped, d.over_budget),
        (0, 0, 0)
    );
}

#[test]
fn shapes_outside_the_view_take_no_budget_from_visible_ones() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    // Atlas mặt nạ 4 MiB, còn 1 MiB cho đích, đọc về và instance; phần ngoài khung cần 2,5 MiB.
    r.set_budget(ResourceBudget::new(5 << 20, 64 << 20));
    let mut list = DisplayList::new();
    for i in 0..40_000 {
        list.push_rect(square(4.0, 100.0 + i as f32 * 10.0));
    }
    list.push_rect(square(4.0, 4.0));
    let image = r.render(&list, SIZE, 1.0, Color::WHITE, None).unwrap();
    assert_ne!(image.pixel(8, 8), [255; 4]);
}

#[test]
fn gradients_outside_the_view_take_no_stops_from_visible_ones() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut list = DisplayList::new();
    for i in 0..=FRAME_STOPS / 32 {
        list.push_rect(square(4.0, 100.0).with_paint(gradient(i, 32)));
    }
    list.push_rect(square(4.0, 4.0).with_paint(gradient(1_000_000, 4)));
    r.render(&list, SIZE, 1.0, Color::WHITE, None).unwrap();
    assert_eq!(r.resource_stats().diagnostics.effects_skipped, 0);
}

/// Chữ ngoài khung không ghi quad nào; chữ vắt qua mép chỉ ghi các glyph chạm khung, và phần nhìn thấy không đổi.
#[test]
fn glyphs_outside_the_view_write_no_instance() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    let mut draw = |origins: &[(f32, f32)]| {
        let mut list = DisplayList::new();
        for &(x, y) in origins {
            let origin = Point::new(x, y);
            list.push_text(TextPrimitive::new(
                origin,
                "MMMMMMMMMM",
                Color::BLACK,
                TextStyle::new(12.0),
            ));
        }
        let image = r
            .render(&list, SIZE, 1.0, Color::WHITE, Some(&mut system))
            .unwrap();
        (image, r.last_frame_stats().instance_bytes)
    };
    let (_, outside) = draw(&[(4.0, 200.0), (4.0, -200.0), (500.0, 4.0), (-500.0, 4.0)]);
    assert_eq!(outside, 0);
    let (_, across) = draw(&[(4.0, 4.0)]);
    assert!((QUAD..10 * QUAD).contains(&across), "{across}");
}

/// Dòng chữ ở xa trên hay dưới khung không rasterize glyph nào và không đụng cache glyph, dù cache đang có gì.
/// Hơn 4096 glyph ẩn không làm mất chữ nhìn thấy.
#[test]
fn text_far_above_or_below_the_view_is_not_rasterized() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    let text = |y: f32, size: f32| {
        let origin = Point::new(4.0, y);
        TextPrimitive::new(origin, "ABCDEFGHIJ", Color::BLACK, TextStyle::new(size))
    };
    let mut draw = |list: &DisplayList| {
        let before = system.rasterized;
        let image = r
            .render(list, SIZE, 1.0, Color::WHITE, Some(&mut system))
            .unwrap();
        let entries = r.resource_stats().glyph_cache_entries;
        (image, system.rasterized - before, entries)
    };
    let mut visible = DisplayList::new();
    visible.push_text(text(4.0, 12.0));
    let mut list = DisplayList::new();
    for i in 0..500 {
        let y = if i % 2 == 0 { 2000.0 } else { -2000.0 };
        list.push_text(text(y, 8.0 + i as f32 / 64.0));
    }
    let (_, rasterized, entries) = draw(&list);
    assert_eq!((rasterized, entries), (0, 0));
    list.push_text(text(4.0, 12.0));
    let (with_hidden, first, entries) = draw(&list);
    assert!(first > 0);
    let (alone, again, same) = draw(&visible);
    assert_eq!((again, same), (0, entries));
    assert!(with_hidden.rgba == alone.rgba);
}

/// Như trên, cho chữ ở xa bên trái hay bên phải khung.
#[test]
fn text_far_left_or_right_of_the_view_is_not_rasterized() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    let mut list = DisplayList::new();
    for i in 0..500 {
        let x = if i % 2 == 0 { 2000.0 } else { -2000.0 };
        let style = TextStyle::new(8.0 + i as f32 / 64.0);
        let origin = Point::new(x, 4.0);
        list.push_text(TextPrimitive::new(
            origin,
            "ABCDEFGHIJ",
            Color::BLACK,
            style,
        ));
    }
    r.render(&list, SIZE, 1.0, Color::WHITE, Some(&mut system))
        .unwrap();
    let entries = r.resource_stats().glyph_cache_entries;
    assert_eq!((system.rasterized, entries), (0, 0));
}

/// Một dòng rất dài vắt qua khung: chỉ nạp các glyph gần khung, và phần nhìn thấy bằng phần cắt ra từ một khung rộng.
#[test]
fn a_long_line_rasterizes_only_the_glyphs_near_the_view() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let line: String = ('A'..='Z').chain('a'..='z').chain('0'..='9').collect();
    const LEFT: f32 = 200.0;
    let mut shot = |shift: f32, width: f32| {
        let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
        let mut list = DisplayList::new();
        list.push_text(TextPrimitive::new(
            Point::new(shift - LEFT, 4.0),
            line.clone(),
            Color::BLACK,
            TextStyle::new(10.0),
        ));
        let size = Size::new(width, SIDE);
        let image = r
            .render(&list, size, 1.0, Color::WHITE, Some(&mut system))
            .unwrap();
        (image, system.rasterized)
    };
    let (small, near) = shot(0.0, SIDE);
    let (large, all) = shot(LEFT, 600.0);
    assert_eq!(all, line.len() as u64);
    assert!((1..all).contains(&near), "{near}/{all}");
    let mut inked = 0;
    for y in 0..small.height {
        for x in 0..small.width {
            assert_eq!(small.pixel(x, y), large.pixel(x + LEFT as u32, y));
            inked += u32::from(small.pixel(x, y) != [255; 4]);
        }
    }
    assert!(inked > 0);
}

/// Cảnh có hình, viền, bo góc, gradient và chữ ở mọi vị trí lẻ quanh mép: phần cắt ra từ một khung lớn, nơi không gì
/// nằm ngoài, phải bằng khung nhỏ.
#[test]
fn culling_does_not_change_a_pixel_at_the_edges() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    // Lệch theo số nguyên pixel ở cả hai scale, nên vị trí con pixel không đổi.
    const SHIFT: f32 = 32.0;
    for scale in [1.0_f32, 1.5] {
        for step in 0..12 {
            // Lẻ 0,1: gốc chữ không rơi đúng nửa pixel, nơi phép làm tròn khác nhau hai phía số 0.
            let near = step as f32 * 0.5 + 0.1;
            for (x, y) in [
                (near - 11.0, 12.0),
                (SIDE + 3.0 - near, 12.0),
                (12.0, near - 11.0),
                (12.0, SIDE + 3.0 - near),
            ] {
                for kind in 0..4 {
                    let mut shot = |shift: f32, side: f32| {
                        let at = Point::new(x + shift, y + shift);
                        let mut list = DisplayList::new();
                        let shape = square(at.x, at.y);
                        match kind {
                            0 => list.push_rect(shape),
                            1 => list.push_rect(shape.rounded(3.0).bordered(1.0, Color::BLACK)),
                            2 => {
                                let end = Point::new(at.x + 8.0, at.y);
                                list.push_rect(shape.with_paint(gradient_between(at, end, 4)));
                            }
                            _ => list.push_text(TextPrimitive::new(
                                at,
                                "Mg",
                                Color::BLACK,
                                TextStyle::new(8.0),
                            )),
                        }
                        r.render(
                            &list,
                            Size::new(side, side),
                            scale,
                            Color::WHITE,
                            Some(&mut system),
                        )
                        .unwrap()
                    };
                    let small = shot(0.0, SIDE);
                    let large = shot(SHIFT, SIDE + 2.0 * SHIFT);
                    let offset = (SHIFT * scale) as u32;
                    for py in 0..small.height {
                        for px in 0..small.width {
                            let (a, b) =
                                (small.pixel(px, py), large.pixel(px + offset, py + offset));
                            let close = a.iter().zip(b).all(|(a, b)| a.abs_diff(b) <= 2);
                            assert!(close, "{scale} {x} {y} {kind} ({px},{py}): {a:?} {b:?}");
                        }
                    }
                }
            }
        }
    }
}

/// Chữ nằm hẳn ngoài khung nhưng sát mép, ở cả bốn phía: không rasterize và không vào atlas.
#[test]
fn text_just_outside_the_view_takes_no_atlas_space() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    for (x, y) in [
        (4.0, -20.0),
        (4.0, SIDE + 4.0),
        (-30.0, 4.0),
        (SIDE + 4.0, 4.0),
    ] {
        let mut list = DisplayList::new();
        let origin = Point::new(x, y);
        list.push_text(TextPrimitive::new(
            origin,
            "Mg",
            Color::BLACK,
            TextStyle::new(12.0),
        ));
        r.render(&list, SIZE, 1.0, Color::WHITE, Some(&mut system))
            .unwrap();
        let used = r.gpu.atlas_use();
        assert_eq!((system.rasterized, used), (0, (0, 0)), "{x} {y}");
    }
}

/// Glyph màu ngoài khung phải rasterize một lần mới biết cỡ, nhưng không vào atlas và không rasterize lại.
#[test]
fn a_colour_glyph_outside_the_view_takes_no_atlas_space() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(EMOJI.to_vec()).unwrap();
    let mut draw = |y: f32| {
        let mut list = DisplayList::new();
        let origin = Point::new(4.0, y);
        let style = TextStyle::new(16.0);
        list.push_text(TextPrimitive::new(origin, "\u{1F600}", Color::BLACK, style));
        let image = r
            .render(&list, SIZE, 1.0, Color::WHITE, Some(&mut system))
            .unwrap();
        let inked = image.rgba.iter().any(|v| *v != 255);
        (system.rasterized, r.gpu.atlas_use().1, inked)
    };
    assert_eq!(draw(SIDE + 12.0), (1, 0, false));
    assert_eq!(draw(SIDE + 12.0), (1, 0, false));
    assert_eq!(draw(4.0), (2, 1, true));
}

const EMOJI: &[u8] = include_bytes!("../../tests/fonts/PavoTestEmoji.ttf");

/// Số giả ngẫu nhiên trong `[0, 1)`.
struct Random(u64);

impl Random {
    fn next(&mut self) -> f32 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 40) as f32 / (1_u64 << 24) as f32
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[(self.next() * of.len() as f32) as usize]
    }
}

fn random_text(random: &mut Random) -> TextPrimitive {
    let text = random.pick(&[
        "Ag",
        "Tiếng Việt: ộ ễ ự",
        "o\u{302}\u{301}\u{323}\u{302}\u{301}\u{302}\u{301}",
        "một\nhai\n\nba bốn năm sáu",
        "ok \u{1F600} fi",
        "漢 thiếu",
        "wide wide wide wide wide wide wide wide",
    ]);
    let first = text.chars().next().unwrap().len_utf8();
    let mut style = TextStyle::new(random.pick(&[6.0, 11.0, 17.5]));
    if random.next() < 0.3 {
        style = style.with_style(FontStyle::Italic);
    }
    if random.next() < 0.3 {
        style = style.with_max_width(random.pick(&[10.0, 40.0]));
        style = style.with_align(random.pick(&[TextAlign::Center, TextAlign::Right]));
    }
    let reach = random.pick(&[24.0, 60.0, 4000.0]);
    let mut at = || (random.next() * 2.0 - 1.0) * reach + SIDE / 2.0 + 0.1;
    let origin = Point::new(at(), at());
    let primitive = TextPrimitive::new(origin, text, INK, style);
    match random.next() {
        v if v < 0.15 => primitive.with_zoom(Zoom::new(1.7)),
        v if v < 0.3 => primitive
            .with_spans(vec![Span::new(0..first).with_size(25.0)])
            .unwrap(),
        _ => primitive,
    }
}

/// Khung vẽ có bỏ chữ không thấy phải giống từng byte khung vẽ dàn và nạp tất cả, qua nhiều khung liền có `R`; damage, biên của
/// lớp và mọi bộ đếm cũng vậy.
#[test]
fn skipping_hidden_text_changes_no_pixel_damage_or_counter() {
    let _watchdog = crate::gpu::test_watchdog();
    let new = || {
        let config = OffscreenConfig::new()
            .with_prefer_software(true)
            .with_retained_target(true)
            .with_profile_level(ProfileLevel::Counters);
        let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
        system.load_font(EMOJI.to_vec()).unwrap();
        (OffscreenRenderer::new(config), system)
    };
    if renderer().is_none() {
        return;
    }
    let mut random = Random(7);
    let mut inked = 0;
    let (mut skipping, mut drawing) = (0, 0);
    for _ in 0..6 {
        let ((a, mut a_text), (b, mut b_text)) = (new(), new());
        let (mut a, mut b) = (a.unwrap(), b.unwrap());
        let mut texts: Vec<_> = (0..14).map(|_| random_text(&mut random)).collect();
        for frame in 0..12 {
            // Mỗi khung đổi một đoạn, nên damage là biên cũ và mới của phần rời.
            let changed = (random.next() * texts.len() as f32) as usize;
            texts[changed] = random_text(&mut random);
            let mut list = DisplayList::new();
            for text in &texts[..6] {
                list.push_text(text.clone());
            }
            let mut inner = DisplayList::new();
            texts[6..10].iter().for_each(|t| inner.push_text(t.clone()));
            let clip = ClipShape::Rect(Rect::new(Point::new(5.0, 5.0), Size::new(14.0, 9.0)));
            list.push_clip(ClipGroup::new(clip, inner).unwrap());
            let mut content = DisplayList::new();
            texts[10..]
                .iter()
                .for_each(|t| content.push_text(t.clone()));
            list.push_layer(LayerPrimitive::new(content).unwrap().with_opacity(0.5));
            let scale = [1.0, 1.5][frame / 6];
            let shot = |r: &mut OffscreenRenderer, system: &mut TextSystem| {
                let image = r
                    .render(&list, SIZE, scale, Color::WHITE, Some(system))
                    .unwrap();
                let s = r.last_frame_stats();
                let layers: Vec<_> = layer_hooks::records()
                    .into_iter()
                    .map(|l| (l.row, l.v, l.builds, l.target, l.quad, l.out))
                    .collect();
                let text = system.stats();
                let numbers = format!(
                    "{:?} {:?} {:?} {:?} {:?}",
                    (s.primitives, s.batches, s.passes, s.instance_bytes),
                    (
                        s.full_redraw,
                        s.damage_rects,
                        s.damage_px,
                        s.damage_px_merged
                    ),
                    (text.glyphs_missing, text.glyphs_fallback),
                    r.resource_stats().diagnostics,
                    layers,
                );
                (image.rgba, numbers)
            };
            let (rgba, numbers) = shot(&mut a, &mut a_text);
            let (want_rgba, want) = drawing_hidden(|| shot(&mut b, &mut b_text));
            assert_eq!(numbers, want, "khung {frame}");
            assert!(rgba == want_rgba, "khung {frame}");
            inked += usize::from(rgba.iter().any(|v| *v != 255));
        }
        skipping += a_text.rasterized;
        drawing += b_text.rasterized;
        assert!(a_text.stats().shapes < b_text.stats().shapes);
        assert!(a.gpu.atlas_use().0 <= b.gpu.atlas_use().0);
    }
    assert!(inked > 60, "{inked}");
    assert!(skipping < drawing, "{skipping} {drawing}");
}

/// Danh sách 10.000 dòng thấy 30 dòng: số lần dàn, số glyph rasterize và chỗ atlas khi bỏ chữ không thấy, so với khi dàn và nạp
/// tất cả. `cargo test ... -- --nocapture` in các con số.
#[test]
fn a_long_list_shapes_and_rasterizes_little_more_than_the_visible_rows() {
    let _watchdog = crate::gpu::test_watchdog();
    const ROWS: usize = 10_000;
    const ROW: f32 = 20.0;
    const SHOWN: usize = 30;
    let mut list = DisplayList::new();
    for i in 0..ROWS {
        let y = (i as f32 - (ROWS / 2) as f32) * ROW + 3.0;
        // Mỗi dòng một chữ cái có dấu riêng, để dòng ẩn nạp glyph mà dòng thấy không có.
        let own = char::from_u32(0x1EA0 + (i % 90) as u32).unwrap();
        list.push_text(TextPrimitive::new(
            Point::new(8.0, y),
            format!("Dòng {i} {own}"),
            Color::BLACK,
            TextStyle::new(13.0),
        ));
    }
    let run = || {
        let mut r = renderer()?;
        let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
        let size = Size::new(300.0, SHOWN as f32 * ROW);
        let image = r
            .render(&list, size, 1.0, Color::WHITE, Some(&mut system))
            .unwrap();
        let (px, glyphs) = r.gpu.atlas_use();
        let shapes = system.stats().shapes;
        Some((image.rgba, shapes, system.rasterized, glyphs, px))
    };
    let Some((after, shapes, rasterized, glyphs, px)) = run() else {
        return;
    };
    let Some((before, all_shapes, all_rasterized, all_glyphs, all_px)) = drawing_hidden(run) else {
        return;
    };
    println!("dàn {all_shapes} -> {shapes}");
    println!("glyph rasterize {all_rasterized} -> {rasterized}");
    println!("glyph trong atlas {all_glyphs} -> {glyphs}, pixel atlas {all_px} -> {px}");
    assert!(after == before);
    assert_eq!(all_shapes, ROWS as u64);
    assert!((SHOWN as u64..300).contains(&shapes), "{shapes}");
    assert!(rasterized < all_rasterized && glyphs < all_glyphs && px < all_px);
}

/// Bench tay cho phép bỏ chữ không thấy: `cargo test -p pavo-engine --release --lib long_list_time_bench -- --ignored
/// --nocapture`. In thời gian một lần hỏi `text_misses`, và thời gian cả khung khi bỏ và khi dàn tất cả.
#[test]
#[ignore = "bench thủ công, in số đo"]
fn long_list_time_bench() {
    use std::hint::black_box;
    use std::time::Instant;
    const ROW: f32 = 20.0;
    const SHOWN: usize = 30;
    const FRAMES: usize = 40;
    let _watchdog = crate::gpu::test_watchdog();
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    let style = TextStyle::new(13.0);
    let size = Size::new(300.0, SHOWN as f32 * ROW);
    let list = |rows: usize, first: usize| {
        let mut list = DisplayList::new();
        for i in 0..rows {
            let y = (i as f32 - first as f32) * ROW + 3.0;
            let text = format!("Dòng {i} có dấu");
            list.push_text(TextPrimitive::new(Point::new(8.0, y), text, INK, style));
        }
        list
    };

    println!("| một lần hỏi | ns trung vị |\n|---|---:|");
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    for (name, y, misses) in [
        ("trong khung", 300, false),
        ("xa dưới", 9_000, true),
        ("xa trên", -9_000, true),
    ] {
        let mut times = Vec::new();
        for _ in 0..101 {
            let t = Instant::now();
            for _ in 0..1000 {
                let at = (1.0, Zoom::new(1.0));
                let view = [0, 0, 300, 600];
                let missed = system.text_misses(
                    black_box("Dòng 5000 có dấu"),
                    &style,
                    &[],
                    at,
                    (8, y),
                    view,
                );
                assert_eq!(missed, misses, "{name}");
            }
            times.push(t.elapsed().as_secs_f64() * 1e6);
        }
        println!("| {name} | {:.0} |", median(times));
    }

    println!(
        "\n| dòng | cách vẽ | khung đầu, ms | khung y hệt, ms | khung cuộn một dòng, ms | dàn mỗi khung cuộn |"
    );
    println!("|---:|---|---:|---:|---:|---:|");
    for rows in [SHOWN, 1_000, 10_000] {
        let first = (rows - SHOWN) / 2;
        let still = list(rows, first);
        let moving: Vec<_> = (0..FRAMES)
            .map(|i| list(rows, (first + i).min(rows - SHOWN)))
            .collect();
        let run = || {
            let mut r = renderer()?;
            let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
            let mut frame = |list: &DisplayList| {
                let before = system.stats().shapes;
                let t = Instant::now();
                black_box(
                    r.render(list, size, 1.0, Color::WHITE, Some(&mut system))
                        .unwrap(),
                );
                (
                    t.elapsed().as_secs_f64() * 1e3,
                    system.stats().shapes - before,
                )
            };
            // Khung mồi chỉ có một hình: dựng pipeline và target trước khi đo.
            let mut warm = DisplayList::new();
            warm.push_rect(square(1.0, 1.0));
            frame(&warm);
            let start = frame(&still).0;
            let same = median((0..FRAMES).map(|_| frame(&still).0).collect());
            let scrolled: Vec<_> = moving.iter().map(&mut frame).collect();
            let shapes = scrolled.iter().map(|f| f.1).sum::<u64>() as f64 / FRAMES as f64;
            Some((
                start,
                same,
                median(scrolled.iter().map(|f| f.0).collect()),
                shapes,
            ))
        };
        for (name, found) in [("bỏ chữ ẩn", run()), ("dàn tất cả", drawing_hidden(run))]
        {
            let Some((start, same, scroll, shapes)) = found else {
                return;
            };
            println!("| {rows} | {name} | {start:.2} | {same:.2} | {scroll:.2} | {shapes:.1} |");
        }
    }
}
