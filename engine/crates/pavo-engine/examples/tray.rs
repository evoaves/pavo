//! Kiểm tay icon khay (ADR 0024). Cần cờ `tray` và một máy có khay thật; CI chỉ biên dịch. Các bước: `docs/CHECK-TRAY.md`.
//!
//! - `cargo run -p pavo-engine --features tray --example tray`: tiến trình không cửa sổ. In mọi sự kiện.
//! - thêm `-- --window`: khay và một cửa sổ trong cùng tiến trình; cửa sổ đổi màu liên tục và in số khung mỗi giây.
//!
//! Tooltip đổi mỗi giây. Menu: `Paused_state` đổi dấu và đổi màu icon, `Long tooltip` thử chỗ cắt, `Quit` gỡ icon rồi kết thúc.
//!
//! Bấm trái và `Open` chỉ cho một cửa sổ. Với `--window`: đưa cửa sổ đó lên trước, kể cả khi đang thu nhỏ. Không có cờ: chạy ví dụ
//! `runtime_window` như một tiến trình riêng (biên dịch nó trước bằng `cargo build -p pavo-engine --example runtime_window`),
//! và không chạy thêm khi nó còn mở.

use std::error::Error;
use std::process::{Child, Command};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use pavo_engine::geometry::{Color, Size};
use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::platform::tray::{Tray, TrayConfig, TrayEvent, TrayMenu};
use pavo_engine::platform::{
    self, App, Context, PlatformEvent, RedrawMode, WindowCommand, WindowConfig,
};
use pavo_engine::scheduler::Proxy;

const EDGE: u32 = 64;

/// Hình tròn có viền trắng, nền trong suốt: thấy được chỗ sai alpha hay sai thứ tự màu.
fn icon(paused: bool) -> Result<DecodedImage, pavo_engine::Error> {
    let fill = if paused {
        [0xe0, 0x8a, 0x1e, 0xff]
    } else {
        [0x2f, 0x6f, 0xed, 0xff]
    };
    let centre = (EDGE as f32 - 1.0) / 2.0;
    let mut rgba = Vec::with_capacity((EDGE * EDGE * 4) as usize);
    for y in 0..EDGE {
        for x in 0..EDGE {
            let distance = (x as f32 - centre).hypot(y as f32 - centre);
            rgba.extend_from_slice(match distance {
                d if d < centre - 6.0 => &fill,
                d if d < centre => &[0xff; 4],
                _ => &[0; 4],
            });
        }
    }
    DecodedImage::from_rgba8(EDGE, EDGE, rgba)
}

fn menu(paused: bool) -> TrayMenu {
    TrayMenu::new()
        .disabled_item("Running & listening")
        .separator()
        .item("open", "Open")
        .check_item("pause", "Paused_state", paused)
        .item("long", "Long tooltip")
        .separator()
        .item("quit", "Quit")
}

/// Việc nơi gọi phải làm sau một sự kiện của khay.
enum Action {
    Stay,
    Open(Option<String>),
    Quit,
}

struct Demo {
    tray: Tray,
    paused: bool,
    long: bool,
    seconds: u32,
}

impl Demo {
    fn new(on_event: impl FnMut(TrayEvent) + Send + 'static) -> Result<Self, Box<dyn Error>> {
        let config = TrayConfig::new("dev.pavo.TrayDemo", icon(false)?)
            .with_tooltip("Pavo tray: just started")
            .with_menu(menu(false));
        Ok(Self {
            tray: Tray::new(config, on_event)?,
            paused: false,
            long: false,
            seconds: 0,
        })
    }

    fn tick(&mut self) -> Result<(), Box<dyn Error>> {
        self.seconds += 1;
        let tail = if self.long {
            " e\u{301}👨‍👩‍👧".repeat(30)
        } else {
            String::new()
        };
        let text = format!("Pavo tray: running for {} s{tail}", self.seconds);
        Ok(self.tray.set_tooltip(text)?)
    }

    fn handle(&mut self, event: TrayEvent) -> Result<Action, Box<dyn Error>> {
        println!("{:>4} s  {event:?}", self.seconds);
        match event {
            TrayEvent::Activated {
                activation_token, ..
            } => return Ok(Action::Open(activation_token)),
            TrayEvent::MenuItem {
                id,
                activation_token,
                ..
            } => match id.as_str() {
                "open" => return Ok(Action::Open(activation_token)),
                "pause" => {
                    self.paused = !self.paused;
                    self.tray.set_icon(icon(self.paused)?)?;
                    self.tray.set_menu(menu(self.paused))?;
                }
                "long" => self.long = !self.long,
                "quit" => return Ok(Action::Quit),
                _ => {}
            },
            _ => {}
        }
        Ok(Action::Stay)
    }
}

/// Mở ví dụ `runtime_window` nằm cạnh ví dụ này.
fn open_window(activation_token: Option<String>) -> Option<Child> {
    let program = std::env::current_exe()
        .map(|path| path.with_file_name(format!("runtime_window{}", std::env::consts::EXE_SUFFIX)));
    let result = program.and_then(|program| {
        let mut command = Command::new(program);
        if let Some(token) = activation_token {
            command.env("XDG_ACTIVATION_TOKEN", token);
        }
        command.spawn()
    });
    result
        .inspect_err(|error| eprintln!("cannot start runtime_window (is it built?): {error}"))
        .ok()
}

fn background() -> Result<(), Box<dyn Error>> {
    let (send, events) = channel();
    let mut demo = Demo::new(move |event| {
        let _ = send.send(event);
    })?;
    println!("the icon is in the tray; choose Quit in its menu to stop");
    let mut window: Option<Child> = None;
    let mut next_tick = Instant::now() + Duration::from_secs(1);
    loop {
        match events.recv_timeout(next_tick.saturating_duration_since(Instant::now())) {
            Ok(event) => match demo.handle(event)? {
                Action::Stay => {}
                Action::Open(token) => {
                    let running = window
                        .as_mut()
                        .is_some_and(|child| matches!(child.try_wait(), Ok(None)));
                    if running {
                        println!("the window is already open");
                    } else {
                        window = open_window(token);
                    }
                }
                Action::Quit => return Ok(()),
            },
            Err(RecvTimeoutError::Timeout) => {
                next_tick += Duration::from_secs(1);
                demo.tick()?;
            }
            Err(RecvTimeoutError::Disconnected) => return Err("the tray has stopped".into()),
        }
    }
}

/// Khay trong tiến trình có cửa sổ: hàm gọi lại gửi vào kênh rồi đánh thức vòng lặp.
#[derive(Default)]
struct WithWindow {
    demo: Option<(Demo, Receiver<TrayEvent>)>,
    started: Option<Instant>,
    frames: u32,
}

impl WithWindow {
    fn start(&mut self, proxy: Proxy) -> Result<(), Box<dyn Error>> {
        let (send, events) = channel();
        let demo = Demo::new(move |event| {
            let _ = send.send(event);
            let _ = proxy.wake();
        })?;
        self.demo = Some((demo, events));
        Ok(())
    }

    fn update(&mut self, ctx: &mut Context) -> Result<(), Box<dyn Error>> {
        let started = *self.started.get_or_insert_with(Instant::now);
        let Some((demo, events)) = &mut self.demo else {
            return self.start(ctx.proxy());
        };
        for event in events.try_iter() {
            match demo.handle(event)? {
                Action::Stay => {}
                Action::Open(_) => ctx.window_command(WindowCommand::Raise),
                Action::Quit => ctx.exit(),
            }
        }
        if started.elapsed().as_secs() > u64::from(demo.seconds) {
            demo.tick()?;
            println!("{:>4} s  {} frames", demo.seconds, self.frames);
            self.frames = 0;
        }
        Ok(())
    }
}

impl App for WithWindow {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::CloseRequested => return ctx.exit(),
            PlatformEvent::Resized { .. } => ctx.set_redraw_mode(RedrawMode::Continuous),
            PlatformEvent::RedrawRequested => {
                self.frames += 1;
                let seconds = self.started.map_or(0.0, |t| t.elapsed().as_secs_f32());
                ctx.clear(Color::rgb(0.1, 0.3 + 0.3 * (seconds * 3.0).sin(), 0.6));
            }
            PlatformEvent::Woken => {}
            _ => return,
        }
        if let Err(error) = self.update(ctx) {
            eprintln!("tray: {error}");
            ctx.exit();
        }
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    if std::env::args().any(|arg| arg == "--window") {
        let config = WindowConfig::new("Pavo tray", Size::new(640.0, 360.0));
        return Ok(platform::run(config, WithWindow::default())?);
    }
    background()
}
