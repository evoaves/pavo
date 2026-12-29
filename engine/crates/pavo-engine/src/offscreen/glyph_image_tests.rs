//! Atlas màu đầy ở mọi khung: ảnh glyph COLR v1 được giữ ở CPU, không vẽ lại mỗi khung (ADR 0022).

use super::*;
use crate::display_list::TextPrimitive;
use crate::geometry::{Point, Zoom};
use crate::memory::{MemoryLedger, MemoryPressure};
use crate::text::{FontFamily, FontId, TextStyle};

const COLR_V1: &[u8] = include_bytes!("../../tests/fonts/PavoTestColrV1Paint.ttf");
const SBIX: &[u8] = include_bytes!("../../tests/fonts/PavoTestSbix.ttf");
const MONO: &[u8] = include_bytes!("../../tests/fonts/PavoTestMono.ttf");
const EMOJI: &str = "\u{E000}";
/// Paint không có biên trong font [`COLR_V1`]: bị từ chối ở mọi cỡ.
const UNSUPPORTED: &str = "\u{E008}";
/// Tên của cache trong sổ bộ nhớ.
const NAME: &str = "pavo.glyph_image";

fn renderer() -> Option<OffscreenRenderer> {
    match OffscreenRenderer::new(OffscreenConfig::new().with_prefer_software(true)) {
        Ok(renderer) => Some(renderer),
        Err(e @ Error::NoAdapter(_)) if std::env::var_os("PAVO_REQUIRE_GPU").is_none() => {
            eprintln!("SKIPPED: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

/// Vẽ `count` emoji khác nhau. Trả số lần gọi `colr::render`, số lần rasterize
/// (mọi loại glyph) và số glyph bị bỏ của lượt này.
fn draw(r: &mut OffscreenRenderer, system: &mut TextSystem, count: u16) -> (u64, u64, u64) {
    draw_text(r, system, EMOJI, count)
}

/// Vẽ `text` ở `count` cỡ từ 200 px, mỗi cỡ là một khoá glyph (bước nhỏ để vài nghìn cỡ vẫn dưới mức kẹp 256); trả như
/// [`draw`].
fn draw_text(
    r: &mut OffscreenRenderer,
    system: &mut TextSystem,
    text: &str,
    count: u16,
) -> (u64, u64, u64) {
    let mut list = DisplayList::new();
    for i in 0..count {
        list.push_text(TextPrimitive::new(
            Point::new(4.0, 4.0),
            text,
            Color::BLACK,
            TextStyle::new(200.0 + f32::from(i) / 64.0),
        ));
    }
    draw_list(r, system, &list)
}

/// Hệ chữ có font emoji và font chữ thường, với id của hai font.
fn mixed_system() -> (TextSystem, FontId, FontId) {
    let mut system = TextSystem::deterministic();
    let emoji = system.load_font(COLR_V1.to_vec()).expect("font emoji");
    let mono = system.load_font(MONO.to_vec()).expect("font chữ");
    (system, emoji, mono)
}

/// Vẽ `letters` (chữ thường) ở 40 cỡ, kèm 40 emoji (không vừa atlas màu) nếu `emoji`; trả như [`draw`]. Bảy chữ khác nhau
/// là 280 glyph mặt nạ: vừa atlas mặt nạ, nhưng hai bộ như vậy thì không. Mỗi chữ một đoạn ở cùng chỗ, vì chữ ngoài khung không
/// vào atlas.
fn draw_mixed(
    r: &mut OffscreenRenderer,
    system: &mut (TextSystem, FontId, FontId),
    emoji: bool,
    letters: &str,
) -> (u64, u64, u64) {
    let list = mixed_list(system, emoji, letters);
    draw_list(r, &mut system.0, &list)
}

/// Cảnh của [`draw_mixed`].
fn mixed_list(
    (_, emoji_font, mono): &(TextSystem, FontId, FontId),
    emoji: bool,
    letters: &str,
) -> DisplayList {
    let mut list = DisplayList::new();
    for i in 0..40_u8 {
        let style = TextStyle::new(200.0 + f32::from(i) / 64.0);
        let mut push = |text: &str, font: FontId| {
            let style = style.with_family(FontFamily::Font(font));
            list.push_text(TextPrimitive::new(
                Point::new(4.0, 4.0),
                text,
                Color::BLACK,
                style,
            ));
        };
        if emoji {
            push(EMOJI, *emoji_font);
        }
        for letter in letters.chars() {
            push(&letter.to_string(), *mono);
        }
    }
    list
}

/// 40 emoji (không vừa atlas màu), chữ "M", rồi `count` khoảng trắng ở các cỡ riêng của `set`: mỗi khoảng trắng là một mục
/// cache glyph, không chiếm chỗ trong atlas.
fn blank_list(system: &(TextSystem, FontId, FontId), set: u16, count: u16) -> DisplayList {
    let mut list = mixed_list(system, true, "M");
    for i in 0..count {
        let style = TextStyle::new(8.0 + f32::from(set * count + i) / 64.0);
        list.push_text(TextPrimitive::new(
            Point::new(4.0, 4.0),
            " ",
            Color::BLACK,
            style.with_family(FontFamily::Font(system.2)),
        ));
    }
    list
}

/// Vẽ một khung như cửa sổ: một lần, không vẽ lại ngay. `previous`: khung trước có đầy atlas không, cập nhật cho khung sau. Trả
/// việc cửa sổ có xin vẽ lại không, và số glyph cùng primitive chữ bị bỏ.
fn window_frame(
    r: &mut OffscreenRenderer,
    system: &mut TextSystem,
    list: &DisplayList,
    previous: &mut bool,
) -> (bool, u64) {
    // `Gpu` không tự lấy khoá. Giữ tới khi GPU xong: driver còn chạy lệnh sau `submit`, ở luồng của nó.
    let _gpu = crate::gpu::lock_gpu();
    let target = r.gpu.core.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("window frame"),
        size: wgpu::Extent3d {
            width: 256,
            height: 256,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let missing = |r: &mut OffscreenRenderer| {
        let d = r.resource_stats().diagnostics;
        d.glyphs_dropped + d.texts_skipped
    };
    let before = missing(r);
    let overflowed = r
        .gpu
        .draw(&view, Color::WHITE, list, Some(system), 1.0, (256, 256));
    r.gpu.submit_frame(&Instant::now);
    let done = r.gpu.core.device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: Some(std::time::Duration::from_secs(10)),
    });
    done.expect("GPU vẽ xong khung");
    let retry = r.gpu.wants_atlas_retry(*previous, overflowed);
    *previous = overflowed;
    (retry, missing(r) - before)
}

/// Vẽ `list` một lượt; trả như [`draw`].
fn draw_list(
    r: &mut OffscreenRenderer,
    system: &mut TextSystem,
    list: &DisplayList,
) -> (u64, u64, u64) {
    let before = (system.colr_rendered, system.rasterized);
    let dropped = r.resource_stats().diagnostics.glyphs_dropped;
    let result = r.render(
        list,
        Size::new(256.0, 256.0),
        1.0,
        Color::rgb(1.0, 1.0, 1.0),
        Some(system),
    );
    // Atlas còn đầy sau lần vẽ lại thì offscreen báo lỗi này; các bộ đếm vẫn đúng.
    match &result {
        Ok(_) => {}
        Err(Error::Device(message)) if message.contains("glyph atlas too small") => {}
        Err(e) => panic!("{e}"),
    }
    (
        system.colr_rendered - before.0,
        system.rasterized - before.1,
        r.resource_stats().diagnostics.glyphs_dropped - dropped,
    )
}

/// `(byte, số mục)` của cache trong sổ; chưa đăng ký thì `(0, 0)`.
fn kept(ledger: &MemoryLedger) -> (u64, u64) {
    ledger
        .memory_stats()
        .cache(NAME, 0)
        .map_or((0, 0), |cache| (cache.held, cache.entries))
}

#[test]
fn a_full_colour_atlas_does_not_render_colr_v1_glyphs_every_frame() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(COLR_V1.to_vec()).unwrap();
    for frame in 1..=5 {
        let (rendered, _, dropped) = draw(&mut r, &mut system, 40);
        assert!(dropped > 0, "cảnh phải làm atlas màu đầy");
        assert!(
            frame < 3 || rendered == 0,
            "khung {frame}: vẽ {rendered} glyph"
        );
    }
}

/// Glyph bị từ chối không có ảnh để giữ, nhưng việc từ chối phải được nhớ qua lần xoá atlas.
#[test]
fn a_full_colour_atlas_does_not_read_unsupported_glyphs_every_frame() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(COLR_V1.to_vec()).unwrap();
    let text = format!("{EMOJI}{UNSUPPORTED}");
    for frame in 1..=5 {
        let before = r.resource_stats().diagnostics.glyphs_unsupported;
        let (rendered, _, dropped) = draw_text(&mut r, &mut system, &text, 40);
        assert!(dropped > 0, "cảnh phải làm atlas màu đầy");
        assert!(
            frame < 3 || rendered == 0,
            "khung {frame}: đọc {rendered} glyph"
        );
        let counted = r.resource_stats().diagnostics.glyphs_unsupported - before;
        assert!(
            counted >= 40,
            "khung {frame}: vẫn đếm mỗi lần gặp: {counted}"
        );
    }
}

/// Cùng khoá ở bộ font khác là glyph khác: điều đã nhớ về font này không được dùng cho font kia.
#[test]
fn an_unsupported_glyph_of_one_font_is_drawn_from_another() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut paint = TextSystem::with_font_data(COLR_V1.to_vec()).unwrap();
    let mut mono = TextSystem::with_font_data(MONO.to_vec()).unwrap();
    let style = TextStyle::new(200.0);
    let glyph = paint.layout(UNSUPPORTED, &style, 1.0)[0].key.glyph_id;
    let same = ('!'..='~').map(String::from).find(|c| {
        let key = mono.layout(c, &style, 1.0)[0].key;
        key.glyph_id == glyph
    });
    let same = same.expect("một ký tự cùng số glyph");
    assert_eq!(
        paint.layout(UNSUPPORTED, &style, 1.0)[0].key,
        mono.layout(&same, &style, 1.0)[0].key
    );
    let mut unsupported = |system: &mut TextSystem, text: &str| {
        let before = r.resource_stats().diagnostics.glyphs_unsupported;
        draw_text(&mut r, system, text, 1);
        r.resource_stats().diagnostics.glyphs_unsupported - before
    };
    assert_eq!(unsupported(&mut paint, UNSUPPORTED), 1);
    assert_eq!(unsupported(&mut mono, &same), 0);
}

/// Hai hệ chữ luân phiên trong lúc atlas màu đầy: lần xoá atlas không được làm quên glyph bị từ chối của hệ đang cất. Ảnh
/// emoji chỉ giữ cho một hệ, nên mỗi lần đổi hệ vẽ lại nhiều nhất 40 emoji; đọc lại glyph bị từ chối sẽ thành 80.
#[test]
fn a_full_colour_atlas_keeps_the_unsupported_glyphs_of_every_text_system() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut systems =
        [(); 2].map(|()| TextSystem::with_font_data(COLR_V1.to_vec()).expect("font thử"));
    let text = format!("{EMOJI}{UNSUPPORTED}");
    for round in 1..=4 {
        for (i, system) in systems.iter_mut().enumerate() {
            let before = r.resource_stats().diagnostics.glyphs_unsupported;
            let (rendered, _, dropped) = draw_text(&mut r, system, &text, 40);
            assert!(dropped > 0, "cảnh phải làm atlas màu đầy");
            assert!(
                round < 3 || rendered <= 40,
                "lượt {round}, hệ {i}: đọc {rendered} glyph"
            );
            let counted = r.resource_stats().diagnostics.glyphs_unsupported - before;
            assert!(counted >= 40, "lượt {round}, hệ {i}: đếm {counted}");
        }
    }
}

/// Trần 4096 khoá bị từ chối tính chung mọi hệ chữ: còn chỗ thì cả hai hệ đều được nhớ; đầy thì phần của hệ đang cất bị
/// quên, hệ đang vẽ vẫn được nhớ.
#[test]
fn the_unsupported_glyph_limit_is_shared_by_text_systems() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let [mut a, mut b] =
        [(); 2].map(|()| TextSystem::with_font_data(COLR_V1.to_vec()).expect("font thử"));
    let mut read = |system: &mut TextSystem, count: u16| {
        let before = r.resource_stats().diagnostics.glyphs_unsupported;
        let (rendered, _, _) = draw_text(&mut r, system, UNSUPPORTED, count);
        let counted = r.resource_stats().diagnostics.glyphs_unsupported - before;
        assert_eq!(counted, u64::from(count), "mỗi lần gặp đều được đếm");
        rendered
    };
    assert_eq!(read(&mut a, 2000), 2000);
    assert_eq!(read(&mut b, 2000), 2000);
    assert_eq!([read(&mut a, 2000), read(&mut b, 2000)], [0, 0], "còn chỗ");
    assert_eq!(read(&mut b, 2200), 200, "vượt trần: hệ đang vẽ giữ phần cũ");
    assert_eq!(read(&mut b, 2200), 0);
    assert_eq!(read(&mut a, 2000), 2000, "phần của hệ đang cất đã bị quên");
}

#[test]
fn kept_glyph_images_are_accounted_and_released() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut ledger = MemoryLedger::new();
    r.attach_memory(&ledger).unwrap();
    let mut system = TextSystem::with_font_data(COLR_V1.to_vec()).unwrap();
    draw(&mut r, &mut system, 4);
    assert_eq!(kept(&ledger), (0, 0), "atlas còn chỗ: không giữ ảnh nào");

    draw(&mut r, &mut system, 40);
    let (bytes, entries) = kept(&ledger);
    assert_eq!(entries, 40);
    // Khung 900 x 900 trên 1000 em, cỡ từ 200 px: mỗi ảnh ít nhất 180 x 180 pixel RGBA.
    assert!((40 * 180 * 180 * 4..=16 << 20).contains(&bytes), "{bytes}");

    draw(&mut r, &mut system, 4);
    assert_eq!(kept(&ledger), (0, 0), "cảnh lại vừa atlas: thả hết");

    draw(&mut r, &mut system, 40);
    assert_eq!(kept(&ledger).1, 40);
    ledger.set_memory_pressure(MemoryPressure::Hidden);
    r.fit_memory(Instant::now);
    assert_eq!(kept(&ledger), (0, 0), "ứng dụng bị ẩn: thả hết");
}

/// Emoji bitmap rẻ: đường của nó không đổi, và không tốn thêm bộ nhớ hay phép chép.
#[test]
fn bitmap_glyphs_are_not_kept() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let ledger = MemoryLedger::new();
    r.attach_memory(&ledger).unwrap();
    let mut system = TextSystem::with_font_data(SBIX.to_vec()).unwrap();
    for _ in 0..2 {
        let (rendered, rasterized, dropped) = draw(&mut r, &mut system, 40);
        assert!(dropped > 0, "cảnh phải làm atlas màu đầy");
        assert_eq!(rendered, 0);
        assert!(rasterized >= 40, "vẫn rasterize như trước: {rasterized}");
        assert_eq!(kept(&ledger), (0, 0));
    }
}

/// Emoji không vừa atlas màu ở mọi khung: chữ thường nằm ở atlas khác, còn nguyên, nên không bị rasterize lại mỗi khung.
#[test]
fn a_full_colour_atlas_does_not_rasterize_plain_text_every_frame() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = mixed_system();
    for frame in 1..=5 {
        let (_, rasterized, dropped) = draw_mixed(&mut r, &mut system, true, "M");
        assert!(dropped > 0, "cảnh phải làm atlas màu đầy");
        assert!(
            frame < 3 || rasterized == 0,
            "khung {frame}: rasterize {rasterized} glyph"
        );
    }
}

/// Như trên với chữ của một hệ đang cất: hệ khác làm đầy atlas màu không làm nó mất chỗ trong atlas mặt nạ.
#[test]
fn a_full_colour_atlas_keeps_the_plain_text_of_every_text_system() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let [mut a, mut b] = [(); 2].map(|()| mixed_system());
    draw_mixed(&mut r, &mut a, true, "M");
    draw_mixed(&mut r, &mut b, true, "M");
    for _ in 0..3 {
        let (_, _, dropped) = draw_mixed(&mut r, &mut a, true, "M");
        assert!(dropped > 0, "cảnh phải làm atlas màu đầy");
    }
    assert_eq!(draw_mixed(&mut r, &mut b, false, "M").1, 0);
}

/// Sau nhiều lần chỉ xoá atlas màu, cảnh vừa atlas phải ra đúng ảnh của bộ vẽ mới: chỗ của chữ thường còn đúng, emoji nạp lại.
#[test]
fn a_scene_after_a_full_colour_atlas_matches_a_new_renderer() {
    let _watchdog = crate::gpu::test_watchdog();
    let (Some(mut used), Some(mut new)) = (renderer(), renderer()) else {
        return;
    };
    let mut system = mixed_system();
    for _ in 0..4 {
        let (_, _, dropped) = draw_mixed(&mut used, &mut system, true, "Mg");
        assert!(dropped > 0, "cảnh phải làm atlas màu đầy");
    }
    let (mut system, emoji, mono) = system;
    let mut list = DisplayList::new();
    for (x, text, font) in [(4.0, "Mg", mono), (250.0, EMOJI, emoji)] {
        list.push_text(TextPrimitive::new(
            Point::new(x, 4.0),
            text,
            Color::BLACK,
            TextStyle::new(200.0).with_family(FontFamily::Font(font)),
        ));
    }
    let mut image = |r: &mut OffscreenRenderer| {
        let size = Size::new(450.0, 256.0);
        r.render(&list, size, 1.0, Color::WHITE, Some(&mut system))
            .expect("cảnh vừa atlas")
            .rgba
    };
    let expected = image(&mut new);
    assert!(expected.iter().any(|&byte| byte != 255));
    assert!(image(&mut used) == expected, "ảnh khác bộ vẽ mới");
}

/// Chữ thường giữ lại không được chiếm chỗ của cảnh sau: atlas mặt nạ hết chỗ thì vẫn xoá cả hai atlas và lần vẽ lại chạy được.
#[test]
fn plain_text_kept_after_a_full_colour_atlas_does_not_block_the_next_scene() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = mixed_system();
    for _ in 0..4 {
        draw_mixed(&mut r, &mut system, true, "MHNUBDE");
    }
    let (_, rasterized, dropped) = draw_mixed(&mut r, &mut system, false, "WXKZAVR");
    assert!(
        rasterized > 280,
        "cảnh phải làm atlas mặt nạ đầy: {rasterized}"
    );
    assert_eq!(dropped, 0, "lần vẽ lại có đủ chỗ");
}

/// Như trên ở cửa sổ, nơi lần vẽ lại là khung sau và phải được xin: không xin thì màn hình thiếu chữ tới khi có việc khác. Cảnh sau
/// không vừa atlas màu cũng chỉ được xin một lần.
#[test]
fn a_window_redraws_when_kept_plain_text_blocks_the_next_scene() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = mixed_system();
    let mut previous = false;
    for emoji in [false, true] {
        let first = mixed_list(&system, true, "MHNUBDE");
        for _ in 0..3 {
            window_frame(&mut r, &mut system.0, &first, &mut previous);
        }
        assert!(previous, "cảnh phải làm atlas màu đầy");
        let next = mixed_list(&system, emoji, "WXKZAVR");
        let frames = [(); 3].map(|()| window_frame(&mut r, &mut system.0, &next, &mut previous));
        assert!(frames[0].1 > 0, "chữ cũ phải chiếm chỗ của cảnh sau");
        assert_eq!(frames.map(|(retry, _)| retry), [true, false, false]);
        assert_eq!(frames[1].1 > 0, emoji, "lần vẽ lại chỉ thiếu emoji");
    }
}

/// Glyph màu phóng lớn không vừa atlas cùng nhau: cửa sổ xin nhiều nhất hai khung vẽ lại, rồi đứng yên với đủ glyph, atlas
/// không còn đầy.
#[test]
fn a_window_settles_when_zoomed_glyphs_do_not_fit_together() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = TextSystem::with_font_data(COLR_V1.to_vec()).unwrap();
    let mut list = DisplayList::new();
    for emoji in '\u{E000}'..='\u{E007}' {
        let text = emoji.to_string();
        let at = Point::new(4.0, 4.0);
        let zoom = Zoom::new(1.0).with_detail(8.0);
        list.push_text(
            TextPrimitive::new(at, text, Color::BLACK, TextStyle::new(64.0)).with_zoom(zoom),
        );
    }
    let mut previous = false;
    let frames = [(); 5].map(|()| {
        let (retry, missing) = window_frame(&mut r, &mut system, &list, &mut previous);
        (retry, previous, missing > 0, system.rasterized)
    });
    assert!(frames[0].0, "tiền đề: khung đầu làm atlas đầy: {frames:?}");
    for (i, pair) in frames.windows(2).enumerate() {
        assert!(!pair[1].2, "khung {}: thiếu glyph: {frames:?}", i + 2);
        assert!(pair[0].0 || !pair[0].1, "đầy mà không xin lại: {frames:?}");
    }
    for frame in &frames[2..] {
        assert_eq!(*frame, (false, false, false, frames[2].3), "{frames:?}");
    }
}

/// Trần số mục của cache cũng vậy: mục của cảnh cũ được giữ, nên cảnh sau có thể chạm trần dù riêng nó thì không.
#[test]
fn a_window_redraws_when_kept_entries_fill_the_glyph_cache() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = mixed_system();
    let mut previous = false;
    let [first, next] = [0, 1].map(|set| blank_list(&system, set, 2500));
    for _ in 0..3 {
        window_frame(&mut r, &mut system.0, &first, &mut previous);
    }
    let skipped = |r: &mut OffscreenRenderer| r.resource_stats().diagnostics.texts_skipped;
    assert_eq!(skipped(&mut r), 0, "riêng một cảnh thì vừa cache");
    let (retry, _) = window_frame(&mut r, &mut system.0, &next, &mut previous);
    let before = skipped(&mut r);
    assert!(before > 0, "hai cảnh phải chạm trần cache");
    assert!(retry, "phải xin vẽ lại");
    let (retry, _) = window_frame(&mut r, &mut system.0, &next, &mut previous);
    assert_eq!(skipped(&mut r), before, "lần vẽ lại đủ chỗ trong cache");
    assert!(!retry, "chỉ còn atlas màu đầy: không xin nữa");
}

/// Cache glyph chạm trần giữa một chuỗi khung đầy atlas màu: phải xoá cả cache, không thì mọi chữ mới bị bỏ từ đó.
#[test]
fn a_full_glyph_cache_is_cleared_while_the_colour_atlas_stays_full() {
    let _watchdog = crate::gpu::test_watchdog();
    let Some(mut r) = renderer() else { return };
    let mut system = mixed_system();
    for set in 0..5 {
        let list = blank_list(&system, set, 1500);
        let before = r.resource_stats().diagnostics.texts_skipped;
        let (_, _, dropped) = draw_list(&mut r, &mut system.0, &list);
        assert!(dropped > 0, "cảnh phải làm atlas màu đầy");
        let skipped = r.resource_stats().diagnostics.texts_skipped - before;
        assert_eq!(skipped, 0, "khung {set}: bỏ chữ vì cache đầy");
    }
}

/// Glyph lớn hơn cạnh atlas (màu và mặt nạ) đứng cạnh glyph thường: chỉ nó bị bỏ. Atlas không bị coi là đầy, nên các khung sau
/// không rasterize, không tải lại gì và không vẽ lại toàn khung.
#[test]
fn a_glyph_larger_than_the_atlas_does_not_reset_it_every_frame() {
    let _watchdog = crate::gpu::test_watchdog();
    for (font, text, scale) in [(SBIX, EMOJI, 8.0), (MONO, "M", 16.0)] {
        let config = OffscreenConfig::new()
            .with_prefer_software(true)
            .with_profile_level(ProfileLevel::Counters);
        let mut r = match OffscreenRenderer::new(config) {
            Ok(r) => r,
            Err(e @ Error::NoAdapter(_)) if std::env::var_os("PAVO_REQUIRE_GPU").is_none() => {
                eprintln!("SKIPPED: {e}");
                return;
            }
            Err(e) => panic!("{e}"),
        };
        let mut system = TextSystem::with_font_data(font.to_vec()).unwrap();
        let mut list = DisplayList::new();
        for size in [256.0, 8.0] {
            list.push_text(TextPrimitive::new(
                Point::new(0.0, 0.0),
                text,
                Color::BLACK,
                TextStyle::new(size),
            ));
        }
        for frame in 1..=3_u64 {
            let before = system.rasterized;
            let image = r
                .render(
                    &list,
                    Size::new(16.0, 16.0),
                    scale,
                    Color::WHITE,
                    Some(&mut system),
                )
                .expect("chỉ glyph quá cỡ bị bỏ");
            assert!(
                image.rgba.as_chunks::<4>().0.iter().any(|p| *p != [255; 4]),
                "glyph thường vẫn được vẽ"
            );
            let d = r.resource_stats().diagnostics;
            assert_eq!((d.glyphs_unsupported, d.glyphs_dropped), (frame, 0));
            if frame > 1 {
                assert_eq!(system.rasterized, before, "khung {frame}: rasterize lại");
                let stats = r.last_frame_stats();
                assert!(!stats.full_redraw, "khung {frame}: vẽ lại toàn khung");
                assert_eq!(stats.bytes_uploaded, stats.instance_bytes);
            }
        }
    }
}
