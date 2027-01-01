//! Test đơn vị của path: dựng, giới hạn, lưới tô và nét, mô hình công.

use lyon_tessellation::Orientation;

use super::builder::Segment;
use super::mesh::MeshLimits;
use super::prepare::flatten_steps;
use super::work::{
    MAX_FLATTEN_STEPS, MAX_MESH_INDICES, MAX_MESH_VERTICES, MIN_TOLERANCE, PairCount,
    fill_lyon_units, stroke_extra_steps, stroke_front_units, stroke_lyon_units, weights,
};
use super::*;
use crate::error::Error;
use crate::geometry::Point;

fn pt(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn vertex_cap(max_vertices: usize) -> MeshLimits {
    MeshLimits {
        max_vertices,
        max_indices: usize::MAX,
        ..MeshLimits::DEFAULT
    }
}

fn square(x: f32, y: f32, side: f32, clockwise: bool) -> [Point; 4] {
    let corners = [
        pt(x, y),
        pt(x + side, y),
        pt(x + side, y + side),
        pt(x, y + side),
    ];
    if clockwise {
        corners
    } else {
        [corners[0], corners[3], corners[2], corners[1]]
    }
}

fn add_polygon(builder: &mut PathBuilder, corners: &[Point]) {
    builder.move_to(corners[0]);
    for c in &corners[1..] {
        builder.line_to(*c);
    }
    builder.close();
}

fn area(mesh: &Mesh) -> f32 {
    mesh.indices
        .chunks(3)
        .map(|t| {
            let [a, b, c] = [t[0], t[1], t[2]].map(|i| mesh.positions[i as usize]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).abs() / 2.0
        })
        .sum()
}

fn bounds(mesh: &Mesh) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in &mesh.positions {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    }
    b
}

fn simple_square() -> Path {
    let mut b = PathBuilder::new();
    add_polygon(&mut b, &square(0.0, 0.0, 100.0, true));
    b.finish().expect("path")
}

fn line(a: Point, b: Point) -> Path {
    let mut builder = PathBuilder::new();
    builder.move_to(a).line_to(b);
    builder.finish().expect("path")
}

#[test]
fn rejects_empty_single_point_and_coincident_paths() {
    assert!(matches!(
        PathBuilder::new().finish(),
        Err(Error::InvalidPath(_))
    ));
    let mut only_move = PathBuilder::new();
    only_move.move_to(pt(1.0, 1.0));
    assert!(only_move.finish().is_err());
    let mut same = PathBuilder::new();
    same.move_to(pt(5.0, 5.0)).line_to(pt(5.0, 5.0));
    assert!(same.finish().is_err());
    let mut same_curve = PathBuilder::new();
    same_curve
        .move_to(pt(5.0, 5.0))
        .cubic_to(pt(5.0, 5.0), pt(5.0, 5.0), pt(5.0, 5.0))
        .close();
    assert!(same_curve.finish().is_err());
    let mut move_close = PathBuilder::new();
    move_close.move_to(pt(1.0, 1.0)).close();
    assert!(move_close.finish().is_err());
}

#[test]
fn rejects_non_finite_and_huge_coordinates() {
    for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 2.0e6, -2.0e6] {
        let mut b = PathBuilder::new();
        b.move_to(pt(0.0, 0.0)).line_to(pt(bad, 1.0));
        assert!(b.finish().is_err(), "{bad}");
        let mut b = PathBuilder::new();
        b.move_to(pt(0.0, 0.0)).quad_to(pt(1.0, bad), pt(2.0, 2.0));
        assert!(b.finish().is_err(), "{bad}");
        let mut b = PathBuilder::new();
        b.move_to(pt(0.0, 0.0))
            .cubic_to(pt(1.0, 1.0), pt(2.0, 2.0), pt(bad, 3.0));
        assert!(b.finish().is_err(), "{bad}");
        let mut b = PathBuilder::new();
        b.move_to(pt(bad, 0.0)).line_to(pt(1.0, 1.0));
        assert!(b.finish().is_err(), "{bad}");
    }
}

#[test]
fn rejects_drawing_before_move_to_and_too_many_segments() {
    let mut b = PathBuilder::new();
    b.line_to(pt(1.0, 1.0));
    assert!(matches!(b.finish(), Err(Error::InvalidPath(_))));
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0));
    for i in 0..MAX_PATH_SEGMENTS {
        b.line_to(pt(i as f32, 1.0));
    }
    assert!(b.finish().is_err());
    let mut ok = PathBuilder::new();
    ok.move_to(pt(0.0, 0.0));
    for i in 0..MAX_PATH_SEGMENTS - 1 {
        ok.line_to(pt(i as f32, 1.0));
    }
    assert_eq!(
        ok.finish().expect("exactly at the limit").segment_count(),
        MAX_PATH_SEGMENTS
    );
}

#[test]
fn error_is_sticky_after_the_first_failure() {
    let mut b = PathBuilder::new();
    b.move_to(pt(f32::NAN, 0.0))
        .move_to(pt(0.0, 0.0))
        .line_to(pt(1.0, 1.0));
    assert!(b.finish().is_err());
}

#[test]
fn drawing_after_close_restarts_at_the_subpath_start() {
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(10.0, 0.0))
        .line_to(pt(10.0, 10.0))
        .close()
        .line_to(pt(0.0, 10.0))
        .line_to(pt(-10.0, 10.0));
    let path = b.finish().expect("path");
    // move, line, line, close, move ngầm, line, line
    assert_eq!(path.segment_count(), 7);
    assert!(path.fill_mesh(FillRule::NonZero, 1.0, 0.1).is_ok());
}

#[test]
fn fill_square_covers_its_area() {
    let mesh = simple_square()
        .fill_mesh(FillRule::NonZero, 1.0, 0.1)
        .expect("mesh");
    assert!((area(&mesh) - 10_000.0).abs() < 0.5);
    assert_eq!(bounds(&mesh), [0.0, 0.0, 100.0, 100.0]);
}

#[test]
fn scale_converts_dp_to_physical_pixels_once() {
    let mesh = simple_square()
        .fill_mesh(FillRule::NonZero, 1.5, 0.1)
        .expect("mesh");
    assert_eq!(bounds(&mesh), [0.0, 0.0, 150.0, 150.0]);
}

#[test]
fn even_odd_and_non_zero_differ_on_a_nested_same_direction_hole() {
    let mut b = PathBuilder::new();
    add_polygon(&mut b, &square(0.0, 0.0, 100.0, true));
    add_polygon(&mut b, &square(30.0, 30.0, 40.0, true));
    let path = b.finish().expect("path");
    let non_zero = area(&path.fill_mesh(FillRule::NonZero, 1.0, 0.1).expect("mesh"));
    let even_odd = area(&path.fill_mesh(FillRule::EvenOdd, 1.0, 0.1).expect("mesh"));
    assert!((non_zero - 10_000.0).abs() < 1.0, "{non_zero}");
    assert!((even_odd - 8_400.0).abs() < 1.0, "{even_odd}");
}

#[test]
fn opposite_direction_inner_square_is_a_hole_in_both_rules() {
    let mut b = PathBuilder::new();
    add_polygon(&mut b, &square(0.0, 0.0, 100.0, true));
    add_polygon(&mut b, &square(30.0, 30.0, 40.0, false));
    let path = b.finish().expect("path");
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        let a = area(&path.fill_mesh(rule, 1.0, 0.1).expect("mesh"));
        assert!((a - 8_400.0).abs() < 1.0, "{rule:?} {a}");
    }
}

#[test]
fn open_path_fill_closes_implicitly() {
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(100.0, 0.0))
        .line_to(pt(0.0, 100.0));
    let a = area(
        &b.finish()
            .expect("path")
            .fill_mesh(FillRule::NonZero, 1.0, 0.1)
            .expect("mesh"),
    );
    assert!((a - 5_000.0).abs() < 1.0);
}

#[test]
fn quadratic_and_cubic_curves_fill_close_to_their_analytic_area() {
    // Bán nguyệt bằng hai Bézier bậc 3 xấp xỉ vòng tròn bán kính 50: diện tích ~ pi r^2 / 2.
    let k = 0.552_284_8 * 50.0;
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .cubic_to(pt(0.0, -k), pt(50.0 - k, -50.0), pt(50.0, -50.0))
        .cubic_to(pt(50.0 + k, -50.0), pt(100.0, -k), pt(100.0, 0.0))
        .close();
    let a = area(
        &b.finish()
            .expect("path")
            .fill_mesh(FillRule::NonZero, 1.0, 0.05)
            .expect("mesh"),
    );
    let expected = std::f32::consts::PI * 50.0 * 50.0 / 2.0;
    assert!((a - expected).abs() / expected < 0.01, "{a} vs {expected}");
    // Parabol dưới đường nối hai đầu: diện tích = 2/3 * đáy * cao (cao = 25).
    let mut q = PathBuilder::new();
    q.move_to(pt(0.0, 0.0))
        .quad_to(pt(50.0, -50.0), pt(100.0, 0.0))
        .close();
    let a = area(
        &q.finish()
            .expect("path")
            .fill_mesh(FillRule::NonZero, 1.0, 0.05)
            .expect("mesh"),
    );
    assert!((a - 2.0 / 3.0 * 100.0 * 25.0).abs() < 5.0, "{a}");
}

#[test]
fn smaller_tolerance_and_larger_scale_make_more_vertices() {
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .cubic_to(pt(0.0, -60.0), pt(100.0, -60.0), pt(100.0, 0.0))
        .close();
    let path = b.finish().expect("path");
    let count = |scale, tolerance| {
        path.fill_mesh(FillRule::NonZero, scale, tolerance)
            .expect("mesh")
            .positions
            .len()
    };
    assert!(count(1.0, 0.01) > count(1.0, 1.0));
    assert!(count(2.0, 0.1) > count(1.0, 0.1));
}

#[test]
fn stroke_line_area_depends_on_cap() {
    let path = line(pt(0.0, 0.0), pt(100.0, 0.0));
    let base = StrokeStyle::new(10.0).expect("style");
    let butt = area(&path.stroke_mesh(&base, 1.0, 0.05).expect("mesh"));
    let square = area(
        &path
            .stroke_mesh(&base.with_cap(LineCap::Square), 1.0, 0.05)
            .expect("mesh"),
    );
    let round = area(
        &path
            .stroke_mesh(&base.with_cap(LineCap::Round), 1.0, 0.05)
            .expect("mesh"),
    );
    assert!((butt - 1_000.0).abs() < 1.0, "{butt}");
    assert!((square - 1_100.0).abs() < 1.0, "{square}");
    let expected_round = 1_000.0 + std::f32::consts::PI * 25.0;
    assert!((round - expected_round).abs() < 2.0, "{round}");
}

#[test]
fn stroke_width_scales_with_dpi_and_supports_thin_lines() {
    let path = line(pt(0.0, 0.0), pt(100.0, 0.0));
    let thin = StrokeStyle::new(0.5).expect("style");
    let mesh = path.stroke_mesh(&thin, 2.0, 0.05).expect("mesh");
    // 0,5 dp ở 200% = 1 pixel dày, dài 200 pixel.
    assert!((area(&mesh) - 200.0).abs() < 1.0);
}

#[test]
fn miter_over_the_limit_becomes_a_bevel() {
    // Góc nhọn ~11 độ: miter dài ~10,4 lần nửa độ rộng, vượt giới hạn mặc định 4.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(100.0, 0.0))
        .line_to(pt(0.0, 20.0));
    let path = b.finish().expect("path");
    let style = StrokeStyle::new(10.0).expect("style");
    let beveled = bounds(&path.stroke_mesh(&style, 1.0, 0.05).expect("mesh"));
    let mitered = bounds(
        &path
            .stroke_mesh(&style.with_miter_limit(50.0).expect("limit"), 1.0, 0.05)
            .expect("mesh"),
    );
    let explicit_bevel = bounds(
        &path
            .stroke_mesh(&style.with_join(LineJoin::Bevel), 1.0, 0.05)
            .expect("mesh"),
    );
    assert_eq!(beveled, explicit_bevel);
    assert!(mitered[2] > beveled[2] + 20.0, "{mitered:?} vs {beveled:?}");
}

#[test]
fn round_join_is_rounder_than_bevel() {
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(50.0, 0.0))
        .line_to(pt(50.0, 50.0));
    let path = b.finish().expect("path");
    let style = StrokeStyle::new(20.0).expect("style");
    let area_of = |join| {
        area(
            &path
                .stroke_mesh(&style.with_join(join), 1.0, 0.05)
                .expect("mesh"),
        )
    };
    assert!(area_of(LineJoin::Round) > area_of(LineJoin::Bevel));
    assert!(area_of(LineJoin::Miter) > area_of(LineJoin::Round));
}

#[test]
fn invalid_stroke_style_values_are_rejected() {
    for width in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(
            matches!(StrokeStyle::new(width), Err(Error::InvalidPath(_))),
            "{width}"
        );
    }
    let style = StrokeStyle::new(1.0).expect("style");
    for limit in [0.5, 0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(style.with_miter_limit(limit).is_err(), "{limit}");
    }
    assert!(style.with_miter_limit(1.0).is_ok());
    // Trường công khai bị sửa thành giá trị sai: tessellation vẫn trả Err, không panic.
    let mut broken = style;
    broken.width = f32::NAN;
    assert!(simple_square().stroke_mesh(&broken, 1.0, 0.1).is_err());
}

#[test]
fn invalid_scale_and_tolerance_are_rejected() {
    let path = simple_square();
    let style = StrokeStyle::new(1.0).expect("style");
    for bad in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        assert!(
            path.fill_mesh(FillRule::NonZero, bad, 0.1).is_err(),
            "scale {bad}"
        );
        assert!(
            path.fill_mesh(FillRule::NonZero, 1.0, bad).is_err(),
            "tolerance {bad}"
        );
        assert!(path.stroke_mesh(&style, bad, 0.1).is_err());
        assert!(path.stroke_mesh(&style, 1.0, bad).is_err());
    }
}

#[test]
fn mesh_over_the_vertex_cap_is_a_budget_error() {
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .cubic_to(pt(0.0, -500.0), pt(1000.0, -500.0), pt(1000.0, 0.0))
        .close();
    let path = b.finish().expect("path");
    assert!(matches!(
        path.fill_mesh_limited(FillRule::NonZero, 1.0, 0.01, vertex_cap(10)),
        Err(Error::Budget(_))
    ));
    let style = StrokeStyle::new(2.0).expect("style");
    assert!(matches!(
        path.stroke_mesh_limited(&style, 1.0, 0.01, vertex_cap(10)),
        Err(Error::Budget(_))
    ));
    assert!(
        path.fill_mesh_limited(FillRule::NonZero, 1.0, 0.5, vertex_cap(10_000))
            .is_ok()
    );
}

#[test]
fn self_intersecting_and_degenerate_shapes_do_not_panic() {
    // Hình nơ, điểm lặp, các đường con một điểm xen kẽ đường thật.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(100.0, 100.0))
        .line_to(pt(100.0, 100.0))
        .line_to(pt(100.0, 0.0))
        .line_to(pt(0.0, 100.0))
        .close()
        .move_to(pt(300.0, 300.0))
        .move_to(pt(10.0, 10.0))
        .quad_to(pt(10.0, 10.0), pt(10.0, 10.0))
        .close();
    let path = b.finish().expect("path");
    for rule in [FillRule::NonZero, FillRule::EvenOdd] {
        let _ = path.fill_mesh(rule, 1.25, 0.1);
    }
    let style = StrokeStyle::new(3.0)
        .expect("style")
        .with_join(LineJoin::Round);
    let _ = path.stroke_mesh(&style, 1.25, 0.1);
    let _ = path.stroke_mesh(&style.with_cap(LineCap::Square), 1.5, 0.1);
}

#[test]
fn public_api_does_not_mention_lyon() {
    let production = [
        include_str!("../path.rs"),
        include_str!("builder.rs"),
        include_str!("fill.rs"),
        include_str!("mesh.rs"),
        include_str!("prepare.rs"),
        include_str!("split.rs"),
        include_str!("style.rs"),
        include_str!("work.rs"),
    ]
    .concat();
    // Phạm vi quét phải có phần lưới, tới tận `Collector::finish`.
    assert!(
        production.contains("fn finish(self) -> Result<Mesh, Error>"),
        "phạm vi quét dừng trước cuối mã sản phẩm ({} dòng)",
        production.lines().count()
    );
    let lines: Vec<&str> = production.lines().map(str::trim_start).collect();
    for (i, line) in lines.iter().enumerate() {
        if !line.starts_with("pub ") {
            continue;
        }
        // Doc và thuộc tính ngay trên mục công khai cũng thuộc API công khai.
        let above = lines[..i]
            .iter()
            .rev()
            .take_while(|l| l.starts_with("///") || l.starts_with("#["));
        for text in std::iter::once(line).chain(above) {
            assert!(
                !text.contains("lyon"),
                "lyon leaks into the public API: {text}"
            );
        }
    }
}

fn big_curve() -> Path {
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .cubic_to(pt(0.0, -500.0), pt(1000.0, -500.0), pt(1000.0, 0.0))
        .close();
    b.finish().expect("path")
}

#[test]
fn index_cap_is_enforced_separately_from_the_vertex_cap() {
    let path = big_curve();
    let only_indices = MeshLimits {
        max_vertices: usize::MAX,
        max_indices: 6,
        ..MeshLimits::DEFAULT
    };
    assert!(matches!(
        path.fill_mesh_limited(FillRule::NonZero, 1.0, 0.05, only_indices),
        Err(Error::Budget(_))
    ));
    let style = StrokeStyle::new(2.0).expect("style");
    assert!(matches!(
        path.stroke_mesh_limited(&style, 1.0, 0.05, only_indices),
        Err(Error::Budget(_))
    ));
    // Đủ chỗ cho chỉ số thì qua; số chỉ số luôn là bội số của 3 và không vượt giới hạn.
    let roomy = MeshLimits {
        max_vertices: usize::MAX,
        max_indices: 1 << 20,
        ..MeshLimits::DEFAULT
    };
    let mesh = path
        .fill_mesh_limited(FillRule::NonZero, 1.0, 0.05, roomy)
        .expect("mesh");
    assert_eq!(mesh.indices.len() % 3, 0);
    assert!(mesh.indices.len() <= roomy.max_indices);
    assert!(
        mesh.indices
            .iter()
            .all(|i| (*i as usize) < mesh.positions.len())
    );
}

#[test]
fn default_limits_bound_memory_to_32_mib() {
    let bytes = MAX_MESH_VERTICES * 8 + MAX_MESH_INDICES * 4;
    assert_eq!(bytes, 32 << 20);
}

#[test]
fn scale_overflowing_a_valid_dp_coordinate_is_an_error() {
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0)).line_to(pt(MAX_PATH_COORD, 1.0));
    let path = b.finish().expect("valid in dp");
    // 1e6 dp * 1e30 tràn thành vô cực; 1e6 * 20 vượt MAX_PIXEL_COORD; 1e6 * 10 đúng bằng giới hạn.
    for scale in [1.0e30, 3.0e38, 20.0] {
        assert!(
            matches!(
                path.fill_mesh(FillRule::NonZero, scale, 0.1),
                Err(Error::InvalidPath(_))
            ),
            "fill at scale {scale}"
        );
        let style = StrokeStyle::new(1.0 / scale.max(1.0)).expect("style");
        assert!(
            matches!(
                path.stroke_mesh(&style, scale, 0.1),
                Err(Error::InvalidPath(_))
            ),
            "stroke at scale {scale}"
        );
    }
    let style = StrokeStyle::new(1.0).expect("style");
    assert!(path.stroke_mesh(&style, 10.0, MAX_TOLERANCE).is_ok());
}

#[test]
fn stroke_width_is_checked_after_scaling() {
    let path = line(pt(0.0, 0.0), pt(10.0, 0.0));
    let width = StrokeStyle::new(1.0e6).expect("a huge width is fine in dp");
    // Sau scale vượt giới hạn: lỗi, không phải lưới khổng lồ hay NaN.
    assert!(matches!(
        path.stroke_mesh(&width, 100.0, 1.0),
        Err(Error::InvalidPath(_))
    ));
    assert!(matches!(
        path.stroke_mesh(&StrokeStyle::new(1.0e30).expect("style"), 1.0, 1.0),
        Err(Error::InvalidPath(_))
    ));
    // Nhân với scale nhỏ khiến rộng nét về 0 (underflow): từ chối thay vì vẽ nét rộng 0.
    let tiny = StrokeStyle::new(1.0e-30).expect("style");
    assert!(path.stroke_mesh(&tiny, 1.0e-30, 0.1).is_err());
}

#[test]
fn segment_cap_counts_the_implicit_move_after_close() {
    // Mỗi cặp (line_to, close) sau close đầu tiên thêm 3 đoạn (move ngầm, line, close). Thử vài
    // số `move_to` đầu để một lần cặp này rơi đúng vào chỗ còn MAX - 1 (trước đây vượt cap 1 đoạn).
    for prefix in 1..=3 {
        let mut b = PathBuilder::new();
        for _ in 0..prefix {
            b.move_to(pt(0.0, 0.0));
        }
        let mut i = 0.0;
        while b.error.is_none() {
            i += 1.0;
            b.line_to(pt(i, 1.0)).close();
            assert!(
                b.segments.len() <= MAX_PATH_SEGMENTS,
                "prefix {prefix}: {} segments",
                b.segments.len()
            );
        }
        assert!(b.finish().is_err());
        assert!(b.segments.len() <= MAX_PATH_SEGMENTS);
    }
}

#[test]
fn segment_cap_is_exact_with_implicit_moves() {
    // move(1) + [line, close](2) lặp, rồi [move ngầm, line](2) ... luôn đúng MAX khi vừa khít.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0));
    b.line_to(pt(1.0, 0.0)).close(); // 3 đoạn
    while b.segments.len() + 3 <= MAX_PATH_SEGMENTS {
        b.line_to(pt(2.0, 1.0)).close(); // +3 (move ngầm, line, close)
    }
    assert!(b.error.is_none());
    let remaining = MAX_PATH_SEGMENTS - b.segments.len();
    // Một đoạn vẽ sau close cần 2 chỗ (move ngầm + line): thiếu chỗ thì lỗi, không vượt cap.
    if remaining < 2 {
        b.line_to(pt(3.0, 3.0));
        assert!(b.error.is_some());
    } else {
        b.line_to(pt(3.0, 3.0));
        assert!(b.error.is_none());
    }
    assert!(b.segments.len() <= MAX_PATH_SEGMENTS);
}

#[test]
fn move_to_and_close_respect_the_segment_cap_too() {
    let mut b = PathBuilder::new();
    for i in 0..MAX_PATH_SEGMENTS {
        b.move_to(pt(i as f32, 0.0));
    }
    assert!(b.error.is_none());
    b.move_to(pt(0.0, 0.0));
    assert!(b.error.is_some());
    assert_eq!(b.segments.len(), MAX_PATH_SEGMENTS);
    let mut c = PathBuilder::new();
    c.move_to(pt(0.0, 0.0));
    for i in 0..MAX_PATH_SEGMENTS - 2 {
        c.line_to(pt(i as f32 + 1.0, 1.0));
    }
    assert_eq!(c.segments.len(), MAX_PATH_SEGMENTS - 1);
    c.close();
    assert!(c.error.is_none());
    assert_eq!(c.segments.len(), MAX_PATH_SEGMENTS);
    c.close(); // đã đóng: bỏ qua, không lỗi, không thêm
    assert_eq!(c.segments.len(), MAX_PATH_SEGMENTS);
}

// ---- Chặn chi phí tính toán: tolerance và đầu vào của lyon ----

#[test]
fn tolerance_has_a_lower_and_an_upper_bound() {
    let path = simple_square();
    let style = StrokeStyle::new(1.0).expect("style");
    let below = MIN_TOLERANCE / 2.0;
    let above = MAX_TOLERANCE * 2.0;
    for bad in [below, above, 1.0e-30, 1.0e30, f32::MIN_POSITIVE] {
        assert!(
            matches!(
                path.fill_mesh(FillRule::NonZero, 1.0, bad),
                Err(Error::InvalidPath(_))
            ),
            "fill tolerance {bad}"
        );
        assert!(
            matches!(
                path.stroke_mesh(&style, 1.0, bad),
                Err(Error::InvalidPath(_))
            ),
            "stroke tolerance {bad}"
        );
    }
    // Đúng biên thì hợp lệ.
    for ok in [MIN_TOLERANCE, MAX_TOLERANCE] {
        assert!(path.fill_mesh(FillRule::NonZero, 1.0, ok).is_ok(), "{ok}");
        assert!(path.stroke_mesh(&style, 1.0, ok).is_ok(), "{ok}");
    }
}

#[test]
fn tolerance_below_the_path_resolution_is_rejected() {
    // Path rộng 2e6 pixel (kể cả điểm điều khiển): tolerance 0.01 nhỏ hơn mức f32 phân giải
    // (2e6 * 2^-20 ~ 1.9).
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .cubic_to(pt(3.0e5, 1.0e6), pt(7.0e5, -1.0e6), pt(1.0e6, 0.0));
    let path = b.finish().expect("path");
    assert!(matches!(
        path.fill_mesh(FillRule::NonZero, 1.0, MIN_TOLERANCE),
        Err(Error::InvalidPath(_))
    ));
    // Cùng path ở tolerance đúng bằng mức phân giải thì qua kiểm này.
    let floor = resolution_floor(&path, 1.0);
    assert!(floor > 1.0, "{floor}");
    assert!(path.fill_mesh(FillRule::NonZero, 1.0, floor).is_ok());
    // Dưới mức đó một chút thì bị từ chối.
    assert!(path.fill_mesh(FillRule::NonZero, 1.0, floor * 0.9).is_err());
}

/// Tolerance nhỏ nhất (cộng 1%) mà kích thước của `path` ở `scale` cho phép.
fn resolution_floor(path: &Path, scale: f32) -> f32 {
    let extent = path.prepare(scale, 1.0).expect("prepared").extent;
    (extent * MIN_RELATIVE_TOLERANCE * 1.01).max(f64::from(MIN_TOLERANCE)) as f32
}

/// Path gồm `count` đường cong bậc 3, mỗi đường rộng `size` pixel (scale 1).
fn many_curves(count: usize, size: f32) -> Path {
    let mut b = PathBuilder::new();
    for i in 0..count {
        let x = (i % 100) as f32 * size * 0.5;
        let y = (i / 100) as f32 * size * 0.5;
        b.move_to(pt(x, y)).cubic_to(
            pt(x + size, y + size),
            pt(x - size * 0.5, y + size),
            pt(x + size, y),
        );
    }
    b.finish().expect("path")
}

#[test]
fn work_estimate_over_the_budget_is_rejected_before_calling_lyon() {
    // 50.000 đường cong 200 px ở tolerance 0.1: ~4 triệu bước làm phẳng, vượt ngân sách.
    let path = many_curves(MAX_PATH_SEGMENTS / 2, 200.0);
    let tolerance = resolution_floor(&path, 1.0).max(0.1);
    let started = std::time::Instant::now();
    let result = path.fill_mesh(FillRule::NonZero, 1.0, tolerance);
    assert!(matches!(result, Err(Error::Budget(_))), "{result:?}");
    // Bị từ chối bằng ước lượng, không phải bằng việc chạy lyon đến khi hết đỉnh.
    assert!(started.elapsed().as_secs() < 5, "{:?}", started.elapsed());
    let style = StrokeStyle::new(2.0).expect("style");
    assert!(matches!(
        path.stroke_mesh(&style, 1.0, tolerance),
        Err(Error::Budget(_))
    ));
}

#[test]
fn round_joins_and_caps_add_to_the_work_estimate() {
    // Đường gấp khúc ngắn nhưng nét rất rộng và nối/đầu tròn ở tolerance nhỏ nhất: mỗi nối là
    // một cung hàng nghìn đoạn. Nối vát thì rẻ.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0));
    for i in 1..=2000 {
        b.line_to(pt(i as f32 * 2.0, if i % 2 == 0 { 0.0 } else { 3.0 }));
    }
    let path = b.finish().expect("path");
    let wide = StrokeStyle::new(2.0e5).expect("style");
    let round = wide.with_join(LineJoin::Round).with_cap(LineCap::Round);
    assert!(matches!(
        path.stroke_mesh(&round, 1.0, MIN_TOLERANCE),
        Err(Error::Budget(_))
    ));
    let bevel = wide.with_join(LineJoin::Bevel).with_cap(LineCap::Butt);
    assert!(path.stroke_mesh(&bevel, 1.0, MIN_TOLERANCE).is_ok());
}

/// Đo một lần tessellation: in thời gian, đỉnh, chỉ số, và trả kết quả. Chỉ khẳng định rằng kết
/// quả là `Ok` hoặc lỗi có kiểu (không panic) và kết thúc trong 30 giây (chặn treo; số đo thật
/// nằm ở đầu ra và được ghi vào mô tả PR).
fn measured(label: &str, run: impl FnOnce() -> Result<Mesh, Error>) -> Result<Mesh, Error> {
    let started = std::time::Instant::now();
    let result = run();
    let elapsed = started.elapsed();
    match &result {
        Ok(mesh) => eprintln!(
            "stress {label}: {elapsed:?}, {} vertices, {} indices",
            mesh.positions.len(),
            mesh.indices.len()
        ),
        Err(error) => eprintln!("stress {label}: {elapsed:?}, error {error}"),
    }
    assert!(elapsed.as_secs() < 30, "{label} took {elapsed:?}");
    assert!(
        matches!(
            result,
            Ok(_) | Err(Error::Budget(_)) | Err(Error::InvalidPath(_))
        ),
        "{label}: {result:?}"
    );
    result
}

#[test]
fn stress_one_very_long_curve() {
    // Một đường cong 1e6 px (giới hạn dp) ở tolerance nhỏ nhất mà kích thước cho phép.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .cubic_to(pt(3.0e5, 1.0e6), pt(7.0e5, -1.0e6), pt(1.0e6, 0.0))
        .close();
    let path = b.finish().expect("path");
    let floor = resolution_floor(&path, 1.0);
    let fill = measured("long curve fill", || {
        path.fill_mesh(FillRule::NonZero, 1.0, floor)
    })
    .expect("within budget");
    let style = StrokeStyle::new(8.0)
        .expect("style")
        .with_join(LineJoin::Round)
        .with_cap(LineCap::Round);
    let stroke = measured("long curve stroke", || path.stroke_mesh(&style, 1.0, floor))
        .expect("within budget");
    // Ước lượng là cận trên của số đỉnh thật (mỗi bước cho tối đa vài đỉnh): kiểm hệ số.
    let prepared = path.prepare(1.0, floor).expect("prepared");
    eprintln!(
        "stress long curve: estimate {} steps, fill {} vertices, stroke {} vertices",
        prepared.steps,
        fill.positions.len(),
        stroke.positions.len()
    );
    assert!(
        (fill.positions.len() as u64) <= prepared.steps * 4,
        "estimate too low"
    );
}

#[test]
fn stress_many_curves_at_the_smallest_tolerance() {
    // Càng nhiều đường cong, mỗi cái 100 px, ở tolerance nhỏ nhất, càng gần ngân sách.
    let path = many_curves(5_000, 100.0);
    let prepared = path.prepare(1.0, MIN_TOLERANCE).expect("prepared");
    eprintln!("stress many curves: estimate {} steps", prepared.steps);
    let fill = measured("5000 curves fill", || {
        path.fill_mesh(FillRule::NonZero, 1.0, MIN_TOLERANCE)
    });
    if let Ok(mesh) = &fill {
        assert!((mesh.positions.len() as u64) <= prepared.steps * 4);
    }
    let style = StrokeStyle::new(3.0).expect("style");
    let _ = measured("5000 curves stroke", || {
        path.stroke_mesh(&style, 1.0, MIN_TOLERANCE)
    });
}

/// Đa giác sao `{n/k}`: mọi cạnh cắt nhiều cạnh khác (tự cắt dày đặc), trường hợp xấu của quét cạnh.
fn star(points: usize, skip: usize, radius: f32) -> Path {
    let mut b = PathBuilder::new();
    for i in 0..points {
        let angle = (i * skip % points) as f32 / points as f32 * std::f32::consts::TAU;
        let p = pt(radius + radius * angle.cos(), radius + radius * angle.sin());
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.close();
    b.finish().expect("path")
}

#[test]
fn stress_dense_self_intersections() {
    for (points, skip) in [
        (101, 50),
        (301, 150),
        (601, 300),
        (1_001, 500),
        (10_001, 5_000),
        (MAX_PATH_SEGMENTS - 2, 49_999),
    ] {
        let path = star(points, skip, 2_000.0);
        for rule in [FillRule::NonZero, FillRule::EvenOdd] {
            let _ = measured(&format!("star {points}/{skip} fill {rule:?}"), || {
                path.fill_mesh(rule, 1.0, 0.1)
            });
        }
        let style = StrokeStyle::new(2.0).expect("style");
        let _ = measured(&format!("star {points}/{skip} stroke"), || {
            path.stroke_mesh(&style, 1.0, 0.1)
        });
    }
}

#[test]
fn stress_finish_on_a_maximum_size_path() {
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0));
    for i in 1..MAX_PATH_SEGMENTS {
        b.line_to(pt((i % 1000) as f32, (i / 1000) as f32));
    }
    let rounds = 20;
    let started = std::time::Instant::now();
    for _ in 0..rounds {
        b.finish().expect("path");
    }
    eprintln!(
        "stress finish: {} segments, {:?} per finish() (average of {rounds})",
        MAX_PATH_SEGMENTS,
        started.elapsed() / rounds
    );

    // Trường hợp xấu nhất của kiểm tra điểm trùng: mọi điểm trùng nhau trừ điểm cuối, nên phải
    // duyệt hết 100.000 đoạn (đường này vẫn hợp lệ).
    let mut b = PathBuilder::new();
    b.move_to(pt(5.0, 5.0));
    for _ in 1..MAX_PATH_SEGMENTS - 1 {
        b.line_to(pt(5.0, 5.0));
    }
    b.line_to(pt(6.0, 5.0));
    let started = std::time::Instant::now();
    for _ in 0..rounds {
        b.finish().expect("path");
    }
    eprintln!(
        "stress finish (full scan): {:?} per finish() (average of {rounds})",
        started.elapsed() / rounds
    );
}

#[test]
fn stress_large_legitimate_paths_are_not_rejected() {
    // Vòng tròn 99.998 đoạn thẳng (gần giới hạn số đoạn): không tự cắt, phải tô và nét được.
    let n = MAX_PATH_SEGMENTS - 2;
    let mut b = PathBuilder::new();
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let p = pt(1000.0 + 1000.0 * a.cos(), 1000.0 + 1000.0 * a.sin());
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.close();
    let circle = b.finish().expect("path");
    // Từ D-2 vòng 99.998 đoạn vượt trần công `U_PATH` (tô 34 ms, nét 8 ms): bị từ chối.
    let fill = measured("circle 99998 fill", || {
        circle.fill_mesh(FillRule::NonZero, 1.0, 0.1)
    });
    assert!(is_work_cap(&fill), "{fill:?}");
    let style = StrokeStyle::new(2.0).expect("style");
    let stroke = measured("circle 99998 stroke", || {
        circle.stroke_mesh(&style, 1.0, 0.1)
    });
    assert!(is_work_cap(&stroke), "{stroke:?}");
    // Vòng 20.000 đoạn: dưới trần, tô và nét được.
    let smaller = self::circle(20_000, 1000.0);
    let fill = measured("circle 20000 fill", || {
        smaller.fill_mesh(FillRule::NonZero, 1.0, 0.1)
    })
    .expect("a smooth outline is not self-intersecting");
    assert!(fill.positions.len() >= 20_000);
    measured("circle 20000 stroke", || {
        smaller.stroke_mesh(&style, 1.0, 0.1)
    })
    .expect("stroke");

    // 3.000 hình chữ nhật rời nhau (12.000 đoạn) và 3.000 đường cong rời nhau. Mỗi đường cong chữ S cắt dây cung của
    // nó (cạnh đóng) ở lòng: một cặp xa mỗi hình. Hàng cách nhau 45 (cao 40) để hộp bao các hình không chạm
    // nhau (bước 40 làm hộp bao hai hàng chạm ở cạnh: thêm cặp xa, tổng vượt trần cặp trước trần công).
    let mut b = PathBuilder::new();
    for i in 0..3000 {
        let x = (i % 60) as f32 * 30.0;
        let y = (i / 60) as f32 * 30.0;
        b.move_to(pt(x, y))
            .line_to(pt(x + 20.0, y))
            .line_to(pt(x + 20.0, y + 20.0))
            .line_to(pt(x, y + 20.0))
            .close();
    }
    let squares = b.finish().expect("path");
    measured("3000 squares fill", || {
        squares.fill_mesh(FillRule::NonZero, 1.0, 0.1)
    })
    .expect("disjoint shapes are cheap");
    let mut b = PathBuilder::new();
    for i in 0..3000 {
        let x = (i % 60) as f32 * 40.0;
        let y = (i / 60) as f32 * 45.0;
        b.move_to(pt(x, y + 20.0))
            .cubic_to(
                pt(x + 10.0, y),
                pt(x + 20.0, y + 40.0),
                pt(x + 30.0, y + 20.0),
            )
            .close();
    }
    let curves = b.finish().expect("path");
    // Ở tolerance nhỏ nhất: 282.000 bước ước lượng, vượt trần bước 2^18 (D-3).
    let result = measured("3000 disjoint curves fill (smallest tolerance)", || {
        curves.fill_mesh(FillRule::NonZero, 1.0, MIN_TOLERANCE)
    });
    assert!(
        matches!(&result, Err(Error::Budget(m)) if m.contains("flattening steps")),
        "{result:?}"
    );
    // Ở tolerance 0,02: ≈ 199.000 bước, dưới trần bước nhưng vượt `U_PATH` (D-2).
    let result = measured("3000 disjoint curves fill (tolerance 0.02)", || {
        curves.fill_mesh(FillRule::NonZero, 1.0, 0.02)
    });
    assert!(is_work_cap(&result), "{result:?}");
    // 1.000 đường cong rời ở tolerance 0,5 (≈ 14.000 bước): dưới trần.
    let mut b = PathBuilder::new();
    for i in 0..1000 {
        let x = (i % 60) as f32 * 40.0;
        let y = (i / 60) as f32 * 45.0;
        b.move_to(pt(x, y + 20.0))
            .cubic_to(
                pt(x + 10.0, y),
                pt(x + 20.0, y + 40.0),
                pt(x + 30.0, y + 20.0),
            )
            .close();
    }
    let fewer = b.finish().expect("path");
    measured("1000 disjoint curves fill (tolerance 0.5)", || {
        fewer.fill_mesh(FillRule::NonZero, 1.0, 0.5)
    })
    .expect("disjoint curves are accepted");
}

// ---- Đếm cặp giao nhau khi tô: cạnh đóng, subpath, đường cong kề ----

/// Số cặp đoạn chồng hộp bao (không giới hạn) của `path` ở scale 1.
fn overlapping_pairs_of(path: &Path) -> u64 {
    pair_count_of(path).pairs
}

/// Tô với chỉ cho phép `max_pairs` cặp.
fn fill_with_pair_cap(path: &Path, max_pairs: u64) -> Result<Mesh, Error> {
    let limits = MeshLimits {
        max_crossing_pairs: max_pairs,
        ..MeshLimits::DEFAULT
    };
    path.fill_mesh_limited(FillRule::NonZero, 1.0, 0.1, limits)
}

fn polyline(points: &[(f32, f32)], close: bool) -> Path {
    let mut b = PathBuilder::new();
    b.move_to(pt(points[0].0, points[0].1));
    for &(x, y) in &points[1..] {
        b.line_to(pt(x, y));
    }
    if close {
        b.close();
    }
    b.finish().expect("path")
}

#[test]
fn simple_polygons_have_no_overlapping_pairs() {
    // Cạnh kề nhau chỉ chạm ở đầu mút chung, cạnh đối không chồng hộp bao.
    let square = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], true);
    assert_eq!(overlapping_pairs_of(&square), 0);
    let triangle = polyline(&[(0.0, 0.0), (10.0, 0.0), (5.0, 8.0)], true);
    assert_eq!(overlapping_pairs_of(&triangle), 0);
    // Không `close` tường minh: tô vẫn đóng ngầm, kết quả như nhau.
    let open_square = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], false);
    assert_eq!(overlapping_pairs_of(&open_square), 0);
}

#[test]
fn closing_edge_crossing_another_segment_is_counted() {
    // P3 -> P0 (cạnh đóng, tường minh hay ngầm định) cắt cạnh P1 -> P2 tại (10, 2.5).
    for close in [true, false] {
        let path = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (20.0, 5.0)], close);
        assert!(overlapping_pairs_of(&path) >= 1, "close = {close}");
        assert!(
            matches!(fill_with_pair_cap(&path, 0), Err(Error::Budget(_))),
            "close = {close}"
        );
    }
}

#[test]
fn adjacent_segments_of_different_subpaths_are_counted() {
    // Hai subpath liền nhau trong mảng, cắt nhau thành chữ X và không chung đầu mút.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0)).line_to(pt(10.0, 10.0));
    b.move_to(pt(0.0, 10.0)).line_to(pt(10.0, 0.0));
    let path = b.finish().expect("path");
    assert!(overlapping_pairs_of(&path) >= 1);
    assert!(matches!(
        fill_with_pair_cap(&path, 0),
        Err(Error::Budget(_))
    ));
}

#[test]
fn adjacent_curves_are_counted_as_pairs_but_not_as_far_pairs() {
    // Hai Bézier kề nhau, chung đầu mút (10, 20) nhưng hộp bao chồng nhau xa hơn điểm đó: một cặp, không phải
    // cặp xa. Trần cặp tính trên cặp xa (D-3), nên trần 0 không từ chối.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .cubic_to(pt(30.0, 0.0), pt(30.0, 20.0), pt(10.0, 20.0))
        .cubic_to(pt(15.0, 20.0), pt(25.0, 15.0), pt(30.0, 10.0));
    let path = b.finish().expect("path");
    let count = pair_count_of(&path);
    assert!(count.pairs >= 1, "{count:?}");
    assert_eq!(count.far, 0, "{count:?}");
    assert!(fill_with_pair_cap(&path, 0).is_ok());
}

#[test]
fn lines_folding_back_over_each_other_are_counted_but_touching_lines_are_not() {
    // A -> B -> A' với A' nằm trên đoạn AB: hai đoạn chồng lên nhau (cùng chung đầu mút B).
    let fold = polyline(&[(0.0, 0.0), (10.0, 0.0), (5.0, 0.0)], false);
    assert!(overlapping_pairs_of(&fold) >= 1);
    // Hai đoạn chung đầu mút nhưng không chồng nhau: không tính.
    let corner = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)], false);
    assert_eq!(overlapping_pairs_of(&corner), 0);
}

/// Vòng tròn bán kính 1000 từ `count` cung Bézier bậc 3 nối tiếp (mỗi chỗ nối là một cặp kề).
fn arc_chain(count: usize) -> Path {
    let step = std::f32::consts::TAU / count as f32;
    let k = 4.0 / 3.0 * (step / 4.0).tan();
    let at = |a: f32| pt(1000.0 + 1000.0 * a.cos(), 1000.0 + 1000.0 * a.sin());
    let mut b = PathBuilder::new();
    b.move_to(at(0.0));
    for i in 0..count {
        let (a0, a1) = (i as f32 * step, (i + 1) as f32 * step);
        // Điểm cuối của cung cuối đúng bằng điểm đầu: không có cạnh đóng ngắn tí hon, vốn làm cung đầu và cung
        // cuối thành một cặp xa.
        let (p0, p3) = (at(a0), if i + 1 == count { at(0.0) } else { at(a1) });
        let c1 = pt(p0.x - k * 1000.0 * a0.sin(), p0.y + k * 1000.0 * a0.cos());
        let c2 = pt(p3.x + k * 1000.0 * a1.sin(), p3.y - k * 1000.0 * a1.cos());
        b.cubic_to(c1, c2, p3);
    }
    b.close();
    b.finish().expect("path")
}

#[test]
fn stress_chain_of_adjacent_curves_is_limited_by_work_not_pairs() {
    // Mỗi chỗ nối hai Bézier là một cặp nhưng không phải cặp xa, nên trần cặp (tính trên cặp xa, D-3) không
    // chạm. Chuỗi 70.000 cung bị trần công `U_PATH` từ chối (D-2), không phải trần cặp.
    let ok = arc_chain(20_000);
    let count = pair_count_of(&ok);
    eprintln!("stress arc chain 20000: {count:?}");
    assert_eq!(count.far, 0);
    measured("arc chain 20000 fill", || {
        ok.fill_mesh(FillRule::NonZero, 1.0, 0.5)
    })
    .expect("20,000 adjacent curves are within the work cap");
    let too_many = arc_chain(70_000);
    let count = pair_count_of(&too_many);
    eprintln!("stress arc chain 70000: {count:?}");
    assert_eq!(count.far, 0);
    assert!(count.pairs > MAX_CROSSING_PAIRS);
    let result = measured("arc chain 70000 fill", || {
        too_many.fill_mesh(FillRule::NonZero, 1.0, 0.5)
    });
    assert!(is_work_cap(&result), "{result:?}");
}

// ---- PathId, hộp bao, mô hình công, trần mới (D-1..D-3), lọc I-P8 ----

/// Số cặp (kể cả cặp xa) của `path` ở scale 1, không giới hạn.
fn pair_count_of(path: &Path) -> PairCount {
    path.prepare(1.0, 0.1)
        .expect("prepared")
        .pair_count::<false>(u64::MAX, &mut WorkMeter::uncapped())
        .expect("count")
}

/// `Err(Budget)` của trần công [`U_PATH`] (không phải trần khác).
fn is_work_cap(result: &Result<Mesh, Error>) -> bool {
    matches!(result, Err(Error::Budget(m)) if m.contains("work units"))
}

fn circle(n: usize, radius: f32) -> Path {
    let mut b = PathBuilder::new();
    for i in 0..n {
        let a = i as f32 / n as f32 * std::f32::consts::TAU;
        let p = pt(radius + radius * a.cos(), radius + radius * a.sin());
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.close();
    b.finish().expect("path")
}

#[test]
fn clone_keeps_the_id_and_every_finish_gets_a_new_one() {
    let a = simple_square();
    let b = simple_square();
    assert_eq!(a.clone().id(), a.id());
    assert_ne!(a.id(), b.id());
    let mut builder = PathBuilder::new();
    add_polygon(&mut builder, &square(0.0, 0.0, 5.0, true));
    let (c, d) = (
        builder.finish().expect("path"),
        builder.finish().expect("path"),
    );
    assert_ne!(c.id(), d.id(), "hai lần finish là hai path");
}

#[test]
fn equality_uses_the_id_first_then_the_content() {
    let a = simple_square();
    // Cùng nội dung, khác id: vẫn bằng nhau (so nội dung, không so id).
    assert_eq!(a, simple_square());
    assert_eq!(a, a.clone());
    let mut other = PathBuilder::new();
    add_polygon(&mut other, &square(0.0, 0.0, 99.0, true));
    assert_ne!(a, other.finish().expect("path"));
}

#[test]
fn control_bounds_cover_control_points_and_match_the_prepared_extent() {
    let mut b = PathBuilder::new();
    b.move_to(pt(-3.0, 2.0))
        .cubic_to(pt(40.0, -20.0), pt(-10.0, 70.0), pt(5.0, 5.0))
        .move_to(pt(100.0, 1.0));
    b.line_to(pt(101.0, 2.0));
    let path = b.finish().expect("path");
    assert_eq!(path.control_bounds(), [-10.0, -20.0, 101.0, 70.0]);
    for scale in [1.0, 1.25, 1.5, 2.0, 3.7] {
        let prepared = path.prepare(scale, 1.0).expect("prepared");
        assert_eq!(path.pixel_extent(scale), prepared.extent, "{scale}");
    }
}

#[test]
fn work_units_saturate() {
    assert_eq!(fill_front_units(u64::MAX), u64::MAX);
    assert_eq!(stroke_front_units(u64::MAX), u64::MAX);
    assert_eq!(fill_lyon_units(u64::MAX, 0, 0), u64::MAX);
    assert_eq!(fill_lyon_units(0, u64::MAX, 0), u64::MAX);
    assert_eq!(fill_lyon_units(0, 0, u64::MAX), u64::MAX);
    assert_eq!(fill_lyon_units(0, 0, 1 << 40), u64::MAX, "far² bão hoà");
    assert_eq!(stroke_lyon_units(u64::MAX, u64::MAX), u64::MAX);
    // Số nhỏ: đúng công thức của mô hình công.
    assert_eq!(fill_front_units(10), 8_000 + 1_500);
    assert_eq!(stroke_front_units(10), 8_000 + 1_000);
    assert_eq!(fill_lyon_units(10, 100, 8), 2_200 + 700 + 10_400 + 4);
    assert_eq!(stroke_lyon_units(10, 7), 1_000 + 210);
    // Đồng hồ không tràn khi cộng gần trần.
    let mut meter = WorkMeter::frame(u64::MAX);
    meter.begin_path(false);
    assert!(matches!(
        meter.charge(u64::MAX),
        Err(Stop::Failed(Error::Budget(_)))
    ));
    assert_eq!(meter.used(), 0);
}

#[test]
fn overlap_count_stops_at_the_remaining_budget() {
    let path = star(61, 30, 500.0);
    let prepared = path.prepare(1.0, 0.1).expect("prepared");
    let full = prepared
        .pair_count::<false>(u64::MAX, &mut WorkMeter::unlimited())
        .expect("count");
    assert!(full.tests > 100, "{full:?}");
    let tests_units = full.tests * weights::TEST;
    // Ngân sách đủ đúng số phép so: chạy hết, tiêu đúng chừng đó.
    let mut meter = WorkMeter::frame(tests_units);
    meter.begin_path(false);
    assert_eq!(prepared.pair_count::<false>(u64::MAX, &mut meter), Ok(full));
    assert_eq!(meter.used(), tests_units);
    // Thiếu một đơn vị: dừng trước phép so làm vượt, phần đã chạy vẫn tính.
    let mut meter = WorkMeter::frame(tests_units - 1);
    meter.begin_path(false);
    assert_eq!(
        prepared.pair_count::<false>(u64::MAX, &mut meter),
        Err(Stop::Deferred)
    );
    assert_eq!(meter.used(), (full.tests - 1) * weights::TEST);
    // Path được miễn (đầu tiên của khung) bỏ qua ngân sách khung.
    let mut meter = WorkMeter::frame(0);
    meter.begin_path(true);
    assert_eq!(prepared.pair_count::<false>(u64::MAX, &mut meter), Ok(full));
    assert_eq!(meter.used(), tests_units);
}

#[test]
fn pair_cap_counts_only_far_pairs() {
    assert_eq!(MAX_CROSSING_PAIRS, 4_096);
    // Chuỗi cung kề nhau: nhiều cặp, không cặp xa nào; trần 0 không từ chối.
    let chain = arc_chain(100);
    let count = pair_count_of(&chain);
    assert!(count.pairs >= 100, "{count:?}");
    assert_eq!(count.far, 0);
    assert!(fill_with_pair_cap(&chain, 0).is_ok());
    // Chữ X (hai đường con, mỗi đường con khi tô có thêm cạnh đóng ngược lại): 2 × 2 = 4 cặp xa; trần 3 từ
    // chối, trần 4 nhận.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0)).line_to(pt(10.0, 10.0));
    b.move_to(pt(0.0, 10.0)).line_to(pt(10.0, 0.0));
    let cross = b.finish().expect("path");
    assert_eq!(pair_count_of(&cross).far, 4);
    assert!(matches!(
        fill_with_pair_cap(&cross, 3),
        Err(Error::Budget(_))
    ));
    assert!(fill_with_pair_cap(&cross, 4).is_ok());
}

#[test]
fn a_curve_and_its_chord_that_cross_are_a_far_pair() {
    // Bézier bậc 3 từ (0, 0) tới (30, 0), điểm điều khiển (10, 10), (20, −10): cắt dây cung (cạnh đóng, cùng hai đầu
    // mút) ở lòng, tại (15, 0). Chung đầu mút không loại được cặp này.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .cubic_to(pt(10.0, 10.0), pt(20.0, -10.0), pt(30.0, 0.0))
        .close();
    let path = b.finish().expect("path");
    assert_eq!(pair_count_of(&path).far, 1);
    assert!(matches!(
        fill_with_pair_cap(&path, 0),
        Err(Error::Budget(_))
    ));
}

/// `k` cánh hoa từ cùng một tâm: mỗi cánh là một đường con gồm Bézier bậc 3 từ tâm ra và cạnh đóng về tâm; điểm
/// điều khiển lệch ±1,2 rad nên các cánh cắt nhau ở lòng. Mọi đoạn chung đầu mút ở tâm.
fn fan(k: usize) -> Path {
    let hub = pt(500.0, 500.0);
    let at = |a: f32| pt(500.0 + 400.0 * a.cos(), 500.0 + 400.0 * a.sin());
    let mut b = PathBuilder::new();
    for i in 0..k {
        let a = i as f32 / k as f32 * std::f32::consts::TAU;
        b.move_to(hub)
            .cubic_to(at(a + 1.2), at(a - 1.2), at(a))
            .close();
    }
    b.finish().expect("path")
}

#[test]
fn curves_fanning_out_of_one_vertex_are_far_pairs() {
    // Mọi hộp bao chứa tâm nên mọi cặp đoạn chồng hộp bao. Cặp xa: mỗi cánh một cặp (đường cong với dây cung của nó,
    // chung cả hai đầu mút), mọi cặp hai đường cong của hai cánh, mọi cặp đường cong với cạnh đóng của cánh khác:
    // `k + 3·k(k − 1)/2`. Hai cạnh đóng chỉ chạm nhau ở tâm: không tính.
    let small = fan(40);
    assert_eq!(pair_count_of(&small).far, 40 + 3 * 40 * 39 / 2);
    measured("fan 40 fill", || {
        small.fill_mesh(FillRule::NonZero, 1.0, 0.1)
    })
    .expect("2.380 far pairs are within the pair cap");
    // 100 cánh: 14.950 cặp xa, trên trần 4.096: bị từ chối ở bước đếm, trước khi gọi lyon.
    let big = fan(100);
    assert_eq!(pair_count_of(&big).far, 100 + 3 * 100 * 99 / 2);
    let result = measured("fan 100 fill", || {
        big.fill_mesh(FillRule::NonZero, 1.0, 0.1)
    });
    assert!(
        matches!(&result, Err(Error::Budget(m)) if m.contains("overlapping pairs")),
        "{result:?}"
    );
}

#[test]
fn lines_sharing_an_endpoint_are_far_only_when_they_overlap() {
    // Hai tam giác chung đỉnh (0, 0), quay về hai phía: các cạnh thẳng chung đầu mút chỉ chạm nhau ở đó.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(10.0, 0.0))
        .line_to(pt(10.0, 10.0))
        .close();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(-10.0, 0.0))
        .line_to(pt(-10.0, -10.0))
        .close();
    let touching = b.finish().expect("path");
    assert_eq!(pair_count_of(&touching).far, 0);
    // Tam giác thứ hai dùng lại đúng cạnh (0, 0)–(10, 0) của tam giác thứ nhất (chồng khít, chung cả hai đầu mút, không
    // liền nhau trong path): cặp xa. Hai cặp xa khác là cạnh chéo của tam giác này chạm góc hộp bao của cạnh đứng tam
    // giác kia ở (10, 0), không chung đầu mút: 3.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(10.0, 0.0))
        .line_to(pt(10.0, 10.0))
        .close();
    b.move_to(pt(0.0, 0.0))
        .line_to(pt(10.0, 0.0))
        .line_to(pt(10.0, -10.0))
        .close();
    let shared_edge = b.finish().expect("path");
    assert_eq!(pair_count_of(&shared_edge).far, 3);
}

#[test]
fn flatten_step_cap_is_two_to_the_eighteenth() {
    assert_eq!(MAX_FLATTEN_STEPS, 1 << 18);
    // ≈ 274.000 bước ước lượng: dưới trần cũ 2^21, trên trần mới; bị từ chối bởi trần bước, trước mọi phép
    // đếm khác.
    let path = many_curves(2_000, 200.0);
    let steps = path.prepare(1.0, 0.05).expect("prepared").steps;
    assert!(steps > 1 << 18 && steps < 1 << 21, "{steps}");
    let result = path.fill_mesh(FillRule::NonZero, 1.0, 0.05);
    assert!(
        matches!(&result, Err(Error::Budget(m)) if m.contains("flattening steps")),
        "{result:?}"
    );
}

#[test]
fn work_cap_rejects_paths_above_u_path() {
    // Vòng tròn 99.998 đoạn: không chạm trần thô nào, nhưng công vượt `U_PATH` (tô và nét).
    let big = circle(MAX_PATH_SEGMENTS - 2, 1000.0);
    let fill = MeshStyle::Fill(FillRule::NonZero);
    let split = big.work_split(&fill, 1.0, 0.1).expect("split");
    assert!(split.check + split.lyon > U_PATH, "{split:?}");
    assert!(is_work_cap(&big.fill_mesh(FillRule::NonZero, 1.0, 0.1)));
    let style = StrokeStyle::new(2.0).expect("style");
    let split = big
        .work_split(&MeshStyle::Stroke(style), 1.0, 0.1)
        .expect("split");
    assert!(split.check + split.lyon > U_PATH, "{split:?}");
    assert!(is_work_cap(&big.stroke_mesh(&style, 1.0, 0.1)));
    // Vòng 20.000 đoạn: dưới trần, tô và nét được.
    let small = circle(20_000, 1000.0);
    let split = small.work_split(&fill, 1.0, 0.1).expect("split");
    assert!(split.check + split.lyon <= U_PATH, "{split:?}");
    assert!(small.fill_mesh(FillRule::NonZero, 1.0, 0.1).is_ok());
    assert!(small.stroke_mesh(&style, 1.0, 0.1).is_ok());
}

#[test]
fn tessellate_charges_exactly_the_work_split() {
    let path = star(31, 15, 100.0);
    for style in [
        MeshStyle::Fill(FillRule::NonZero),
        MeshStyle::Stroke(StrokeStyle::new(3.0).expect("style")),
    ] {
        let split = path.work_split(&style, 1.25, 0.05).expect("split");
        let mut meter = WorkMeter::unlimited();
        meter.begin_path(false);
        path.tessellate(&style, 1.25, 0.05, &mut meter)
            .expect("mesh");
        assert_eq!(meter.path_units(), split.check + split.lyon, "{style:?}");
        assert_eq!(meter.used(), meter.path_units());
        // Ngân sách khung thiếu phần lyon: hoãn, chỉ tiêu phần kiểm trước.
        let mut meter = WorkMeter::frame(split.check + split.lyon - 1);
        meter.begin_path(false);
        assert_eq!(
            path.tessellate(&style, 1.25, 0.05, &mut meter),
            Err(Stop::Deferred)
        );
        assert_eq!(meter.used(), split.check, "{style:?}");
    }
}

/// Vùng tô dưới một biểu đồ nhiễu `lines` đoạn, 1.200 × 600 px: hình đơn điệu theo `x`, nên ở mỗi `y` có hàng nghìn cạnh.
fn chart(lines: usize) -> Path {
    let mut state = 0x5eed_c4a7_u64;
    let mut b = PathBuilder::new();
    for i in 0..=lines {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let noise = (state >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0;
        let t = i as f32 / lines as f32;
        let p = pt(
            40.0 + 1200.0 * t,
            60.0 + 600.0 * (0.5 + 0.3 * (t * 37.0).sin() + 0.15 * noise),
        );
        if i == 0 {
            b.move_to(p);
        } else {
            b.line_to(p);
        }
    }
    b.line_to(pt(1240.0, 660.0))
        .line_to(pt(40.0, 660.0))
        .close();
    b.finish().expect("path")
}

/// Vùng tô dưới `curves` cubic nối nhau chạy ngang, mỗi đoạn uốn mạnh theo chiều dọc.
fn wave(curves: usize) -> Path {
    let mut b = PathBuilder::new();
    b.move_to(pt(40.0, 300.0));
    for i in 0..curves {
        let x = |k: f32| 40.0 + 1200.0 * (i as f32 + k) / curves as f32;
        let bend = 40.0 + (i * 7 % 13) as f32 * 2.0;
        b.cubic_to(
            pt(x(1.0 / 3.0), 300.0 - bend),
            pt(x(2.0 / 3.0), 300.0 + bend),
            pt(x(1.0), 300.0),
        );
    }
    b.line_to(pt(1240.0, 660.0))
        .line_to(pt(40.0, 660.0))
        .close();
    b.finish().expect("path")
}

/// Diện tích của biên đã làm phẳng ở `tolerance`.
fn outline_area(path: &Path, tolerance: f32) -> f64 {
    use lyon_tessellation::path::iterator::PathIterator;
    let prepared = path.prepare(1.0, tolerance).expect("prepared");
    let cross = |a: lyon_tessellation::math::Point, b: lyon_tessellation::math::Point| {
        f64::from(a.x) * f64::from(b.y) - f64::from(b.x) * f64::from(a.y)
    };
    let twice: f64 = (prepared.path.iter().flattened(tolerance))
        .map(|event| match event {
            lyon_tessellation::path::PathEvent::Line { from, to } => cross(from, to),
            lyon_tessellation::path::PathEvent::End { last, first, .. } => cross(last, first),
            _ => 0.0,
        })
        .sum();
    (twice / 2.0).abs()
}

/// Hình dày cạnh theo một trục mà thưa theo trục kia thì tô được trong [`U_PATH`], đủ diện tích, không thủng, không chồng.
#[test]
fn long_charts_are_filled_within_the_work_cap() {
    for (name, path) in [("chart 10000", chart(10_000)), ("cubic 300", wave(300))] {
        let prepared = path.prepare(1.0, 0.05).expect("prepared");
        let down = prepared.sweep_activity(0.05, Orientation::Vertical);
        assert!(
            weights::ACTIVITY * down > U_PATH,
            "{name}: quét dọc đã vừa trần"
        );
        let mut meter = WorkMeter::unlimited();
        meter.begin_path(false);
        let style = MeshStyle::Fill(FillRule::NonZero);
        let mesh = path.tessellate(&style, 1.0, 0.05, &mut meter);
        println!(
            "MEASURED {name}: {} đơn vị của path, {} của khung",
            meter.path_units(),
            meter.used()
        );
        let mesh = mesh.unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(meter.path_units() <= U_PATH, "{name}");
        let want = outline_area(&path, 0.05);
        let unsigned = unsigned_area(&mesh);
        // Tổng diện tích không dấu bằng diện tích biên: không tam giác nào chồng, không chỗ nào hở.
        assert!(
            (unsigned - want).abs() < want * 1e-4,
            "{name}: lưới {unsigned}, biên {want}"
        );
    }
}

/// Vùng tô nhiều cubic uốn mạnh vượt trần ở số bước ước lượng thì được tính theo số đoạn thật, rồi làm phẳng thô hơn (tối đa 4
/// lần) tới khi vừa; quá nữa mới bị từ chối.
#[test]
fn a_thousand_bent_cubics_are_filled_within_the_work_cap() {
    // Lệch diện tích trên mỗi đoạn cong của hình cùng loại vốn đã vừa trần: lyon gộp đỉnh sát nhau, và tam giác lật bị bỏ.
    let small = wave(300);
    let mesh = small.fill_mesh(FillRule::NonZero, 1.0, 0.05).expect("mesh");
    let usual = (unsigned_area(&mesh) - outline_area(&small, 0.05)).abs() / 300.0;
    println!("MEASURED bent 300: lệch {usual:.5} px² mỗi đoạn cong");
    for (curves, coarser) in [(700, 1.0), (1_000, 2.0), (1_500, 4.0)] {
        for (name, path) in [
            ("ngang", wave(curves)),
            // Cùng hình xoay 90 độ: chỉ quét dọc mới rẻ.
            ("dọc", turned(&wave(curves))),
        ] {
            let steps = path.prepare(1.0, 0.05).expect("prepared").steps;
            assert!(
                (weights::ACTIVITY_COUNT + weights::STEP_FILL) * steps > U_PATH,
                "{curves}: ước lượng đã vừa trần"
            );
            let mut meter = WorkMeter::unlimited();
            meter.begin_path(false);
            let style = MeshStyle::Fill(FillRule::NonZero);
            let mesh = path.tessellate(&style, 1.0, 0.05, &mut meter);
            println!(
                "MEASURED bent {curves} {name}: {} đơn vị của path, {} của khung",
                meter.path_units(),
                meter.used()
            );
            let mesh = mesh.unwrap_or_else(|e| panic!("{curves} {name}: {e:?}"));
            assert!(meter.path_units() <= U_PATH, "{curves} {name}");
            // Đúng diện tích của biên làm phẳng ở tolerance đó: đủ hình, không thủng, không chồng.
            let want = outline_area(&path, 0.05 * coarser);
            let off = (unsigned_area(&mesh) - want) / curves as f64;
            println!("MEASURED bent {curves} {name}: lệch {off:.5} px² mỗi đoạn cong");
            assert!(
                off.abs() < 0.05,
                "{curves} {name}: {off} px² mỗi đoạn cong, thường {usual}"
            );
        }
    }
    let error = wave(3_000).fill_mesh(FillRule::NonZero, 1.0, 0.05);
    assert!(matches!(error, Err(Error::Budget(_))), "{error:?}");
}

/// `path` với `x` và `y` đổi chỗ.
fn turned(path: &Path) -> Path {
    let t = |p: Point| pt(p.y, p.x);
    let mut b = PathBuilder::new();
    for segment in path.data.segments.iter() {
        match *segment {
            Segment::MoveTo(a) => b.move_to(t(a)),
            Segment::LineTo(a) => b.line_to(t(a)),
            Segment::QuadTo(c, a) => b.quad_to(t(c), t(a)),
            Segment::CubicTo(c1, c2, a) => b.cubic_to(t(c1), t(c2), t(a)),
            Segment::Close => b.close(),
        };
    }
    b.finish().expect("path")
}

/// Tổng diện tích không dấu của các tam giác.
fn unsigned_area(mesh: &Mesh) -> f64 {
    (mesh.indices.as_chunks::<3>().0.iter())
        .map(|t| {
            let [a, b, c] = t.map(|i| mesh.positions[i as usize].map(f64::from));
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() / 2.0
        })
        .sum()
}

/// `A` đếm thô (O(V·E)) theo định nghĩa: Σ qua đỉnh, số cạnh có `y_min < y < y_max`.
fn brute_activity(points: &[(f32, f32)]) -> u64 {
    let mut a = 0;
    for &(_, y) in points {
        for i in 0..points.len() {
            let (y0, y1) = (points[i].1, points[(i + 1) % points.len()].1);
            if y0.min(y1) < y && y < y0.max(y1) {
                a += 1;
            }
        }
    }
    a
}

#[test]
fn sweep_activity_matches_a_brute_force_count() {
    let triangle = [(0.0, 0.0), (10.0, 5.0), (0.0, 10.0)];
    let path = polyline(&triangle, true);
    let prepared = path.prepare(1.0, 0.1).expect("prepared");
    assert_eq!(prepared.sweep_activity(0.1, Orientation::Vertical), 1);
    let mut state = 0x5eed_a11c_u64;
    let mut next = move || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 40) as f32 / (1u64 << 24) as f32
    };
    for case in 0..50 {
        let n = 3 + case * 7;
        let points: Vec<(f32, f32)> = (0..n)
            .map(|_| ((next() * 200.0).round(), (next() * 200.0).round()))
            .collect();
        let path = polyline(&points, true);
        let prepared = path.prepare(1.0, 0.1).expect("prepared");
        assert_eq!(
            prepared.sweep_activity(0.1, Orientation::Vertical),
            brute_activity(&points),
            "ca {case}"
        );
        let turned: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (y, x)).collect();
        assert_eq!(
            prepared.sweep_activity(0.1, Orientation::Horizontal),
            brute_activity(&turned),
            "ca {case}, quét ngang"
        );
    }
}

/// Nét tròn trên đường cong uốn gấp không thò ra ngoài nửa bề rộng: lyon nối các dây cung bên trong một đường cong bằng miter.
#[test]
fn round_strokes_do_not_stick_out_where_a_curve_turns_sharply() {
    use lyon_tessellation::path::iterator::PathIterator;
    let mut quad = PathBuilder::new();
    quad.move_to(pt(60.0, 60.0))
        .quad_to(pt(160.0, 61.0), pt(62.0, 64.0));
    let mut cubic = PathBuilder::new();
    cubic
        .move_to(pt(60.0, 160.0))
        .cubic_to(pt(200.0, 60.0), pt(60.0, 60.0), pt(196.0, 160.0));
    for (name, path) in [("bậc 2", quad), ("bậc 3", cubic)] {
        let path = path.finish().expect("path");
        for width in [1.0, 4.0, 24.0, 48.0] {
            let style = StrokeStyle::new(width)
                .expect("style")
                .with_join(LineJoin::Round)
                .with_cap(LineCap::Round);
            let mesh = path.stroke_mesh(&style, 1.0, 0.05).expect("mesh");
            let line: Vec<_> = (path.prepare(1.0, 0.01).expect("prepared").path.iter())
                .flattened(0.01)
                .filter_map(|event| match event {
                    lyon_tessellation::path::PathEvent::Line { from, to } => Some((from, to)),
                    _ => None,
                })
                .collect();
            let out = (mesh.positions.iter())
                .map(|&[x, y]| {
                    let p = lyon_tessellation::math::point(x, y);
                    let near = |&(a, b): &(lyon_tessellation::math::Point, _)| {
                        let d: lyon_tessellation::math::Vector = b - a;
                        let t = ((p - a).dot(d) / d.square_length()).clamp(0.0, 1.0);
                        (p - (a + d * t)).length()
                    };
                    line.iter().map(near).fold(f32::INFINITY, f32::min) - width / 2.0
                })
                .fold(0.0, f32::max);
            println!("MEASURED round {name} rộng {width}: thò ra {out:.3} px");
            assert!(out < 0.35, "{name} rộng {width}: thò ra {out} px");
        }
    }
}

#[test]
fn round_join_estimate_counts_joins_not_flattening_steps() {
    // 1.000 cubic nối nhau, nét Round/Round rộng 2 dp ở scale 2, tolerance 0,05 (bench `bez1000 s2 t0,05`):
    // cung 7 đoạn; nối ở 1.000 chỗ nối đoạn + 3 chỗ quay gắt mỗi cubic, cộng hai đầu.
    let mut b = PathBuilder::new();
    b.move_to(pt(0.0, 0.0));
    for i in 0..1_000 {
        let x = i as f32 * 10.0;
        b.cubic_to(pt(x + 3.0, 8.0), pt(x + 7.0, -8.0), pt(x + 10.0, 0.0));
    }
    let path = b.finish().expect("path");
    let style = StrokeStyle::new(2.0)
        .expect("style")
        .with_join(LineJoin::Round)
        .with_cap(LineCap::Round);
    let prepared = path.prepare(2.0, 0.05).expect("prepared");
    let arc = flatten_steps(2.0, 0.05);
    assert_eq!(arc, 7);
    assert!(prepared.steps > 4_000, "{}", prepared.steps);
    assert_eq!(
        stroke_extra_steps(&prepared, &style, 4.0, 0.05),
        (1_000 + 3 * 1_000) * arc + 2 * arc
    );
    // Polyline: một nối mỗi đoạn vẽ, không đổi so với trước.
    let line = polyline(&[(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)], false);
    let prepared = line.prepare(2.0, 0.05).expect("prepared");
    assert_eq!(
        stroke_extra_steps(&prepared, &style, 4.0, 0.05),
        3 * arc + 2 * arc
    );
}

/// Hướng của tam giác `[a, b, c]` sau khi snap toạ độ pixel về lưới `1/256` (như GPU).
fn snapped_orientation(mesh: &Mesh, t: &[u32]) -> i128 {
    let p = |i: u32| {
        let q = mesh.positions[i as usize];
        q.map(|v| (f64::from(v) * 256.0).round_ties_even() as i128)
    };
    let (a, b, c) = (p(t[0]), p(t[1]), p(t[2]));
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// Ca 1767 của bộ sinh I-P8: tô `EvenOdd` ở 2x thì bộ lọc bỏ tam giác, nên biên được tô lại.
fn folded_path() -> Path {
    let mut b = PathBuilder::new();
    b.move_to(pt(22.0, 7.5))
        .line_to(pt(17.212_56, 8.325_42))
        .line_to(pt(7.5, 10.0))
        .line_to(pt(5.5, 24.0));
    b.finish().expect("path")
}

/// Lưới của [`folded_path`] và công đã tiêu với đồng hồ `meter`.
fn fill_folded(mut meter: WorkMeter, exempt: bool) -> (Result<Mesh, Stop>, u64) {
    meter.begin_path(exempt);
    let style = MeshStyle::Fill(FillRule::EvenOdd);
    let mesh = folded_path().tessellate(&style, 2.0, 0.05, &mut meter);
    (mesh, meter.path_units())
}

/// Công của [`folded_path`] khi chưa kể lượt tô lại biên.
fn first_pass_units() -> u64 {
    let split = folded_path()
        .work_split(&MeshStyle::Fill(FillRule::EvenOdd), 2.0, 0.05)
        .expect("split");
    split.check + split.lyon
}

#[test]
fn refill_work_counts_against_the_frame_budget() {
    let (mesh, units) = fill_folded(WorkMeter::unlimited(), false);
    assert!(mesh.is_ok() && units > first_pass_units(), "{units}");
    assert_eq!(
        fill_folded(WorkMeter::frame(units), false),
        (mesh.clone(), units)
    );
    // Thiếu một đơn vị: hoãn, không trả lưới chưa tô lại (lưới trong cache không được phụ thuộc ngân sách khung).
    let (deferred, used) = fill_folded(WorkMeter::frame(units - 1), false);
    assert_eq!(deferred, Err(Stop::Deferred));
    assert!((first_pass_units()..units).contains(&used), "{used}");
    assert_eq!(fill_folded(WorkMeter::frame(1), true), (mesh, units));
}

#[test]
fn refill_over_the_path_cap_keeps_the_filtered_mesh() {
    let (refilled, _) = fill_folded(WorkMeter::unlimited(), false);
    let cap = first_pass_units();
    let capped = WorkMeter {
        path_cap: cap,
        ..WorkMeter::unlimited()
    };
    let (kept, used) = fill_folded(capped, false);
    assert_eq!(used, cap);
    let kept = kept.expect("path vẽ được trước đây vẫn vẽ được");
    assert!(!kept.indices.is_empty());
    assert_ne!(Ok(kept), refilled);
}

#[test]
fn fill_meshes_keep_one_orientation_after_snapping() {
    // Hai ca rút gọn: ca 705 (NonZero, 1,25x, hai tam giác mảnh chung cạnh cùng phía) và ca
    // 1767 (EvenOdd, 2x, tam giác mảnh đổi chiều khi snap). Sau lọc I-P8 không còn tam giác ngược chiều
    // sau snap (tam giác diện tích 0 được giữ).
    let mut b = PathBuilder::new();
    b.move_to(pt(22.5, 11.5))
        .move_to(pt(31.5, 10.5))
        .line_to(pt(21.805_128, 15.720_316))
        .line_to(pt(5.5, 24.5))
        .line_to(pt(2.0, 35.5));
    let case_705 = b.finish().expect("path");
    let case_1767 = folded_path();
    for (path, rule, scale) in [
        (&case_705, FillRule::NonZero, 1.25),
        (&case_1767, FillRule::EvenOdd, 2.0),
    ] {
        let mesh = path.fill_mesh(rule, scale, 0.05).expect("mesh");
        let signs: Vec<i128> = mesh
            .indices
            .chunks(3)
            .map(|t| snapped_orientation(&mesh, t).signum())
            .collect();
        // Tam giác diện tích 0 sau snap không phủ mẫu nào nên được giữ; mọi tam giác còn lại cùng một hướng.
        let covering: Vec<i128> = signs.iter().copied().filter(|&s| s != 0).collect();
        assert!(!covering.is_empty());
        assert!(
            covering.iter().all(|&s| s == covering[0]),
            "{rule:?} {scale}: {signs:?}"
        );
    }
}

/// Đo giá của lyon trên vùng tô nhiều cubic uốn mạnh, so với mô hình công (bản release): thời gian nhỏ nhất của 20 lần.
/// `cargo test --release -p pavo-engine --lib --locked measure_bent_fills -- --ignored --nocapture --test-threads=1`
#[test]
#[ignore = "phép đo, chạy tay"]
fn measure_bent_fills() {
    use lyon_tessellation as lyon;
    use lyon_tessellation::path::iterator::PathIterator;
    for curves in [300, 1_000, 1_500, 2_000, 3_000] {
        let path = wave(curves);
        for tolerance in [0.05, 0.1, 0.2] {
            let prepared = path.prepare(1.0, tolerance).expect("prepared");
            let real = prepared.path.iter().flattened(tolerance).count();
            for sweep in [Orientation::Vertical, Orientation::Horizontal] {
                // Quét dọc tốn theo số cạnh ở mỗi `y`: hàng giây khi có hàng nghìn đoạn cong.
                if sweep == Orientation::Vertical && curves > 300 {
                    continue;
                }
                let options = lyon::FillOptions::tolerance(tolerance)
                    .with_sweep_orientation(sweep)
                    .with_fill_rule(lyon::path::FillRule::NonZero);
                let mut least = [u128::MAX; 2];
                let mut activity = 0;
                for _ in 0..20 {
                    let started = std::time::Instant::now();
                    activity = std::hint::black_box(prepared.sweep_activity(tolerance, sweep));
                    least[0] = least[0].min(started.elapsed().as_nanos());
                    let mut out = MeshLimits::DEFAULT.collector();
                    let started = std::time::Instant::now();
                    lyon::FillTessellator::new()
                        .tessellate_path(&prepared.path, &options, &mut out)
                        .expect("lyon");
                    least[1] = least[1].min(started.elapsed().as_nanos());
                }
                println!(
                    "MEASURED bent curves={curves} tolerance={tolerance} sweep={sweep:?} estimated={} real={real} \
                     activity={activity} count_ns={} lyon_ns={}",
                    prepared.steps, least[0], least[1]
                );
            }
        }
    }
}

/// Đo thời gian trên mỗi đơn vị của mô hình công (bản release): mỗi ca chạy 7 lượt, mỗi lượt lấy lần nhanh nhất của 5 lần; in
/// trung vị, lượt lâu nhất của `ns/u` và tỉ số của chúng.
/// `cargo test --release -p pavo-engine --lib --locked measure_time_per_unit -- --ignored --nocapture --test-threads=1`
#[test]
#[ignore = "phép đo, chạy tay"]
fn measure_time_per_unit() {
    let fill = MeshStyle::Fill(FillRule::NonZero);
    let stroke = |join, cap| {
        let style = StrokeStyle::new(3.0).expect("stroke");
        MeshStyle::Stroke(style.with_join(join).with_cap(cap))
    };
    let miter = stroke(LineJoin::Miter, LineCap::Butt);
    let round = stroke(LineJoin::Round, LineCap::Round);
    let cases = [
        ("fill circle 5000", circle(5_000, 500.0), &fill),
        ("fill star 91/45", star(91, 45, 500.0), &fill),
        ("fill arcs 1000", arc_chain(1_000), &fill),
        ("fill fan 60", fan(60), &fill),
        ("fill chart 1000", chart(1_000), &fill),
        ("fill chart 10000", chart(10_000), &fill),
        ("fill wave 300", wave(300), &fill),
        ("fill wave 700", wave(700), &fill),
        ("fill wave 1000", wave(1_000), &fill),
        ("stroke miter chart 10000", chart(10_000), &miter),
        ("stroke round chart 10000", chart(10_000), &round),
        ("stroke miter wave 1000", wave(1_000), &miter),
        ("stroke round wave 1000", wave(1_000), &round),
        ("stroke round curves 1000", many_curves(1_000, 60.0), &round),
    ];
    for (name, path, style) in cases {
        let mut units = 0;
        let mut rounds = Vec::new();
        for _ in 0..7 {
            let mut least = u128::MAX;
            for _ in 0..5 {
                let mut meter = WorkMeter::unlimited();
                meter.begin_path(false);
                let started = std::time::Instant::now();
                let mesh = path.tessellate(style, 1.0, 0.05, &mut meter);
                least = least.min(started.elapsed().as_nanos());
                if let Err(e) = std::hint::black_box(mesh) {
                    println!("MEASURED ns/u {name}: bị từ chối, {e:?}");
                }
                units = meter.used();
            }
            rounds.push(least as f64 / units as f64);
        }
        rounds.sort_by(f64::total_cmp);
        println!(
            "MEASURED ns/u {name}: units={units} median={:.3} worst={:.3} worst/median={:.3}",
            rounds[3],
            rounds[6],
            rounds[6] / rounds[3]
        );
    }
}
