//! Compares the two values of `TextContrast`: in a window where a key switches between them, or as a PNG.
//!
//! ```sh
//! cargo run -p pavo-engine --example text_contrast -- [--linear] [--seconds N]
//! cargo run -p pavo-engine --example text_contrast -- --png contrast.png [--software] [--scale 1.5]
//! ```
//!
//! - Space or a click: switch between `Enhanced` (the default) and `Linear`. The title says which one is shown.
//! - `--linear`: start with `Linear`. `--seconds N`: close after N seconds. Escape: close.
//! - `--png FILE`: no window; `Linear` on the left, `Enhanced` on the right, every pixel enlarged 3 times.
//!
//! Dark text on the light half must look darker and crisper with `Enhanced`. Light text on the dark half must not change.
//! Needs a screen without `--png`; CI only builds it.

use std::time::Duration;

use pavo_engine::display_list::{DisplayList, RectPrimitive, TextPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::input::{ButtonState, Key, NamedKey};
use pavo_engine::offscreen::{Image, OffscreenConfig, OffscreenRenderer};
use pavo_engine::platform::{self, App, Context, PlatformEvent, WindowConfig};
use pavo_engine::text::{FontConfig, TextContrast, TextStyle, TextSystem};

const SIZE: Size = Size::new(440.0, 400.0);
const ZOOM: usize = 3;

fn scene() -> DisplayList {
    let mut list = DisplayList::new();
    let light = [
        Color::BLACK,
        Color::rgb(0.2, 0.2, 0.2),
        Color::rgb(0.42, 0.42, 0.42),
        Color::rgb(0.1, 0.34, 0.86),
    ];
    let dark = [
        Color::WHITE,
        Color::rgb(0.8, 0.8, 0.8),
        Color::rgb(0.6, 0.6, 0.6),
        Color::rgb(0.43, 0.66, 1.0),
    ];
    let halves = [
        (0.0, Color::WHITE, light),
        (SIZE.height / 2.0, Color::rgb(0.12, 0.12, 0.12), dark),
    ];
    for (top, paper, inks) in halves {
        list.push_rect(RectPrimitive::new(
            Rect::new(
                Point::new(0.0, top),
                Size::new(SIZE.width, SIZE.height / 2.0),
            ),
            paper,
        ));
        let mut y = top + 8.0;
        for (ink, size) in inks.into_iter().zip([12.0, 14.0, 16.0, 20.0]) {
            for words in ["The quick brown fox, 0123456789", "Tiếng Việt: Ặ ữ Đ đ"] {
                list.push_text(TextPrimitive::new(
                    Point::new(12.0, y),
                    words,
                    ink,
                    TextStyle::new(size),
                ));
                y += size * 1.4;
            }
        }
    }
    list
}

struct Example {
    contrast: TextContrast,
    /// Close after this long.
    limit: Option<Duration>,
    started: bool,
}

impl Example {
    fn apply(&self, ctx: &mut Context) {
        if let Err(error) = ctx.set_font_config(FontConfig::default().with_contrast(self.contrast))
        {
            eprintln!("font config: {error}");
        }
        ctx.set_title(format!("TextContrast::{:?} (Space: switch)", self.contrast));
        ctx.request_redraw();
    }

    fn switch(&mut self, ctx: &mut Context) {
        self.contrast = match self.contrast {
            TextContrast::Linear => TextContrast::Enhanced,
            _ => TextContrast::Linear,
        };
        self.apply(ctx);
    }
}

impl App for Example {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if !std::mem::replace(&mut self.started, true) {
            self.apply(ctx);
            if let Some(limit) = self.limit
                && let Err(error) = ctx.set_timer_after(limit)
            {
                eprintln!("no timer: {error}");
            }
        }
        match event {
            PlatformEvent::CloseRequested | PlatformEvent::Timer(_) => ctx.exit(),
            PlatformEvent::Resized { .. } => ctx.request_redraw(),
            PlatformEvent::PointerButton {
                state: ButtonState::Pressed,
                ..
            } => self.switch(ctx),
            PlatformEvent::Key {
                key: Key::Named(key),
                state: ButtonState::Pressed,
                repeat: false,
                ..
            } => match key {
                NamedKey::Escape => ctx.exit(),
                NamedKey::Space => self.switch(ctx),
                _ => {}
            },
            PlatformEvent::RedrawRequested => {
                ctx.clear(Color::WHITE);
                ctx.draw(scene());
            }
            _ => {}
        }
    }
}

/// The two images side by side, each pixel enlarged [`ZOOM`] times.
fn side_by_side(images: &[Image; 2]) -> Image {
    let [left, right] = images.each_ref().map(|image| {
        let row = image.width as usize * 4;
        image.rgba.chunks_exact(row).collect::<Vec<_>>()
    });
    let mut rgba = Vec::new();
    for (left, right) in left.iter().zip(&right) {
        let row: Vec<u8> = left
            .as_chunks::<4>()
            .0
            .iter()
            .chain(right.as_chunks::<4>().0)
            .flat_map(|pixel| pixel.repeat(ZOOM))
            .collect();
        rgba.extend(row.repeat(ZOOM));
    }
    Image {
        width: images[0].width * 2 * ZOOM as u32,
        height: images[0].height * ZOOM as u32,
        rgba,
    }
}

fn write_png(path: &str, software: bool, scale: f32) -> Result<(), pavo_engine::Error> {
    let config = OffscreenConfig::new().with_prefer_software(software);
    let mut renderer = OffscreenRenderer::new(config)?;
    let mut text = TextSystem::new()?;
    let mut render = |contrast| {
        text.set_font_config(FontConfig::default().with_contrast(contrast))?;
        renderer.render(&scene(), SIZE, scale, Color::WHITE, Some(&mut text))
    };
    let images = [
        render(TextContrast::Linear)?,
        render(TextContrast::Enhanced)?,
    ];
    side_by_side(&images).write_png(path)?;
    println!("{path} (adapter: {})", renderer.adapter_name());
    Ok(())
}

fn main() -> Result<(), pavo_engine::Error> {
    let mut args = std::env::args().skip(1);
    let mut example = Example {
        contrast: TextContrast::Enhanced,
        limit: None,
        started: false,
    };
    let (mut png, mut software, mut scale) = (None, false, 1.0_f32);
    while let Some(arg) = args.next() {
        let mut number = || args.next().and_then(|value| value.parse::<f32>().ok());
        match arg.as_str() {
            "--linear" => example.contrast = TextContrast::Linear,
            "--software" => software = true,
            "--scale" => scale = number().unwrap_or(1.0),
            "--seconds" => {
                example.limit = number().and_then(|s| Duration::try_from_secs_f32(s).ok());
            }
            "--png" => png = args.next(),
            other => eprintln!("unknown argument: {other}"),
        }
    }
    match png {
        Some(path) => write_png(&path, software, scale),
        None => platform::run(WindowConfig::new("Pavo text_contrast", SIZE), example),
    }
}
