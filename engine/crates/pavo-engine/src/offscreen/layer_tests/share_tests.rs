//! Lớp anh em dùng chung target trên GPU: byte vật lý, số texture và số pass theo ngân sách của ADR 0019 mục 6, và ảnh bằng
//! từng byte ảnh vẽ không dùng chung.

use super::super::scene3d_tests::{scene3d, small_scene};
use super::*;
use crate::damage::model::Rng;
use crate::gpu::share_hooks;
use crate::graphics::effect::{Blur, DropShadow, Effect};
use crate::graphics::scene3d::tests::cube;

/// S20: 20 lớp anh em 600 × 450 px, `o = 0,9`, mỗi lớp một nền trắng và vài hình, chồng lên nhau.
fn s20() -> DisplayList {
    let mut list = DisplayList::new();
    for j in 0..4u8 {
        for i in 0..5u8 {
            let (x, y) = (330.0 * f32::from(i), 210.0 * f32::from(j));
            let mut content = DisplayList::new();
            content.push_rect(solid(rect(x, y, x + 600.0, y + 450.0), Color::WHITE));
            for k in 0..5u8 {
                let (cx, cy) = (x + 20.0 + 90.0 * f32::from(k), y + 40.0);
                let c = color([40 * k, 50 * j, 50 * i]);
                content.push_rect(solid(rect(cx, cy, cx + 60.0, cy + 300.0), c));
            }
            list.push_layer(layer(content, 0.9));
        }
    }
    list
}

const S20_SIZE: (f32, f32) = (1920.0, 1080.0);
/// Byte của một target 600 × 450 px.
const ONE: u64 = 600 * 450 * 4;

/// Ngân sách của ADR 0019 mục 6: 21.600.000 B (20 target) xuống 1.080.000 B (một target), 40 pass; khung sau dùng lại
/// chính target đó.
#[test]
fn s20_uses_one_target() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    let Some(mut rig) = Rig::new() else {
        return;
    };
    for (frame, created) in [(1, 1), (2, 0)] {
        let (_, work) = rig.draw(&s20(), S20_SIZE, 1.0, Color::WHITE);
        println!(
            "MEASURED S20 khung {frame}: created={} peak={} pool={} passes={}",
            work.targets_created,
            work.transient_peak_bytes,
            rig.r.gpu.pool_bytes().1,
            work.passes
        );
        assert_eq!(work.layers, 20, "khung {frame}: mọi lớp có target");
        assert_eq!(work.targets_created, created, "khung {frame}: texture tạo");
        assert_eq!(rig.r.gpu.pool_bytes().1, ONE, "khung {frame}: byte vật lý");
        let stats = rig.r.resource_stats();
        assert_eq!(stats.gpu_layer_bytes, ONE, "khung {frame}: thống kê");
        assert!(stats.gpu_bytes_held >= ONE, "khung {frame}: tổng");
        assert_eq!(work.transient_peak_bytes, ONE, "khung {frame}: đỉnh");
        assert_eq!(work.passes, 40, "khung {frame}: pass");
    }
}

/// Một nút con của cảnh ngẫu nhiên.
struct Sibling {
    kind: usize,
    at: (f32, f32),
    size: (f32, f32),
    color: Color,
}

impl Sibling {
    fn random(rng: &mut Rng, snap: bool) -> Self {
        let mut at = (rng.range(-10.0, 130.0), rng.range(-10.0, 90.0));
        if snap {
            at = (at.0.round(), at.1.round());
        }
        Self {
            kind: rng.below(6),
            at,
            size: [(64.0, 48.0), (40.0, 56.0)][rng.below(2)],
            color: Color::rgb(rng.range(0.0, 1.0), rng.range(0.0, 1.0), 0.4),
        }
    }

    fn push(&self, list: &mut DisplayList) {
        let ((x, y), (w, h)) = (self.at, self.size);
        let mut content = list_of(&[
            solid(rect(x, y, x + w, y + h), self.color),
            solid(rect(x + 8.0, y + 6.0, x + w - 9.0, y + 20.0), Color::WHITE),
        ]);
        let effects = |effects: Vec<Effect>, content| {
            layer(content, 0.8)
                .with_effects(effects)
                .expect("chuỗi hợp lệ")
        };
        let shadow = |dx| Effect::from(DropShadow::new(Point::new(dx, 3.0), 2.0, Color::BLACK));
        match self.kind {
            0 | 1 => list.push_layer(layer(content, 0.7)),
            2 => {
                // Nội dung viewport ở toạ độ riêng của nó, có path (4 mẫu ở `Auto`).
                let mut inner = list_of(&[solid(rect(5.0, 5.0, w - 9.5, 30.0), self.color)]);
                inner.push_path(triangle((4.0, 8.0), self.color));
                let area = rect(x, y, x + w, y + h);
                let clear = Color::new(0.2, 0.3, 0.1, 0.6);
                list.push_viewport(ViewportPrimitive::new(area, clear, inner));
            }
            3 => {
                content.push_path(triangle((x + 5.0, y + 5.0), Color::BLACK));
                list.push_layer(layer(content, 0.6));
            }
            4 => list.push_layer(effects(vec![Effect::from(Blur::new(2.0))], content)),
            // Một bóng: ảnh cuối nằm ở target trung gian. Hai bóng: ở target nội dung.
            _ => {
                let mut chain = vec![shadow(2.0)];
                if w > h {
                    chain.push(shadow(-4.0));
                }
                list.push_layer(effects(chain, content));
            }
        }
    }
}

fn triangle((x, y): (f32, f32), c: Color) -> PathPrimitive {
    let mut path = PathBuilder::new();
    path.move_to(Point::new(x, y + 4.0));
    path.line_to(Point::new(x + 27.0, y));
    path.line_to(Point::new(x + 19.5, y + 21.0));
    path.close();
    PathPrimitive::fill(path.finish().expect("tam giác"), FillRule::NonZero, c)
}

/// Mỗi đường của khung (D; F, P, C khi có `R`), mọi chế độ mẫu, lớp thường, lớp có hiệu ứng, viewport chồng nhau và hình
/// của lớp chính xen giữa: ảnh dùng chung ô bằng từng byte ảnh mỗi target một ô, qua nhiều khung.
#[test]
fn shared_targets_change_no_pixel() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    let mut paths = std::collections::BTreeMap::<String, usize>::new();
    let (mut split, mut fewer, mut four) = (0, 0, 0);
    for seed in 0..18_u64 {
        let msaa = [Msaa::Off, Msaa::Auto, Msaa::X4][(seed % 3) as usize];
        let config = OffscreenConfig::new()
            .with_msaa(msaa)
            .with_retained_target(seed % 2 == 0);
        let (Some(mut shared), Some(mut apart)) =
            (Rig::with_config(config), Rig::with_config(config))
        else {
            return;
        };
        let mut rng = Rng::new(0x5A4E + seed);
        let scale = [1.0, 1.25, 1.5][(seed / 3 % 3) as usize];
        let clear = Color::new(0.9, 0.8, 0.7, [1.0, 0.4][(seed / 2 % 2) as usize]);
        let nodes: Vec<Sibling> = (0..4 + rng.below(4))
            .map(|_| Sibling::random(&mut rng, scale == 1.0))
            .collect();
        let mut marks = [(20.0, 20.0, 0.1), (120.0, 80.0, 0.6)];
        for step in 0..6 {
            // Khung 3 không đổi (C); khung khác đổi một dấu, khung 5 cả hai.
            if step != 3 {
                marks[step % 2].2 = rng.range(0.0, 1.0);
            }
            if step == 5 {
                marks[0].2 = rng.range(0.0, 1.0);
            }
            let mut list = DisplayList::new();
            let mut part = |key: u64, content: DisplayList| {
                list.push_segment(SegmentPrimitive::new(SegmentKey(key), content));
            };
            for (i, node) in nodes.iter().enumerate() {
                let mut content = DisplayList::new();
                node.push(&mut content);
                let (x, y) = node.at;
                let bar = rect(x + 3.0, y + 25.0, x + 50.0, y + 31.0);
                content.push_rect(solid(bar, Color::new(0.1, 0.1, 0.8, 0.5)));
                part(i as u64, content);
            }
            for (i, (x, y, shade)) in marks.into_iter().enumerate() {
                let mark = solid(rect(x, y, x + 9.0, y + 9.0), Color::rgb(shade, 0.4, 0.2));
                part(100 + i as u64, list_of(&[mark]));
            }
            let size = (180.0, 130.0);
            let (got, work) =
                share_hooks::splitting_freely(|| shared.draw(&list, size, scale, clear));
            let (want, plain) =
                share_hooks::without_sharing(|| apart.draw(&list, size, scale, clear));
            let what = format!("seed {seed} khung {step} {msaa:?} {:?}", work.render_path);
            same(&got, &want, &what);
            assert_eq!(work.render_path, plain.render_path, "{what}");
            assert_eq!(work.layers, plain.layers, "{what}");
            let pools = [&shared, &apart].map(|rig| rig.r.gpu.pool_bytes().1);
            assert!(pools[0] <= pools[1], "{what}: byte {pools:?}");
            assert!(
                work.transient_peak_bytes <= plain.transient_peak_bytes,
                "{what}"
            );
            // Cắt chỉ khi bớt byte.
            if work.passes > plain.passes {
                split += 1;
                assert!(msaa != Msaa::X4, "{what}: gốc 4 mẫu bị cắt");
            }
            fewer += usize::from(pools[0] < pools[1]);
            four += usize::from(msaa == Msaa::X4 && pools[0] < pools[1]);
            *paths.entry(format!("{:?}", work.render_path)).or_default() += 1;
        }
    }
    println!("MEASURED dùng chung: {split} khung cắt, {fewer} bớt byte ({four} ở X4), {paths:?}");
    assert!(split >= 10 && fewer >= 20, "cắt {split}, bớt byte {fewer}");
    assert_eq!(paths.len(), 4, "đủ bốn đường: {paths:?}");
}

/// Nhiều lớp nhỏ: cắt chỉ bớt được ít byte cho mỗi pass thêm, dù tổng có lớn, nên giữ một pass gốc.
#[test]
fn small_siblings_keep_one_root_pass() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    let Some(mut rig) = Rig::new() else {
        return;
    };
    for (count, side) in [(20u8, 40.0), (100, 150.0)] {
        let mut list = DisplayList::new();
        for i in 0..count {
            let (x, y) = (90.0 * f32::from(i % 20), 170.0 * f32::from(i / 20));
            let content = list_of(&[
                solid(rect(x, y, x + side, y + side), Color::WHITE),
                solid(rect(x + 5.0, y + 5.0, x + 25.0, y + 25.0), Color::BLACK),
            ]);
            list.push_layer(layer(content, 0.5));
        }
        let (_, work) = rig.draw(&list, S20_SIZE, 1.0, Color::WHITE);
        let count = u32::from(count);
        assert_eq!((work.layers, work.passes), (count, count + 1), "{side}");
    }
}

/// Hai lớp khác cỡ: cắt không bớt byte nào, nên giữ một pass gốc.
#[test]
fn equal_bytes_keep_one_root_pass() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    let Some(mut rig) = Rig::new() else {
        return;
    };
    let mut list = DisplayList::new();
    for (x, w) in [(5.0, 60.0), (30.0, 70.0)] {
        let r = rect(x, 10.0, x + w, 60.0);
        let half = rect(x, 10.0, x + 20.0, 40.0);
        let content = list_of(&[solid(r, Color::WHITE), solid(half, Color::BLACK)]);
        list.push_layer(layer(content, 0.5));
    }
    let (_, work) = rig.draw(&list, (120.0, 80.0), 1.0, Color::WHITE);
    assert_eq!((work.layers, work.passes), (2, 3));
    assert_eq!(work.targets_created, 2);
}

/// Ô 3D trong lớp chính, trong lớp và trong viewport, xen với lớp và viewport cùng cỡ: ảnh dùng chung ô bằng từng byte ảnh mỗi
/// target một ô. Pass 3D của một cây con đi cùng cây con đó khi pass gốc bị cắt.
#[test]
fn shared_targets_with_3d_cells_change_no_pixel() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    let (mut split, mut partial) = (0, 0);
    for (msaa, retained, scale) in [
        (Msaa::Off, false, 1.0),
        (Msaa::Off, true, 1.25),
        (Msaa::Auto, true, 1.0),
        (Msaa::X4, true, 1.5),
    ] {
        let config = OffscreenConfig::new()
            .with_msaa(msaa)
            .with_retained_target(retained);
        let (Some(mut shared), Some(mut apart)) =
            (Rig::with_config(config), Rig::with_config(config))
        else {
            return;
        };
        let meshes =
            [&mut shared, &mut apart].map(|rig| rig.r.create_mesh(&cube(1.0)).expect("lưới"));
        let scene = |mesh, turn: f32, shade: f32| {
            let mut list = DisplayList::new();
            for i in 0..6u8 {
                let (x, y) = (4.0 + 26.0 * f32::from(i), 6.0 + 9.0 * f32::from(i));
                let turn = turn + f32::from(i);
                let area = rect(x, y, x + 48.0, y + 40.0);
                let back = Color::rgb(0.15 * f32::from(i), 0.5, 0.7);
                let mut part = DisplayList::new();
                match i % 3 {
                    // Ô 3D trong lớp: hộp của lớp là hộp của nền.
                    0 => {
                        let mut content = list_of(&[solid(area, back)]);
                        let cell = rect(x + 6.0, y + 4.0, x + 40.0, y + 34.0);
                        content.push(scene3d(small_scene(mesh, cell, turn)));
                        part.push_layer(layer(content, 0.7));
                    }
                    1 => {
                        let mut content = list_of(&[solid(rect(3.0, 3.0, 30.0, 20.0), back)]);
                        let cell = rect(8.0, 2.0, 44.0, 36.0);
                        content.push(scene3d(small_scene(mesh, cell, turn)));
                        let clear = Color::new(0.2, 0.3, 0.1, 0.6);
                        part.push_viewport(ViewportPrimitive::new(area, clear, content));
                    }
                    _ => part.push(scene3d(small_scene(mesh, area, turn))),
                }
                part.push_rect(solid(
                    rect(x + 3.0, y + 25.0, x + 60.0, y + 31.0),
                    Color::new(0.1, 0.1, 0.8, 0.5),
                ));
                list.push_segment(SegmentPrimitive::new(SegmentKey(u64::from(i)), part));
            }
            let mark = solid(rect(8.0, 8.0, 17.0, 17.0), Color::rgb(shade, 0.4, 0.2));
            list.push_segment(SegmentPrimitive::new(SegmentKey(9), list_of(&[mark])));
            list
        };
        for (step, (turn, shade)) in [(0.3, 0.1), (0.3, 0.9), (0.3, 0.9), (0.8, 0.9)]
            .into_iter()
            .enumerate()
        {
            let size = (240.0, 160.0);
            let list = scene(meshes[0], turn, shade);
            let (got, work) =
                share_hooks::splitting_freely(|| shared.draw(&list, size, scale, Color::WHITE));
            let list = scene(meshes[1], turn, shade);
            let (want, plain) =
                share_hooks::without_sharing(|| apart.draw(&list, size, scale, Color::WHITE));
            let what = format!("{msaa:?} R {retained} khung {step} {:?}", work.render_path);
            same(&got, &want, &what);
            assert_eq!(work.render_path, plain.render_path, "{what}");
            split += u32::from(work.passes > plain.passes);
            let path = work.render_path;
            partial += u32::from(path == Some(crate::profile::RenderPath::RetainedPartial));
        }
    }
    println!("MEASURED dùng chung có ô 3D: {split} khung cắt, {partial} khung P");
    assert!(split >= 4 && partial >= 2, "cắt {split}, P {partial}");
}

/// Hai bên ngưỡng 512 KiB mỗi pass thêm: hai lớp chồng nhau, target 512 × 256 px thì cắt, thấp hơn một hàng pixel thì không, và
/// ảnh cả hai bên bằng từng byte ảnh của bộ vẽ không dùng chung target.
#[test]
fn both_sides_of_the_split_threshold_draw_the_same_image() {
    let _watchdog = crate::gpu::test_watchdog();
    let _hooks = Hooks::new();
    let (Some(mut shared), Some(mut apart)) = (Rig::new(), Rig::new()) else {
        return;
    };
    for (height, passes, targets) in [(256.0, 4, 1), (255.0, 3, 2)] {
        let mut list = DisplayList::new();
        for (x, y, color) in [
            (10.0, 10.0, Color::rgb(0.9, 0.2, 0.1)),
            (60.0, 40.0, Color::rgb(0.1, 0.3, 0.9)),
        ] {
            let content = list_of(&[
                solid(rect(x, y, x + 512.0, y + height), color),
                solid(rect(x + 30.0, y + 30.0, x + 200.0, y + 90.0), Color::BLACK),
            ]);
            list.push_layer(layer(content, 0.5));
        }
        let size = (600.0, 320.0);
        let (got, work) = shared.draw(&list, size, 1.0, Color::WHITE);
        let (want, plain) =
            share_hooks::without_sharing(|| apart.draw(&list, size, 1.0, Color::WHITE));
        assert_eq!((work.passes, plain.passes), (passes, 3), "cao {height}");
        assert_eq!(work.targets_created, targets, "cao {height}");
        same(&got, &want, &format!("cao {height}"));
    }
}
