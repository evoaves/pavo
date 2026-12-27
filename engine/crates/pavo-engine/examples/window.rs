//! Mở một cửa sổ và xoá màu. Đóng cửa sổ để thoát.

use pavo_engine::geometry::{Color, Size};
use pavo_engine::platform::{self, App, Context, PlatformEvent, WindowConfig};

struct ClearApp;

impl App for ClearApp {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::CloseRequested => ctx.exit(),
            PlatformEvent::RedrawRequested => ctx.clear(Color::rgb(0.10, 0.35, 0.60)),
            PlatformEvent::Resized {
                size, scale_factor, ..
            } => {
                println!(
                    "resized: {}x{} dp @ {scale_factor}x",
                    size.width, size.height
                );
                ctx.request_redraw();
            }
            _ => {}
        }
    }
}

fn main() -> Result<(), pavo_engine::Error> {
    platform::run(
        WindowConfig::new("Pavo window", Size::new(800.0, 600.0)),
        ClearApp,
    )
}
