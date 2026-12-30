//! Lớp lùi hay hạ bậc hiệu ứng vì ngân sách rồi có lại chất lượng khi danh sách không đổi (ADR 0015 QĐ-15): khung chỉ vẽ lại
//! vùng của lớp đó, và luôn bằng từng byte ảnh của bộ vẽ không giữ `R`. Thiếu chỗ là lỗi giả (móc `Deny`) hoặc trần
//! `ResourceBudget` thấp; không test nào làm hết bộ nhớ GPU.

use super::*;
use crate::damage::model::Rng;
use crate::damage::{MUTATION, Mutation};
use crate::graphics::effect::{Blur, Effect};
use crate::profile::RenderPath;

const SIZE: (f32, f32) = (180.0, 130.0);

fn pair() -> Option<[Rig; 2]> {
    let config = OffscreenConfig::new();
    let on = Rig::with_config(config.with_retained_target(true))?;
    let off = Rig::with_config(config.with_retained_target(false))?;
    Some([on, off])
}

/// Nội dung 40 × 40 dp ở (`x`, `y`) gồm hai hình chồng nhau: lùi cho ảnh khác vẽ qua target.
fn content(x: f32, y: f32) -> Arc<DisplayList> {
    Arc::new(list_of(&[
        solid(rect(x, y, x + 30.0, y + 30.0), Color::rgb(0.9, 0.2, 0.1)),
        solid(
            rect(x + 10.0, y + 10.0, x + 40.0, y + 40.0),
            Color::rgb(0.1, 0.3, 0.9),
        ),
    ]))
}

/// Mỗi lớp một segment, khoá theo thứ tự.
fn scene(layers: &[LayerPrimitive]) -> DisplayList {
    let mut list = DisplayList::new();
    for (key, layer) in (0..).zip(layers) {
        let mut one = DisplayList::new();
        one.push_layer(layer.clone());
        list.push_segment(SegmentPrimitive::new(SegmentKey(key), one));
    }
    list
}

fn deny(select: Option<Select>) {
    layer_hooks::set_deny(select.map(|select| Deny {
        check: LayerCheck::Pre,
        cause: LayerDenial::Demand,
        select,
    }));
}

/// Lớp thiếu chỗ mà cảnh đứng yên thì khung chỉ chép `R`; đủ chỗ lại thì đúng vùng của lớp đó được vẽ lại, lớp kia không.
#[test]
fn a_layer_that_fits_again_is_redrawn_alone() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    let Some(mut rigs) = pair() else {
        return;
    };
    let contents = [content(10.0, 20.0), content(100.0, 50.0)];
    let list = scene(&contents.clone().map(|c| layer(c, 0.5)));
    let short = Some(Select::content(&contents[1]));
    let (full, partial, copy) = (
        RenderPath::RetainedFull,
        RenderPath::RetainedPartial,
        RenderPath::RetainedCopyOnly,
    );
    let area = pixel_box(100, 50, 140, 90);
    let frames = [
        (short, full, None),
        (short, copy, None),
        (None, partial, Some(area)),
        (None, copy, None),
        (short, partial, Some(area)),
    ];
    for (i, (select, path, damaged)) in frames.into_iter().enumerate() {
        deny(select);
        let [(now, work), (want, _)] = rigs
            .each_mut()
            .map(|rig| rig.draw(&list, SIZE, 1.0, Color::BLACK));
        same(&now, &want, &format!("khung {i}"));
        let gpu = &rigs[0].r.gpu;
        assert_eq!(
            gpu.layer_retry.short(),
            usize::from(select.is_some()),
            "khung {i}"
        );
        assert_eq!(work.render_path, Some(path), "khung {i}");
        if path != full {
            let rects = &rigs[0].r.last_damage().rects;
            assert_eq!(rects.as_slice(), damaged.as_slice(), "khung {i}");
        }
        if path == copy {
            assert_eq!(work.passes, 0, "khung {i}");
        }
    }
}

/// Đối chứng: không so chất lượng của lớp thì khung có lại đủ chỗ chép ảnh cũ.
#[test]
fn missing_layer_damage_shows_a_stale_layer() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    for mutation in [Mutation::None, Mutation::NoLayerDamage] {
        let Some([mut on, _]) = pair() else {
            return;
        };
        let list = scene(&[layer(content(10.0, 20.0), 0.5)]);
        deny(Some(Select::All));
        let (before, _) = on.draw(&list, SIZE, 1.0, Color::BLACK);
        deny(None);
        MUTATION.with(|m| m.set(mutation));
        let (after, _) = on.draw(&list, SIZE, 1.0, Color::BLACK);
        MUTATION.with(|m| m.set(Mutation::None));
        let stale = mutation != Mutation::None;
        assert_eq!(before.rgba == after.rgba, stale, "{mutation:?}");
    }
}

/// Lớp mờ lùi thì phủ ít pixel hơn khi có target. Nhánh của nó được dùng lại lúc có lại target, rồi bị bỏ khỏi danh sách: cả
/// phần loang cũng phải được vẽ lại.
#[test]
fn a_removed_layer_leaves_nothing_of_its_wider_target() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    let Some(mut rigs) = pair() else {
        return;
    };
    let blurred = layer(content(60.0, 40.0), 0.9)
        .with_effects(vec![Effect::from(Blur::new(2.0))])
        .expect("chuỗi hợp lệ");
    let still = layer(content(5.0, 5.0), 0.5);
    let both = scene(&[still.clone(), blurred]);
    let one = scene(&[still]);
    for (i, (list, select)) in [(&both, Some(Select::All)), (&both, None), (&one, None)]
        .into_iter()
        .enumerate()
    {
        deny(select);
        let [(now, work), (want, _)] = rigs
            .each_mut()
            .map(|rig| rig.draw(list, (420.0, 320.0), 1.0, Color::BLACK));
        same(&now, &want, &format!("khung {i}"));
        let partial = work.render_path == Some(RenderPath::RetainedPartial);
        assert_eq!(partial, i > 0, "khung {i}: {:?}", work.render_path);
    }
}

/// Chuỗi ngẫu nhiên: lớp thường và lớp mờ, ẩn, hiện, đổi chỗ thiếu; thiếu bằng lỗi giả hoặc bằng trần thấp (hạ bậc hiệu ứng).
#[test]
fn frames_with_layers_short_of_room_equal_direct_frames() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    // Đích đủ rộng để vài lớp mờ đổi cùng lúc vẫn là khung P.
    let size = (420.0, 320.0);
    let (mut kept, mut reduced, mut drawn) = (0, 0, 0);
    for seed in 0..6_u64 {
        let Some(mut rigs) = pair() else {
            return;
        };
        let mut rng = Rng::new(0xDE27 + seed);
        let contents: Vec<_> = (0..5)
            .map(|_| content(rng.range(0.0, 370.0).round(), rng.range(0.0, 275.0).round()))
            .collect();
        let sigmas: Vec<f32> = (0..5).map(|_| [0.0, 3.0, 9.0][rng.below(3)]).collect();
        let mut shown = [true; 5];
        for step in 0..14 {
            if rng.below(3) == 0 {
                let i = rng.below(5);
                shown[i] = !shown[i];
            }
            let mut list = DisplayList::new();
            for i in (0..5).filter(|&i| shown[i]) {
                let mut one = layer(Arc::clone(&contents[i]), 0.6);
                if sigmas[i] > 0.0 {
                    one = one
                        .with_effects(vec![Effect::from(Blur::new(sigmas[i]))])
                        .expect("chuỗi hợp lệ");
                }
                let mut part = DisplayList::new();
                part.push_layer(one);
                list.push_segment(SegmentPrimitive::new(SegmentKey(i as u64), part));
            }
            let short = rng.below(5);
            deny((rng.below(2) == 0).then(|| Select::content(&contents[short])));
            let room = rng.below(3) == 0;
            let spare = 4_096 + rng.below(120_000) as u64;
            let [(now, work), (want, _)] = rigs.each_mut().map(|rig| {
                let base = rig.base_bytes((size.0 as u32, size.1 as u32));
                let max = if room { base + spare } else { u64::MAX };
                rig.r.set_budget(ResourceBudget::new(max, u64::MAX));
                rig.try_draw(&list, size, 1.0, Color::BLACK)
            });
            let what = format!("seed {seed} khung {step} trần thấp {room} dư {spare}");
            match (now, want) {
                (Ok(now), Ok(want)) => {
                    same(&now, &want, &what);
                    drawn += 1;
                }
                (now, want) => assert_eq!(now.is_ok(), want.is_ok(), "{what}"),
            }
            let missing = rigs[0].r.gpu.layer_retry.short();
            assert_eq!(missing, rigs[1].r.gpu.layer_retry.short(), "{what}");
            kept += u32::from(missing > 0 && work.render_path == Some(RenderPath::RetainedPartial));
            reduced += rigs[0].r.gpu.layer_counts.effects_degraded;
        }
    }
    println!(
        "MEASURED lớp thiếu chỗ: {drawn} khung, {kept} khung P còn lớp thiếu, {reduced} nấc hạ"
    );
    assert!(drawn >= 60 && kept >= 8 && reduced >= 3, "bộ ca lệch");
}

/// Lớp cần nhiều chỗ hơn cả ngân sách khi không có `R`: bỏ `R` vô ích, nên `R` ở lại. Khung đứng yên chỉ chép `R`, khung có ô
/// nhỏ chuyển động chỉ vẽ vùng đổi, và ảnh vẫn bằng từng byte ảnh của bộ vẽ không giữ `R`, ở mọi mức chỗ trống.
#[test]
fn a_layer_that_never_fits_leaves_the_retained_target() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    const SIDE: u32 = 200;
    let scene_bytes = u64::from(SIDE * SIDE * 4);
    let mut kept = 0;
    // Chỗ trống theo phần mười của `R`.
    for tenths in [11, 15, 19, 24, 30, 45] {
        for moving in [false, true] {
            let Some(mut rigs) = pair() else {
                return;
            };
            // Nội dung và phần loang của lớp mờ vượt ra ngoài cửa sổ: target của nó lớn hơn `R`.
            let content = list_of(&[
                solid(rect(-60.0, -60.0, 260.0, 260.0), Color::rgb(0.9, 0.2, 0.1)),
                solid(rect(40.0, 40.0, 150.0, 150.0), Color::rgb(0.1, 0.3, 0.9)),
            ]);
            let blurred = layer(content, 0.5)
                .with_effects(vec![Effect::from(Blur::new(20.0))])
                .expect("chuỗi hợp lệ");
            for frame in 0..20u8 {
                let mut list = scene(std::slice::from_ref(&blurred));
                let x = if moving { 5.0 * f32::from(frame) } else { 0.0 };
                let mark = solid(rect(x, 20.0, x + 9.0, 29.0), Color::WHITE);
                list.push_segment(SegmentPrimitive::new(SegmentKey(9), list_of(&[mark])));
                let [(now, work), (want, _)] = rigs.each_mut().map(|rig| {
                    let base = rig.base_bytes((SIDE, SIDE));
                    let max = base + scene_bytes * tenths / 10;
                    rig.r.set_budget(ResourceBudget::new(max, u64::MAX));
                    rig.draw(&list, (SIDE as f32, SIDE as f32), 1.0, Color::BLACK)
                });
                let what = format!("chỗ trống {tenths}/10, chuyển động {moving}, khung {frame}");
                same(&now, &want, &what);
                let gpu = &rigs[0].r.gpu;
                let short = gpu.layer_retry.short();
                assert_eq!(short, rigs[1].r.gpu.layer_retry.short(), "{what}");
                if tenths < 20 {
                    assert_eq!(gpu.layer_counts.fallbacks, 1, "{what}: tiền đề");
                    assert_eq!(gpu.retained.counters().created, 1, "{what}: tạo `R`");
                    let path = match (frame, moving) {
                        (0, _) => RenderPath::RetainedFull,
                        (_, false) => RenderPath::RetainedCopyOnly,
                        (_, true) => RenderPath::RetainedPartial,
                    };
                    assert_eq!(work.render_path, Some(path), "{what}");
                    kept += 1;
                }
            }
        }
    }
    assert_eq!(kept, 3 * 2 * 20);
}
