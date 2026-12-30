//! The options of the window.

use pavo_ui::engine;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::graphics::image::DecodedImage;
use pavo_ui::engine::graphics::msaa::Msaa;
use pavo_ui::engine::platform::{WindowFrame, WindowMaterial};

use super::support::{Form, form, parts};
use crate::app::{Application, Error};

#[test]
fn the_window_has_the_given_title_and_a_default_size() {
    let (config, _) = parts(form());
    assert_eq!(config.title, "Form");
    assert_eq!(config.size, Size::new(800.0, 600.0));
}

#[test]
fn size_sets_the_size_of_the_window() {
    let (config, _) = parts(form().size(480.0, 320.0));
    assert_eq!(config.size, Size::new(480.0, 320.0));
}

#[test]
fn frame_sets_who_draws_the_title_bar_and_nothing_else() {
    let (plain, _) = parts(form());
    assert_eq!(plain.frame, WindowFrame::System, "not the default");
    let (custom, _) = parts(form().frame(WindowFrame::Custom));
    assert_eq!(custom, plain.clone().with_frame(WindowFrame::Custom));
    let twice = form().frame(WindowFrame::Custom).frame(WindowFrame::System);
    assert_eq!(parts(twice).0, plain, "the last call does not win");
}

fn square(edge: u32) -> DecodedImage {
    let pixels = [11, 110, 79, 255].repeat((edge * edge) as usize);
    DecodedImage::from_rgba8(edge, edge, pixels).expect("a valid picture")
}

#[test]
fn each_window_option_sets_its_value_and_nothing_else() {
    let config = |application| parts::<Form>(application).0;
    let plain = config(form());
    assert_eq!(plain.min_size, None, "not the default");
    assert!(plain.resizable, "not the default");
    assert_eq!(plain.icon, None, "not the default");
    assert_eq!(plain.msaa, Msaa::Off, "not the default");
    assert_eq!(plain.material, None, "not the default");

    let small = Size::new(320.0, 200.0);
    let limited = plain.clone().with_min_size(small);
    assert_eq!(config(form().min_size(320.0, 200.0)), limited);
    let twice = form().min_size(1.0, 2.0).min_size(320.0, 200.0);
    assert_eq!(config(twice), limited, "the last call does not win");

    let fixed = plain.clone().with_resizable(false);
    assert_eq!(config(form().resizable(false)), fixed);
    let twice = form().resizable(false).resizable(true);
    assert_eq!(config(twice), plain, "the last call does not win");

    let marked = plain.clone().with_icon(square(32));
    assert_eq!(config(form().icon(square(32))), marked);
    let twice = form().icon(square(16)).icon(square(32));
    assert_eq!(config(twice), marked, "the last call does not win");

    for msaa in [Msaa::Auto, Msaa::X4] {
        let smooth = plain.clone().with_msaa(msaa);
        assert_eq!(config(form().msaa(msaa)), smooth);
        let twice = form().msaa(msaa).msaa(Msaa::Off);
        assert_eq!(config(twice), plain, "the last call does not win");
    }

    let glass = plain.clone().with_material(WindowMaterial::Acrylic);
    assert_eq!(config(form().material(WindowMaterial::Acrylic)), glass);
    let twice = form()
        .material(WindowMaterial::Mica)
        .material(WindowMaterial::Acrylic);
    assert_eq!(config(twice), glass, "the last call does not win");
}

/// The engine refuses these before it creates its event loop, which would panic here, outside the main thread.
#[test]
fn window_options_that_cannot_be_used_are_errors_of_run() {
    let refused = |application: Application<Form>| {
        let result = application.run();
        assert!(
            matches!(result, Err(Error::Platform(engine::Error::InvalidSize(_)))),
            "{result:?}"
        );
    };
    refused(form().size(-1.0, 200.0));
    refused(form().size(320.0, f32::NAN));
    refused(form().size(f32::INFINITY, 200.0));
    refused(form().min_size(-1.0, 200.0));
    refused(form().min_size(320.0, f32::NAN));
    refused(form().icon(square(15)));
    refused(form().icon(square(257)));
}
