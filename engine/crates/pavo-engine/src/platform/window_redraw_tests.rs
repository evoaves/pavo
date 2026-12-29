//! Cửa sổ thật chỉ vẽ lại vùng đổi (cờ nội bộ `WindowConfig::damage_rendering`): đường mà từng khung đi, vùng đổi báo khi trình,
//! và phép đo thời gian so với vẽ đủ khung. Ảnh so từng byte với khung vẽ đủ nằm ở `gpu/window_scene_tests.rs`: bề mặt thật
//! không đọc ảnh về được.
//!
//! **Đo.** Chỉ bản release, trên GPU thật, máy không chạy việc khác, cửa sổ không bị che (khoảng 90 giây, mở bốn cửa sổ):
//! `cargo test --release -p pavo-engine --lib --locked
//! platform::window_redraw_tests::window_redraw_frame_times -- --ignored --exact --nocapture`. Chọn backend bằng `WGPU_BACKEND`,
//! cỡ cửa sổ (dp) bằng `PAVO_REDRAW_SIZE=2560x1440` (mặc định 1280x800).
//!
//! **Tải.** Lưới 10 × 10 ô phủ kín cửa sổ, mỗi ô một segment (nền, thẻ bo góc có viền và bóng, một dòng chữ). Mỗi khung đổi
//! màu `k` ô đầu; một ca là dãy `k` lặp lại ([`CASES`]).
//!
//! **Số ghi**, mili giây mỗi khung: từ lúc ứng dụng nhận `RedrawRequested` tới khi GPU chạy xong mọi lệnh, trừ lúc chờ lấy
//! texture của bề mặt (vsync). Gồm lần chép `R` (timestamp của profiler không gồm nó) và lời gọi trình khung; KHÔNG gồm việc của
//! trình ghép, nơi vùng đổi đã báo có tác dụng: muốn thấy phần đó thì xem công suất GPU và tải của trình ghép bằng công cụ ngoài.
//!
//! **Thứ tự.** Bốn tiến trình: cờ tắt, bật, bật, tắt. Mỗi ca bỏ [`WARMUP`] khung đầu, ghi [`FRAMES`] khung. So bằng TRUNG BÌNH,
//! vì ở ca xen kẽ các khung không giống nhau.
//!
//! **Luật đọc.** Hai lượt cùng cờ lệch quá 5 % và quá 0,05 ms: ca đó "chưa đủ dữ liệu". Bật cờ mặc định cần mọi ca có tỷ lệ
//! bật/tắt không quá 1,03, và ca 1 % và 5 % dưới 1.
#![cfg(test)]

use std::process::Command;
use std::time::Duration;

use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::window::{Window, WindowId};

use super::runner::Runner;
use super::window_loss_tests::{NO_ADAPTER, NO_WINDOW, event_loop, limit_child, run_child_of};
use super::{App, Context, PlatformEvent, WindowConfig};
use crate::display_list::{
    DisplayList, RectPrimitive, SegmentKey, SegmentPrimitive, TextPrimitive,
};
use crate::error::Error;
use crate::geometry::{Color, Point, Rect, Size};
use crate::graphics::effect::BoxShadow;
use crate::profile::{DirectReason, FrameAttemptOutcome, FrameStats, ProfileLevel, RenderPath};
use crate::text::{TextStyle, TextSystem};
use crate::time::Instant;

const MODULE: &str = "platform::window_redraw_tests";

/// Tên ca, và số ô đổi ở từng khung của dãy lặp.
type Case = (&'static str, &'static [usize]);

const CASES: [Case; 8] = [
    ("đổi 1 %", &[1]),
    ("đổi 5 %", &[5]),
    ("đổi 20 %", &[20]),
    ("đổi 50 %", &[50]),
    ("đổi 90 %", &[90]),
    ("đổi 100 %", &[100]),
    ("4 khung 100 %, 1 khung 1 %", &[100, 100, 100, 100, 1]),
    ("xen kẽ 100 % và 1 %", &[100, 1]),
];

const WARMUP: usize = 20;
const FRAMES: usize = 120;

/// Tỷ lệ bật/tắt lớn nhất mà một ca được phép có.
const MOST: f64 = 1.03;

/// Đầu dòng số đo mà tiến trình con in: `REDRAW|ca|ms|số khung P|số khung D|số khung có vùng đổi`.
const ROW: &str = "REDRAW|";
const DONE: &str = "REDRAW DONE on";

/// Cờ của tiến trình con khi đo.
const FLAG_VAR: &str = "PAVO_REDRAW";
const SIZE_VAR: &str = "PAVO_REDRAW_SIZE";

/// Lưới ô phủ cửa sổ.
struct Cells {
    size: Size,
    hot: [bool; 100],
    level: ProfileLevel,
    /// Lúc nhận `RedrawRequested` gần nhất.
    started: Option<Instant>,
    failed: Option<Error>,
}

impl Cells {
    fn list(&self) -> DisplayList {
        let (w, h) = (self.size.width / 10.0, self.size.height / 10.0);
        let area = |x, y, w, h| Rect::new(Point::new(x, y), Size::new(w, h));
        let mut list = DisplayList::new();
        for (i, hot) in self.hot.iter().enumerate() {
            let (x, y) = ((i % 10) as f32 * w, (i / 10) as f32 * h);
            let color = if *hot {
                Color::rgb(0.5, 0.2, 0.2)
            } else {
                Color::rgb(0.2, 0.2, 0.3)
            };
            let shadow = BoxShadow::new(Point::new(0.0, 1.0), 2.0, Color::BLACK);
            let mut cell = DisplayList::new();
            cell.push_rect(RectPrimitive::new(area(x, y, w, h), color));
            cell.push_rect(
                RectPrimitive::new(
                    area(x + w * 0.1, y + h * 0.1, w * 0.8, h * 0.8),
                    Color::BLACK,
                )
                .rounded(4.0)
                .bordered(1.0, color)
                .with_shadow(shadow),
            );
            cell.push_text(TextPrimitive::new(
                Point::new(x + w * 0.2, y + h * 0.2),
                "Hàm gỡ",
                Color::WHITE,
                TextStyle::new(h * 0.25),
            ));
            list.push_segment(SegmentPrimitive::new(SegmentKey(i as u64), cell));
        }
        list
    }
}

impl App for Cells {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::Resized { size, .. } => {
                self.size = size;
                ctx.set_profile_level(self.level);
            }
            PlatformEvent::RedrawRequested => {
                self.started = Some(Instant::now());
                ctx.clear(Color::BLACK);
                ctx.draw(self.list());
            }
            PlatformEvent::Frame(crate::runtime::frame::FrameOutcome::GpuError(e)) => {
                self.failed = Some(e);
            }
            PlatformEvent::GpuUnavailable(e) => panic!("GPU không trở lại: {e}"),
            _ => {}
        }
    }
}

/// Một khung đã hiện.
struct Seen {
    stats: FrameStats,
    ms: f64,
    hinted: bool,
}

/// Việc cần làm sau một khung.
enum Next {
    /// Đổi màu chừng này ô đầu rồi vẽ tiếp.
    Change(usize),
    /// Đổi cỡ cửa sổ (pixel) rồi vẽ tiếp.
    Resize(u32, u32),
    Exit,
}

/// Chạy `Runner` như `platform::run`, và hỏi `script` sau mỗi khung đã hiện.
struct Drive<F> {
    runner: Runner<Cells>,
    script: F,
    last: u64,
    hinted: u64,
}

impl<F: FnMut(&Seen, PhysicalSize<u32>) -> Next> Drive<F> {
    fn advance(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(error) = &self.runner.app.failed {
            panic!("khung lỗi: {error}");
        }
        let stats = self.runner.profiler.last();
        if stats.frame_attempt_id == self.last || self.runner.app.started.is_none() {
            return self.runner.request_frame();
        }
        self.last = stats.frame_attempt_id;
        let Some(renderer) = self.runner.renderer_mut() else {
            return;
        };
        let _ = renderer.device().poll(wgpu::PollType::wait_indefinitely());
        let hinted = renderer.hinted_frames();
        let elapsed = self.runner.app.started.map_or(0.0, |at| ms(at.elapsed()));
        let waited = ms(Duration::from_nanos(stats.acquire_ns.unwrap_or(0)));
        let seen = Seen {
            stats,
            ms: elapsed - waited,
            hinted: std::mem::replace(&mut self.hinted, hinted) != hinted,
        };
        // Bề mặt lỗi thời hay bị che là chuyện thường của cửa sổ vừa mở hay vừa đổi cỡ; engine tự vẽ lại.
        if stats.outcome == FrameAttemptOutcome::Presented {
            let window = &self.runner.state.as_ref().expect("window").window;
            match (self.script)(&seen, window.inner_size()) {
                Next::Change(cells) => {
                    for hot in &mut self.runner.app.hot[..cells] {
                        *hot = !*hot;
                    }
                }
                Next::Resize(w, h) => {
                    let _ = window.request_inner_size(PhysicalSize::new(w, h));
                }
                Next::Exit => return event_loop.exit(),
            }
        }
        self.runner.request_frame();
    }
}

impl<F: FnMut(&Seen, PhysicalSize<u32>) -> Next> ApplicationHandler<()> for Drive<F> {
    fn new_events(&mut self, event_loop: &ActiveEventLoop, cause: StartCause) {
        self.runner.new_events(event_loop, cause);
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.runner.resumed(event_loop);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: ()) {
        self.runner.user_event(event_loop, event);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        self.runner.window_event(event_loop, id, event);
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.runner.about_to_wait(event_loop);
        if self.runner.state.is_some() && !event_loop.exiting() {
            self.advance(event_loop);
            // Có hạn: khung xin lúc cửa sổ đổi cỡ có thể bị hệ điều hành gộp mất.
            let tick = Instant::now() + Duration::from_millis(50);
            event_loop.set_control_flow(ControlFlow::WaitUntil(tick));
        }
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// Mở cửa sổ cỡ `size` và chạy `script` tới khi nó trả [`Next::Exit`]. `Some`: card đã dùng, và nó có phải bộ vẽ phần mềm
/// không. `None`: máy không chạy được (đã in lý do).
fn drive(
    size: Size,
    damage_rendering: bool,
    level: ProfileLevel,
    script: impl FnMut(&Seen, PhysicalSize<u32>) -> Next,
) -> Option<(String, bool)> {
    limit_child();
    let event_loop = match event_loop() {
        Ok(event_loop) => event_loop,
        Err(why) => {
            println!("{NO_WINDOW} {why}");
            return None;
        }
    };
    let mut config = WindowConfig::new("pavo-engine window_redraw_tests", size);
    config.damage_rendering = damage_rendering;
    let app = Cells {
        size,
        hot: [false; 100],
        level,
        started: None,
        failed: None,
    };
    let attributes = Window::default_attributes().with_active(false);
    let text = TextSystem::new().expect("text system");
    let runner = Runner::new(&event_loop, attributes, config, app, text).expect("runner");
    let mut drive = Drive {
        runner,
        script,
        last: 0,
        hinted: 0,
    };
    event_loop.run_app(&mut drive).expect("event loop");
    match drive.runner.error.take() {
        None => {}
        Some(Error::NoAdapter(why)) => {
            println!("{NO_ADAPTER} {why}");
            return None;
        }
        Some(e) => panic!("{e}"),
    }
    let card = drive.runner.renderer_mut().expect("renderer").card();
    Some((card.to_string(), card.software))
}

/// Nửa con của `a_real_window_redraws_only_what_changed`.
#[test]
#[ignore = "chỉ chạy trong tiến trình con có màn hình"]
fn child_redraws_only_what_changed() {
    /// Số khung bỏ qua ở đầu mỗi chặng, và số khung kiểm.
    const SKIP: usize = 8;
    const KEEP: usize = 6;
    // (số ô đổi mỗi khung, đổi cỡ trước chặng, đường, lý do)
    let direct = Some(DirectReason::LargeDamageStreak);
    let stages = [
        (1, None, RenderPath::RetainedPartial, None),
        (100, None, RenderPath::Direct, direct),
        (1, None, RenderPath::RetainedPartial, None),
        (0, None, RenderPath::RetainedCopyOnly, None),
        (1, Some((300, 200)), RenderPath::RetainedPartial, None),
    ];
    let (mut stage, mut frame) = (0, 0);
    let mut target = None;
    let script = |seen: &Seen, size: PhysicalSize<u32>| {
        if target.is_some_and(|t| t != (size.width, size.height)) {
            return Next::Change(1);
        }
        target = None;
        let (cells, _, path, reason) = stages[stage];
        if frame >= SKIP {
            let at = format!("chặng {stage}, khung {frame}");
            assert_eq!(seen.stats.render_path, Some(path), "{at}");
            assert_eq!(seen.stats.direct_reason, reason, "{at}");
            let partial = path == RenderPath::RetainedPartial;
            assert_eq!(seen.hinted, partial, "{at}: vùng đổi báo khi trình");
        }
        frame += 1;
        if frame < SKIP + KEEP {
            return Next::Change(cells);
        }
        (stage, frame) = (stage + 1, 0);
        match stages.get(stage) {
            None => Next::Exit,
            Some((_, Some((w, h)), ..)) => {
                target = Some((*w, *h));
                Next::Resize(*w, *h)
            }
            Some((cells, ..)) => Next::Change(*cells),
        }
    };
    let size = Size::new(400.0, 300.0);
    if let Some((card, _)) = drive(size, true, ProfileLevel::Counters, script) {
        println!("{DONE} {card}");
    }
}

/// Cửa sổ thật, bật cờ: đổi ít thì chỉ vùng đổi được vẽ và báo cho trình ghép; đổi cả khung kéo dài thì vẽ thẳng; sau đó, và sau
/// khi cửa sổ đổi cỡ, lại vẽ một phần.
#[test]
fn a_real_window_redraws_only_what_changed() {
    if let Some(card) = run_child_of(MODULE, "child_redraws_only_what_changed", DONE) {
        println!("MEASURED: cửa sổ thật vẽ lại vùng đổi trên {card}");
    }
}

fn window_size() -> Size {
    let Ok(text) = std::env::var(SIZE_VAR) else {
        return Size::new(1280.0, 800.0);
    };
    let sides = text.split_once('x').map(|(w, h)| (w.parse(), h.parse()));
    let Some((Ok(w), Ok(h))) = sides else {
        panic!("{SIZE_VAR} phải có dạng 2560x1440, không phải {text:?}");
    };
    Size::new(w, h)
}

/// Nửa con của `window_redraw_frame_times`.
#[test]
#[ignore = "chỉ chạy từ window_redraw_frame_times"]
fn child_measures_window_redraw() {
    let on = std::env::var(FLAG_VAR).expect("chạy window_redraw_frame_times") == "on";
    let (mut case, mut frame) = (0, 0);
    let (mut total, mut partial, mut direct, mut hinted) = (0.0, 0, 0, 0);
    let script = |seen: &Seen, _: PhysicalSize<u32>| {
        if frame >= WARMUP {
            total += seen.ms;
            partial += u32::from(seen.stats.render_path == Some(RenderPath::RetainedPartial));
            direct += u32::from(seen.stats.render_path == Some(RenderPath::Direct));
            hinted += u32::from(seen.hinted);
        }
        frame += 1;
        if frame == WARMUP + FRAMES {
            let mean = total / FRAMES as f64;
            println!(
                "\n{ROW}{}|{mean:.4}|{partial}|{direct}|{hinted}",
                CASES[case].0
            );
            (case, frame) = (case + 1, 0);
            (total, partial, direct, hinted) = (0.0, 0, 0, 0);
        }
        match CASES.get(case) {
            Some((_, cells)) => Next::Change(cells[frame % cells.len()]),
            None => Next::Exit,
        }
    };
    let Some((card, software)) = drive(window_size(), on, ProfileLevel::Timings, script) else {
        panic!("máy không mở được cửa sổ có GPU");
    };
    assert!(!software, "phép đo cần GPU thật, không phải {card}");
    println!("\n{DONE} {card}");
}

/// Trung bình của hai lượt, và chúng có đủ gần nhau không.
fn both(a: f64, b: f64) -> (f64, bool) {
    let apart = (a - b).abs();
    ((a + b) / 2.0, apart <= 0.05 * a.max(b) || apart <= 0.05)
}

#[test]
#[ignore = "đo, chạy tay (release, GPU thật, có màn hình)"]
fn window_redraw_frame_times() {
    if cfg!(debug_assertions) {
        panic!("chỉ đo bản release");
    }
    let _gpu = crate::gpu::test_gpu();
    let runs = ["off", "on", "on", "off"].map(|flag| {
        let out = Command::new(std::env::current_exe().expect("current_exe"))
            .args([
                "--exact",
                &format!("{MODULE}::child_measures_window_redraw"),
                "--ignored",
                "--nocapture",
            ])
            .env(FLAG_VAR, flag)
            .output()
            .expect("chạy tiến trình con");
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let errors = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{}\n{text}\n{errors}", out.status);
        let card = text.lines().find_map(|l| l.strip_prefix(DONE));
        println!("MEASURED window-redraw {flag}:{}", card.unwrap_or(" ?"));
        let rows = text.lines().filter_map(|l| l.strip_prefix(ROW));
        let rows: Vec<(f64, String)> = rows
            .map(|row| {
                let mut parts = row.splitn(3, '|').skip(1);
                let ms = parts.next().and_then(|ms| ms.parse().ok());
                (ms.expect("ms"), parts.next().expect("đường").to_owned())
            })
            .collect();
        assert_eq!(rows.len(), CASES.len(), "{text}");
        rows
    });
    let size = window_size();
    println!("MEASURED window-redraw {} x {} dp", size.width, size.height);
    for (i, (name, _)) in CASES.iter().enumerate() {
        let (off, off_steady) = both(runs[0][i].0, runs[3][i].0);
        let (on, on_steady) = both(runs[1][i].0, runs[2][i].0);
        let ratio = on / off;
        let verdict = match (off_steady && on_steady, ratio <= MOST) {
            (false, _) => "chưa đủ dữ liệu",
            (true, true) => "đạt",
            (true, false) => "CHẬM HƠN",
        };
        println!(
            "MEASURED window-redraw {name}: tắt {off:.3} ms, bật {on:.3} ms, tỷ lệ {ratio:.3}; khung P|D|có vùng đổi {}; {verdict}",
            runs[1][i].1
        );
    }
}
