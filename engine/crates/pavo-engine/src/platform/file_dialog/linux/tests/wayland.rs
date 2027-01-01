//! Gắn hộp thoại vào cửa sổ trên Wayland (ADR 0031 QĐ-3): một cửa sổ thật của `winit`, trên một compositor giả chỉ nói vừa đủ giao thức cho
//! nó và cho `xdg-foreign`. Mốc so là `rfd`: nó phải đưa cho portal cùng một cửa sổ cha.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};

use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::platform::wayland::EventLoopBuilderExtWayland;
use winit::window::{Window, WindowAttributes, WindowId};

use super::*;
use crate::platform::clipboard_linux::tests::compositor::{message, string, text, word};
use crate::platform::file_dialog::Wait;
use crate::platform::file_dialog::linux::{EXPORT_LIMIT, show};

const V1: &str = "zxdg_exporter_v1";
const V2: &str = "zxdg_exporter_v2";

/// Compositor giả làm gì khi được xin xuất một cửa sổ.
#[derive(Clone, Copy)]
enum Export {
    Answer(&'static str),
    Silent,
    HangUp,
}

struct State {
    /// Các giao thức xuất cửa sổ, theo thứ tự báo.
    exporters: &'static [&'static str],
    export: Export,
    /// Những gì đã xảy ra với cửa sổ và phần đã xuất.
    log: Vec<String>,
}

enum Object {
    Registry,
    Compositor,
    Surface,
    Shell,
    ShellSurface,
    Toplevel,
    Exporter(String),
    Exported,
}

/// Compositor giả, cho đúng một kết nối: của `winit`.
struct Desk(Mutex<State>);

impl Desk {
    fn start() -> Arc<Self> {
        let desk = Arc::new(Self(Mutex::new(State {
            exporters: &[V1, V2],
            export: Export::Answer("tay-nắm"),
            log: Vec::new(),
        })));
        let listener = UnixListener::bind(std::env::var_os("WAYLAND_DISPLAY").unwrap()).unwrap();
        let own = Arc::clone(&desk);
        thread::spawn(move || {
            own.talk(listener.accept().unwrap().0);
            own.note("gone");
        });
        desk
    }

    fn set(&self, exporters: &'static [&'static str], export: Export) {
        let mut state = self.0.lock().unwrap();
        (state.exporters, state.export) = (exporters, export);
        state.log.clear();
    }

    fn note(&self, what: impl Into<String>) {
        self.0.lock().unwrap().log.push(what.into());
    }

    fn log(&self) -> Vec<String> {
        self.0.lock().unwrap().log.clone()
    }

    /// Chờ tới khi nhật ký có `what`.
    fn wait_for(&self, what: &str) {
        let start = Instant::now();
        while !self.log().iter().any(|entry| entry == what) {
            assert!(start.elapsed() < LIMIT, "{what}: {:?}", self.log());
            thread::sleep(Duration::from_millis(5));
        }
    }

    fn talk(&self, mut stream: UnixStream) {
        let mut objects = BTreeMap::new();
        let (mut bytes, mut chunk) = (Vec::new(), [0; 4096]);
        // Tệp mô tả gửi kèm (bộ nhớ chung của con trỏ) không ai cần: `read` bỏ chúng.
        while let Ok(got @ 1..) = stream.read(&mut chunk) {
            bytes.extend(&chunk[..got]);
            while bytes.len() >= 8 && bytes.len() >= (word(&bytes, 1) >> 16) as usize {
                let head = word(&bytes, 1);
                let request: Vec<u8> = bytes.drain(..(head >> 16) as usize).collect();
                let Some(out) = self.answer(&mut objects, head & 0xffff, &request) else {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                };
                if stream.write_all(&out).is_err() {
                    return;
                }
            }
        }
    }

    /// `None`: đóng kết nối.
    fn answer(
        &self,
        objects: &mut BTreeMap<u32, Object>,
        opcode: u32,
        request: &[u8],
    ) -> Option<Vec<u8>> {
        let (object, args) = (word(request, 0), &request[8..]);
        if object == 1 {
            let new = word(args, 0);
            if opcode == 0 {
                // `sync`
                return Some(message(new, 0, &[0; 4]));
            }
            objects.insert(new, Object::Registry);
            let exporters = self.0.lock().unwrap().exporters;
            let globals = ["wl_compositor", "wl_shm", "xdg_wm_base"];
            let mut out = Vec::new();
            for (name, interface) in (0u32..).zip(globals.iter().chain(exporters)) {
                let mut global = name.to_ne_bytes().to_vec();
                global.extend(text(interface));
                global.extend(1u32.to_ne_bytes());
                out.extend(message(new, 0, &global));
            }
            return Some(out);
        }
        match (objects.get(&object), opcode) {
            // `bind`: id mới là từ cuối.
            (Some(Object::Registry), 0) => {
                let interface = string(&args[4..]);
                let bound = match &*interface {
                    "wl_compositor" => Object::Compositor,
                    "xdg_wm_base" => Object::Shell,
                    V1 | V2 => Object::Exporter(interface),
                    _ => return Some(Vec::new()),
                };
                objects.insert(word(args, args.len() / 4 - 1), bound);
            }
            // `create_surface`, `get_xdg_surface`
            (Some(Object::Compositor), 0) => drop(objects.insert(word(args, 0), Object::Surface)),
            (Some(Object::Shell), 2) => drop(objects.insert(word(args, 0), Object::ShellSurface)),
            // `get_toplevel`: hai `configure`, để `winit` coi là cửa sổ đã hiện.
            (Some(Object::ShellSurface), 1) => {
                let toplevel = word(args, 0);
                objects.insert(toplevel, Object::Toplevel);
                let mut out = message(toplevel, 0, &[0; 12]);
                out.extend(message(object, 0, &1u32.to_ne_bytes()));
                return Some(out);
            }
            (Some(Object::Toplevel), 0) => self.note("close"),
            // `export`, `export_toplevel`
            (Some(Object::Exporter(protocol)), 1) => {
                self.note(format!("export {protocol}"));
                let (new, surface) = (word(args, 0), word(args, 1));
                assert!(matches!(objects.get(&surface), Some(Object::Surface)));
                objects.insert(new, Object::Exported);
                let export = self.0.lock().unwrap().export;
                match export {
                    Export::Answer(handle) => return Some(message(new, 0, &text(handle))),
                    Export::Silent => {}
                    Export::HangUp => return None,
                }
            }
            (Some(Object::Exported), 0) => self.note("unexport"),
            _ => {}
        }
        Some(Vec::new())
    }
}

/// Ứng dụng không làm gì.
struct Idle;

impl ApplicationHandler for Idle {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

/// Ứng dụng bị đánh thức đều đặn từ luồng khác, tới khi có câu trả lời.
struct Woken<T> {
    answer: Receiver<T>,
    answered: Option<T>,
    last: Instant,
    /// Lâu nhất giữa hai lần được đánh thức.
    longest: Duration,
}

impl<T> ApplicationHandler for Woken<T> {
    fn resumed(&mut self, _: &ActiveEventLoop) {}

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}

    fn user_event(&mut self, events: &ActiveEventLoop, (): ()) {
        self.longest = self.longest.max(self.last.elapsed());
        self.last = Instant::now();
        self.answered = self.answered.take().or_else(|| self.answer.try_recv().ok());
        if self.answered.is_some() {
            events.exit();
        }
    }
}

/// Vòng lặp của `winit`; mỗi tiến trình chỉ có được một.
struct Loop(EventLoop<()>);

impl Loop {
    fn new() -> Self {
        let mut builder = EventLoop::builder();
        builder.with_wayland().with_any_thread(true);
        Self(builder.build().unwrap())
    }

    fn window(&self) -> Arc<Window> {
        #[expect(deprecated)]
        let window = self.0.create_window(WindowAttributes::default());
        Arc::new(window.unwrap())
    }

    fn turn(&mut self) {
        let _ = self
            .0
            .pump_app_events(Some(Duration::from_millis(10)), &mut Idle);
    }

    /// Chạy `work` ở luồng khác, như engine làm, và quay vòng lặp tới khi nó xong. Trả về cả số lượt đã quay.
    fn while_waiting<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> (T, usize) {
        let (work, start) = (thread::spawn(work), Instant::now());
        let mut turns = 0;
        while !work.is_finished() {
            assert!(start.elapsed() < LIMIT * 2, "không bao giờ xong");
            self.turn();
            turns += 1;
        }
        (work.join().unwrap(), turns)
    }

    /// Như [`Loop::while_waiting`], nhưng vòng lặp chạy như trong ứng dụng thật (`pump_events` có thêm một luồng đọc riêng) và cứ 5 ms lại bị
    /// đánh thức. Trả về cả quãng lâu nhất mà nó không đáp lại.
    fn while_woken<T: Send + 'static>(
        &mut self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> (T, Duration) {
        let (sender, answer) = channel();
        let waker = self.0.create_proxy();
        let work = thread::spawn(move || sender.send(work()).unwrap());
        thread::spawn(move || {
            let start = Instant::now();
            while start.elapsed() < LIMIT * 2 && waker.send_event(()).is_ok() {
                thread::sleep(Duration::from_millis(5));
            }
        });
        let mut app = Woken {
            answer,
            answered: None,
            last: Instant::now(),
            longest: Duration::ZERO,
        };
        self.0.run_app_on_demand(&mut app).unwrap();
        work.join().unwrap();
        (app.answered.unwrap(), app.longest)
    }
}

fn dialog(window: &Arc<Window>) -> Wait {
    show(FileDialog::open_file(), window)
}

fn chosen() -> Chosen {
    Ok(vec!["/tmp/a".into()])
}

fn say_yes(call: &Call<'_>) {
    call.accept();
    call.answer(0, &["file:///tmp/a"]);
}

#[test]
fn on_wayland_the_dialog_belongs_to_the_window() {
    run_child("wayland::attached_session", true);
}

#[test]
fn a_compositor_that_cannot_export_leaves_the_dialog_alone() {
    run_child("wayland::unattached_session", true);
}

#[test]
fn a_silent_compositor_does_not_stop_the_event_loop() {
    run_child("wayland::silent_session", true);
}

#[test]
fn a_window_closed_under_its_dialog_lives_until_the_dialog_is_gone() {
    run_child("wayland::closed_session", true);
}

#[test]
#[ignore = "chạy trong bus riêng của on_wayland_the_dialog_belongs_to_the_window"]
fn attached_session() {
    let (desk, portal) = (Desk::start(), Portal::start());
    let mut events = Loop::new();
    let window = events.window();
    for (exporters, used) in [
        (&[V1, V2][..], V2),
        (&[V2, V1], V2),
        (&[V2], V2),
        (&[V1], V1),
    ] {
        desk.set(exporters, Export::Answer("tay-nắm"));
        let exported = format!("export {used}");
        let (seen, (sender, while_open)) = (Arc::clone(&desk), channel());
        portal.then(move |call| {
            call.accept();
            thread::sleep(Duration::from_millis(50));
            sender.send(seen.log()).unwrap();
            call.answer(0, &["file:///tmp/a"]);
        });
        let (answer, _) = events.while_waiting(dialog(&window));
        assert_eq!(answer, chosen());
        assert_eq!(portal.request().parent, "wayland:tay-nắm");
        // Khi hộp thoại còn mở, phần đã xuất vẫn còn.
        assert_eq!(while_open.recv().unwrap(), [&*exported]);
        desk.wait_for("unexport");
        assert_eq!(desk.log(), [&*exported, "unexport"]);
    }

    desk.set(&[V2], Export::Answer("tay-nắm"));
    portal.then(say_yes);
    let parent = Arc::clone(&window);
    let old = move || rfd::FileDialog::new().set_parent(&*parent).pick_file();
    assert_eq!(events.while_waiting(old).0, Some("/tmp/a".into()));
    assert_eq!(portal.request().parent, "wayland:tay-nắm");
}

#[test]
#[ignore = "chạy trong bus riêng của a_compositor_that_cannot_export_leaves_the_dialog_alone"]
fn unattached_session() {
    let (desk, portal) = (Desk::start(), Portal::start());
    let mut events = Loop::new();
    let window = events.window();
    for (exporters, export) in [(&[][..], Export::Silent), (&[V2], Export::Answer(""))] {
        desk.set(exporters, export);
        portal.then(say_yes);
        let start = Instant::now();
        assert_eq!(events.while_waiting(dialog(&window)).0, chosen());
        assert!(start.elapsed() < EXPORT_LIMIT);
        assert_eq!(portal.request().parent, "");
    }

    // Compositor im lặng: hộp thoại mở muộn, còn vòng lặp vẫn quay, và phần xin dở được trả lại.
    desk.set(&[V2], Export::Silent);
    portal.then(say_yes);
    let start = Instant::now();
    let (answer, turns) = events.while_waiting(dialog(&window));
    assert_eq!(answer, chosen());
    assert!(start.elapsed() >= EXPORT_LIMIT && start.elapsed() < LIMIT / 2);
    assert!(turns >= 10, "{turns}");
    assert_eq!(portal.request().parent, "");
    desk.wait_for("unexport");

    // Compositor biến mất.
    desk.set(&[V2], Export::HangUp);
    portal.then(say_yes);
    assert_eq!(dialog(&window)(), chosen());
    assert_eq!(portal.request().parent, "");
    assert_eq!(desk.log()[0], format!("export {V2}"));
}

#[test]
#[ignore = "chạy trong bus riêng của a_silent_compositor_does_not_stop_the_event_loop"]
fn silent_session() {
    let (desk, portal) = (Desk::start(), Portal::start());
    let mut events = Loop::new();
    let window = events.window();
    desk.set(&[V2], Export::Silent);
    portal.then(say_yes);
    let start = Instant::now();
    let (answer, longest) = events.while_woken(dialog(&window));
    assert_eq!(answer, chosen());
    assert!(start.elapsed() >= EXPORT_LIMIT);
    assert!(longest < EXPORT_LIMIT / 4, "{longest:?}");
    assert_eq!(portal.request().parent, "");
}

#[test]
#[ignore = "chạy trong bus riêng của a_window_closed_under_its_dialog_lives_until_the_dialog_is_gone"]
fn closed_session() {
    let (desk, portal) = (Desk::start(), Portal::start());
    let mut events = Loop::new();
    let (first, second) = (events.window(), events.window());

    // Portal giả trả lời khi test cho phép.
    let hold = || {
        let (answer, held) = channel::<()>();
        portal.then(move |call| {
            call.accept();
            held.recv_timeout(LIMIT).unwrap();
            call.answer(0, &["file:///tmp/a"]);
        });
        answer
    };

    let answer = hold();
    let open = thread::spawn(dialog(&first));
    assert_eq!(portal.request().parent, "wayland:tay-nắm");
    drop(first);
    for _ in 0..10 {
        events.turn();
    }
    assert_eq!(desk.log(), [format!("export {V2}")]);
    answer.send(()).unwrap();
    assert_eq!(events.while_waiting(|| open.join().unwrap()).0, chosen());
    let start = Instant::now();
    while desk.log().len() < 3 && start.elapsed() < LIMIT {
        events.turn();
    }
    assert_eq!(desk.log(), [&format!("export {V2}"), "unexport", "close"]);

    // Cả vòng lặp, tức là bên chủ của kết nối, cũng đã đi.
    desk.set(&[V2], Export::Answer("tay-nắm"));
    let answer = hold();
    let open = thread::spawn(dialog(&second));
    assert_eq!(portal.request().parent, "wayland:tay-nắm");
    drop((second, events));
    thread::sleep(Duration::from_millis(50));
    assert_eq!(desk.log(), [format!("export {V2}")]);
    answer.send(()).unwrap();
    assert_eq!(open.join().unwrap(), chosen());
    desk.wait_for("gone");
    assert_eq!(desk.log()[1], "unexport");
}
