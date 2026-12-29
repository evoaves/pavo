//! Kiểm tay hộp thoại chọn tệp và dán ảnh trên cửa sổ thật; các bước và kết quả mong đợi ở `docs/CHECK-DESKTOP.md`.
//!
//! `cargo run -p pavo-engine --features file-dialog --example desktop_check -- [--seconds N] [--open]`
//!
//! - `O` một tệp, `M` nhiều tệp, `D` thư mục, `S` chỗ lưu tệp (không ghi gì), `V` dán ảnh, `Esc` thoát.
//! - Cửa sổ tự đóng sau `N` giây (mặc định 120), kể cả khi hộp thoại còn mở.
//! - `--open`: tự mở hộp thoại một lần lúc bắt đầu, để thử mà không cần bấm phím.
//!
//! Số trên cửa sổ tăng mỗi 100 ms. Nó phải tiếp tục tăng khi hộp thoại mở: vòng lặp không bị chặn.

use std::time::{Duration, Instant};

use pavo_engine::display_list::{DisplayList, ImagePrimitive, TextPrimitive};
use pavo_engine::file_dialog::{FileDialog, FileDialogError};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::image::{DecodeLimits, DecodedImage};
use pavo_engine::graphics::texture::TextureHandle;
use pavo_engine::input::{ButtonState, Key, NamedKey};
use pavo_engine::platform::{self, App, Context, PlatformEvent, WindowConfig};
use pavo_engine::text::TextStyle;

const TICK: Duration = Duration::from_millis(100);
const WINDOW: Size = Size::new(720.0, 480.0);
/// Vùng vẽ ảnh đã dán.
const PICTURE: Rect = Rect::new(Point::new(16.0, 112.0), Size::new(688.0, 352.0));

struct Check {
    /// Thời gian chạy, tính từ khung đầu: tạo GPU có thể mất nhiều giây.
    lasts: Duration,
    started: Option<Instant>,
    open_at_start: bool,
    ticks: u32,
    /// Số nhịp lúc hộp thoại mở; `None` khi không có hộp thoại.
    opened_at: Option<u32>,
    asked_at: Instant,
    status: String,
    picture: Option<(TextureHandle, Size)>,
}

impl Check {
    fn say(&mut self, ctx: &mut Context, status: String) {
        println!("{status}");
        self.status = status;
        ctx.request_redraw();
    }

    fn open(&mut self, ctx: &mut Context, dialog: FileDialog) {
        if ctx.open_file_dialog(dialog) {
            self.opened_at = Some(self.ticks);
            self.say(ctx, "dialog: open".into());
        } else {
            self.say(ctx, "dialog: refused, one is already open".into());
        }
    }

    fn key(&mut self, ctx: &mut Context, key: &str) {
        let images = |dialog: FileDialog| {
            dialog
                .with_filter("Images", &["png", "jpg"])
                .with_filter("All files", &["*"])
        };
        match key {
            "o" => self.open(ctx, images(FileDialog::open_file()).with_title("One file")),
            "m" => self.open(
                ctx,
                images(FileDialog::open_files()).with_title("Many files"),
            ),
            "d" => self.open(ctx, FileDialog::open_folder().with_title("A folder")),
            "s" => {
                let dialog = FileDialog::save_file()
                    .with_file_name("picture.png")
                    .with_filter("PNG", &["png"]);
                self.open(ctx, dialog);
            }
            "v" => {
                self.asked_at = Instant::now();
                ctx.request_clipboard_image(DecodeLimits::default());
            }
            _ => {}
        }
    }

    fn show(&mut self, ctx: &mut Context, image: &DecodedImage) {
        let took = self.asked_at.elapsed().as_millis();
        let (width, height) = (image.width(), image.height());
        match ctx.create_texture(image) {
            Ok(texture) => {
                let size = Size::new(width as f32, height as f32);
                if let Some((old, _)) = self.picture.replace((texture, size)) {
                    let _ = ctx.destroy_texture(old);
                }
                self.say(ctx, format!("image: {width} x {height} after {took} ms"));
            }
            Err(error) => self.say(
                ctx,
                format!("image: {width} x {height}, no texture: {error}"),
            ),
        }
    }

    fn list(&self) -> DisplayList {
        let mut list = DisplayList::new();
        let help = "O file   M files   D folder   S save   V paste image   Esc quit";
        let clock = format!("{}", self.ticks);
        for (y, text) in [(16.0, help), (44.0, &clock), (72.0, &self.status)] {
            list.push_text(TextPrimitive::new(
                Point::new(16.0, y),
                text,
                Color::WHITE,
                TextStyle::new(16.0),
            ));
        }
        if let Some((texture, size)) = self.picture {
            let room = PICTURE.size;
            let scale = (room.width / size.width)
                .min(room.height / size.height)
                .min(1.0);
            let size = Size::new(size.width * scale, size.height * scale);
            list.push_image(ImagePrimitive::new(
                texture,
                Rect::new(PICTURE.origin, size),
            ));
        }
        list
    }

    fn tick(&mut self, ctx: &mut Context) {
        let started = *self.started.get_or_insert_with(Instant::now);
        if started.elapsed() >= self.lasts {
            println!("time is up: closing");
            ctx.exit();
            return;
        }
        self.ticks += 1;
        if let Some(opened) = self.opened_at
            && (self.ticks - opened).is_multiple_of(10)
        {
            println!("dialog: still open, {} ticks", self.ticks - opened);
        }
        ctx.request_redraw();
        if let Err(error) = ctx.set_timer_after(TICK) {
            eprintln!("no timer: {error}");
        }
    }
}

impl App for Check {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::CloseRequested => ctx.exit(),
            PlatformEvent::Resized { .. } => ctx.request_redraw(),
            PlatformEvent::RedrawRequested => {
                if self.started.is_none() {
                    self.tick(ctx);
                    if std::mem::take(&mut self.open_at_start) {
                        self.open(ctx, FileDialog::open_file());
                    }
                }
                ctx.clear(Color::rgb(0.12, 0.14, 0.18));
                ctx.draw(self.list());
            }
            PlatformEvent::Timer(_) => self.tick(ctx),
            PlatformEvent::Key {
                key,
                state: ButtonState::Pressed,
                ..
            } => match key {
                Key::Named(NamedKey::Escape) => ctx.exit(),
                Key::Character(c) => self.key(ctx, &c.to_lowercase()),
                _ => {}
            },
            PlatformEvent::FileDialogClosed(answer) => {
                let ticks = self.ticks - self.opened_at.take().unwrap_or(self.ticks);
                let answer = match answer.as_deref() {
                    Ok([path]) => path.display().to_string(),
                    Ok(paths) => format!("{} files", paths.len()),
                    Err(FileDialogError::Cancelled) => "cancelled".into(),
                    Err(error) => error.to_string(),
                };
                self.say(ctx, format!("dialog: {answer} ({ticks} ticks while open)"));
            }
            PlatformEvent::ClipboardImage(Ok(image)) => self.show(ctx, &image),
            PlatformEvent::ClipboardImage(Err(error)) => self.say(ctx, format!("image: {error}")),
            // Texture của card cũ đã mất theo card.
            PlatformEvent::GpuRestored => self.picture = None,
            _ => {}
        }
    }
}

fn main() -> Result<(), pavo_engine::Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seconds = args
        .iter()
        .position(|arg| arg == "--seconds")
        .and_then(|at| args.get(at + 1)?.parse().ok())
        .unwrap_or(120);
    platform::run(
        WindowConfig::new("Pavo desktop check", WINDOW),
        Check {
            lasts: Duration::from_secs(seconds),
            started: None,
            open_at_start: args.iter().any(|arg| arg == "--open"),
            ticks: 0,
            opened_at: None,
            asked_at: Instant::now(),
            status: "ready".into(),
            picture: None,
        },
    )
}
