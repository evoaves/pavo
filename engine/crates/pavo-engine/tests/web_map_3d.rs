//! Phần thuần của ví dụ `web_map_3d` (`examples/web_map_3d/town.rs`): hình của nhà, camera nghiêng, bấm trúng, kéo, phóng, xoay, các
//! lưới và chỗ của nhãn. Không cần GPU. Đọc JSON và hộp thư là của `web_map`, đã có `tests/web_map.rs`.

#[path = "../examples/web_map_3d/sample.rs"]
mod sample;
#[path = "../examples/web_map_3d/town.rs"]
mod town;

use glam::DVec3;
use glam::dcamera::rh::proj::directx::perspective_infinite_reverse;
use glam::dcamera::rh::view::look_at_mat4;
use pavo_engine::geometry::{Color, Point, Size};
use pavo_engine::graphics::Camera3d;
use pavo_engine::input::{ButtonState, PinchPhase, PointerButton, ScrollDelta};
use pavo_engine::platform::PlatformEvent;

use town::camera::{Camera, FOV_Y, PITCHES};
use town::flat::{LABEL_SIZES, Lot, Outcome, State, parse_data};
use town::house::{House, LIGHT, Part, Shape, Style};
use town::{SELECTED, Town, YARD, wall_color};

const SIZE: Size = Size::new(960.0, 540.0);
const LEFT: PointerButton = PointerButton::Primary;
const RIGHT: PointerButton = PointerButton::Secondary;
const PARTS: [Part; 5] = [
    Part::Yard,
    Part::Walls,
    Part::Windows,
    Part::Door,
    Part::Roof,
];
/// Một lô cho mỗi kiểu nhà, và một lô nằm ngang.
const LOTS: [(f64, f64); 4] = [(4.0, 17.0), (5.5, 17.0), (8.5, 17.0), (30.0, 8.0)];

fn town(count: usize) -> Town {
    let mut town = Town::new(SIZE);
    town.set_data(parse_data(&sample::json(count)).expect("dữ liệu mẫu"));
    town
}

fn camera(town: &Town) -> Camera {
    town.camera.expect("đã có dữ liệu")
}

fn lot(x: f64, y: f64, w: f64, h: f64) -> Lot {
    Lot {
        id: "a".to_owned(),
        x,
        y,
        w,
        h,
        state: State::Free,
    }
}

fn at(x: f32, y: f32) -> Point {
    Point::new(x, y)
}

fn button(button: PointerButton, state: ButtonState, position: Point) -> PlatformEvent {
    PlatformEvent::pointer_button(button, state, position)
}

fn press(which: PointerButton, position: Point) -> PlatformEvent {
    button(which, ButtonState::Pressed, position)
}

fn release(which: PointerButton, position: Point) -> PlatformEvent {
    button(which, ButtonState::Released, position)
}

fn moved(position: Point) -> PlatformEvent {
    PlatformEvent::pointer_moved(position)
}

fn wheel(lines: f32, position: Point) -> PlatformEvent {
    PlatformEvent::scroll(ScrollDelta::Lines { x: 0.0, y: lines }, position)
}

fn click(town: &mut Town, position: Point) -> Outcome {
    assert_eq!(town.event(&press(LEFT, position)), Outcome::Nothing);
    town.event(&release(LEFT, position))
}

/// Chỗ trong cửa sổ của một điểm bản đồ.
fn on_screen(town: &Town, point: DVec3) -> Point {
    let ((x, y), _) = camera(town)
        .project(point, town.size())
        .expect("ở trước mắt");
    at(x as f32, y as f32)
}

fn near(a: (f64, f64), b: (f64, f64), tolerance: f64) {
    let away = (a.0 - b.0).hypot(a.1 - b.1);
    assert!(away <= tolerance, "{a:?} và {b:?} cách nhau {away}");
}

fn faces(house: &House, part: Part) -> Vec<Vec<DVec3>> {
    let mut all = Vec::new();
    house.faces(part, |corners| all.push(corners.to_vec()));
    all
}

/// Vài camera khắp dải góc, kể cả hai góc nghiêng giới hạn.
fn cameras() -> Vec<Camera> {
    let mut all = Vec::new();
    for pitch in [PITCHES.0, 0.85, PITCHES.1] {
        for turn in 0..8 {
            all.push(Camera {
                target: (1234.5, -678.9),
                distance: 90.0,
                yaw: f64::from(turn) * 0.8,
                pitch,
            });
        }
    }
    all
}

#[test]
fn every_face_looks_away_from_the_house() {
    for (w, h) in LOTS.into_iter().chain([(10.0, 10.0), (12.0, 12.0)]) {
        let house = House::new(&lot(3.0, 4.0, w, h), (0.0, 0.0));
        let middle = house.top() - DVec3::Y * house.height() / 2.0;
        for part in PARTS {
            let faces = faces(&house, part);
            // Cửa mỏng và nằm ngoài tường, nên lấy chính tâm của nó.
            let corners: Vec<DVec3> = faces.concat();
            let center = match part {
                Part::Door => corners.iter().sum::<DVec3>() / corners.len() as f64,
                Part::Yard => middle,
                _ => DVec3::new(middle.x, house.height() * 0.6, middle.z),
            };
            for face in faces {
                let normal = (face[1] - face[0]).cross(face[2] - face[0]);
                let outward = match part {
                    Part::Yard => DVec3::Y,
                    _ => face[0] - center,
                };
                assert!(normal.dot(outward) > 0.0, "{part:?} {w}×{h}: {face:?}");
                for corner in &face {
                    let off = (*corner - face[0]).dot(normal.normalize());
                    assert!(off.abs() < 1.0e-9, "{part:?} không phẳng");
                }
            }
        }
    }
}

#[test]
fn a_house_stands_inside_its_lot_with_the_door_in_front() {
    for (w, h) in LOTS.into_iter().chain([(10.0, 10.0), (0.2, 900.0)]) {
        let lot = lot(-20.0, 7.0, w, h);
        let house = House::new(&lot, (0.0, 0.0));
        for corner in PARTS.iter().flat_map(|&part| faces(&house, part).concat()) {
            assert!(corner.x >= lot.x - 1.0e-9 && corner.x <= lot.x + w + 1.0e-9);
            assert!(corner.z >= lot.y - 1.0e-9 && corner.z <= lot.y + h + 1.0e-9);
            assert!(corner.y >= 0.0 && corner.y <= house.height() + 1.0e-9);
        }
        let front = |part| {
            let corners = faces(&house, part).concat();
            corners.iter().map(|c| c.z).fold(f64::MIN, f64::max)
        };
        assert!(front(Part::Door) > front(Part::Walls), "cửa nhô khỏi tường");
        // Nóc chạy theo cạnh dài.
        let ridge: Vec<DVec3> = faces(&house, Part::Roof)
            .concat()
            .into_iter()
            .filter(|c| c.y > house.height() - 1.0e-9)
            .collect();
        let span = |axis: usize| {
            let values = ridge.iter().map(|c| c[axis]);
            values.clone().fold(f64::MIN, f64::max) - values.fold(f64::MAX, f64::min)
        };
        assert_eq!(span(0) > span(2), w > h, "{w}×{h}");
    }
}

/// Khoảng của một trục trên các đỉnh.
fn span(corners: &[DVec3], axis: usize) -> (f64, f64) {
    let values = corners.iter().map(|c| c[axis]);
    (
        values.clone().fold(f64::MAX, f64::min),
        values.fold(f64::MIN, f64::max),
    )
}

#[test]
fn walls_are_tall_and_stand_out_from_the_yard_and_the_roof() {
    for (w, h) in LOTS {
        let house = House::new(&lot(0.0, 0.0, w, h), (0.0, 0.0));
        let walls = faces(&house, Part::Walls).concat();
        let (left, right) = span(&walls, 0);
        let (back, front) = span(&walls, 2);
        let (tall, width) = (span(&walls, 1).1, (right - left).min(front - back));
        assert!(tall >= 0.75 * width, "{w}×{h}: tường {tall}, rộng {width}");
        assert!(tall > house.height() / 2.0, "{w}×{h}: mái cao hơn tường");
    }
    let bright = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    for state in [State::Free, State::Held, State::Sold] {
        let wall = bright(wall_color(state));
        assert!(wall < bright(YARD) - 0.15, "{state:?}: tường nhạt như sân");
        assert!(
            wall > bright(state.color()) + 0.1,
            "{state:?}: tường như mái"
        );
    }
}

#[test]
fn the_size_of_a_lot_picks_one_of_three_styles_and_the_sample_has_them_all() {
    let of = |(w, h)| House::new(&lot(0.0, 0.0, w, h), (0.0, 0.0)).style;
    assert_eq!(
        LOTS.map(of),
        [Style::Cottage, Style::Townhouse, Style::Villa, Style::Villa]
    );
    assert_eq!(of((17.0, 4.0)), Style::Cottage, "xoay lô không đổi kiểu");
    let roofs = LOTS.map(|(w, h)| {
        let house = House::new(&lot(0.0, 0.0, w, h), (0.0, 0.0));
        let mut sizes: Vec<_> = faces(&house, Part::Roof).iter().map(Vec::len).collect();
        sizes.push((house.height() * 1000.0) as usize);
        sizes
    });
    assert!(roofs[0] != roofs[1] && roofs[1] != roofs[2] && roofs[0] != roofs[2]);
    let town = town(60);
    for style in [Style::Cottage, Style::Townhouse, Style::Villa] {
        let mut lots = town.lots.iter();
        assert!(
            lots.any(|lot| House::new(lot, (0.0, 0.0)).style == style),
            "{style:?}"
        );
    }
}

#[test]
fn windows_lie_on_all_four_walls_clear_of_the_door() {
    for (w, h) in LOTS.into_iter().chain([(10.0, 10.0), (17.0, 9.0)]) {
        let house = House::new(&lot(-3.0, 2.0, w, h), (0.0, 0.0));
        let walls = faces(&house, Part::Walls);
        let door = faces(&house, Part::Door).concat();
        let mut on_wall = [0; 4];
        for window in faces(&house, Part::Windows) {
            let mut seen = 0;
            for (i, wall) in walls.iter().enumerate() {
                let normal = (wall[1] - wall[0]).cross(wall[2] - wall[0]).normalize();
                let off = (window[0] - wall[0]).dot(normal);
                if off <= 0.0 {
                    continue;
                }
                seen += 1;
                on_wall[i] += 1;
                assert!(off < 0.1, "{w}×{h}: cửa sổ rời tường {off}");
                let along = (wall[1] - wall[0]).normalize();
                for corner in &window {
                    assert!(((*corner - wall[0]).dot(normal) - off).abs() < 1.0e-9);
                    let place = (*corner - wall[0]).dot(along);
                    assert!(place > 0.0 && place < wall[0].distance(wall[1]));
                    assert!(corner.y > 0.0 && corner.y < wall[2].y);
                }
            }
            assert_eq!(seen, 1, "mỗi cửa sổ ở ngoài đúng một tường");
            let apart = |axis: usize| {
                let (a, b) = (span(&window, axis), span(&door, axis));
                a.1 < b.0 || b.1 < a.0
            };
            assert!(apart(0) || apart(1) || apart(2), "{w}×{h}: đè lên cửa");
        }
        assert!(on_wall.iter().all(|&n| n >= 2), "{w}×{h}: {on_wall:?}");
    }
}

/// Bóng là hình chiếu của nhà theo tia đèn, nằm ngay trên mặt sân.
#[test]
fn the_shadow_is_the_house_projected_away_from_the_light() {
    let light = DVec3::from(LIGHT.map(f64::from));
    for (w, h) in LOTS {
        let house = House::new(&lot(3.0, 4.0, w, h), (0.0, 0.0));
        let shadow = house.shadow();
        assert!(shadow.len() >= 4, "{w}×{h}: không có bóng");
        let lift = shadow[0].y;
        assert!(lift > 0.0 && lift < 0.02 * house.height());
        let edges = || shadow.iter().zip(shadow.iter().cycle().skip(1));
        let body = [faces(&house, Part::Walls), faces(&house, Part::Roof)].concat();
        let cast: Vec<DVec3> = body
            .concat()
            .iter()
            .map(|c| (*c - light * (c.y / light.y)).with_y(lift))
            .collect();
        for (&a, &b) in edges() {
            assert_eq!(a.y, lift, "bóng nằm phẳng");
            // Mặt ngửa lên, lồi, và phủ mọi điểm chiếu xuống.
            for point in &cast {
                assert!((b - a).cross(*point - a).y >= -1.0e-9, "{w}×{h}: {point}");
            }
        }
        for corner in &shadow {
            assert!(cast.iter().any(|point| point.distance(*corner) < 1.0e-9));
        }
    }
}

#[test]
fn a_shadow_beyond_the_lot_is_not_clickable() {
    let lot = lot(0.0, 0.0, 8.5, 17.0);
    let house = House::new(&lot, (0.0, 0.0));
    let tip = house
        .shadow()
        .into_iter()
        .max_by(|a, b| a.x.total_cmp(&b.x));
    let tip = tip.expect("có bóng");
    assert!(tip.x > lot.w, "bóng đổ ra ngoài lô");
    let inside = tip - DVec3::X * ((tip.x - lot.w) / 2.0);
    assert_eq!(house.hit(inside + DVec3::Y * 50.0, -DVec3::Y), None);
}

/// Đối chiếu với phép chiếu dựng bằng ma trận của `glam`, từ đúng tham số đưa cho engine.
#[test]
fn the_projection_agrees_with_the_camera_given_to_the_engine() {
    for camera in cameras() {
        let origin = (1200.0, -700.0);
        let view = camera.view(origin);
        let up = [0.0, 1.0, 0.0];
        Camera3d::new(view.eye, view.target, up, FOV_Y as f32, view.near, view.far)
            .expect("engine nhận camera");
        let eye = DVec3::from(view.eye.map(f64::from));
        let target = DVec3::from(view.target.map(f64::from));
        let aspect = f64::from(SIZE.width / SIZE.height);
        let matrix =
            perspective_infinite_reverse(FOV_Y, aspect, 0.1) * look_at_mat4(eye, target, DVec3::Y);
        for point in [
            DVec3::new(1234.5, 0.0, -678.9),
            DVec3::new(1250.0, 6.0, -690.0),
            DVec3::new(1225.0, 2.0, -660.0),
        ] {
            let clip = matrix.project_point3(point - DVec3::new(origin.0, 0.0, origin.1));
            let want = (
                (clip.x + 1.0) / 2.0 * f64::from(SIZE.width),
                (1.0 - clip.y) / 2.0 * f64::from(SIZE.height),
            );
            let (have, _) = camera.project(point, SIZE).expect("ở trước mắt");
            near(have, want, 0.01);
        }
    }
}

#[test]
fn every_place_in_the_window_is_ground_that_gets_drawn() {
    for camera in cameras() {
        let view = camera.view(camera.target);
        for (x, y) in [
            (0.0, 0.0),
            (960.0, 0.0),
            (480.0, 270.0),
            (0.0, 540.0),
            (960.0, 540.0),
        ] {
            let (eye, dir) = camera.ray(at(x, y), SIZE).expect("cửa sổ có diện tích");
            let depth = eye.y / -dir.y;
            assert!(depth > f64::from(view.near) && depth < f64::from(view.far));
            let (gx, gz) = camera.ground(at(x, y), SIZE).expect("có mặt đất");
            let (back, _) = camera
                .project(DVec3::new(gx, 0.0, gz), SIZE)
                .expect("ở trước mắt");
            near(back, (f64::from(x), f64::from(y)), 1.0e-6);
        }
    }
}

#[test]
fn the_first_data_is_seen_whole_once_the_window_has_a_size() {
    for (width, height) in [(960.0, 540.0), (360.0, 700.0), (1600.0, 200.0)] {
        for count in [1, 60, 2000] {
            let mut town = Town::new(Size::new(0.0, 0.0));
            town.set_data(parse_data(&sample::json(count)).expect("dữ liệu mẫu"));
            assert!(town.camera.is_none());
            let size = Size::new(width, height);
            let resized = PlatformEvent::resized(size, 1.0);
            assert_eq!(town.event(&resized), Outcome::Redraw);
            for lot in &town.lots {
                let house = House::new(lot, (0.0, 0.0));
                for corner in PARTS.iter().flat_map(|&part| faces(&house, part).concat()) {
                    let ((x, y), _) = camera(&town).project(corner, size).expect("trước mắt");
                    assert!(x > 0.0 && x < f64::from(width), "{count} lô: x = {x}");
                    assert!(y > 0.0 && y < f64::from(height), "{count} lô: y = {y}");
                }
            }
        }
    }
}

/// Nhà mẫu cao thấp khác nhau, nhưng không nhà nào cao tới mức che nóc nhà bên cạnh.
#[test]
fn clicking_the_roof_of_any_house_reports_its_lot() {
    for yaw in [0.0, 0.4, 2.0, 4.0] {
        let mut town = town(60);
        town.camera.as_mut().expect("đã có dữ liệu").yaw = yaw;
        for lot in town.lots.clone() {
            let roof = House::new(&lot, (0.0, 0.0)).top() - DVec3::Y * 0.01;
            let place = on_screen(&town, roof);
            assert_eq!(
                click(&mut town, place),
                Outcome::Clicked(Some(lot.id.clone()))
            );
            assert_eq!(town.selected, Some(lot.id));
        }
    }
}

#[test]
fn a_house_hides_the_yard_behind_it_and_a_yard_is_part_of_its_lot() {
    let json = r#"{"lots":[
        {"id":"behind","x":0,"y":0,"w":10,"h":10,"state":"free"},
        {"id":"front","x":0,"y":10,"w":10,"h":10,"state":"sold"}
    ]}"#;
    let mut town = Town::new(SIZE);
    town.set_data(parse_data(json).expect("hợp lệ"));
    let camera = town.camera.as_mut().expect("đã có dữ liệu");
    // Đứng xa để các tia gần như song song.
    (camera.yaw, camera.pitch, camera.distance) = (0.0, PITCHES.0, 1000.0);
    let mut id = |x, y, z| {
        let place = on_screen(&town, DVec3::new(x, y, z));
        match click(&mut town, place) {
            Outcome::Clicked(id) => id,
            other => panic!("{other:?}"),
        }
    };
    // Mép dưới của sân sau nằm sau nhà trước; mép dưới của sân trước thì trống.
    assert_eq!(id(5.0, 0.0, 9.5).as_deref(), Some("front"));
    assert_eq!(id(5.0, 0.0, 19.8).as_deref(), Some("front"));
    assert_eq!(id(0.3, 0.0, 9.5).as_deref(), Some("behind"), "sân trống");
    assert_eq!(id(5.0, 0.0, 21.0), None, "ngoài mọi lô");
}

#[test]
fn a_drag_carries_the_grabbed_ground_and_clicks_nothing() {
    let mut town = town(60);
    let (from, to) = (at(300.0, 400.0), at(700.0, 120.0));
    let held = camera(&town).ground(from, SIZE).expect("mặt đất");
    town.event(&press(LEFT, from));
    assert_eq!(town.event(&moved(at(302.0, 401.0))), Outcome::Nothing);
    // Ra khỏi mép trên rồi quay lại: không có chỗ nào không xác định, và không trôi.
    for place in [at(500.0, 200.0), at(500.0, -5000.0), to] {
        assert_eq!(town.event(&moved(place)), Outcome::Redraw);
        let target = camera(&town).target;
        assert!(target.0.is_finite() && target.1.is_finite());
    }
    near(
        camera(&town).ground(to, SIZE).expect("mặt đất"),
        held,
        1.0e-6,
    );
    assert_eq!(town.event(&release(LEFT, to)), Outcome::Nothing);
    assert_eq!(town.event(&moved(from)), Outcome::Nothing, "đã nhả");
    assert_eq!(town.selected, None);
}

#[test]
fn the_right_button_turns_the_view_within_limits_and_never_clicks() {
    let mut town = town(60);
    let before = camera(&town);
    let place = at(480.0, 270.0);
    town.event(&press(RIGHT, place));
    assert_eq!(town.event(&release(RIGHT, place)), Outcome::Nothing);
    assert_eq!(town.selected, None);
    for (dy, limit) in [(9000.0, PITCHES.1), (-9000.0, PITCHES.0)] {
        town.event(&press(RIGHT, place));
        // Nút trái nhấn và nhả giữa lúc đang xoay thì không phải là bấm.
        town.event(&press(LEFT, place));
        assert_eq!(town.event(&release(LEFT, place)), Outcome::Nothing);
        town.event(&moved(at(560.0, 270.0 + dy)));
        town.event(&release(RIGHT, place));
        assert_eq!(camera(&town).pitch, limit);
    }
    let after = camera(&town);
    assert_ne!(after.yaw, before.yaw);
    assert_eq!(
        (after.target, after.distance),
        (before.target, before.distance)
    );
}

#[test]
fn a_cancelled_press_never_clicks() {
    let place = at(480.0, 270.0);
    for cancel in [
        PlatformEvent::PointerLeft,
        PlatformEvent::FocusChanged(false),
    ] {
        let mut town = town(60);
        town.event(&press(LEFT, place));
        town.event(&cancel);
        assert_eq!(town.event(&release(LEFT, place)), Outcome::Nothing);
    }
}

#[test]
fn the_wheel_zooms_around_the_pointer_and_stays_above_the_roofs() {
    let mut town = town(60);
    let place = at(200.0, 430.0);
    let held = camera(&town).ground(place, SIZE).expect("mặt đất");
    let start = camera(&town).distance;
    assert_eq!(town.event(&wheel(2.0, place)), Outcome::Redraw);
    assert!(camera(&town).distance < start);
    near(
        camera(&town).ground(place, SIZE).expect("mặt đất"),
        held,
        1.0e-6,
    );
    for _ in 0..300 {
        town.event(&wheel(3.0, place));
    }
    let mut lowest = camera(&town);
    lowest.pitch = PITCHES.0;
    let roof = House::new(&town.lots[0], (0.0, 0.0)).height();
    let (eye, _) = lowest.ray(place, SIZE).expect("cửa sổ có diện tích");
    assert!(eye.y > roof, "mắt cao {}, nóc cao {roof}", eye.y);
    near(ground(&town, place), held, 1.0e-3);
    for _ in 0..600 {
        town.event(&wheel(-3.0, place));
    }
    let far = camera(&town);
    assert!(far.distance.is_finite() && far.distance > start);
    let view = far.view(town.origin());
    let up = [0.0, 1.0, 0.0];
    Camera3d::new(view.eye, view.target, up, FOV_Y as f32, view.near, view.far)
        .expect("engine nhận camera ở mức thu nhỏ nhất");
}

fn ground(town: &Town, place: Point) -> (f64, f64) {
    camera(town).ground(place, SIZE).expect("mặt đất")
}

#[test]
fn a_pinch_keeps_the_held_ground_between_the_fingers() {
    let mut town = town(60);
    let start = camera(&town).distance;
    let from = at(400.0, 300.0);
    let held = camera(&town).ground(from, SIZE).expect("mặt đất");
    town.event(&PlatformEvent::pinch(PinchPhase::Started, from, 1.0));
    // Quá giới hạn phóng rồi về: khoảng cách tính từ lúc bắt đầu.
    for (center, scale) in [(at(420.0, 310.0), 1.0e6), (at(500.0, 200.0), 2.0)] {
        let event = PlatformEvent::pinch(PinchPhase::Moved, center, scale);
        assert_eq!(town.event(&event), Outcome::Redraw);
        near(ground(&town, center), held, 1.0e-6);
    }
    assert!((camera(&town).distance - start / 2.0).abs() < 1.0e-9);
    let end = at(500.0, 200.0);
    town.event(&PlatformEvent::pinch(PinchPhase::Ended, end, 2.0));
    let late = PlatformEvent::pinch(PinchPhase::Moved, end, 3.0);
    assert_eq!(town.event(&late), Outcome::Nothing);
}

#[test]
fn new_data_keeps_the_view_and_the_selection_that_still_exists() {
    let mut town = town(60);
    let place = on_screen(&town, House::new(&town.lots[0], (0.0, 0.0)).top());
    click(&mut town, place);
    let before = camera(&town);
    (town.parts_stale, town.highlight_stale) = (false, false);
    town.set_data(parse_data(&sample::json(2000)).expect("dữ liệu mẫu"));
    assert_eq!(town.camera, Some(before));
    assert_eq!(town.selected.as_deref(), Some("A-1"));
    assert!(town.parts_stale && town.highlight_stale);
    town.set_data(parse_data(r#"{"lots":[]}"#).expect("hợp lệ"));
    assert_eq!((town.camera, town.selected.clone()), (Some(before), None));
    assert!(town.parts().is_empty() && town.highlight().is_none());
}

/// Số lệnh vẽ không tăng theo số nhà, và 2.000 nhà còn xa trần 4.194.304 đỉnh mỗi lưới của engine.
#[test]
fn two_thousand_houses_are_a_handful_of_meshes() {
    let mut sizes = Vec::new();
    for count in [60, 2000] {
        let parts = town(count).parts();
        assert_eq!(
            parts.len(),
            11,
            "3 màu tường, 3 màu mái, cửa sổ, cửa, bóng, sân, đường"
        );
        let bytes = |(shape, _): &(Shape, _)| 24 * shape.positions.len() + 4 * shape.indices.len();
        sizes.push(parts.iter().map(bytes).sum::<usize>());
        for state in [State::Free, State::Held, State::Sold] {
            for color in [state.color(), wall_color(state)] {
                assert!(parts.iter().any(|(_, c)| *c == color));
            }
        }
        for (shape, _) in parts {
            assert!(shape.positions.len() < 4_194_304 / 20);
            shape.data().expect("engine nhận lưới");
        }
    }
    // README ghi khoảng 4,2 KB mỗi nhà.
    for (bytes, count) in sizes.into_iter().zip([60, 2000]) {
        let each = bytes / count;
        assert!((4_100..4_300).contains(&each), "{each} byte mỗi nhà");
    }
}

/// Nhà đang chọn chỉ thắng nhà trong lưới chung khi từng đỉnh trùng khít.
#[test]
fn the_highlight_repeats_the_very_triangles_of_the_house() {
    let mut town = town(60);
    assert!(town.highlight().is_none());
    town.selected = Some("B-7".to_owned());
    let highlight = town.highlight().expect("lô có thật");
    let triangles = |shape: &Shape| -> Vec<[[f32; 3]; 3]> {
        let corner = |i: u32| shape.positions[i as usize];
        let all = shape.indices.as_chunks::<3>().0;
        all.iter().map(|t| t.map(corner)).collect()
    };
    let parts = town.parts();
    let all: Vec<_> = parts
        .iter()
        .flat_map(|(shape, _)| triangles(shape))
        .collect();
    let own = triangles(&highlight);
    assert!(own.len() > 10);
    assert!(own.iter().all(|triangle| all.contains(triangle)));
    assert!(parts.iter().all(|(_, color)| *color != SELECTED));
}

#[test]
fn far_or_tiny_lots_still_give_meshes_the_engine_takes() {
    for (x, y, w, h) in [
        (9.0e6, -9.0e6, 5.0, 17.0),
        (0.0, 0.0, 1.0e-300, 1.0e-300),
        (-1.0e7, -1.0e7, 1.0e7, 1.0e7),
    ] {
        let mut town = Town::new(SIZE);
        let json = format!(
            r#"{{"lots":[{{"id":"a","x":{x:e},"y":{y:e},"w":{w:e},"h":{h:e},"state":"held"}}]}}"#
        );
        town.set_data(parse_data(&json).expect("hợp lệ"));
        for (shape, _) in town.parts() {
            shape.data().expect("engine nhận lưới");
        }
        let view = camera(&town).view(town.origin());
        let up = [0.0, 1.0, 0.0];
        Camera3d::new(view.eye, view.target, up, FOV_Y as f32, view.near, view.far)
            .expect("engine nhận camera");
    }
}

#[test]
fn labels_sit_centred_on_their_ground_and_only_in_view() {
    let measure = |text: &str, style: &pavo_engine::text::TextStyle| {
        Size::new(text.chars().count() as f32 * 7.0, style.size * 1.25)
    };
    let mut town = town(60);
    assert!(town.labels(|_, _| panic!("chưa có font")).is_empty());
    town.has_font = true;
    let place = at(480.0, 270.0);
    for (step, (dx, dy)) in [(0.0, 0.0), (90.0, 40.0), (200.0, -60.0)]
        .into_iter()
        .enumerate()
    {
        town.event(&press(RIGHT, place));
        town.event(&moved(at(place.x + dx, place.y + dy)));
        town.event(&release(RIGHT, place));
        let shown = town.labels(measure);
        if step == 0 {
            assert_eq!(shown.len(), 4, "nhìn cả khu thì thấy mọi nhãn");
        }
        for label in shown {
            let data = town.labels.iter().find(|l| l.text == label.text.text);
            let data = data.expect("nhãn của dữ liệu");
            let want = on_screen(&town, DVec3::new(data.x, 0.0, data.y));
            let text = measure(&data.text, &label.text.style);
            for (origin, size) in [
                (label.back.rect.origin, label.back.rect.size),
                (label.text.origin, text),
            ] {
                let center = (
                    f64::from(origin.x + size.width / 2.0),
                    f64::from(origin.y + size.height / 2.0),
                );
                near(center, (f64::from(want.x), f64::from(want.y)), 0.01);
            }
            assert!(LABEL_SIZES.contains(&label.text.style.size));
        }
    }
    // Nhãn sau lưng mắt không hiện ở phía đối diện.
    let camera = town.camera.as_mut().expect("đã có dữ liệu");
    (camera.target, camera.yaw) = ((63.0, -3000.0), 0.0);
    assert!(town.labels(measure).is_empty());
}
