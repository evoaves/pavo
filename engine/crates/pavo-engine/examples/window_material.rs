//! A window with a Windows 11 material behind it (Mica or Acrylic), for the checks in `docs/CHECK-MATERIAL.md`.
//!
//! ```sh
//! cargo run -p pavo-engine --example window_material -- [--acrylic | --none] [--custom] [--seconds N]
//! ```
//!
//! - `--acrylic`: Acrylic instead of Mica. `--none`: an ordinary window, to compare with.
//! - `--custom`: the application draws the title bar. Drag it to move the window, double-click it to maximize.
//! - `--seconds N`: close after N seconds.
//! - S: opaque background on and off. Escape: close.
//!
//! The text follows the light or dark mode of the system, as an application with a material should. The console shows whether the
//! material can show, dropped files and typed text. Needs a screen; CI only builds it.

use std::time::Duration;

use pavo_engine::display_list::{DisplayList, RectPrimitive, TextPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::effect::BoxShadow;
use pavo_engine::input::{ButtonState, Key, NamedKey, PointerButton};
use pavo_engine::platform::{
    self, App, Context, PlatformEvent, SystemTheme, WindowCommand, WindowConfig, WindowFrame,
    WindowMaterial,
};
use pavo_engine::text::TextStyle;
use pavo_engine::time::Instant;

const BAR: f32 = 36.0;
const DOUBLE_CLICK: Duration = Duration::from_millis(500);

struct Example {
    /// The application draws the title bar.
    custom: bool,
    /// Close after this long.
    limit: Option<Duration>,
    started: bool,
    solid: bool,
    size: Size,
    /// Where the title bar was pressed, and when it was pressed last.
    press: Option<Point>,
    last_press: Option<Instant>,
}

impl Example {
    fn report(&self, why: &str, ctx: &Context) {
        println!(
            "{why}: window_material = {:?}, system_theme = {:?}",
            ctx.window_material(),
            ctx.system_theme()
        );
    }

    fn start(&mut self, ctx: &mut Context) {
        if std::mem::replace(&mut self.started, true) {
            return;
        }
        self.report("open", ctx);
        if let Some(limit) = self.limit
            && let Err(error) = ctx.set_timer_after(limit)
        {
            eprintln!("no timer: {error}");
        }
    }

    fn button(&mut self, state: ButtonState, at: Point, ctx: &mut Context) {
        self.press = None;
        if !self.custom || state != ButtonState::Pressed || at.y >= BAR {
            return;
        }
        let now = Instant::now();
        let last = self.last_press.replace(now);
        if last.is_some_and(|last| now.saturating_duration_since(last) < DOUBLE_CLICK) {
            self.last_press = None;
            ctx.window_command(WindowCommand::ToggleMaximize);
        } else {
            self.press = Some(at);
        }
    }

    fn draw(&self, ctx: &mut Context) {
        let dark = ctx.system_theme() == Some(SystemTheme::Dark);
        let (ink, paper) = if dark {
            (Color::WHITE, Color::rgb(0.13, 0.13, 0.13))
        } else {
            (Color::rgb(0.1, 0.1, 0.1), Color::rgb(0.95, 0.95, 0.95))
        };
        // Alpha 0 lets the material through. Without a material the engine draws `paper` opaque.
        let alpha = if self.solid { 1.0 } else { 0.0 };
        ctx.clear(Color { a: alpha, ..paper });

        let mut list = DisplayList::new();
        let text = |list: &mut DisplayList, x, y, size, color, words: &str| {
            let style = TextStyle::new(size);
            list.push_text(TextPrimitive::new(Point::new(x, y), words, color, style));
        };
        if self.custom {
            let bar = Rect::new(Point::default(), Size::new(self.size.width, BAR));
            list.push_rect(RectPrimitive::new(bar, Color { a: 0.08, ..ink }));
            text(
                &mut list,
                12.0,
                9.0,
                13.0,
                ink,
                "Drag here, or double-click",
            );
        }
        let status = format!("window_material: {:?}", ctx.window_material());
        text(&mut list, 24.0, 52.0, 20.0, ink, &status);
        for (row, size) in [11.0, 13.0, 16.0].into_iter().enumerate() {
            let y = 88.0 + 24.0 * row as f32;
            let words = "Text on the background: Tiếng Việt, 0123456789";
            text(&mut list, 24.0, y, size, ink, words);
        }

        // An opaque card with a shadow, then half-transparent white, black and orange.
        let card = |x| Rect::new(Point::new(x, 180.0), Size::new(150.0, 90.0));
        let shadow = BoxShadow::css(0.0, 8.0, 24.0, 0.0, Color::new(0.0, 0.0, 0.0, 0.4));
        let cards = [
            ("opaque", paper, ink),
            ("white 50 %", Color::new(1.0, 1.0, 1.0, 0.5), Color::BLACK),
            ("black 50 %", Color::new(0.0, 0.0, 0.0, 0.5), Color::WHITE),
            ("orange 50 %", Color::new(1.0, 0.5, 0.0, 0.5), Color::BLACK),
        ];
        for (index, (name, fill, words)) in cards.into_iter().enumerate() {
            let rect = card(24.0 + 170.0 * index as f32);
            let mut shape = RectPrimitive::new(rect, fill).rounded(10.0);
            if index == 0 {
                shape = shape.with_shadow(shadow);
            }
            list.push_rect(shape);
            let (x, y) = (rect.origin.x + 14.0, rect.origin.y + 14.0);
            text(&mut list, x, y, 14.0, words, name);
        }
        let help = "S: opaque background on and off.  Escape: close.";
        text(&mut list, 24.0, 310.0, 13.0, ink, help);
        ctx.draw(list);
    }
}

impl App for Example {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::CloseRequested | PlatformEvent::Timer(_) => ctx.exit(),
            PlatformEvent::Resized { size, .. } => {
                self.start(ctx);
                self.size = size;
                ctx.request_redraw();
            }
            PlatformEvent::SystemThemeChanged { .. } => {
                self.report("theme changed", ctx);
                ctx.request_redraw();
            }
            PlatformEvent::GpuRestored => self.report("GPU restored", ctx),
            PlatformEvent::PointerButton {
                button: PointerButton::Primary,
                state,
                position,
                ..
            } => self.button(state, position, ctx),
            PlatformEvent::PointerMoved { position, .. } => {
                if let Some(start) = self.press
                    && (position.x - start.x).hypot(position.y - start.y) > 4.0
                {
                    self.press = None;
                    self.last_press = None;
                    ctx.window_command(WindowCommand::Drag);
                }
            }
            PlatformEvent::Key {
                key,
                state: ButtonState::Pressed,
                ..
            } => match key {
                Key::Named(NamedKey::Escape) => ctx.exit(),
                Key::Character(c) if c.eq_ignore_ascii_case("s") => {
                    self.solid = !self.solid;
                    println!("opaque background: {}", self.solid);
                    ctx.request_redraw();
                }
                _ => {}
            },
            PlatformEvent::TextInput(text) => println!("typed: {text}"),
            PlatformEvent::FilesDropped { paths, .. } => println!("dropped: {} files", paths.len()),
            PlatformEvent::RedrawRequested => self.draw(ctx),
            _ => {}
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);
    let limit = match args.iter().position(|arg| arg == "--seconds") {
        Some(at) => {
            let seconds = args.get(at + 1).ok_or("--seconds needs a number")?;
            Some(Duration::from_secs(seconds.parse()?))
        }
        None => None,
    };
    let custom = has("--custom");
    let mut config = WindowConfig::new("Pavo window_material", Size::new(720.0, 360.0));
    if custom {
        config = config.with_frame(WindowFrame::Custom);
    }
    if has("--acrylic") {
        config = config.with_material(WindowMaterial::Acrylic);
    } else if !has("--none") {
        config = config.with_material(WindowMaterial::Mica);
    }
    let app = Example {
        custom,
        limit,
        started: false,
        solid: false,
        size: Size::default(),
        press: None,
        last_press: None,
    };
    platform::run(config, app)?;
    Ok(())
}
