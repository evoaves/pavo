//! The example `model`, and what a test of an application with 3D models can do without a GPU.

use pavo::app::{ButtonState, PlatformEvent, PointerButton, WidgetId};
use pavo::drawing::{Point, Rect};
use pavo::prelude::*;
use pavo::testing::{Harness, dump_display_list};

// A test cannot open the window that `main` opens, so `main` is unused here.
#[allow(dead_code)]
#[path = "../examples/model.rs"]
mod model;

use model::{DISTANCE, Msg, Shape, Viewer};

const WINDOW: Size = Size::new(480.0, 480.0);

/// The example as it is after its start message, with a GPU that only keeps the books.
fn start() -> Harness<Viewer> {
    let mut ui = Harness::builder(Viewer::default(), WINDOW)
        .simulated_gpu(true)
        .start();
    ui.post([Msg::Load]);
    ui
}

fn middle(ui: &Harness<Viewer>) -> Point {
    let canvas = ui.rect_of(&WidgetId::from_keys(["model"]));
    let Rect { origin, size } = canvas.expect("a canvas");
    Point::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0)
}

fn scenes(ui: &mut Harness<Viewer>) -> usize {
    dump_display_list(ui.render()).matches("scene3d ").count()
}

fn primary(state: ButtonState, at: Point) -> PlatformEvent {
    PlatformEvent::pointer_button(PointerButton::Primary, state, at)
}

#[test]
fn the_model_turns_only_while_the_button_is_down() {
    let mut ui = start();
    assert_eq!(scenes(&mut ui), 1);
    let (from, before) = (middle(&ui), ui.app().view);
    let to = Point::new(from.x + 50.0, from.y + 20.0);

    ui.hover(from).hover(to);
    assert_eq!(ui.app().view, before, "turned without the button");

    let picture = ui.render().clone();
    ui.hover(from).send(primary(ButtonState::Pressed, from));
    ui.hover(to);
    let turned = ui.app().view;
    assert!(turned.yaw < before.yaw && turned.pitch > before.pitch);
    assert_eq!(turned.distance, before.distance);
    assert_ne!(*ui.render(), picture, "the picture did not follow");

    // Outside the canvas and far up: the camera stops before it is above the model.
    ui.hover(Point::new(to.x, 5000.0));
    assert!(ui.app().view.pitch < std::f32::consts::FRAC_PI_2);

    ui.send(primary(ButtonState::Released, to));
    let released = ui.app().view;
    ui.hover(from);
    assert_eq!(ui.app().view, released);
}

#[test]
fn the_wheel_moves_the_camera_within_its_limits() {
    let mut ui = start();
    let (at, before) = (middle(&ui), ui.app().view);
    ui.scroll_at(at, 1.0);
    assert!(ui.app().view.distance < before.distance);
    ui.scroll_at(at, 100.0);
    assert_eq!(ui.app().view.distance, DISTANCE.0);
    ui.scroll_at(at, -100.0);
    assert_eq!(ui.app().view.distance, DISTANCE.1);
}

#[test]
fn the_next_model_replaces_the_old_one_on_the_gpu() {
    let mut ui = start();
    let cube = ui.app().model.clone().expect("a cube");
    for shape in [Shape::Ball, Shape::Cube, Shape::Ball] {
        ui.click(&WidgetId::from_keys(["next"]));
        assert_eq!(ui.app().shape, shape);
        assert_ne!(ui.app().model, Ok(cube));
        let host = ui.host();
        assert_eq!((host.live_meshes(), host.live_textures()), (1, 1));
        assert_eq!(scenes(&mut ui), 1);
    }
    assert_eq!(ui.host().mesh_draws_skipped(), 0);
}

#[test]
fn the_model_is_created_again_when_the_gpu_is_back() {
    let mut ui = start();
    let old = ui.app().model.clone().expect("a model");
    ui.lose_gpu().restore_gpu();
    assert_ne!(ui.app().model.clone().expect("a model"), old);
    let host = ui.host();
    assert_eq!((host.live_meshes(), host.live_textures()), (1, 1));

    let skipped = ui.host().mesh_draws_skipped();
    assert_eq!(scenes(&mut ui), 1);
    let now = ui.host().mesh_draws_skipped();
    assert_eq!(now, skipped, "the old handles are still in the picture");
}

#[test]
fn a_gpu_that_refuses_the_model_is_named() {
    let mut ui = Harness::new(Viewer::default(), WINDOW);
    ui.post([Msg::Load]);
    assert!(ui.app().model.is_err());
    let painted = dump_display_list(ui.render());
    assert!(painted.contains("No model: "), "{painted}");
    assert!(!painted.contains("scene3d "), "{painted}");
}
