//! Opens files in the applications that the system uses for them, and prints the answers.
//!
//! `cargo run -p pavo-engine --features open-file --example open_file -- "film.mp4"`. What to look at: `docs/CHECK-OPEN-FILE.md`.
//!
//! **This is a tool for checks by hand: it opens everything that it is given, so a program is run.** An application decides first
//! which kinds of files it opens, see `Context::open_with_default_app`.

use std::ffi::OsString;

use pavo_engine::geometry::Size;
use pavo_engine::platform::{self, App, Context, PlatformEvent, WindowConfig};

struct Opener {
    files: Vec<OsString>,
    asked: bool,
    waiting: usize,
    stay: bool,
}

impl App for Opener {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::CloseRequested => ctx.exit(),
            PlatformEvent::RedrawRequested if !self.asked => {
                self.asked = true;
                for file in &self.files {
                    match ctx.open_with_default_app(file) {
                        Ok(()) => self.waiting += 1,
                        Err(error) => println!("{}: refused: {error:?}", file.display()),
                    }
                }
                if self.waiting == 0 && !self.stay {
                    ctx.exit();
                }
            }
            PlatformEvent::FileOpened { path, result } => {
                println!("{}: {result:?}", path.display());
                self.waiting -= 1;
                if self.waiting == 0 && !self.stay {
                    ctx.exit();
                }
            }
            _ => {}
        }
    }
}

fn main() -> Result<(), pavo_engine::Error> {
    let (options, files): (Vec<_>, Vec<_>) = std::env::args_os()
        .skip(1)
        .partition(|argument| argument == "--stay");
    if files.is_empty() {
        println!("usage: open_file [--stay] <file>...");
        return Ok(());
    }
    let opener = Opener {
        files,
        asked: false,
        waiting: 0,
        stay: !options.is_empty(),
    };
    platform::run(
        WindowConfig::new("Open files", Size::new(320.0, 120.0)),
        opener,
    )
}
