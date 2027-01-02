//! Quad chữ giữ qua khung (`gpu/glyph_runs.rs`): khung dùng lại phải giống từng byte và từng bộ đếm khung ghi lại mọi glyph.

use super::*;
use crate::display_list::layer::LayerPrimitive;
use crate::display_list::{
    ClipGroup, ClipShape, RectPrimitive, SegmentKey, SegmentPrimitive, TextPrimitive,
    ViewportPrimitive,
};
use crate::geometry::{Point, Rect, Zoom};
use crate::gpu::{LayerCheck, LayerDenial, glyph_run_hooks::rewriting, layer_hooks};
use crate::memory::MemoryPressure;
use crate::resource::{BYTES_PER_QUAD, ResourceBudget};
use crate::text::{FontConfig, FontStyle, Span, TextContrast, TextStyle};

const LATIN: &[u8] = include_bytes!("../../tests/fonts/BeVietnamPro-Regular.ttf");
const EMOJI: &[u8] = include_bytes!("../../tests/fonts/PavoTestEmoji.ttf");
const MONO: &[u8] = include_bytes!("../../tests/fonts/PavoTestMono.ttf");
const SIZE: Size = Size::new(120.0, 80.0);
const INK: Color = Color::rgb(0.1, 0.2, 0.7);

fn renderer(retained: bool) -> Option<OffscreenRenderer> {
    let config = OffscreenConfig::new()
        .with_prefer_software(true)
        .with_retained_target(retained)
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

fn system() -> TextSystem {
    let mut system = TextSystem::with_font_data(LATIN.to_vec()).unwrap();
    system.load_font(EMOJI.to_vec()).unwrap();
    system
}

fn line(x: f32, y: f32, text: &str) -> TextPrimitive {
    TextPrimitive::new(Point::new(x, y), text, INK, TextStyle::new(12.0))
}

fn list_of(texts: impl IntoIterator<Item = TextPrimitive>) -> DisplayList {
    let mut list = DisplayList::new();
    texts.into_iter().for_each(|text| list.push_text(text));
    list
}

/// Ảnh, và số quad dùng lại của khung này.
fn shot(r: &mut OffscreenRenderer, system: &mut TextSystem, list: &DisplayList) -> (Vec<u8>, u64) {
    let before = r.gpu.glyph_quads_reused();
    let image = r
        .render(list, SIZE, 1.0, Color::WHITE, Some(system))
        .unwrap();
    (image.rgba, r.gpu.glyph_quads_reused() - before)
}

/// Khung `list` từ bộ vẽ mới, không giữ gì.
fn fresh(list: &DisplayList) -> Vec<u8> {
    let mut r = renderer(false).unwrap();
    rewriting(|| shot(&mut r, &mut system(), list)).0
}

fn quads(r: &OffscreenRenderer) -> u64 {
    r.last_frame_stats().instance_bytes / BYTES_PER_QUAD as u64
}

#[test]
fn a_still_frame_writes_its_text_from_the_kept_quads() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer(false) else { return };
    let mut system = system();
    let list = list_of([line(5.0, 5.0, "Một dòng"), line(5.0, 30.0, "ok \u{1F600}")]);
    shot(&mut r, &mut system, &list);
    let all = quads(&r);
    assert_eq!(all, 10, "bảy chữ cái, hai chữ cái và một emoji");
    let (image, reused) = shot(&mut r, &mut system, &list);
    assert_eq!(reused, all);
    assert_eq!(quads(&r), all);
    assert!(image == fresh(&list));
}

#[test]
fn text_that_moves_inside_the_clip_keeps_its_quads() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer(false) else { return };
    let mut system = system();
    shot(&mut r, &mut system, &list_of([line(5.0, 5.0, "cuộn")]));
    for at in [(5.0, 21.0), (60.4, 40.6), (5.0, 5.0)] {
        let list = list_of([line(at.0, at.1, "cuộn")]);
        let (image, reused) = shot(&mut r, &mut system, &list);
        assert_eq!(reused, 4, "{at:?}");
        assert!(image == fresh(&list), "{at:?}");
    }
    // Một phần ra ngoài khung: số quad ghi khác đi, nên không dùng lại.
    let list = list_of([line(-9.0, 5.0, "cuộn")]);
    let (image, reused) = shot(&mut r, &mut system, &list);
    assert_eq!(reused, 0);
    assert!(image == fresh(&list));
}

#[test]
fn equal_texts_share_their_quads() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer(false) else { return };
    let mut system = system();
    let list = list_of((0..4).map(|i| line(5.0, 2.0 + 18.0 * i as f32, "Mở")));
    shot(&mut r, &mut system, &list);
    let (image, reused) = shot(&mut r, &mut system, &list);
    assert_eq!(reused, 8);
    assert!(image == fresh(&list));
}

/// Mỗi thay đổi làm byte của quad cũ sai: khung sau phải giống bộ vẽ mới.
#[test]
fn a_change_that_makes_the_kept_quads_wrong_rewrites_them() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer(false) else { return };
    let mut system = system();
    let text = "Chữ \u{1F600}";
    let list = list_of([line(5.0, 5.0, text)]);
    let warm = |r: &mut OffscreenRenderer, system: &mut TextSystem| {
        shot(r, system, &list);
        assert_eq!(shot(r, system, &list).1, 4, "đã giữ");
    };

    warm(&mut r, &mut system);
    let mut other = line(5.0, 5.0, text);
    other.color = Color::rgb(0.9, 0.1, 0.1);
    let (image, reused) = shot(&mut r, &mut system, &list_of([other.clone()]));
    assert_eq!(reused, 0, "màu khác");
    assert!(image == fresh(&list_of([other])));

    // Atlas đặt lại: glyph nạp theo thứ tự khác nên nằm ở chỗ khác.
    warm(&mut r, &mut system);
    r.gpu.fill_glyph_atlas();
    let both = list_of([line(5.0, 40.0, "khác hẳn"), line(5.0, 5.0, text)]);
    let (image, _) = shot(&mut r, &mut system, &both);
    assert!(image == fresh(&both), "atlas đặt lại");

    // Lỗi GPU: mọi glyph đã nạp bị quên.
    warm(&mut r, &mut system);
    r.gpu.distrust_frame_resources();
    let (image, reused) = shot(&mut r, &mut system, &both);
    assert_eq!(reused, 0, "sau lỗi GPU");
    assert!(image == fresh(&both), "sau lỗi GPU");

    // Cấu hình chữ đổi cách tô mép chữ tối.
    let dark = {
        let mut dark = line(5.0, 5.0, "Chữ");
        dark.color = Color::BLACK;
        list_of([dark])
    };
    shot(&mut r, &mut system, &dark);
    let (enhanced, _) = shot(&mut r, &mut system, &dark);
    let config = FontConfig::default().with_contrast(TextContrast::Linear);
    system.set_font_config(config).unwrap();
    let (linear, reused) = shot(&mut r, &mut system, &dark);
    assert_eq!(reused, 0, "cấu hình chữ");
    assert!(linear != enhanced);
}

/// Lớp có một ô ở `x` và ba chữ cái đứng yên.
fn layer(x: f32, opacity: f32) -> DisplayList {
    let mut content = DisplayList::new();
    content.push_rect(RectPrimitive::new(
        Rect::new(Point::new(x, 10.0), Size::new(70.0, 50.0)),
        Color::rgb(0.8, 0.9, 0.7),
    ));
    content.push_text(line(35.0, 20.0, "lớp"));
    let mut list = DisplayList::new();
    list.push_layer(LayerPrimitive::new(content).unwrap().with_opacity(opacity));
    list
}

/// Trong lớp, quad tính từ gốc target của lớp; lớp không có target thì opacity nhân vào màu chữ.
#[test]
fn the_target_and_the_opacity_of_a_layer_are_part_of_the_kept_quads() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer(false) else { return };
    let mut system = system();
    let warm = |r: &mut OffscreenRenderer, system: &mut TextSystem| {
        shot(r, system, &layer(10.0, 0.5));
        assert_eq!(shot(r, system, &layer(10.0, 0.5)).1, 3, "đã giữ");
    };

    // Chữ đứng yên, target cùng cỡ nhưng dời gốc.
    warm(&mut r, &mut system);
    let (image, reused) = shot(&mut r, &mut system, &layer(20.0, 0.5));
    assert_eq!(reused, 0, "gốc target khác");
    assert!(image == fresh(&layer(20.0, 0.5)), "gốc target khác");

    layer_hooks::set_deny(Some(deny_all()));
    warm(&mut r, &mut system);
    let (image, reused) = shot(&mut r, &mut system, &layer(10.0, 0.9));
    let want = fresh(&layer(10.0, 0.9));
    layer_hooks::reset();
    assert_eq!(reused, 0, "opacity khác");
    assert!(image == want, "opacity khác");
}

/// Lớp dựng lại ở hộp lớn hơn: chỗ trong atlas của lần dựng bị bỏ được cấp lại, nên quad của lần đó không được giữ.
#[test]
fn the_quads_of_an_abandoned_layer_build_are_not_kept() {
    let _watchdog = crate::gpu::test_watchdog();
    let kept = |px: i64| {
        let mut r = renderer(false)?;
        layer_hooks::set_shrink(Some(shrink(px)));
        shot(&mut r, &mut system(), &layer(10.0, 0.5));
        let builds = layer_hooks::records()[0].builds.len();
        layer_hooks::reset();
        Some((builds, r.gpu.kept_glyph_bytes()))
    };
    let Some((builds, once)) = kept(0) else {
        return;
    };
    assert_eq!(builds, 1);
    assert!(once > 0);
    assert_eq!(kept(4), Some((2, once)));
}

/// Thu biên ước lượng của mọi lớp `px` pixel: lớp dựng xong phải dựng lại (`begin_replay`).
fn shrink(px: i64) -> layer_hooks::Shrink {
    layer_hooks::Shrink {
        px,
        edges: layer_hooks::Edges::LeftTop,
        select: layer_hooks::Select::All,
    }
}

/// Mọi lớp bị từ chối target, nên vẽ thẳng vào cha.
fn deny_all() -> layer_hooks::Deny {
    layer_hooks::Deny {
        check: LayerCheck::Pre,
        cause: LayerDenial::Demand,
        select: layer_hooks::Select::All,
    }
}

#[test]
fn kept_quads_are_dropped_when_not_drawn_hidden_or_over_the_cap() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer(false) else { return };
    let mut ledger = MemoryLedger::new();
    r.attach_memory(&ledger).unwrap();
    let mut system = system();
    let list = list_of([line(5.0, 5.0, "giữ")]);
    shot(&mut r, &mut system, &list);
    shot(&mut r, &mut system, &list);
    assert!(r.gpu.kept_glyph_bytes() >= 3 * BYTES_PER_QUAD);

    shot(&mut r, &mut system, &DisplayList::new());
    assert_eq!(r.gpu.kept_glyph_bytes(), 0, "chữ không còn được vẽ");

    shot(&mut r, &mut system, &list);
    shot(&mut r, &mut system, &list);
    ledger.set_memory_pressure(MemoryPressure::Hidden);
    r.fit_memory(Instant::now);
    assert_eq!(r.gpu.kept_glyph_bytes(), 0, "ứng dụng bị ẩn");
    ledger.set_memory_pressure(MemoryPressure::Normal);

    // Mỗi dòng 60 glyph, mọi dòng trong khung và khác nhau: nhiều hơn trần.
    let many = list_of((0..1200).map(|i| {
        let text = format!("{i:060}");
        TextPrimitive::new(Point::new(1.0, 1.0), text, INK, TextStyle::new(2.0))
    }));
    shot(&mut r, &mut system, &many);
    shot(&mut r, &mut system, &many);
    let kept = r.gpu.kept_glyph_bytes();
    assert!(kept > 0 && kept <= 4 << 20, "{kept}");
}

/// Mỗi chữ một màu, nên mỗi chữ một đoạn: phần lớn byte là bảng băm, không phải quad.
#[test]
fn many_short_texts_stay_under_the_cap_and_give_their_memory_back() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer(false) else { return };
    let mut system = system();
    let many = list_of((0..12_000).map(|i| {
        let color = Color::rgb(i as f32 / 12_000.0, 0.2, 0.7);
        TextPrimitive::new(Point::new(1.0, 1.0), "ab", color, TextStyle::new(4.0))
    }));
    shot(&mut r, &mut system, &many);
    let (_, reused) = shot(&mut r, &mut system, &many);
    assert!(reused > 0);
    let kept = r.gpu.kept_glyph_bytes();
    assert!(kept <= 4 << 20, "{kept}");

    // Khung đầu chưa giữ được gì: các đoạn cũ còn chiếm hết trần tới cuối khung.
    let one = list_of([line(5.0, 5.0, "ab")]);
    shot(&mut r, &mut system, &one);
    assert!(r.gpu.kept_glyph_bytes() < 8 << 10);
    shot(&mut r, &mut system, &one);
    let kept = r.gpu.kept_glyph_bytes();
    assert!(kept > 0 && kept < 8 << 10, "{kept}");
}

/// Màu của mọi chữ đổi ở mọi khung: giữ quad chỉ tốn công, nên phần lớn khung không giữ. Chữ đứng yên lại thì được dùng lại.
#[test]
fn quads_are_seldom_kept_while_every_text_changes() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer(false) else { return };
    let mut system = system();
    let tinted = |step: usize| {
        let mut text = line(5.0, 5.0, "đổi màu");
        text.color = Color::rgb(step as f32 / 100.0, 0.2, 0.7);
        list_of([text])
    };
    let mut kept = 0;
    for step in 0..64 {
        let list = tinted(step);
        let (image, reused) = shot(&mut r, &mut system, &list);
        assert_eq!(reused, 0, "{step}");
        assert!(image == fresh(&list), "{step}");
        kept += usize::from(r.gpu.kept_glyph_bytes() > 0);
    }
    assert!((1..=16).contains(&kept), "{kept}");

    let still = tinted(99);
    let first = (0..20).position(|_| shot(&mut r, &mut system, &still).1 > 0);
    assert!(first.is_some(), "chữ đứng yên phải được dùng lại");
    assert!(shot(&mut r, &mut system, &still).1 > 0);
}

/// Hai cửa sổ chung một hệ chữ, nên chung vùng nhớ bố cục, nhưng glyph nằm ở chỗ khác nhau trong atlas của mỗi cửa sổ.
#[test]
fn two_renderers_of_one_text_system_keep_their_own_quads() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut a) = renderer(false) else { return };
    let mut b = renderer(false).unwrap();
    let mut system = system();
    let list = list_of([line(5.0, 5.0, "Hai \u{1F600}")]);
    shot(&mut b, &mut system, &list_of([line(5.0, 5.0, "khác hẳn")]));
    let want = fresh(&list);
    for frame in 0..4 {
        for r in [&mut a, &mut b] {
            let (image, reused) = shot(r, &mut system, &list);
            assert_eq!(reused, if frame == 0 { 0 } else { 4 }, "{frame}");
            assert!(image == want, "{frame}");
        }
    }
}

struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }

    fn pick<T: Copy>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())]
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

fn random_origin(random: &mut Random) -> Point {
    let at = |random: &mut Random, side: f32| {
        // Phần lớn ở trong khung; đôi khi cắt qua mép hay ở xa.
        let near = random.below((side * 1.4) as usize) as f32 - side * 0.2;
        let part = random.pick(&[0.0, 0.0, 0.3, 0.5]);
        if random.chance(4) {
            near + 3000.0
        } else {
            near + part
        }
    };
    Point::new(at(random, SIZE.width), at(random, SIZE.height))
}

fn random_text(random: &mut Random) -> TextPrimitive {
    let text = random.pick(&[
        "Ag",
        "Tiếng Việt: ộ ễ",
        "một\nhai ba",
        "ok \u{1F600} fi",
        "漢 thiếu",
        " ",
        "",
    ]);
    let mut style = TextStyle::new(random.pick(&[7.0, 11.0, 17.5]));
    if random.chance(20) {
        style = style.with_style(FontStyle::Italic);
    }
    if random.chance(20) {
        style = style.with_max_width(40.0);
    }
    let color = random.pick(&[INK, Color::BLACK, Color::new(0.8, 0.1, 0.1, 0.5)]);
    let primitive = TextPrimitive::new(random_origin(random), text, color, style);
    if text.starts_with('A') && random.chance(40) {
        let span = Span::new(0..1).with_color(random.pick(&[Color::BLACK, INK]));
        return primitive.with_spans(vec![span]).unwrap();
    }
    if random.chance(8) {
        return primitive.with_zoom(Zoom::new(1.7));
    }
    primitive
}

/// Cảnh của một khung: chữ rời, chữ trong segment, trong clip (có khi bo góc), trong lớp mờ và trong viewport.
fn scene(texts: &[TextPrimitive], clip: ClipShape, opacity: f32) -> DisplayList {
    let part = |range: std::ops::Range<usize>| list_of(texts[range].iter().cloned());
    let mut list = part(0..5);
    list.push_segment(SegmentPrimitive::new(SegmentKey(1), part(5..8)));
    list.push_clip(ClipGroup::new(clip, part(8..11)).unwrap());
    let mut content = part(11..14);
    content.push_rect(RectPrimitive::new(
        Rect::new(Point::new(30.0, 20.0), Size::new(40.0, 10.0)),
        Color::new(0.2, 0.8, 0.3, 0.5),
    ));
    list.push_layer(LayerPrimitive::new(content).unwrap().with_opacity(opacity));
    list.push_viewport(ViewportPrimitive::new(
        Rect::new(Point::new(60.0, 40.0), Size::new(50.0, 30.0)),
        Color::WHITE,
        part(14..16),
    ));
    list
}

/// Chuỗi khung ngẫu nhiên: bộ vẽ giữ quad và bộ vẽ ghi lại mọi glyph cho cùng ảnh, cùng damage, cùng mọi bộ đếm. Giữa
/// các khung đổi một phần cảnh, và đôi khi đổi tỉ lệ, font, atlas, ngân sách, mức đo, từ chối target của lớp, bắt lớp dựng lại hay bỏ
/// tài nguyên như sau lỗi GPU.
#[test]
fn keeping_quads_changes_no_pixel_damage_or_counter() {
    let _watchdog = crate::gpu::test_watchdog();
    if renderer(false).is_none() {
        return;
    }
    let mut random = Random(0x9E37_79B9_7F4A_7C15);
    let (mut reused, mut drawn, mut inked) = (0, 0, 0);
    for round in 0..8 {
        let retained = round % 2 == 1;
        let [mut a, mut b] = [(); 2].map(|()| (renderer(retained).unwrap(), system()));
        let mut texts: Vec<_> = (0..16).map(|_| random_text(&mut random)).collect();
        let mut clip = ClipShape::Rect(Rect::new(Point::new(5.0, 5.0), Size::new(90.0, 60.0)));
        let (mut scale, mut opacity) = (1.0, 0.5);
        for frame in 0..30 {
            match random.below(12) {
                0..=3 => {
                    let at = random.below(texts.len());
                    texts[at] = random_text(&mut random);
                }
                // Cuộn: nhiều đoạn dời cùng một khoảng.
                4..=6 => {
                    let by = random.pick(&[-7.0, -1.0, 3.0, 12.0]);
                    texts[..8].iter_mut().for_each(|t| t.origin.y += by);
                }
                7 => {
                    let at = random.below(8);
                    texts.swap(at, at + 1);
                }
                8 => {
                    let size = Size::new(random.pick(&[20.0, 70.0]), random.pick(&[15.0, 75.0]));
                    clip = ClipShape::Rect(Rect::new(Point::new(8.0, 3.0), size));
                }
                9 => opacity = random.pick(&[0.5, 0.8, 1.0]),
                _ => {}
            }
            if random.chance(5) {
                scale = random.pick(&[1.0, 1.25, 1.5]);
            }
            let event = random.below(40);
            let list = scene(&texts, clip.clone(), opacity);
            let level = if event == 7 {
                ProfileLevel::Off
            } else {
                ProfileLevel::Counters
            };
            let budget = if event == 6 {
                // Đủ cho hai atlas và khung, chỉ đủ cho một phần chữ.
                ResourceBudget::new(64 << 20, 40 * BYTES_PER_QUAD as u64)
            } else {
                ResourceBudget::default()
            };
            let shot = |(r, system): &mut (OffscreenRenderer, TextSystem)| {
                match event {
                    0 => r.gpu.fill_glyph_atlas(),
                    1 => r.gpu.distrust_frame_resources(),
                    2 => {
                        system.load_font(MONO.to_vec()).unwrap();
                    }
                    3 => {
                        let config = FontConfig::default().with_contrast(TextContrast::Linear);
                        system.set_font_config(config).unwrap();
                    }
                    4 => *system = self::system(),
                    _ => {}
                }
                r.set_budget(budget);
                r.set_profile_level(level);
                let image = r.render(&list, SIZE, scale, Color::WHITE, Some(system));
                let s = r.last_frame_stats();
                let layers: Vec<_> = layer_hooks::records()
                    .into_iter()
                    .map(|l| (l.row, l.v, l.builds, l.target, l.quad, l.out))
                    .collect();
                let text = system.stats();
                let numbers = format!(
                    "{:?} {:?} {:?} {:?} {:?} {:?} {:?}",
                    (s.primitives, s.batches, s.passes, s.instance_bytes),
                    (
                        s.full_redraw,
                        s.damage_rects,
                        s.damage_px,
                        s.damage_px_merged
                    ),
                    (s.render_path, s.layout_cache_hits, s.shapes),
                    (text.glyphs_missing, text.glyphs_fallback, text.shapes),
                    (r.gpu.atlas_use(), system.rasterized),
                    r.resource_stats().diagnostics,
                    layers,
                );
                (image.map(|i| i.rgba).map_err(|e| e.to_string()), numbers)
            };
            match event {
                5 => layer_hooks::set_deny(Some(deny_all())),
                8 => layer_hooks::set_shrink(Some(shrink(4))),
                _ => {}
            }
            let before = a.0.gpu.glyph_quads_reused();
            let (got, numbers) = shot(&mut a);
            let (want, want_numbers) = rewriting(|| shot(&mut b));
            layer_hooks::reset();
            let what = format!("vòng {round} khung {frame} sự kiện {event}");
            assert_eq!(numbers, want_numbers, "{what}");
            assert!(got == want, "{what}");
            reused += a.0.gpu.glyph_quads_reused() - before;
            drawn += quads(&a.0);
            inked += usize::from(got.is_ok_and(|rgba| rgba.iter().any(|v| *v != 255)));
        }
        assert_eq!(b.0.gpu.glyph_quads_reused(), 0);
    }
    assert!(inked > 200, "{inked}");
    // Test có ý nghĩa chỉ khi phần lớn quad được dùng lại.
    assert!(reused * 2 > drawn, "{reused} / {drawn}");
}
