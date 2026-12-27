//! Hệ số phóng của chữ và path (`geometry::Zoom`) trên bộ vẽ offscreen: cỡ hình, không dựng lại khi chỉ đổi mức phóng,
//! giữ bản cũ khi lưới nét chưa xong, và các đường vẽ khác (clip bo góc, lớp, damage) với hình đã phóng.

use super::path_tests::{polygon, pt, rect_path, regular, renderer, renderer_with};
use super::*;
use crate::display_list::layer::LayerPrimitive;
use crate::display_list::{ClipGroup, ClipShape, PathPrimitive, TextPrimitive};
use crate::geometry::{Rect, Zoom};
use crate::gpu::FRAME_TESSELLATION_UNITS;
use crate::graphics::gradient::{GradientStop, LinearGradient, Spread};
use crate::graphics::path::{FillRule, Path, StrokeStyle};
use crate::text::TextStyle;

const LATIN: &[u8] = include_bytes!("../../tests/fonts/BeVietnamPro-Regular.ttf");
const COLOUR: &[u8] = include_bytes!("../../tests/fonts/PavoTestColrV1Paint.ttf");

fn system() -> TextSystem {
    TextSystem::with_font_data(LATIN.to_vec()).unwrap()
}

fn words(text: &str, size: f32, zoom: Zoom) -> TextPrimitive {
    TextPrimitive::new(pt(20.0, 10.0), text, Color::BLACK, TextStyle::new(size)).with_zoom(zoom)
}

fn one_text(text: TextPrimitive) -> DisplayList {
    let mut list = DisplayList::new();
    list.push_text(text);
    list
}

fn one_path(path: PathPrimitive) -> DisplayList {
    let mut list = DisplayList::new();
    list.push_path(path);
    list
}

fn draw(
    r: &mut OffscreenRenderer,
    list: &DisplayList,
    size: (f32, f32),
    scale: f32,
    text: Option<&mut TextSystem>,
) -> Image {
    r.render(list, Size::new(size.0, size.1), scale, Color::WHITE, text)
        .expect("render")
}

/// Hộp `[x0, y0, x1, y1)` của các pixel có kênh đỏ nhỏ hơn `below` trên nền trắng.
fn ink_below(image: &Image, below: u8) -> Option<[i64; 4]> {
    let mut found: Option<[i64; 4]> = None;
    for y in 0..image.height {
        for x in 0..image.width {
            if image.pixel(x, y)[0] < below {
                let (x, y) = (i64::from(x), i64::from(y));
                let [x0, y0, x1, y1] = found.unwrap_or([x, y, x + 1, y + 1]);
                found = Some([x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)]);
            }
        }
    }
    found
}

/// Hộp của mực phủ hơn nửa pixel (188 là mã sRGB của nửa trắng tuyến tính).
fn ink(image: &Image) -> [i64; 4] {
    ink_below(image, 188).expect("phải có mực")
}

fn assert_near(got: [i64; 4], want: [i64; 4], slack: i64, what: &str) {
    let far = got.iter().zip(want).any(|(g, w)| (g - w).abs() > slack);
    assert!(!far, "{what}: được {got:?}, kỳ vọng {want:?} ± {slack}");
}

/// Tổng độ tối tuyến tính của ảnh đen trên trắng.
fn darkness(image: &Image) -> f64 {
    let linear = |code: u8| {
        let c = f64::from(code) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| 1.0 - linear(p[0]))
        .sum()
}

// ------------------------------------------------------------------ chữ

/// Chữ 48 ở 800 %: cùng hộp mực với chữ dàn thật ở cỡ gấp 8 (scale 8, vượt trần cỡ chữ theo dp), lệch tối đa 1 px. Bản kéo
/// giãn từ glyph cỡ gốc lệch không quá một texel nguồn (8 px).
#[test]
fn text_48_at_800_percent_is_eight_times_larger() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    let size = (1500.0, 560.0);
    let truth = {
        let mut text = words("Việt gy", 48.0, Zoom::ONE);
        text.origin = pt(20.0 / 8.0, 10.0 / 8.0);
        let size = (size.0 / 8.0, size.1 / 8.0);
        ink(&draw(&mut r, &one_text(text), size, 8.0, Some(&mut system)))
    };
    assert!(
        truth[2] < 1490 && truth[3] < 550,
        "tiền đề: chữ nằm trọn {truth:?}"
    );
    let mut at = |zoom| {
        let list = one_text(words("Việt gy", 48.0, zoom));
        ink(&draw(&mut r, &list, size, 1.0, Some(&mut system)))
    };
    assert_near(at(Zoom::new(8.0)), truth, 1, "bản nét");
    assert_near(
        at(Zoom::new(8.0).with_detail(1.0)),
        truth,
        8,
        "bản kéo giãn",
    );
}

/// Chữ lớn nhất (256 dp) ở 800 %: vẫn hiện, đúng cỡ, không glyph nào bị coi là không vẽ được, ở scale 1 và 2.
#[test]
fn the_largest_text_at_800_percent_is_drawn_at_scale_1_and_2() {
    let _watchdog = crate::gpu::test_watchdog();
    for scale in [1.0_f32, 2.0] {
        let Some(mut r) = renderer() else { return };
        let mut system = system();
        let size = (1500.0, 2600.0);
        let small = {
            let mut text = words("V", 256.0, Zoom::ONE);
            text.origin = pt(20.0, 10.0);
            draw(
                &mut r,
                &one_text(text),
                (400.0, 400.0),
                scale,
                Some(&mut system),
            )
        };
        let list = one_text(words("V", 256.0, Zoom::new(8.0)));
        let image = draw(&mut r, &list, size, scale, Some(&mut system));
        let origin = [20.0, 10.0].map(|v| (v * scale) as i64);
        let base = ink(&small);
        let want = [0, 1, 2, 3].map(|i| origin[i % 2] + (base[i] - origin[i % 2]) * 8);
        assert_near(ink(&image), want, 12, "chữ 256 ở 800 %");
        let d = r.resource_stats().diagnostics;
        assert_eq!(
            (d.glyphs_unsupported, d.glyphs_dropped, d.texts_skipped),
            (0, 0, 0),
            "scale {scale}"
        );
    }
}

/// Glyph màu cũng phóng theo.
#[test]
fn a_colour_glyph_is_zoomed() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(COLOUR.to_vec()).unwrap();
    let mut at = |zoom| {
        let list = one_text(words("\u{E000}", 24.0, zoom));
        let image = draw(&mut r, &list, (300.0, 300.0), 1.0, Some(&mut system));
        let mut found: Option<[i64; 4]> = None;
        for y in 0..image.height {
            for x in 0..image.width {
                if image.pixel(x, y)[..3].iter().any(|c| *c < 128) {
                    let (x, y) = (i64::from(x), i64::from(y));
                    let [x0, y0, x1, y1] = found.unwrap_or([x, y, x + 1, y + 1]);
                    found = Some([x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)]);
                }
            }
        }
        found.expect("glyph màu phải hiện")
    };
    let sharp = at(Zoom::new(5.0));
    assert!(sharp[2] - sharp[0] > 60, "{sharp:?}");
    assert_near(at(Zoom::new(5.0).with_detail(1.0)), sharp, 6, "kéo giãn");
}

/// Đang thu nhỏ từ bản dựng ở 800 %: lượng mực gần bằng bản nét, không nét nào biến mất vì lấy mẫu thưa.
#[test]
fn shrinking_detailed_text_keeps_its_ink() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    let mut at = |zoom| {
        let list = one_text(words("Việt Nam lilil", 24.0, zoom));
        darkness(&draw(&mut r, &list, (220.0, 60.0), 1.0, Some(&mut system)))
    };
    let sharp = at(Zoom::new(1.0).with_detail(1.0));
    for detail in [2.0, 3.5] {
        let shrunk = at(Zoom::new(1.0).with_detail(detail));
        assert!(
            (shrunk / sharp - 1.0).abs() < 0.1,
            "detail {detail}: {shrunk:.1} so với {sharp:.1}"
        );
    }
}

/// Chữ nhỏ hơn một pixel vẫn để lại mực thay vì hiện glyph không scale hay biến mất.
#[test]
fn text_smaller_than_a_pixel_is_only_a_faint_mark() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    let list = one_text(words("Việt Nam", 10.0, Zoom::new(0.05)));
    let image = draw(&mut r, &list, (100.0, 60.0), 1.0, Some(&mut system));
    let mark = ink_below(&image, 255).expect("còn vết mực");
    assert!(mark[2] - mark[0] <= 6 && mark[3] - mark[1] <= 4, "{mark:?}");
}

/// Ảnh glyph lớn hơn cả atlas: chữ có mức phóng lấy ảnh nhỏ hơn rồi kéo giãn, không bỏ glyph.
#[test]
fn a_glyph_larger_than_the_atlas_uses_a_smaller_image() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    let mut at = |zoom| {
        let mut text = words("W", 256.0, zoom);
        text.origin = pt(0.0, 0.0);
        let image = draw(
            &mut r,
            &one_text(text),
            (260.0, 260.0),
            10.0,
            Some(&mut system),
        );
        let unsupported = r.resource_stats().diagnostics.glyphs_unsupported;
        (ink_below(&image, 188).is_some(), unsupported)
    };
    assert_eq!(at(Zoom::new(1.0).with_detail(2.0)), (true, 0));
    // Lần sau đã biết khoá không dựng được: vẫn vẽ, vẫn không đếm.
    assert_eq!(at(Zoom::new(1.0).with_detail(2.0)), (true, 0));
    assert_eq!(at(Zoom::ONE), (false, 1), "tiền đề: vượt atlas");
}

/// Chữ phóng lớn chỉ nạp glyph chạm khung, và glyph có bút ngoài khung vẫn hiện phần thò vào.
#[test]
fn large_zoomed_text_loads_only_the_glyphs_in_view() {
    let _watchdog = crate::gpu::test_watchdog();
    for zoom in [Zoom::new(8.0), Zoom::new(8.0).with_detail(3.0)] {
        let Some(mut r) = renderer() else { return };
        let Some(mut wide) = renderer() else { return };
        let mut system = system();
        let mut at = |r: &mut OffscreenRenderer, x: f32, width: f32| {
            let mut text = words("abcdefghijklmnop", 40.0, zoom);
            text.origin = pt(x, 0.0);
            draw(r, &one_text(text), (width, 440.0), 1.0, Some(&mut system))
        };
        let all = at(&mut wide, 0.0, 3000.0);
        let part = at(&mut r, -1100.0, 300.0);
        for y in 0..part.height {
            for x in 0..part.width {
                // Ảnh kéo giãn ở hai toạ độ khác nhau làm tròn lệch nhau một mã.
                let (got, want) = (part.pixel(x, y), all.pixel(x + 1100, y));
                assert!(
                    got.iter().zip(want).all(|(g, w)| g.abs_diff(w) <= 2),
                    "{zoom:?} ({x}, {y}): {got:?}, kỳ vọng {want:?}"
                );
            }
        }
        let entries = r.resource_stats().glyph_cache_entries;
        assert!((2..=4).contains(&entries), "{zoom:?}: nạp {entries} glyph");
    }
}

/// Tám glyph màu cỡ ảnh 512 px mỗi em không vừa atlas màu: glyph thiếu chỗ lấy ảnh nhỏ hơn, và các khung sau giữ nguyên, không
/// dựng lại gì.
#[test]
fn colour_glyphs_that_do_not_fit_together_all_stay_visible() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(COLOUR.to_vec()).unwrap();
    let zoom = Zoom::new(1.0).with_detail(8.0);
    let mut list = DisplayList::new();
    for (i, emoji) in ('\u{E000}'..='\u{E007}').enumerate() {
        let mut text = words(&emoji.to_string(), 64.0, zoom);
        text.origin = pt(80.0 * i as f32, 0.0);
        list.push_text(text);
    }
    let mut first = None;
    for frame in 1..=4 {
        let image = draw(&mut r, &list, (640.0, 100.0), 1.0, Some(&mut system));
        for i in 0..8 {
            let cell = (0..100).flat_map(|y| (0..80).map(move |x| (80 * i + x, y)));
            let drawn = cell
                .filter(|(x, y)| image.pixel(*x, *y) != [255; 4])
                .count();
            assert!(drawn > 100, "khung {frame}: mất glyph {i} ({drawn} pixel)");
        }
        let d = r.resource_stats().diagnostics;
        assert_eq!((d.glyphs_dropped, d.glyphs_unsupported), (0, 0));
        let (rgba, rasterized) = first.get_or_insert((image.rgba.clone(), system.rasterized));
        assert!(image.rgba == *rgba, "khung {frame}: ảnh đổi");
        assert_eq!(system.rasterized, *rasterized, "khung {frame}: dựng lại");
    }
}

/// Chữ phóng lớn chiếm hết atlas mặt nạ thì phải nhường chỗ: mọi chữ, kể cả nhãn không phóng vẽ sau cùng, đều hiện.
#[test]
fn large_zoomed_letters_leave_room_for_each_other_and_for_plain_text() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    let zoom = Zoom::new(1.0).with_detail(8.0);
    let letters: Vec<char> = ('A'..='Z').chain('a'..='z').collect();
    let mut list = DisplayList::new();
    for (i, letter) in letters.iter().enumerate() {
        let mut text = words(&letter.to_string(), 64.0, zoom);
        text.origin = pt(80.0 * (i % 13) as f32, 100.0 * (i / 13) as f32);
        list.push_text(text);
    }
    let mut label = words("Nhãn", 40.0, Zoom::ONE);
    label.origin = pt(0.0, 400.0);
    list.push_text(label);
    for frame in 1..=4 {
        let image = draw(&mut r, &list, (1040.0, 460.0), 1.0, Some(&mut system));
        let inked = |x0: u32, y0: u32, w: u32, h: u32| {
            (y0..y0 + h).any(|y| (x0..x0 + w).any(|x| image.pixel(x, y)[0] < 128))
        };
        for (i, letter) in letters.iter().enumerate() {
            let (column, row) = ((i % 13) as u32, (i / 13) as u32);
            assert!(
                inked(80 * column, 100 * row, 80, 100),
                "khung {frame}: mất chữ {letter}"
            );
        }
        assert!(inked(0, 400, 120, 60), "khung {frame}: mất nhãn");
        assert_eq!(r.resource_stats().diagnostics.glyphs_dropped, 0);
    }
}

// ------------------------------------------------------------------ path

/// Phóng path nhân hình, bề rộng nét và gradient quanh gốc của path; `offset` không bị nhân.
#[test]
fn a_zoomed_path_equals_the_same_path_built_larger() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let red = Color::rgb(0.8, 0.1, 0.1);
    let shape = |k: f32| {
        polygon(&[[2.0, 1.0], [20.0, 4.0], [12.0, 18.0]].map(|p: [f32; 2]| p.map(|v| v * k)))
    };
    let gradient = |k: f32| {
        let stops =
            [(0.0, Color::BLACK), (1.0, red)].map(|(at, color)| GradientStop::new(at, color));
        LinearGradient::new(
            pt(2.0 * k, 0.0),
            pt(20.0 * k, 9.0 * k),
            stops.to_vec(),
            Spread::Clamp,
        )
        .expect("gradient")
    };
    let stroke = |k: f32| StrokeStyle::new(1.5 * k).expect("nét");
    type Build<'a> = Box<dyn Fn(f32) -> PathPrimitive + 'a>;
    let cases: [(&str, Build<'_>); 3] = [
        (
            "tô",
            Box::new(|k| PathPrimitive::fill(shape(k), FillRule::NonZero, red)),
        ),
        (
            "nét",
            Box::new(|k| PathPrimitive::stroke(shape(k), stroke(k), red)),
        ),
        (
            "gradient",
            Box::new(|k| {
                PathPrimitive::fill(shape(k), FillRule::NonZero, red).with_paint(gradient(k))
            }),
        ),
    ];
    for (name, build) in &cases {
        let offset = pt(7.0, 5.0);
        let mut image = |path: PathPrimitive| {
            draw(
                &mut r,
                &one_path(path.with_offset(offset)),
                (110.0, 100.0),
                1.25,
                None,
            )
        };
        let want = image(build(4.0));
        for zoom in [Zoom::new(4.0), Zoom::new(4.0).with_detail(1.0)] {
            let got = image(build(1.0).with_zoom(zoom));
            // Cạnh không trơn (1 mẫu): vài pixel trên cạnh có thể đổi phía vì đỉnh làm tròn khác nhau.
            let differ = got
                .rgba
                .as_chunks::<4>()
                .0
                .iter()
                .zip(want.rgba.as_chunks::<4>().0)
                .filter(|(g, w)| g.iter().zip(*w).any(|(g, w)| g.abs_diff(*w) > 2))
                .count();
            assert!(differ <= 12, "{name}, {zoom:?}: {differ} pixel khác");
        }
    }
}

/// Đổi mức phóng mà giữ `detail`: không chia lưới lại, không rasterize lại, không thêm khoá glyph.
#[test]
fn changing_only_the_factor_rebuilds_nothing() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    let path = regular(200, 40.0, 40.0, 30.0);
    let scene = |factor: f32| {
        let zoom = Zoom::new(factor).with_detail(1.0);
        let mut list = one_path(
            PathPrimitive::fill(path.clone(), FillRule::NonZero, Color::rgb(0.2, 0.4, 0.9))
                .with_zoom(zoom),
        );
        list.push_text(words("Việt", 48.0, zoom));
        list
    };
    let size = (900.0, 700.0);
    draw(&mut r, &scene(1.5), size, 1.0, Some(&mut system));
    let (rasterized, shapes) = (system.rasterized, system.stats().shapes);
    let entries = r.resource_stats().glyph_cache_entries;
    let mut last = Vec::new();
    for factor in [0.3, 0.9, 2.0, 3.7, 8.0] {
        let image = draw(&mut r, &scene(factor), size, 1.0, Some(&mut system));
        assert_eq!(r.gpu.path_counters().misses, 0, "{factor}: chia lưới lại");
        assert_eq!(system.rasterized, rasterized, "{factor}: rasterize lại");
        assert_eq!(system.stats().shapes, shapes, "{factor}: dàn lại");
        assert_eq!(r.resource_stats().glyph_cache_entries, entries, "{factor}");
        assert_ne!(image.rgba, last, "{factor}: ảnh phải đổi theo mức phóng");
        last = image.rgba;
    }
}

/// Dừng phóng: lưới nét vượt công của khung nên bị hoãn, nhưng path vẫn hiện bằng lưới cũ kéo giãn ở MỌI khung chờ; cuối
/// cùng đủ lưới nét, đúng từng byte ảnh vẽ thẳng.
#[test]
fn a_deferred_sharp_mesh_shows_the_old_one_meanwhile() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let centres = [16.0_f32, 48.0, 80.0, 112.0];
    let paths: Vec<Path> = centres
        .iter()
        .map(|x| regular(10_000, *x, 16.0, 14.0))
        .collect();
    let scene = |zoom: Zoom| {
        let mut list = DisplayList::new();
        for path in &paths {
            list.push_path(
                PathPrimitive::fill(path.clone(), FillRule::NonZero, Color::BLACK).with_zoom(zoom),
            );
        }
        list
    };
    let size = (256.0, 64.0);
    draw(&mut r, &scene(Zoom::ONE), size, 1.0, None);
    r.set_path_frame_budget(Some(FRAME_TESSELLATION_UNITS));
    // Cùng khung nhìn với bản nét, để so khung cuối.
    let want = {
        let mut fresh = renderer().expect("adapter");
        draw(&mut fresh, &scene(Zoom::new(2.0)), size, 1.0, None)
    };
    let mut deferred = 0;
    for frame in 0..centres.len() {
        let image = draw(&mut r, &scene(Zoom::new(2.0)), size, 1.0, None);
        for x in centres {
            for dx in [-26.0, 0.0, 26.0] {
                let probe = image.pixel((x * 2.0 + dx) as u32, 32);
                assert_eq!(probe[..3], [0, 0, 0], "khung {frame}: thiếu hình tâm {x}");
            }
        }
        let now = r.resource_stats().diagnostics.paths_deferred;
        if frame == 0 {
            assert!(now > 0, "tiền đề: khung đầu phải hoãn");
            assert!(r.wants_path_frame(), "còn lưới cũ trên màn: xin khung tiếp");
        }
        if now == deferred {
            assert_eq!(image.rgba, want.rgba, "khung đủ lưới nét");
            assert_eq!(r.resource_stats().diagnostics.paths_dropped, 0);
            return;
        }
        deferred = now;
    }
    let image = draw(&mut r, &scene(Zoom::new(2.0)), size, 1.0, None);
    assert_eq!(image.rgba, want.rgba, "sau N khung phải đủ lưới nét");
}

// ------------------------------------------------------------------ giá trị sai

/// Mức phóng không dùng được: path đếm ở `paths_dropped`, chữ không vẽ (như cỡ chữ sai); không panic.
#[test]
fn an_unusable_zoom_draws_nothing() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    let bad = [0.0, -2.0, f32::NAN, f32::INFINITY];
    let zooms = bad.iter().flat_map(|v| {
        [
            Zoom::new(*v),
            Zoom::ONE.with_detail(*v),
            Zoom::new(*v).with_detail(1.0),
        ]
    });
    for (i, zoom) in zooms.enumerate() {
        let mut list = one_path(
            PathPrimitive::fill(
                rect_path(0.0, 0.0, 9.0, 9.0),
                FillRule::NonZero,
                Color::BLACK,
            )
            .with_zoom(zoom),
        );
        list.push_text(words("Việt", 24.0, zoom));
        let image = draw(&mut r, &list, (90.0, 60.0), 1.0, Some(&mut system));
        assert_eq!(ink_below(&image, 255), None, "{zoom:?}");
        let dropped = r.resource_stats().diagnostics.paths_dropped;
        assert_eq!(dropped, i as u64 + 1, "{zoom:?}");
    }
    // Hữu hạn nhưng tràn toạ độ: path bị bỏ và đếm; chữ không làm hỏng khung.
    let huge = Zoom::new(1.0e30).with_detail(1.0);
    let before = r.resource_stats().diagnostics.paths_dropped;
    let mut list = one_path(
        PathPrimitive::fill(
            rect_path(0.0, 0.0, 9.0, 9.0),
            FillRule::NonZero,
            Color::BLACK,
        )
        .with_zoom(huge),
    );
    list.push_text(words("Việt", 24.0, huge));
    draw(&mut r, &list, (90.0, 60.0), 1.0, Some(&mut system));
    assert_eq!(r.resource_stats().diagnostics.paths_dropped, before + 1);
}

// ------------------------------------------------------------------ các đường vẽ khác

fn mixed(zoom: Zoom) -> DisplayList {
    let mut list = one_path(
        PathPrimitive::stroke(
            regular(40, 20.0, 20.0, 12.0),
            StrokeStyle::new(2.0).expect("nét"),
            Color::BLACK,
        )
        .with_offset(pt(10.0, 60.0))
        .with_zoom(zoom),
    );
    list.push_text(words("Vệ", 20.0, zoom));
    list
}

/// Biên nội dung của lớp phải chứa hết hình đã phóng: lớp mờ không cắt mất mực.
#[test]
fn a_layer_holds_all_the_zoomed_ink() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    for zoom in [
        Zoom::new(3.0),
        Zoom::new(3.0).with_detail(0.5),
        Zoom::new(0.4).with_detail(4.0),
    ] {
        let content = mixed(zoom);
        let direct = draw(&mut r, &content, (220.0, 220.0), 1.0, Some(&mut system));
        let mut list = DisplayList::new();
        list.push_layer(LayerPrimitive::new(content).expect("lớp").with_opacity(0.6));
        let layered = draw(&mut r, &list, (220.0, 220.0), 1.0, Some(&mut system));
        // Ngưỡng bỏ các pixel gần trắng mà lớp mờ làm tròn về trắng.
        assert_near(
            ink_below(&layered, 250).expect("mực"),
            ink_below(&direct, 245).expect("mực"),
            1,
            &format!("{zoom:?}"),
        );
    }
}

/// Clip bo góc dùng biến thể shader riêng: hình kéo giãn bên trong giữ nguyên.
#[test]
fn a_rounded_clip_draws_stretched_text() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = system();
    let content = mixed(Zoom::new(3.0).with_detail(1.0));
    let direct = draw(&mut r, &content, (220.0, 220.0), 1.0, Some(&mut system));
    let area = Rect::new(pt(1.0, 1.0), Size::new(218.0, 218.0));
    let mut list = DisplayList::new();
    list.push_clip(ClipGroup::new(ClipShape::rounded_rect(area, 6.0), content).expect("clip"));
    let clipped = draw(&mut r, &list, (220.0, 220.0), 1.0, Some(&mut system));
    assert_eq!(clipped.rgba, direct.rgba);
}

/// Damage của hình đã phóng phủ đủ vị trí cũ và mới: vẽ lại từng phần lên `R` bằng ảnh vẽ mới từ đầu.
#[test]
fn partial_redraws_of_a_zoomed_scene_match_a_full_one() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer_with(true) else {
        return;
    };
    let mut system = system();
    let size = (400.0, 400.0);
    for zoom in [
        Zoom::ONE,
        Zoom::new(1.3).with_detail(1.0),
        Zoom::new(3.0).with_detail(1.0),
        Zoom::new(3.0),
        Zoom::new(0.6).with_detail(3.0),
        Zoom::new(0.6),
    ] {
        let list = mixed(zoom);
        let got = draw(&mut r, &list, size, 1.0, Some(&mut system));
        let mut fresh = renderer().expect("adapter");
        let want = draw(&mut fresh, &list, size, 1.0, Some(&mut system));
        assert!(got.rgba == want.rgba, "{zoom:?}: vẽ từng phần khác vẽ mới");
    }
}
