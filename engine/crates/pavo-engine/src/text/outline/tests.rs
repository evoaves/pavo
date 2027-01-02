use super::*;
use crate::text::coverage::cubic_at;

#[test]
fn a_mask_box_grows_to_whole_pixels_after_the_shift() {
    let mut path = Vec::new();
    add_rect(&mut path, (0.25, -1.5), 2.5, 4.0);
    let area = |dx, dy| PixelBox::of_mask(&path, Point::new(dx, dy));
    let expected = |left, top, width, height| PixelBox {
        left,
        top,
        width,
        height,
    };
    assert_eq!(area(0.0, 0.0), expected(0, 3, 3, 5));
    assert_eq!(area(0.25, 0.5), expected(0, 3, 3, 4));
    assert_eq!(area(0.75, 0.0), expected(1, 3, 3, 5));
    assert_eq!(area(-0.5, 0.0), expected(-1, 3, 4, 5));
    // Hình không có điểm nào nằm ở bút.
    assert_eq!(
        PixelBox::of_mask(&[], Point::new(0.25, 0.0)),
        expected(0, 0, 1, 0)
    );
}

#[test]
fn bounds_include_control_points() {
    let path = [
        Command::MoveTo(Point::new(1.0, 1.0)),
        Command::QuadTo(Point::new(5.0, -3.0), Point::new(2.0, 2.0)),
        Command::Close,
    ];
    assert_eq!(bounds(&path), (Point::new(1.0, -3.0), Point::new(5.0, 2.0)));
}

/// Cung từ `from` tới `to`, mỗi lệnh 8 điểm.
fn arc(from: Point, radii: (f32, f32), degrees: f32, flags: (bool, bool), to: Point) -> Vec<Point> {
    let mut path = Vec::new();
    add_arc(&mut path, from, radii, degrees, flags, to);
    let (mut at, mut points) = (from, vec![from]);
    for command in path {
        let Command::CurveTo(a, b, c) = command else {
            panic!("{command:?}");
        };
        points.extend((1..=8).map(|i| cubic_at([at, a, b, c], i as f32 / 8.0)));
        at = c;
    }
    assert_eq!(at, to);
    points
}

/// Góc quay có dấu quanh `center` khi đi hết `points`.
fn turn(points: &[Point], center: Point) -> f32 {
    let steps = points.windows(2).map(|w| {
        let (a, b) = (w[0] - center, w[1] - center);
        a.cross(b).atan2(a.dot(b))
    });
    steps.sum::<f32>().to_degrees()
}

/// Bốn cung giữa (10, 0) và (0, 10), bán kính 10: tâm ở (0, 0) hoặc (10, 10), một phần tư hay ba phần tư vòng.
#[test]
fn the_flags_of_an_arc_choose_one_of_four() {
    let (from, to) = (Point::new(10.0, 0.0), Point::new(0.0, 10.0));
    for (large, sweep, center, degrees) in [
        (false, true, 0.0, 90.0),
        (true, false, 0.0, -270.0),
        (false, false, 10.0, -90.0),
        (true, true, 10.0, 270.0),
    ] {
        let points = arc(from, (10.0, 10.0), 0.0, (large, sweep), to);
        let center = Point::new(center, center);
        for p in &points {
            let radius = (*p - center).length();
            assert!((radius - 10.0).abs() < 0.01, "{large} {sweep}: {p:?}");
        }
        let turned = turn(&points, center);
        assert!((turned - degrees).abs() < 0.1, "{large} {sweep}: {turned}");
    }
}

/// Ellipse quay 30°: đưa về hệ của nó thì mọi điểm nằm trên đường tròn đơn vị quanh cùng một tâm.
#[test]
fn a_rotated_arc_stays_on_its_ellipse() {
    let (rx, ry, degrees) = (8.0, 3.0, 30.0_f32);
    let (sin, cos) = degrees.to_radians().sin_cos();
    let unit = |p: Point| Point::new((cos * p.x + sin * p.y) / rx, (cos * p.y - sin * p.x) / ry);
    let points = arc(
        Point::new(1.0, 2.0),
        (rx, ry),
        degrees,
        (true, true),
        Point::new(4.0, 5.0),
    );
    let points: Vec<Point> = points.into_iter().map(unit).collect();
    // Tâm là giao của hai đường trung trực.
    let (a, b, c) = (
        points[0],
        points[points.len() / 3],
        points[2 * points.len() / 3],
    );
    let (u, v) = (b - a, c - a);
    let d = 2.0 * u.cross(v);
    let (uu, vv) = (u.dot(u), v.dot(v));
    let center = a + Point::new((v.y * uu - u.y * vv) / d, (u.x * vv - v.x * uu) / d);
    for p in &points {
        assert!(
            ((*p - center).length() - 1.0).abs() < 0.002,
            "{p:?} {center:?}"
        );
    }
    assert!(turn(&points, center) > 180.0);
}

/// Bán kính không đủ dài thì ellipse được phóng vừa đủ: nửa vòng có tâm ở giữa.
#[test]
fn a_short_radius_is_scaled_up() {
    let points = arc(
        Point::ZERO,
        (1.0, 1.0),
        0.0,
        (false, true),
        Point::new(10.0, 0.0),
    );
    for p in &points {
        assert!(
            ((*p - Point::new(5.0, 0.0)).length() - 5.0).abs() < 0.01,
            "{p:?}"
        );
    }
    assert!(points.iter().all(|p| p.y <= 1e-3), "quay theo chiều dương");
}

#[test]
fn corner_radii_stop_at_half_a_side() {
    let mut path = Vec::new();
    add_round_rect(&mut path, (0.0, 0.0), 10.0, 4.0, (50.0, 1.0));
    assert_eq!(path[0], Command::MoveTo(Point::new(5.0, 0.0)));
    assert_eq!(bounds(&path), (Point::ZERO, Point::new(10.0, 4.0)));
}
