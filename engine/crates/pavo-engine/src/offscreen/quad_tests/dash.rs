//! Viền nét đứt của lệnh vẽ nhóm (`with_outline_dash`, ADR 0023 mục 9): vị trí từng nét, tham chiếu CPU `Placed::dashes`, nét nối qua
//! hai lô, nét nhỏ hơn pixel, và giá trị không có tác dụng hay sai.

use super::look::{SHADE, draw_with, lots_and_hidden};
use super::*;

const BLUE_PIXEL: [u8; 4] = [0, 0, 255, 255];
const RED_PIXEL: [u8; 4] = [255, 0, 0, 255];

/// Camera đặt điểm bản đồ (x, y) đúng ở pixel (x, y) khi tỷ lệ là 1.
fn plain_camera() -> Camera2d {
    Camera2d::new([48.0, 32.0], 1.0)
}

/// Hình 40 × 20 ở 28..68 × 22..42, viền 2, nét 6 hở 4: mỗi cạnh đúng số chu kỳ nguyên, mọi mép nét trùng biên pixel. Nửa nét ở hai đầu
/// cạnh, nên góc luôn liền. Nhóm chọn cạnh: cạnh không viền không có nét, và không đổi nét của cạnh khác.
#[test]
fn every_edge_starts_and_ends_with_half_a_dash() {
    for msaa in [Msaa::Off, Msaa::X4] {
        let Some(mut r) = renderer_with(false, msaa) else {
            return;
        };
        let quad = Quad::new([48.0, 32.0], [40.0, 20.0], BLUE);
        let group = r.create_quads(&[quad]).expect("create");
        // Vị trí dọc cạnh, tính từ đầu cạnh: nét ở 0..3, 7..13, 17..23, ...
        let drawn = |along: u32| (along + 3) % 10 < 6;
        for edges in [
            QuadEdges::ALL,
            QuadEdges::TOP,
            QuadEdges::RIGHT | QuadEdges::BOTTOM,
        ] {
            r.set_quad_edges(group, 0, &[edges]).expect("edges");
            for seamless in [false, true] {
                let quads = QuadGroupPrimitive::new(group, full(), plain_camera())
                    .with_seamless(seamless)
                    .with_outline(2.0, RED)
                    .with_outline_dash(6.0, 4.0);
                let image = draw(&mut r, &list_of(quads));
                for (x, y) in (0..40).flat_map(|x| (0..20).map(move |y| (x, y))) {
                    let has = |edge, near: bool| near && edges.contains(edge);
                    let across = has(QuadEdges::TOP, y < 2) || has(QuadEdges::BOTTOM, y >= 18);
                    let down = has(QuadEdges::LEFT, x < 2) || has(QuadEdges::RIGHT, x >= 38);
                    let ink = (across && drawn(x)) || (down && drawn(y));
                    assert_eq!(
                        image.pixel(28 + x, 22 + y),
                        if ink { RED_PIXEL } else { BLUE_PIXEL },
                        "{msaa:?} {edges:?} seamless {seamless}: {x},{y}"
                    );
                }
            }
        }
    }
}

/// Bốn hình rời nhau, mỗi hình xoay thêm `turn`: lớn, mờ, nhỏ, và hẹp hơn hai lần bề rộng viền.
fn apart(turn: f32) -> Vec<Quad> {
    [
        ([20.3, 16.2], [24.0, 17.0], 1.0),
        ([64.4, 19.1], [31.0, 21.0], 0.6),
        ([21.0, 47.2], [15.0, 13.0], 1.0),
        ([66.2, 50.3], [37.0, 3.1], 1.0),
    ]
    .map(|(center, size, alpha)| {
        Quad::new(center, size, Color::new(0.0, 0.3, 1.0, alpha)).with_rotation(turn)
    })
    .to_vec()
}

fn some_edges(i: usize) -> QuadEdges {
    [
        QuadEdges::ALL.without(QuadEdges::LEFT),
        QuadEdges::TOP | QuadEdges::RIGHT,
        QuadEdges::BOTTOM,
        QuadEdges::ALL,
    ][i % 4]
}

/// Vẽ `quads` theo `look` rồi so với tham chiếu CPU: mọi kênh (tuyến tính) lệch không quá `limit`, tổng mực lệch dưới `total` phần.
/// Trả về mức lệch lớn nhất của một kênh.
fn compare(
    r: &mut OffscreenRenderer,
    group: QuadGroupHandle,
    quads: &[Quad],
    scale: f32,
    look: Look,
    [limit, total]: [f64; 2],
) -> f64 {
    let camera = plain_camera();
    let list = list_of(draw_with(group, camera, look));
    let image = r
        .render(&list, SIZE, scale, Color::BLACK, None)
        .expect("render");
    let expected = reference_with(quads, full(), &camera, scale, Color::BLACK, look);
    let light = |code: &u8| srgb_to_linear(f64::from(*code) / 255.0);
    let pairs = image.rgba.iter().zip(&expected.rgba);
    let worst = pairs
        .map(|(a, b)| (light(a) - light(b)).abs())
        .fold(0.0, f64::max);
    let at = format!("{quads:?} {look:?} x{scale}");
    assert!(worst <= limit, "{at}: lệch {worst}");
    let ink = |image: &Image| -> f64 { image.rgba.chunks(4).map(|p| light(&p[0])).sum() };
    let (drawn, exact) = (ink(&image), ink(&expected));
    assert!(
        (drawn - exact).abs() < total * exact,
        "{at}: tổng mực {drawn} thay vì {exact}"
    );
    worst
}

/// Khớp diện tích đúng của từng nét. Không xoay: tới mức làm tròn 8 bit. Xoay: dải viền và nét được đo bằng cửa sổ 1 px dọc trục của
/// hình thay cho diện tích đúng, nên từng pixel lệch thêm một ít; tổng màu mực thì không.
#[test]
fn dashes_match_the_cpu_reference() {
    for msaa in [Msaa::Off, Msaa::X4] {
        let Some(mut r) = renderer_with(false, msaa) else {
            return;
        };
        for (turn, limit) in [(0.0, 0.02), (0.3, 0.12), (0.785, 0.12), (-1.2, 0.12)] {
            let quads = apart(turn);
            let mut furthest = 0.0_f64;
            let group = r.create_quads(&quads).expect("create");
            for edges in [None, Some(some_edges as fn(usize) -> QuadEdges)] {
                if let Some(edges) = edges {
                    let edges: Vec<_> = (0..quads.len()).map(edges).collect();
                    r.set_quad_edges(group, 0, &edges).expect("edges");
                }
                for (dash, scale, min_size) in [
                    ([6.0, 4.0], 1.0, 0.0),
                    ([7.0, 2.5], 1.5, 0.0),
                    ([6.0, 7.0], 1.0, 6.3),
                ] {
                    let look = Look {
                        min_size,
                        outline: Some((1.7, RED)),
                        dash: Some(dash),
                        edges,
                        ..Look::default()
                    };
                    let limits = [limit, 0.01];
                    furthest = furthest.max(compare(&mut r, group, &quads, scale, look, limits));
                }
            }
            r.destroy_quads(group).expect("destroy");
            println!("{msaa:?} xoay {turn}: pixel lệch nhất {furthest:.3} (tuyến tính)");
        }
    }
}

/// Bề rộng viền bằng nửa nét cộng khoảng hở: ở góc, mép trong của viền và đầu nét thứ hai rơi vào cùng một pixel mà không chồng
/// nhau. Cạnh dài đúng số chu kỳ nguyên, hình dịch từng phần tư pixel. Nửa nét ngắn hơn 1 px thì cửa sổ ở mép hình thấy cả phần
/// ngoài hình, nên ca cuối có mức chặn riêng. Khoảng hở 1 px xoay 45° gần cộng hưởng với lưới pixel: tổng mực lệch tới 1,4 %, đổi
/// dấu khi dịch hình.
#[test]
fn a_dash_that_starts_where_the_corner_ends_matches_the_cpu_reference() {
    for msaa in [Msaa::Off, Msaa::X4] {
        let Some(mut r) = renderer_with(false, msaa) else {
            return;
        };
        for (turn, limit) in [(0.0, 0.02), (0.3, 0.12), (0.785, 0.12), (-1.2, 0.12)] {
            let mut furthest = 0.0_f64;
            for (width, dash, scale, size, least) in [
                (3.0, [4.0, 1.0], 1.0, [40.0, 20.0], 0.0),
                (3.0, [3.0, 1.5], 1.0, [45.0, 18.0], 0.0),
                (4.0, [4.0, 2.0], 1.0, [42.0, 24.0], 0.0),
                (3.0, [2.0, 2.0], 1.5, [40.0, 20.0], 0.0),
                (1.5, [1.0, 1.0], 1.0, [40.0, 20.0], 0.08),
            ] {
                let limits = [
                    f64::max(limit, least),
                    if turn == 0.0 { 0.01 } else { 0.015 },
                ];
                for shift in [0.0, 0.25, 0.5, 0.75] {
                    let center = [48.0 + shift, 32.0 + shift];
                    let quads = [Quad::new(center, size, BLUE).with_rotation(turn)];
                    let group = r.create_quads(&quads).expect("create");
                    for edges in [None, Some(some_edges as fn(usize) -> QuadEdges)] {
                        if let Some(edges) = edges {
                            r.set_quad_edges(group, 0, &[edges(0)]).expect("edges");
                        }
                        let look = Look {
                            outline: Some((width, RED)),
                            dash: Some(dash),
                            edges,
                            ..Look::default()
                        };
                        furthest =
                            furthest.max(compare(&mut r, group, &quads, scale, look, limits));
                    }
                    r.destroy_quads(group).expect("destroy");
                }
            }
            println!("góc, {msaa:?} xoay {turn}: pixel lệch nhất {furthest:.3} (tuyến tính)");
        }
    }
}

/// Hai lô chung cạnh, chỉ viền ngoài, `seamless`: nét chạy liền qua chỗ hai lô gặp nhau, như trên một hình gấp đôi.
#[test]
fn dashes_run_on_from_one_quad_to_the_next() {
    let Some(mut r) = renderer() else { return };
    for turn in [0.0_f32, 0.4] {
        let (sin, cos) = f64::from(turn).sin_cos();
        let lot = |along: f64| {
            let center = [48.0 + along * cos, 32.0 + along * sin];
            Quad::new(center, [20.0, 20.0], BLUE).with_rotation(turn)
        };
        let lots = r.create_quads(&[lot(-10.0), lot(10.0)]).expect("create");
        let outside = [
            QuadEdges::ALL.without(QuadEdges::RIGHT),
            QuadEdges::ALL.without(QuadEdges::LEFT),
        ];
        r.set_quad_edges(lots, 0, &outside).expect("edges");
        let whole = Quad::new([48.0, 32.0], [40.0, 20.0], BLUE).with_rotation(turn);
        let whole = r.create_quads(&[whole]).expect("create");
        let [image, expected] = [lots, whole].map(|group| {
            let quads = QuadGroupPrimitive::new(group, full(), plain_camera())
                .with_seamless(true)
                .with_outline(2.0, RED)
                .with_outline_dash(6.0, 4.0);
            draw(&mut r, &list_of(quads))
        });
        let mut reds = 0;
        for (x, y) in (0..96).flat_map(|x| (0..64).map(move |y| (x, y))) {
            let (dx, dy) = (f64::from(x) - 47.5, f64::from(y) - 31.5);
            let local = [dx * cos + dy * sin, dy * cos - dx * sin];
            // Pixel có tâm trong hình: ngoài mép còn chấm đậm của `seamless`.
            if local[0].abs() < 20.0 && local[1].abs() < 10.0 {
                let (a, b) = (image.pixel(x, y), expected.pixel(x, y));
                let diff = (0..4).map(|c| a[c].abs_diff(b[c])).max();
                assert!(diff <= Some(2), "xoay {turn}, {x},{y}: {a:?} thay vì {b:?}");
                reds += usize::from(b == RED_PIXEL);
            }
        }
        // Viền liền có 224 pixel.
        assert!((40..180).contains(&reds), "xoay {turn}: {reds} pixel mực");
    }
}

/// Nét nhỏ hơn pixel nhạt đều thành màu trung bình ở mọi vị trí lẻ, nên không nhấp nháy khi dịch hay thu nhỏ. Cả khi số nét
/// không đếm nổi.
#[test]
fn dashes_below_a_pixel_blend_evenly() {
    let Some(mut r) = renderer() else { return };
    let quad = Quad::new([48.0, 32.0], [60.0, 40.0], Color::BLACK);
    let group = r.create_quads(&[quad]).expect("create");
    for (length, gap) in [(0.15, 0.05), (0.03, 0.01), (3e-20, 1e-20)] {
        for shift in [0.0, 0.3, 0.71] {
            let camera = Camera2d::new([48.0 + shift, 32.0], 1.0);
            let quads = QuadGroupPrimitive::new(group, full(), camera)
                .with_outline(3.0, RED)
                .with_outline_dash(length, gap);
            let image = draw(&mut r, &list_of(quads));
            for x in 24..72 {
                let ink = srgb_to_linear(f64::from(image.pixel(x, 13)[0]) / 255.0);
                assert!(
                    (ink - 0.75).abs() < 0.06,
                    "nét {length}, dịch {shift}, x {x}: {ink}"
                );
            }
        }
    }
}

/// Hình đục chung cạnh, `seamless` và viền nét đứt: khoảng hở là màu hình, không lộ nền trắng.
#[test]
fn gaps_show_the_quad_and_not_the_background() {
    let Some(mut r) = renderer() else { return };
    let quads: Vec<_> = (0..48)
        .map(|i| {
            let at = [f64::from(i % 8) * 9.0 + 16.5, f64::from(i / 8) * 8.0 + 12.0];
            Quad::new(at, [9.0, 8.0], Color::BLACK)
        })
        .collect();
    let group = r.create_quads(&quads).expect("create");
    let camera = plain_camera().with_rotation(0.13);
    let quads = QuadGroupPrimitive::new(group, full(), camera)
        .with_seamless(true)
        .with_outline(1.0, RED)
        .with_outline_dash(3.0, 2.0);
    let image = draw(&mut r, &list_of(quads));
    let inside: Vec<_> = (24..72)
        .flat_map(|x| (20..44).map(move |y| (x, y)))
        .map(|(x, y)| image.pixel(x, y))
        .collect();
    assert_eq!(inside.iter().map(|p| p[1]).max(), Some(0), "lộ nền");
    let solid = draw(&mut r, &list_of(quads.with_outline_dash(3.0, 0.0)));
    assert_ne!(image.max_channel_diff(&solid), Some(0), "không có nét đứt");
}

/// Khoảng hở 0, hay không có viền: ảnh giống TỪNG BYTE khi không đặt. Độ dài nét 0: như không viền. Không tải byte nhóm nào, khung
/// không thêm byte, lượt vẽ hay buffer; đổi nét làm hỏng đúng ô của nhóm.
#[test]
fn dashes_without_effect_change_no_byte_and_cost_nothing() {
    for msaa in [Msaa::Off, Msaa::X4] {
        let Some(mut r) = renderer_with(true, msaa) else {
            return;
        };
        let quads = lots_and_hidden();
        let camera = Camera2d::new([36.3, 22.6], 1.3).with_rotation(0.7);
        let view = rect(10.0, 10.0, 60.0, 40.0);
        for edged in [false, true] {
            let group = r.create_quads(&quads).expect("create");
            if edged {
                let edges: Vec<_> = (0..quads.len()).map(some_edges).collect();
                r.set_quad_edges(group, 0, &edges).expect("edges");
            }
            let bare = QuadGroupPrimitive::new(group, view, camera);
            let lined = bare.with_outline(1.7, SHADE);
            let uploaded = r.gpu.quad_bytes_uploaded();
            let unlined = draw(&mut r, &list_of(bare));
            let solid = draw(&mut r, &list_of(lined));
            let cost = |r: &OffscreenRenderer| {
                let stats = r.last_frame_stats();
                (stats.instance_bytes, stats.batches, stats.buffers_created)
            };
            let usual = cost(&r);
            let zero = draw(&mut r, &list_of(lined.with_outline_dash(5.0, 0.0)));
            assert_eq!(zero.max_channel_diff(&solid), Some(0), "khoảng hở 0");
            let none = draw(&mut r, &list_of(bare.with_outline_dash(5.0, 3.0)));
            assert_eq!(none.max_channel_diff(&unlined), Some(0), "không viền");
            let empty = draw(&mut r, &list_of(lined.with_outline_dash(0.0, 3.0)));
            let diff = empty.max_channel_diff(&unlined);
            assert!(diff.is_some_and(|d| d <= 1), "nét dài 0: {diff:?}");
            let dashed = draw(&mut r, &list_of(lined.with_outline_dash(3.0, 2.0)));
            assert_ne!(dashed.max_channel_diff(&solid), Some(0), "{msaa:?}");
            assert_eq!(cost(&r), usual);
            assert_eq!(r.last_damage().px_merged, 60 * 40);
            assert_eq!(r.gpu.quad_bytes_uploaded(), uploaded);
        }
        assert_eq!(skipped(&r), (0, 0));
    }
}

/// Số âm hay không hữu hạn, và số tràn khi nhân tỷ lệ: bỏ lệnh vẽ và đếm, có viền hay không.
#[test]
fn bad_dashes_skip_the_group() {
    let Some(mut r) = renderer() else { return };
    let quad = Quad::new([48.0, 32.0], [20.0, 20.0], BLUE);
    let group = r.create_quads(&[quad]).expect("create");
    let bare = QuadGroupPrimitive::new(group, full(), plain_camera());
    let mut expected = 0;
    for bad in [-1.0, f32::NAN, f32::INFINITY] {
        for quads in [bare, bare.with_outline(2.0, RED)] {
            for quads in [
                quads.with_outline_dash(bad, 4.0),
                quads.with_outline_dash(6.0, bad),
                quads.with_outline_dash(bad, 0.0),
            ] {
                let image = draw(&mut r, &list_of(quads));
                expected += 1;
                assert_eq!(skipped(&r), (expected, 0), "{quads:?}");
                assert_eq!(image.pixel(48, 32), [255; 4]);
            }
        }
    }
    let huge = bare.with_outline_dash(f32::MAX, f32::MAX);
    draw(&mut r, &list_of(huge));
    assert_eq!(skipped(&r), (expected + 1, 0), "tràn f32");
}
