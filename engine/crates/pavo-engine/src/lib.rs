//! Pavo Engine: the shared runtime and graphics foundation.
//!
//! The engine knows nothing about widgets or UI; `pavo-ui` depends on this crate, not the other way round.
//! All coordinates here are logical units (dp); they are converted to physical pixels only at the platform/renderer
//! boundary.
//!
//! # Status
//!
//! Version 1.17.0. Since 1.0 the API follows Semantic Versioning; not published on crates.io yet (`publish = false`).
//! Known limits and how far they have been checked: `docs/RELEASE_NOTES.md`.
//!
//! # Module map
//!
//! - [`platform`]: windows and the event loop (`App`, `Context`, `PlatformEvent`, `platform::run`); the tray icon is in
//!   `platform::tray` (feature `tray`), and the guard for one running copy in `platform::instance` (feature
//!   `single-instance`).
//! - [`headless`]: runs the same `App` without a window, optionally in virtual time.
//! - [`offscreen`]: renders a display list to an RGBA image (`OffscreenRenderer`, `Image`).
//! - [`display_list`]: the data that describes what to draw (rect, text, path, image, clip, segment, viewport...).
//! - [`geometry`]: `Point`, `Size`, `Rect`, `Color` in dp.
//! - [`text`]: text measuring and layout (`TextSystem`, `TextStyle`).
//! - [`text_index`]: converts indices between bytes, characters, graphemes and UTF-16.
//! - [`memory`]: the shared ledger of cache memory (`MemoryLedger`, profiles, pressure, quotas by kind).
//! - [`profile`]: numbers of each frame attempt (`FrameStats`), the measuring level (`ProfileLevel`) and the
//!   p50/p95/p99 table (`FrameReport`).
//! - [`graphics`]: the CPU part of 2D graphics (image decoding, path, gradient). Paths are drawn through the display
//!   list with `Primitive::Path`, gradients with `with_paint` of `RectPrimitive` or `PathPrimitive`; textures of the
//!   application are drawn with `Primitive::Image`. The multisample antialiasing choice of the renderer:
//!   [`graphics::msaa::Msaa`].
//! - [`scheduler`]: timers and the `Proxy` that lets a background thread wake the loop.
//! - [`time`]: the clock of the loop and the [`time::Instant`] type shared by every host (native is
//!   `std::time::Instant`, wasm32 is `web_time::Instant`; ADR 0018, decision 2).
//! - [`input`]: raw input types (keys, mouse, scroll).
//! - [`accessibility`]: the accessibility tree for screen readers (`AccessTree`, `Context::set_accessibility_tree`;
//!   ADR 0021).
//! - [`clipboard`]: errors and limits of the clipboard (`Context::set_clipboard_text`,
//!   `Context::request_clipboard_text`, `Context::request_clipboard_files`, `Context::request_clipboard_image`).
//! - `file_dialog` (Cargo feature `file-dialog`): the file selection dialogs of the operating system
//!   (`Context::open_file_dialog`).
//! - `open_file` (Cargo feature `open-file`): why a file was not opened in the application of the system for it
//!   (`Context::open_with_default_app`), or a link in the browser (`Context::open_in_browser`).
//! - [`Error`]: the common error of the engine.
//!
//! # Quick start
//!
//! A windowed application: receive events in `App::event`, draw only on `RedrawRequested`. `PlatformEvent`
//! is `#[non_exhaustive]`, so a `match` needs a `_` arm.
//!
//! ```no_run
//! use pavo_engine::display_list::{DisplayList, RectPrimitive};
//! use pavo_engine::geometry::{Color, Point, Rect, Size};
//! use pavo_engine::platform::{self, App, Context, PlatformEvent, WindowConfig};
//!
//! struct Hello;
//!
//! impl App for Hello {
//!     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
//!         match event {
//!             PlatformEvent::CloseRequested => ctx.exit(),
//!             PlatformEvent::Resized { .. } => ctx.request_redraw(),
//!             PlatformEvent::RedrawRequested => {
//!                 let mut list = DisplayList::new();
//!                 list.push_rect(
//!                     RectPrimitive::new(
//!                         Rect::new(Point::new(20.0, 20.0), Size::new(200.0, 120.0)),
//!                         Color::rgb(0.2, 0.5, 0.9),
//!                     )
//!                     .rounded(12.0),
//!                 );
//!                 ctx.draw(list);
//!             }
//!             _ => {}
//!         }
//!     }
//! }
//!
//! fn main() -> Result<(), pavo_engine::Error> {
//!     platform::run(
//!         WindowConfig::new("Hello", Size::new(640.0, 360.0)),
//!         Hello,
//!     )
//! }
//! ```
//!
//! Without a window: [`headless::run`] runs the same kind of `App` in virtual time and gives each frame to a callback.
//! A GPU adapter is only needed when the app draws or creates textures (the renderer is created lazily at the first
//! frame that draws or at the first texture creation; a machine without an adapter returns [`Error::NoAdapter`] then).
//! System fonts, however, are needed at start: a machine without fonts returns [`Error::Font`], even for an app that
//! does not draw.
//!
//! ```no_run
//! use std::time::Duration;
//!
//! use pavo_engine::Error;
//! use pavo_engine::display_list::{DisplayList, RectPrimitive};
//! use pavo_engine::geometry::{Color, Point, Rect, Size};
//! use pavo_engine::headless::{self, HeadlessConfig, TimeMode};
//! use pavo_engine::platform::{App, Context, PlatformEvent};
//!
//! struct Still;
//!
//! impl App for Still {
//!     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
//!         match event {
//!             PlatformEvent::Resized { .. } => ctx.request_redraw(),
//!             PlatformEvent::RedrawRequested => {
//!                 let mut list = DisplayList::new();
//!                 list.push_rect(RectPrimitive::new(
//!                     Rect::new(Point::new(8.0, 8.0), Size::new(40.0, 20.0)),
//!                     Color::rgb(1.0, 0.0, 0.0),
//!                 ));
//!                 ctx.draw(list);
//!             }
//!             _ => {}
//!         }
//!     }
//! }
//!
//! fn main() -> Result<(), Error> {
//!     let config = HeadlessConfig::new(Size::new(96.0, 48.0))
//!         .with_time(TimeMode::Virtual)
//!         .with_duration(Some(Duration::from_millis(100)));
//!     let mut frames = 0;
//!     match headless::run(config, Still, |_image| frames += 1) {
//!         Err(Error::NoAdapter(reason)) => println!("SKIPPED: no GPU adapter ({reason})"),
//!         other => other?,
//!     }
//!     println!("{frames} frames");
//!     Ok(())
//! }
//! ```
//!
//! Building a display list is pure data, no GPU needed:
//!
//! ```
//! use pavo_engine::display_list::{DisplayList, RectPrimitive};
//! use pavo_engine::geometry::{Color, Point, Rect, Size};
//!
//! let mut list = DisplayList::new();
//! list.push_rect(
//!     RectPrimitive::new(
//!         Rect::new(Point::new(8.0, 8.0), Size::new(80.0, 32.0)),
//!         Color::rgb(0.2, 0.5, 0.9),
//!     )
//!     .rounded(6.0),
//! );
//! assert_eq!(list.len(), 1);
//! ```
//!
//! # Examples
//!
//! In `crates/pavo-engine/examples/`:
//!
//! - `runtime_headless.rs`: a square moves in virtual time, PNGs are written and compared with an image built directly
//!   (`cargo run -p pavo-engine --example runtime_headless -- --software --check`).
//! - `runtime_window.rs`: a window woken by a background thread and scheduling frames
//!   (`cargo run -p pavo-engine --example runtime_window`; needs a screen).
//! - `runtime_animation.rs`: a square moves across for 3 seconds in `OnDemand` mode and stops scheduling frames when
//!   the time is over (`cargo run -p pavo-engine --example runtime_animation`; needs a screen).
//!

// `unsafe` (ADR 0024 QĐ-3, ADR 0030, ADR 0031 QĐ-3): chỉ bản Windows, và bản Linux có cờ `file-dialog`, ở mức `deny` của workspace, để
// năm module `win32` và một module `foreign` được nới; mọi bản khác cấm tuyệt đối. `tools/check_boundaries.py` so nguyên văn thuộc tính này.
#![cfg_attr(
    not(any(windows, all(target_os = "linux", feature = "file-dialog"))),
    forbid(unsafe_code)
)]

pub mod accessibility;
mod block_on;
use block_on::block_on;
mod damage;
pub mod display_list;
pub mod error;
pub mod geometry;
mod gpu;
pub use runtime::frame::{FrameOutcome, RetryReason};
pub mod graphics;
pub mod headless;
pub mod memory;
pub mod offscreen;
pub mod platform;
pub mod profile;
mod runtime;
#[cfg(feature = "file-dialog")]
pub use runtime::file_dialog;
#[cfg(feature = "open-file")]
pub use runtime::open_file;
pub use runtime::{clipboard, input, scheduler};
pub mod time;

mod resource;
pub use resource::{Diagnostics, ResourceBudget, ResourceStats};
pub mod text;
pub mod text_index;
mod unicode;
mod zlib;

pub use error::Error;
