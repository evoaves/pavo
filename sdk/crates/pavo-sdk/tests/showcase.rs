//! The four `showcase_*` examples, and the pictures of them in `docs/gallery/`.
//!
//! The examples are included as they are, so a picture shows the code that a user runs. The first test draws each one
//! without a GPU. The pictures are written by a second test, which needs a GPU adapter and is ignored by default:
//!
//! ```sh
//! SHOWCASE_OUT=$PWD/../docs/gallery cargo test -p pavo-sdk --test showcase --locked -- --ignored
//! ```
//!
//! It draws with the fonts in `fonts/`, never with fonts of the system, on the software adapter, in a light and a dark
//! theme, 1280 x 800 dp at 1.25x (1600 x 1000 pixels). The same build on the same machine writes the same bytes.
//! Each picture is then reduced to a palette of 256 colours, without dithering, and compressed as strongly as PNG
//! allows: the repository is downloaded with the library, so the pictures have to stay small.

// Each example includes `showcase/kit.rs` for itself, as it must to run alone.
#![allow(clippy::duplicate_mod)]

use std::collections::HashMap;
use std::path::Path;

use pavo::app::Ui;
use pavo::prelude::*;
use pavo_ui::engine::offscreen::{Image, OffscreenConfig, OffscreenRenderer};
use pavo_ui::engine::text::{FontConfig, FontFamily, TextSystem};
use pavo_ui::testing::{Harness, dump_display_list};

// A test cannot open the window that `main` opens, so `main` is unused here.
#[allow(dead_code)]
#[path = "../examples/showcase_dashboard.rs"]
mod dashboard;
#[allow(dead_code)]
#[path = "../examples/showcase_messages.rs"]
mod messages;
#[allow(dead_code)]
#[path = "../examples/showcase_settings.rs"]
mod settings;
#[allow(dead_code)]
#[path = "../examples/showcase_workspace.rs"]
mod workspace;

const SIZE: Size = Size::new(1280.0, 800.0);
const SCALE: f32 = 1.25;

const REGULAR: &[u8] = include_bytes!(
    "../../../../ui/crates/pavo-ui/examples/gallery_render/fonts/BeVietnamPro-Regular.ttf"
);
const SEMIBOLD: &[u8] = include_bytes!("fonts/BeVietnamPro-SemiBold.ttf");
const MONO: &[u8] = include_bytes!("fonts/DMMono-Regular.ttf");
const SYMBOLS: &[u8] = include_bytes!("fonts/PavoGallerySymbols.ttf");

/// Only the fonts of this file: Be Vietnam Pro for text, DM Mono for code, the symbols for the icons.
fn fonts() -> TextSystem {
    let mut text = TextSystem::with_font_data(REGULAR.to_vec()).expect("regular");
    text.load_font(SEMIBOLD.to_vec()).expect("semi-bold");
    let mono = text.load_font(MONO.to_vec()).expect("mono");
    let symbols = text.load_font(SYMBOLS.to_vec()).expect("symbols");
    text.set_generic(FontFamily::Monospace, mono).expect("mono");
    let config = FontConfig::default().with_fallback(vec![symbols]);
    text.set_font_config(config).expect("fallback");
    text
}

/// The first frame of an application that settled, without a window.
fn harness<A: Ui + 'static>(app: A) -> Harness<A>
where
    A::Msg: Clone + 'static,
{
    let mut harness = Harness::builder(app, SIZE)
        .scale(SCALE)
        .measure(fonts())
        .start();
    harness.render();
    harness.render();
    assert!(harness.ui_app().last_error().is_none(), "view rejected");
    harness
}

/// Draws one showcase in one theme and hands its harness to `each`.
fn for_each(mut each: impl FnMut(&str, bool, &dyn Fn(&mut dyn FnMut(&Shot<'_>)))) {
    fn one<A: Ui + 'static>(app: A, each: &mut dyn FnMut(&Shot<'_>))
    where
        A::Msg: Clone + 'static,
    {
        let theme = app.theme();
        let harness = harness(app);
        let list = harness.presented().expect("a frame");
        each(&Shot {
            list,
            background: theme.colors.background,
            text: dump_display_list(list),
        });
    }
    for dark in [false, true] {
        each("workspace", dark, &|f| {
            let mut app = workspace::Workspace::new().expect("layout");
            app.dark = dark;
            one(app, f);
        });
        each("dashboard", dark, &|f| {
            let app = dashboard::Dashboard {
                dark,
                ..dashboard::Dashboard::default()
            };
            one(app, f);
        });
        each("settings", dark, &|f| {
            let app = settings::Preferences {
                dark,
                ..settings::Preferences::default()
            };
            one(app, f);
        });
        each("messages", dark, &|f| {
            let app = messages::Messages {
                dark,
                ..messages::Messages::default()
            };
            one(app, f);
        });
    }
}

/// One drawn frame.
struct Shot<'a> {
    list: &'a pavo_ui::engine::display_list::DisplayList,
    background: pavo_ui::engine::geometry::Color,
    text: String,
}

#[test]
fn every_showcase_draws_in_both_themes() {
    let mut seen = Vec::new();
    for_each(|name, dark, draw| {
        draw(&mut |shot| {
            let wanted = match name {
                "workspace" => "router.rs",
                "dashboard" => "checkout-api",
                "settings" => "Appearance",
                _ => "Write a message",
            };
            assert!(shot.text.contains(wanted), "{name}: no {wanted:?}");
            seen.push((name.to_owned(), dark, shot.background));
        });
    });
    assert_eq!(seen.len(), 8);
    for i in 0..4 {
        assert_ne!(seen[i].2, seen[i + 4].2, "{}: one theme twice", seen[i].0);
    }
}

#[test]
#[ignore = "needs a GPU adapter; writes the pictures to SHOWCASE_OUT"]
fn export_the_gallery() {
    let out = std::env::var_os("SHOWCASE_OUT").expect("set SHOWCASE_OUT to a directory");
    let out = Path::new(&out);
    std::fs::create_dir_all(out).expect("create SHOWCASE_OUT");
    let mut renderer =
        OffscreenRenderer::new(OffscreenConfig::new().with_prefer_software(true)).expect("adapter");
    println!("adapter: {}", renderer.adapter_name());
    for_each(|name, dark, draw| {
        draw(&mut |shot| {
            let mut render = || {
                // A text system of its own for each picture, so that nothing depends on the order.
                let mut text = fonts();
                let image = renderer
                    .render(shot.list, SIZE, SCALE, shot.background, Some(&mut text))
                    .expect("render");
                assert_eq!(text.stats().glyphs_missing, 0, "{name}: missing glyphs");
                indexed_png(&image)
            };
            let png = render();
            assert!(png == render(), "{name}: two renders differ");
            let file = format!("{name}-{}.png", if dark { "dark" } else { "light" });
            println!("{file}: {} bytes", png.len());
            std::fs::write(out.join(file), png).expect("write");
        });
    });
}

/// The picture with at most 256 colours. The 96 most frequent ones (the flat backgrounds and texts) are kept exactly;
/// the rest, mostly the edges of letters, is cut into boxes (median cut). Ties are broken by the colour itself.
fn palette_of(pixels: &[[u8; 3]]) -> Vec<[u8; 3]> {
    let mut counts = HashMap::new();
    for pixel in pixels {
        *counts.entry(*pixel).or_insert(0u64) += 1;
    }
    let mut colors: Vec<([u8; 3], u64)> = counts.into_iter().collect();
    colors.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    if colors.len() <= 256 {
        return colors.into_iter().map(|c| c.0).collect();
    }
    let rest = colors.split_off(96);
    let mut palette: Vec<[u8; 3]> = colors.into_iter().map(|c| c.0).collect();
    let mut boxes = vec![rest];
    // The side of a box that spreads the most, and how far.
    let widest = |colors: &[([u8; 3], u64)]| {
        (0..3)
            .map(|side| {
                let values = colors.iter().map(|c| c.0[side]);
                let low = values.clone().min().unwrap_or(0);
                (values.max().unwrap_or(0) - low, side)
            })
            .max()
            .unwrap_or((0, 0))
    };
    while palette.len() + boxes.len() < 256 {
        let next = boxes
            .iter()
            .enumerate()
            .filter(|(_, b)| b.len() > 1)
            .max_by_key(|(i, b)| {
                let weight: u64 = b.iter().map(|c| c.1).sum();
                (u64::from(widest(b).0) * weight.isqrt(), usize::MAX - i)
            });
        let Some((at, _)) = next else {
            break;
        };
        let mut low = boxes.swap_remove(at);
        let side = widest(&low).1;
        low.sort_by_key(|c| (c.0[side], c.0));
        let half = low.iter().map(|c| c.1).sum::<u64>() / 2;
        let mut sum = 0;
        let cut = low
            .iter()
            .position(|c| {
                sum += c.1;
                sum > half
            })
            .unwrap_or(0)
            .clamp(1, low.len() - 1);
        let high = low.split_off(cut);
        boxes.push(low);
        boxes.push(high);
    }
    for colors in boxes {
        let weight: u64 = colors.iter().map(|c| c.1).sum();
        palette.push(std::array::from_fn(|side| {
            let sum: u64 = colors.iter().map(|c| u64::from(c.0[side]) * c.1).sum();
            ((sum + weight / 2) / weight) as u8
        }));
    }
    palette
}

fn indexed_png(image: &Image) -> Vec<u8> {
    let pixels: Vec<[u8; 3]> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let palette = palette_of(&pixels);
    let distance = |a: &[u8; 3], b: &[u8; 3]| -> i32 {
        // Green counts most and blue least, as the eye does.
        [2, 4, 1]
            .iter()
            .enumerate()
            .map(|(i, w)| w * (i32::from(a[i]) - i32::from(b[i])).pow(2))
            .sum()
    };
    let mut nearest = HashMap::new();
    let indices: Vec<u8> = pixels
        .iter()
        .map(|pixel| {
            *nearest.entry(*pixel).or_insert_with(|| {
                let best = palette
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, color)| distance(pixel, color));
                best.map_or(0, |(i, _)| i as u8)
            })
        })
        .collect();
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, image.width, image.height);
    encoder.set_color(png::ColorType::Indexed);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_palette(palette.concat());
    encoder.set_compression(png::Compression::High);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header().expect("PNG header");
    writer.write_image_data(&indices).expect("PNG data");
    writer.finish().expect("PNG end");
    bytes
}
