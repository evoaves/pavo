//! So nét viền với định nghĩa của nó: với đầu tròn và chỗ nối tròn, một điểm thuộc nét khi cách đường không quá nửa bề rộng.

use super::*;
use crate::text::coverage::cover;
use crate::text::old_ink;
use crate::text::outline::{Rule, add_arc, add_ellipse, add_rect, add_round_rect, bounds};
use crate::text::test_faces::Random;

const SIDE: usize = 48;
const MOST: usize = 1 << 18;

fn p(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn round(width: f32) -> Stroke {
    Stroke {
        width,
        cap: Cap::Round,
        join: Join::Round,
        miter_limit: 4.0,
    }
}

fn mask(path: &[Command], style: &Stroke) -> Vec<u8> {
    let outline = stroke(path, style, MOST).unwrap();
    cover(&outline, Rule::NonZero, (0, 0), (SIDE, SIDE))
}

fn old_mask(path: &[Command], style: &Stroke) -> Vec<u8> {
    let outline = old_ink::stroke(path, style, MOST).unwrap();
    old_ink::cover(&outline, Rule::NonZero, (0, 0), (SIDE, SIDE))
}

/// Đường gồm các đoạn thẳng rất ngắn.
fn points(path: &[Command]) -> Vec<[Point; 2]> {
    let (mut start, mut at, mut out) = (Point::ZERO, Point::ZERO, Vec::new());
    for command in path {
        let curve: [Point; 4] = match *command {
            Command::MoveTo(to) => {
                (start, at) = (to, to);
                continue;
            }
            Command::LineTo(to) => [at, at.lerp(to, 1.0 / 3.0), at.lerp(to, 2.0 / 3.0), to],
            Command::QuadTo(c, to) => [at, at.lerp(c, 2.0 / 3.0), to.lerp(c, 2.0 / 3.0), to],
            Command::CurveTo(a, b, to) => [at, a, b, to],
            Command::Close => {
                let to = start;
                [at, at.lerp(to, 1.0 / 3.0), at.lerp(to, 2.0 / 3.0), to]
            }
        };
        for i in 1..=64 {
            let next = cubic_at(curve, i as f32 / 64.0);
            out.push([at, next]);
            at = next;
        }
    }
    out
}

/// Độ phủ theo định nghĩa, 16 × 16 điểm mẫu mỗi pixel ở mép nét.
fn sampled(path: &[Command], width: f32) -> Vec<u8> {
    const GRID: usize = 16;
    let parts = points(path);
    let distance = |q: Point, [a, b]: [Point; 2]| {
        let way = b - a;
        let t = ((q - a).dot(way) / way.dot(way).max(1e-12)).clamp(0.0, 1.0);
        (q - a.lerp(b, t)).length()
    };
    let radius = width / 2.0;
    let pixel = |x: usize, y: usize| {
        let middle = p(x as f32 + 0.5, y as f32 + 0.5);
        let away: Vec<f32> = parts.iter().map(|part| distance(middle, *part)).collect();
        let nearest = away.iter().copied().fold(f32::MAX, f32::min);
        if (nearest - radius).abs() > 0.75 {
            return if nearest < radius { 255 } else { 0 };
        }
        // Chỉ các đoạn có thể chạm tới pixel này.
        let close: Vec<_> = parts
            .iter()
            .zip(&away)
            .filter(|(_, d)| **d < radius + 0.75)
            .collect();
        let inside = (0..GRID * GRID).filter(|i| {
            let at = |base: usize, i: usize| base as f32 + (i as f32 + 0.5) / GRID as f32;
            let q = p(at(x, i % GRID), at(y, i / GRID));
            close.iter().any(|(part, _)| distance(q, **part) <= radius)
        });
        (inside.count() * 255 / (GRID * GRID)) as u8
    };
    (0..SIDE * SIDE)
        .map(|i| pixel(i % SIDE, i / SIDE))
        .collect()
}

/// Số pixel lệch quá `limit`, và lệch lớn nhất.
fn difference(a: &[u8], b: &[u8], limit: u8) -> (usize, u8) {
    let differences = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b));
    let over = differences.clone().filter(|d| *d > limit).count();
    (over, differences.max().unwrap())
}

fn shapes() -> Vec<(&'static str, Vec<Command>)> {
    let mut circle = Vec::new();
    add_ellipse(&mut circle, (24.0, 24.0), 15.0, 11.0);
    let mut card = Vec::new();
    add_round_rect(&mut card, (8.0, 10.0), 30.0, 26.0, (9.0, 8.0));
    let mut square = Vec::new();
    add_rect(&mut square, (10.3, 9.6), 25.0, 27.0);
    let mut arc = vec![Command::MoveTo(p(10.0, 30.0))];
    add_arc(
        &mut arc,
        p(10.0, 30.0),
        (16.0, 9.0),
        25.0,
        (true, true),
        p(33.0, 22.0),
    );
    let wave = vec![
        Command::MoveTo(p(7.0, 30.0)),
        Command::CurveTo(p(15.0, 10.0), p(28.0, 42.0), p(40.0, 14.0)),
    ];
    let open = vec![
        Command::MoveTo(p(8.0, 9.0)),
        Command::LineTo(p(38.0, 12.0)),
        Command::LineTo(p(31.0, 36.0)),
        Command::QuadTo(p(18.0, 40.0), p(11.0, 27.0)),
    ];
    vec![
        ("ellipse", circle),
        ("góc tròn", card),
        ("vuông", square),
        ("cung", arc),
        ("bậc ba", wave),
        ("gãy", open),
    ]
}

/// Nét có mép trong gấp lại: đường cong gắt hơn nửa bề rộng nét, điểm nhọn, đi rồi quay lại.
fn tight_shapes() -> Vec<(&'static str, Vec<Command>)> {
    let mut dot = Vec::new();
    add_ellipse(&mut dot, (24.0, 24.0), 2.5, 2.0);
    vec![
        ("vòng nhỏ", dot),
        (
            "điểm lùi",
            vec![
                Command::MoveTo(p(12.0, 34.0)),
                Command::CurveTo(p(40.0, 8.0), p(8.0, 8.0), p(36.0, 34.0)),
            ],
        ),
        (
            "quay lại",
            vec![
                Command::MoveTo(p(12.0, 20.0)),
                Command::LineTo(p(36.0, 24.0)),
                Command::LineTo(p(14.0, 26.0)),
            ],
        ),
        (
            "đoạn ngắn",
            vec![
                Command::MoveTo(p(12.0, 24.0)),
                Command::LineTo(p(24.0, 24.0)),
                Command::LineTo(p(25.0, 26.0)),
                Command::LineTo(p(24.0, 27.0)),
                Command::LineTo(p(36.0, 30.0)),
            ],
        ),
    ]
}

#[test]
fn a_round_stroke_is_every_point_near_the_path() {
    for (name, path) in shapes() {
        for width in [0.8, 2.0, 5.0, 9.0] {
            let (over, worst) = difference(&mask(&path, &round(width)), &sampled(&path, width), 16);
            // Lưới 16 × 16 tự nó lệch tới 1/32 pixel ở mỗi mép thẳng đứng. Góc trong của chỗ nối với một đường cong: các đoạn
            // của đường cong quá ngắn để cắt mép, nên một hai pixel được tính phủ hơn một chút.
            println!("nét tròn {name} {width}: {over} pixel quá 16, nhất {worst}");
            assert!(
                worst <= 32 && over <= 4,
                "{name} {width}: {worst}, {over} pixel"
            );
        }
    }
}

/// Ở đây hai phần của nét chồng lên nhau, nên pixel ở mép chồng được tính phủ nhiều hơn một chút; nhưng không được có lỗ.
#[test]
fn a_stroke_that_folds_over_itself_has_no_holes() {
    for (name, path) in tight_shapes() {
        for width in [3.0, 8.0, 14.0] {
            let (ours, expected) = (mask(&path, &round(width)), sampled(&path, width));
            for (i, (a, b)) in ours.iter().zip(&expected).enumerate() {
                let at = (i % SIDE, i / SIDE);
                assert!(
                    *a >= b.saturating_sub(40),
                    "{name} {width} {at:?}: {a} < {b}"
                );
                assert!(*b > 0 || *a <= 24, "{name} {width} {at:?}: {a} ngoài nét");
            }
        }
    }
}

/// Đường ngẫu nhiên: không pixel nào nằm hẳn trong nét bị bỏ trống, không pixel nào ở xa có mực.
#[test]
fn random_strokes_cover_what_they_should() {
    let mut random = Random(0x0032_0004_57a0_0001);
    for case in 0..60 {
        let mut point = || {
            p(
                10.0 + random.below(280) as f32 / 10.0,
                10.0 + random.below(280) as f32 / 10.0,
            )
        };
        let mut path = vec![Command::MoveTo(point())];
        for i in 0..3 {
            path.push(match (case + i) % 3 {
                0 => Command::LineTo(point()),
                1 => Command::QuadTo(point(), point()),
                _ => Command::CurveTo(point(), point(), point()),
            });
        }
        if case % 2 == 0 {
            path.push(Command::Close);
        }
        let width = [1.5, 4.0, 11.0][case % 3];
        let (ours, expected) = (mask(&path, &round(width)), sampled(&path, width));
        for (i, (a, b)) in ours.iter().zip(&expected).enumerate() {
            let at = (i % SIDE, i / SIDE);
            assert!(*b < 255 || *a >= 215, "{case} {at:?}: lỗ {a}, {path:?}");
            assert!(*b > 0 || *a <= 32, "{case} {at:?}: thừa {a}, {path:?}");
        }
    }
}

/// Góc quay không quá 90°: như bộ tô cũ, trừ mép trong của chỗ nối, nơi bản cũ tính phủ hai lần.
#[test]
fn strokes_look_like_the_old_ones() {
    let (mut off, mut errors) = (Vec::new(), [0.0_f64; 2]);
    for (name, path) in shapes() {
        for (join, cap) in [
            (Join::Miter, Cap::Butt),
            (Join::Round, Cap::Round),
            (Join::Bevel, Cap::Square),
        ] {
            for width in [0.8, 2.0, 5.0] {
                let style = Stroke {
                    join,
                    cap,
                    ..round(width)
                };
                let (ours, old) = (mask(&path, &style), old_mask(&path, &style));
                let (over, worst) = difference(&ours, &old, 8);
                if cap == Cap::Round {
                    let wanted = sampled(&path, width);
                    for (sum, mask) in errors.iter_mut().zip([&ours, &old]) {
                        let off = mask
                            .iter()
                            .zip(&wanted)
                            .map(|(a, b)| f64::from(a.abs_diff(*b)));
                        *sum += off.sum::<f64>();
                    }
                }
                let inked = ours
                    .iter()
                    .zip(&old)
                    .filter(|(a, b)| a.max(b) > &&0)
                    .count();
                off.push((over as f64 / inked as f64, worst, name, join, width));
            }
        }
    }
    off.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("tổng lệch so với định nghĩa: mới và cũ {errors:?}");
    for off in &off {
        println!("nét {off:?}");
    }
    for (_, worst, name, join, width) in off {
        // Góc trong của chỗ nối được bản cũ tính phủ hai lần.
        let corners = matches!(name, "vuông" | "gãy");
        assert!(corners || worst <= 56, "{name} {join:?} {width}: {worst}");
    }
    // Chỗ lệch là do bản cũ làm phẳng thô.
    assert!(errors[0] * 2.5 <= errors[1], "{errors:?}");
}

/// Mũi nhọn của góc 90° dài căn hai lần nửa bề rộng; góc 30° cần giới hạn 3,86.
#[test]
fn a_miter_follows_its_limit_at_every_angle() {
    let tip = |degrees: f32, limit: f32| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        let path = [
            Command::MoveTo(p(20.0, 0.0)),
            Command::LineTo(p(0.0, 0.0)),
            Command::LineTo(p(20.0 * cos, 20.0 * sin)),
        ];
        let style = Stroke {
            join: Join::Miter,
            cap: Cap::Butt,
            miter_limit: limit,
            ..round(2.0)
        };
        // Mũi nhọn nằm ngược hướng phân giác của góc.
        let way = p(
            (degrees / 2.0).to_radians().cos(),
            (degrees / 2.0).to_radians().sin(),
        );
        let outline = stroke(&path, &style, MOST).unwrap();
        let reach = outline
            .iter()
            .flat_map(Command::points)
            .map(|q| -q.dot(way));
        reach.fold(f32::MIN, f32::max)
    };
    assert!((tip(90.0, 4.0) - std::f32::consts::SQRT_2).abs() < 1e-3);
    // Nhọn hơn 90° vẫn có mũi khi còn trong giới hạn: bản cũ vát mọi góc như vậy.
    assert!((tip(30.0, 4.0) - 3.8637).abs() < 1e-3);
    assert!(tip(30.0, 3.8) < 1.0);
    assert!(tip(0.0, 4.0) < 1.0, "quay ngược hẳn lại: không có mũi");
}

#[test]
fn a_path_without_length_shows_only_its_caps() {
    let dot = [Command::MoveTo(p(9.0, 9.0)), Command::LineTo(p(9.0, 9.0))];
    let closed = [Command::MoveTo(p(9.0, 9.0)), Command::Close];
    for path in [dot, closed] {
        for (cap, area) in [
            (Cap::Butt, 0.0),
            (Cap::Square, 16.0),
            (Cap::Round, 4.0 * std::f32::consts::PI),
        ] {
            let mask = mask(&path, &Stroke { cap, ..round(4.0) });
            let found = mask.iter().map(|v| f32::from(*v)).sum::<f32>() / 255.0;
            assert!((found - area).abs() < 0.05, "{cap:?}: {found}");
        }
    }
    // Chỉ nhấc bút thì không có gì.
    let moved = [Command::MoveTo(p(9.0, 9.0)), Command::MoveTo(p(3.0, 3.0))];
    assert!(stroke(&moved, &round(4.0), MOST).unwrap().is_empty());
}

/// Hai đường con chồng nhau cùng chiều quấn: chỗ chồng không thủng, kể cả khi một đường chỉ là một chấm.
#[test]
fn overlapping_subpaths_do_not_cancel() {
    let path = [
        Command::MoveTo(p(10.0, 24.0)),
        Command::LineTo(p(38.0, 24.0)),
        Command::MoveTo(p(38.0, 20.0)),
        Command::LineTo(p(10.0, 28.0)),
        Command::MoveTo(p(24.0, 24.0)),
        Command::LineTo(p(24.0, 24.0)),
    ];
    let mask = mask(&path, &round(8.0));
    for x in 12..36 {
        assert_eq!(mask[24 * SIDE + x], 255, "{x}");
    }
}

#[test]
fn a_stroke_past_the_limit_is_refused() {
    let mut path = vec![Command::MoveTo(Point::ZERO)];
    path.extend((0..1000).map(|i| Command::LineTo(p((i % 7) as f32, (i % 5) as f32))));
    assert!(stroke(&path, &round(1.0), 1000).is_none());
    assert!(stroke(&path, &round(1.0), MOST).is_some());
}

#[test]
fn broken_numbers_do_no_harm() {
    let mut random = Random(0x0032_0004_bad0_0002);
    let strange = [
        f32::NAN,
        f32::INFINITY,
        -1e30,
        1e30,
        1e-30,
        1e5,
        0.0,
        3.0,
        -2.0,
    ];
    for case in 0..3000 {
        let mut point = || p(random.pick(&strange), random.pick(&strange));
        let path = [
            Command::MoveTo(point()),
            Command::LineTo(point()),
            Command::QuadTo(point(), point()),
            Command::CurveTo(point(), point(), point()),
            Command::Close,
        ];
        let style = Stroke {
            width: random.pick(&[1e-20, 1.0, 1e20]),
            cap: [Cap::Butt, Cap::Round, Cap::Square][case % 3],
            join: [Join::Miter, Join::Round, Join::Bevel][case / 3 % 3],
            miter_limit: random.pick(&[f32::NAN, 0.0, 4.0, 1e30]),
        };
        if let Some(outline) = stroke(&path, &style, MOST) {
            bounds(&outline);
            cover(&outline, Rule::NonZero, (0, 0), (5, 5));
        }
    }
}
