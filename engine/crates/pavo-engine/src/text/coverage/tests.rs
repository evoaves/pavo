//! So độ phủ với tích phân tính thẳng bằng `f64`, mỗi pixel một phép tính riêng, trên đường cong chia rất mịn.

use super::*;
use crate::text::outline::{add_ellipse, add_rect};
use crate::text::test_faces::Random;

/// Các đoạn thẳng của hình, đã đóng mọi đường con.
fn segments(commands: &[Command]) -> Vec<[(f64, f64); 2]> {
    let wide = |p: Point| (f64::from(p.x), f64::from(p.y));
    let mix = |a: (f64, f64), b: (f64, f64), t: f64| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    let mut out = Vec::new();
    let (mut start, mut at) = ((0.0, 0.0), (0.0, 0.0));
    for command in commands {
        let mut points: Vec<_> = command.points().map(wide).collect();
        match command {
            Command::MoveTo(_) => {
                out.push([at, start]);
                (start, at) = (points[0], points[0]);
                continue;
            }
            Command::Close => points.push(start),
            _ => {}
        }
        points.insert(0, at);
        // Dây cung cách đường cong chưa tới một phần nghìn pixel.
        let steps = points
            .windows(2)
            .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1));
        let count = match points.len() {
            2 => 1,
            _ => (steps.sum::<f64>() * 2000.0).sqrt().ceil() as usize + 1,
        };
        for i in 1..=count {
            let t = i as f64 / count as f64;
            // De Casteljau cho bậc bất kỳ.
            let mut level = points.clone();
            while level.len() > 1 {
                level = level.windows(2).map(|w| mix(w[0], w[1], t)).collect();
            }
            out.push([at, level[0]]);
            at = level[0];
        }
    }
    out.push([at, start]);
    out
}

/// Độ phủ chính xác (0..=255) của từng pixel.
pub(in crate::text) fn exact(
    commands: &[Command],
    rule: Rule,
    (width, height): (usize, usize),
) -> Vec<f64> {
    // Nguyên hàm của `clamp(u, 0, 1)`.
    let ramp = |u: f64| match u {
        ..0.0 => 0.0,
        0.0..1.0 => u * u / 2.0,
        _ => u - 0.5,
    };
    let mut winding = vec![0.0; width * height];
    for [a, b] in segments(commands) {
        let (top, bottom) = (a.1.min(b.1), a.1.max(b.1));
        let rows = top.max(0.0) as usize..(bottom.ceil().max(0.0) as usize).min(height);
        for y in rows {
            let (from, to) = (top.max(y as f64), bottom.min(y as f64 + 1.0));
            if to <= from {
                continue;
            }
            let x = |y: f64| a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1);
            let sign = if b.1 > a.1 { to - from } else { from - to };
            for (column, cell) in winding[y * width..][..width].iter_mut().enumerate() {
                let right = column as f64 + 1.0;
                let (u, v) = (right - x(from), right - x(to));
                let part = if (u - v).abs() < 1e-9 {
                    u.clamp(0.0, 1.0)
                } else {
                    (ramp(v) - ramp(u)) / (v - u)
                };
                *cell += sign * part;
            }
        }
    }
    let covered = |w: f64| match rule {
        Rule::NonZero => w.abs().min(1.0),
        Rule::EvenOdd => (w.abs() % 2.0).min(2.0 - w.abs() % 2.0),
    };
    winding.into_iter().map(|w| covered(w) * 255.0).collect()
}

/// Lệch lớn nhất giữa bộ tô và phép tính chính xác.
fn error(commands: &[Command], rule: Rule, size: (usize, usize)) -> f64 {
    let ours = cover(commands, rule, (0, 0), size);
    let exact = exact(commands, rule, size);
    assert_eq!(ours.len(), exact.len());
    let differences = ours
        .iter()
        .zip(&exact)
        .map(|(a, b)| (f64::from(*a) - b).abs());
    differences.fold(0.0, f64::max)
}

#[test]
fn coverage_is_the_area_inside_the_shape() {
    let mut random = Random(0x0032_0004_c07e_0001);
    let mut worst: f64 = 0.0;
    for case in 0..400 {
        let size = (1 + random.below(40), 1 + random.below(40));
        // Một phần của hình nằm ngoài ảnh, ở cả bốn phía.
        let spread = random.pick(&[1.0, 1.0, 3.0, 20.0]);
        let mut point = || {
            let mut at = |side: usize| {
                let t = random.below(10_000) as f32 / 10_000.0;
                (t - 0.5) * side as f32 * spread + side as f32 / 2.0
            };
            Point::new(at(size.0), at(size.1))
        };
        let mut path = vec![Command::MoveTo(point())];
        for i in 0..6 {
            let (a, b, c) = (point(), point(), point());
            path.push(match (case + i) % 5 {
                0 => Command::QuadTo(a, b),
                1 => Command::CurveTo(a, b, c),
                2 if case % 2 == 0 => Command::Close,
                3 if case % 3 == 0 => Command::MoveTo(a),
                _ => Command::LineTo(a),
            });
        }
        let rule = if case % 2 == 0 {
            Rule::NonZero
        } else {
            Rule::EvenOdd
        };
        let error = error(&path, rule, size);
        assert!(error <= 2.0, "{case}: lệch {error}: {path:?}");
        worst = worst.max(error);
    }
    println!("lệch lớn nhất {worst}");
}

#[test]
fn whole_pixels_are_full_and_the_rest_is_empty() {
    let mut path = Vec::new();
    add_rect(&mut path, (1.0, 2.0), 3.0, 1.0);
    let mut expected = [0; 6 * 4];
    expected[2 * 6 + 1..2 * 6 + 4].fill(255);
    assert_eq!(cover(&path, Rule::NonZero, (0, 0), (6, 4)), expected);
    // Góc ảnh dời hình đi bấy nhiêu pixel.
    assert_eq!(cover(&path, Rule::NonZero, (1, 2), (3, 1)), [255; 3]);
    let mut half = Vec::new();
    add_rect(&mut half, (0.5, 0.25), 1.0, 0.5);
    assert_eq!(cover(&half, Rule::NonZero, (0, 0), (2, 1)), [64, 64]);
}

#[test]
fn the_rule_decides_what_a_doubly_wound_area_is() {
    let mut path = Vec::new();
    add_rect(&mut path, (0.0, 0.0), 4.0, 4.0);
    add_rect(&mut path, (1.0, 1.0), 2.0, 2.0);
    let middle = |rule| cover(&path, rule, (0, 0), (4, 4))[5];
    assert_eq!((middle(Rule::NonZero), middle(Rule::EvenOdd)), (255, 0));
}

#[test]
fn a_large_circle_has_the_area_of_a_circle() {
    let mut path = Vec::new();
    add_ellipse(&mut path, (600.0, 600.0), 590.0, 590.0);
    let mask = cover(&path, Rule::NonZero, (0, 0), (1200, 1200));
    let area = mask.iter().map(|v| f64::from(*v)).sum::<f64>() / 255.0;
    let expected = std::f64::consts::PI * 590.0 * 590.0;
    // Đường cong bậc ba thay cho cung tròn tự nó lệch tới 2 phần vạn bán kính.
    assert!((area / expected - 1.0).abs() < 4e-4, "{area} {expected}");
}

/// Một chữ rất lớn không để lại vùng nhớ lớn cho tới hết chương trình.
#[test]
fn a_huge_image_does_not_keep_its_memory() {
    let mut canvas = Canvas::default();
    let mut path = Vec::new();
    add_rect(&mut path, (1.0, 1.0), 3000.0, 3000.0);
    for (side, most) in [(3000, 1 << 20), (40, 1 << 20)] {
        let image = canvas.cover(&path, Rule::NonZero, (side, side), |p| p);
        assert_eq!(image.len(), side * side);
        assert!(canvas.cells.capacity() <= most, "{side}");
    }
}

/// Số vô hạn, `NaN` và toạ độ rất lớn: không panic, không treo.
#[test]
fn broken_coordinates_do_no_harm() {
    let mut random = Random(0x0032_0004_bad0_0001);
    let strange = [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::MAX,
        f32::MIN,
        f32::MIN_POSITIVE,
        1e20,
        -1e20,
        1e9,
        3.0,
        0.0,
    ];
    for case in 0..3000 {
        let mut point = || Point::new(random.pick(&strange), random.pick(&strange));
        let path = [
            Command::MoveTo(point()),
            Command::LineTo(point()),
            Command::QuadTo(point(), point()),
            Command::CurveTo(point(), point(), point()),
            Command::Close,
            Command::LineTo(point()),
        ];
        let rule = if case % 2 == 0 {
            Rule::NonZero
        } else {
            Rule::EvenOdd
        };
        assert_eq!(cover(&path, rule, (0, 0), (9, 7)).len(), 63);
    }
    assert!(cover(&[], Rule::NonZero, (0, 0), (0, 7)).is_empty());
    assert_eq!(cover(&[], Rule::NonZero, (0, 0), (2, 1)), [0, 0]);
}
