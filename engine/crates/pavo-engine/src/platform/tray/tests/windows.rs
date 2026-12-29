//! Khay với cửa sổ ẩn, menu và ảnh thật của Windows. Explorer thì giả, trừ hai test ghi rõ: không test nào chứng minh icon hiện ra, việc đó
//! cần người xem (`docs/CHECK-TRAY.md`).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

use windows_sys::Win32::UI::WindowsAndMessaging::{
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEMOVE, WM_QUIT,
    WM_RBUTTONDOWN, WM_RBUTTONUP,
};

use super::super::rules::Shell;
use super::super::windows::win32::testing::{self, WindowId};
use super::super::windows::{IconBackend, Look};
use super::super::worker::CLOSE_LIMIT;
use super::*;

/// Explorer giả: ghi lời gọi, từ chối theo ý test.
#[derive(Default)]
struct Explorer {
    calls: Mutex<Vec<String>>,
    absent: AtomicBool,
    refuse_modify: AtomicBool,
}

impl Explorer {
    fn log(&self, what: &str, tooltip: &str) {
        let call = format!("{what} {tooltip}");
        self.calls.lock().unwrap().push(call.trim_end().into());
    }

    fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

struct FakeShell(Arc<Explorer>);

impl Shell for FakeShell {
    type Look = Look;

    fn add(&mut self, look: &Look) -> bool {
        self.0.log("add", &look.tooltip);
        !self.0.absent.load(Ordering::SeqCst)
    }

    fn modify(&mut self, look: &Look) -> bool {
        self.0.log("modify", &look.tooltip);
        !self.0.absent.load(Ordering::SeqCst) && !self.0.refuse_modify.load(Ordering::SeqCst)
    }

    fn delete(&mut self) {
        self.0.log("delete", "");
    }
}

/// Một khay với cửa sổ thật và Explorer giả.
struct Rig {
    explorer: Arc<Explorer>,
    window: WindowId,
    sink: Sink,
    events: Receiver<TrayEvent>,
    tray: Tray,
}

fn rig(explorer: Explorer) -> Rig {
    rig_with(explorer, |_| {})
}

/// `act` chạy trên luồng khay với mỗi sự kiện, trước khi test nhận được nó.
fn rig_with(explorer: Explorer, mut act: impl FnMut(&TrayEvent) + Send + 'static) -> Rig {
    let explorer = Arc::new(explorer);
    let (mut record, events) = recorder();
    let (send, created) = channel();
    let on_event = move |event| {
        act(&event);
        record(event);
    };
    let shell = explorer.clone();
    let tray = Tray::with_backend(config(), on_event, move |desired, sink| {
        // Lần dựng lại thì không còn ai nhận.
        let _ = send.send((WindowId::current(), sink.clone()));
        IconBackend::with_shell(desired, sink, FakeShell(shell.clone()))
    })
    .unwrap();
    let (window, sink) = created.recv_timeout(LIMIT).unwrap();
    assert!(window.exists());
    Rig {
        explorer,
        window,
        sink,
        events,
        tray,
    }
}

impl Rig {
    /// Chờ mọi việc đã gửi xong, rồi trả các sự kiện của chúng. Hai dấu mốc: cú bấm qua cửa sổ vào hàng sự kiện sau dấu mốc thứ nhất, nhưng
    /// chắc chắn trước dấu thứ hai.
    fn settle(&self) -> Vec<TrayEvent> {
        let mut events = Vec::new();
        for _ in 0..2 {
            self.sink.event(chosen("mốc"));
            let next = || self.events.recv_timeout(LIMIT).unwrap();
            events.extend(std::iter::repeat_with(next).take_while(|event| *event != chosen("mốc")));
        }
        events
    }

    /// Chờ `Stopped`, rồi kiểm khay đã đóng hẳn và thả nó không phải chờ.
    fn stops(self) {
        let stopped = self.events.recv_timeout(LIMIT).unwrap();
        let TrayEvent::Stopped { error } = stopped else {
            panic!("{stopped:?}");
        };
        assert!(matches!(error, TrayError::Unavailable(_)), "{error:?}");
        // Hàm của ứng dụng đã bị thả: không còn tin nào.
        assert!(self.events.recv_timeout(LIMIT).is_err());
        assert_eq!(self.tray.set_tooltip("x"), Err(TrayError::Closed));
        let start = Instant::now();
        drop(self.tray);
        assert!(start.elapsed() < CLOSE_LIMIT / 2);
        assert!(!self.window.exists());
    }

    /// Báo Explorer vừa khởi động lại và chờ icon được thêm lại. Không gửi gì khác: tin đó phải tự đánh thức khay.
    fn restarts_explorer(&self) -> Vec<String> {
        self.explorer.calls.lock().unwrap().clear();
        self.window.explorer_started();
        let start = Instant::now();
        while self.explorer.calls().len() < 2 {
            assert!(start.elapsed() < LIMIT, "{:?}", self.explorer.calls());
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(self.settle(), []);
        self.explorer.calls()
    }

    /// Chờ tới khi Explorer đã nhận đúng các lời gọi này.
    fn waits_for(&self, wanted: &[&str]) {
        let start = Instant::now();
        while self.explorer.calls() != wanted {
            assert!(start.elapsed() < LIMIT, "{:?}", self.explorer.calls());
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Đổi tooltip và chờ nó tới Explorer.
    fn shows(&self, tooltip: &str) {
        self.tray.set_tooltip(tooltip).unwrap();
        assert_eq!(self.settle(), []);
        let calls = self.explorer.calls();
        assert!(calls.last().unwrap().ends_with(tooltip), "{calls:?}");
    }
}

/// Lệnh từ luồng khác đánh thức vòng thông điệp, hai khay cùng lúc.
#[test]
fn the_message_loop_serves_updates_from_other_threads() {
    let rigs = [rig(Explorer::default()), rig(Explorer::default())];
    assert_ne!(rigs[0].window, rigs[1].window);
    for text in ["a", "b", "c"] {
        for rig in &rigs {
            rig.shows(text);
        }
    }
    for rig in rigs {
        drop(rig.tray);
        assert!(!rig.window.exists());
        let calls = rig.explorer.calls();
        assert_eq!(
            calls,
            ["add first", "modify a", "modify b", "modify c", "delete"]
        );
    }
}

#[test]
fn a_left_click_activates_only_its_own_tray() {
    let (one, two) = (rig(Explorer::default()), rig(Explorer::default()));
    two.window.mouse(WM_MOUSEMOVE);
    two.window.mouse(WM_LBUTTONDOWN);
    two.window.mouse(WM_LBUTTONUP);
    two.window.mouse(WM_MBUTTONUP);
    assert_eq!(one.settle(), []);
    assert_eq!(two.settle(), [ACTIVATED]);
}

/// Windows gửi: nhấn, nhả, nhấp đúp, nhả.
#[test]
fn a_double_click_activates_once() {
    let rig = rig(Explorer::default());
    for message in [WM_LBUTTONDOWN, WM_LBUTTONUP, WM_LBUTTONDBLCLK, WM_LBUTTONUP] {
        rig.window.mouse(message);
    }
    assert_eq!(rig.settle(), [ACTIVATED]);
}

/// Menu thật mở ra rồi bị đóng: khay chạy tiếp, việc tới trong lúc đó không mất. Máy không mở được menu thì nó coi như đóng ngay.
#[test]
fn the_tray_goes_on_after_its_menu_closes() {
    let rig = rig(Explorer::default());
    rig.window.mouse(WM_RBUTTONDOWN);
    rig.window.mouse(WM_RBUTTONUP);
    rig.window.mouse(WM_LBUTTONUP);
    rig.tray.set_menu(TrayMenu::new()).unwrap();
    let start = Instant::now();
    let activated = loop {
        assert!(start.elapsed() < LIMIT);
        rig.window.cancel_menu();
        if let Ok(event) = rig.events.recv_timeout(Duration::from_millis(5)) {
            break event;
        }
    };
    assert_eq!(activated, ACTIVATED);
    rig.shows("later");
}

#[test]
fn a_close_message_from_another_program_does_nothing() {
    let rig = rig(Explorer::default());
    rig.window.close();
    assert!(rig.window.exists());
    rig.shows("later");
    rig.window.mouse(WM_LBUTTONUP);
    assert_eq!(rig.settle(), [ACTIVATED]);
}

#[test]
fn a_quit_message_does_not_stop_the_tray() {
    let rig = rig_with(Explorer::default(), |event| {
        if *event == ACTIVATED {
            testing::post_quit();
        }
    });
    for text in ["a", "b"] {
        rig.window.mouse(WM_LBUTTONUP);
        assert_eq!(rig.settle(), [ACTIVATED]);
        rig.shows(text);
        // Lần này tới khi khay đang chờ trong `GetMessageW`.
        std::thread::sleep(Duration::from_millis(20));
        rig.window.post(WM_QUIT);
    }
    rig.shows("c");
}

#[test]
fn losing_the_window_stops_the_tray_once() {
    let rig = rig_with(Explorer::default(), |event| {
        if *event == ACTIVATED {
            testing::destroy_window();
        }
    });
    rig.window.mouse(WM_LBUTTONUP);
    assert_eq!(rig.events.recv_timeout(LIMIT).unwrap(), ACTIVATED);
    rig.stops();
}

/// Cửa sổ bị huỷ trong một lời gọi mà Windows chạy bên trong `GetMessageW`: lời chờ đó phải trả về, không ai khác đánh thức khay.
#[test]
fn losing_the_window_while_waiting_stops_the_tray_once() {
    let rig = rig(Explorer::default());
    assert_eq!(rig.settle(), []);
    // Khay phải đang chờ trong `GetMessageW`.
    std::thread::sleep(Duration::from_millis(50));
    rig.window.destroy_inside();
    rig.stops();
}

/// `GetMessageW` trả -1: cửa sổ còn đó nhưng khay không chạy tiếp được.
#[test]
fn a_failed_message_loop_stops_the_tray_once() {
    let rig = rig_with(Explorer::default(), |event| {
        if *event == ACTIVATED {
            testing::fail_next_wait();
        }
    });
    rig.window.mouse(WM_LBUTTONUP);
    assert_eq!(rig.events.recv_timeout(LIMIT).unwrap(), ACTIVATED);
    // Không ai đánh thức nữa: khay phải tự thấy là vòng lặp đã hỏng.
    let explorer = rig.explorer.clone();
    rig.stops();
    // Cửa sổ còn nên icon gỡ được.
    assert_eq!(explorer.calls(), ["add first", "delete"]);
}

/// Lúc nào cũng có việc chờ sẵn: cú bấm vẫn phải tới.
#[test]
fn constant_work_does_not_hold_back_clicks() {
    let slot: Arc<Mutex<Option<Sink>>> = Arc::default();
    let rig = rig_with(Explorer::default(), {
        let slot = slot.clone();
        move |event| {
            if let Some(sink) = &*slot.lock().unwrap()
                && *event == chosen("bận")
            {
                sink.event(chosen("bận"));
            }
        }
    });
    *slot.lock().unwrap() = Some(rig.sink.clone());
    rig.sink.event(chosen("bận"));
    assert_eq!(rig.events.recv_timeout(LIMIT).unwrap(), chosen("bận"));
    rig.window.mouse(WM_LBUTTONUP);
    let start = Instant::now();
    while rig.events.recv_timeout(LIMIT).unwrap() != ACTIVATED {
        assert!(start.elapsed() < LIMIT);
    }
    slot.lock().unwrap().take();
}

#[test]
fn a_wake_message_that_fails_once_does_not_silence_the_tray() {
    let rig = rig(Explorer::default());
    assert_eq!(rig.settle(), []);
    // Khay phải đang chờ trong `GetMessageW` thì lời đánh thức mới cần tới thông điệp.
    std::thread::sleep(Duration::from_millis(50));
    testing::fail_next_post();
    rig.tray.set_tooltip("lost").unwrap();
    rig.shows("next");
}

#[test]
fn without_explorer_the_icon_waits_and_nothing_fails() {
    let rig = rig(Explorer {
        absent: true.into(),
        ..Explorer::default()
    });
    rig.shows("second");
    rig.tray.set_icon(icon(32, 32)).unwrap();
    rig.tray.set_menu(TrayMenu::new()).unwrap();
    assert_eq!(rig.settle(), []);
    rig.explorer.absent.store(false, Ordering::SeqCst);
    // Trước đó có thể có thêm một lần tự thử lại.
    let calls = rig.restarts_explorer();
    assert!(
        calls.ends_with(&["delete".into(), "add second".into()]),
        "{calls:?}"
    );
    rig.shows("third");
    assert_eq!(rig.explorer.calls().last().unwrap(), "modify third");
}

#[test]
fn a_missing_icon_appears_without_another_call() {
    let rig = rig(Explorer {
        absent: true.into(),
        ..Explorer::default()
    });
    rig.explorer.absent.store(false, Ordering::SeqCst);
    rig.waits_for(&["add first", "delete", "add first"]);
    assert_eq!(rig.settle(), []);
}

#[test]
fn a_new_menu_tries_a_missing_icon_at_once() {
    let rig = rig(Explorer {
        absent: true.into(),
        ..Explorer::default()
    });
    rig.explorer.absent.store(false, Ordering::SeqCst);
    rig.tray.set_menu(TrayMenu::new()).unwrap();
    assert_eq!(rig.settle(), []);
    assert_eq!(rig.explorer.calls(), ["add first", "delete", "add first"]);
}

#[test]
fn a_busy_explorer_keeps_the_icon_and_gets_the_tooltip_later() {
    let rig = rig(Explorer::default());
    rig.explorer.absent.store(true, Ordering::SeqCst);
    rig.shows("second");
    rig.explorer.absent.store(false, Ordering::SeqCst);
    rig.waits_for(&["add first", "modify second", "add second", "modify second"]);
}

#[test]
fn closing_while_waiting_to_try_again_does_not_wait() {
    let rig = rig(Explorer {
        absent: true.into(),
        ..Explorer::default()
    });
    assert_eq!(rig.settle(), []);
    let start = Instant::now();
    drop(rig.tray);
    assert!(start.elapsed() < CLOSE_LIMIT / 2);
    assert!(!rig.window.exists());
}

#[test]
fn a_refused_change_adds_the_icon_again_without_a_rebuild() {
    let rig = rig(Explorer {
        refuse_modify: true.into(),
        ..Explorer::default()
    });
    rig.shows("second");
    let calls = ["add first", "modify second", "add second"];
    assert_eq!(rig.explorer.calls(), calls);
}

/// Icon cũ có thể vẫn còn khi Explorer báo.
#[test]
fn explorer_starting_again_replaces_the_icon_with_the_latest_state() {
    let rig = rig(Explorer::default());
    rig.shows("second");
    assert_eq!(rig.restarts_explorer(), ["delete", "add second"]);
}

#[test]
fn rebuilding_the_icon_keeps_the_window() {
    /// Từ chối lần cập nhật đầu tiên.
    struct Refusing(IconBackend<FakeShell>, Arc<AtomicBool>);
    impl Backend for Refusing {
        fn block_on(future: impl Future<Output = ()>) {
            IconBackend::<FakeShell>::block_on(future);
        }
        fn apply(&mut self, desired: &Desired, changes: Changes) -> Result<(), Refused> {
            if self.1.swap(false, Ordering::SeqCst) {
                return Err(Refused);
            }
            self.0.apply(desired, changes)
        }
        fn poll_broken(&mut self, cx: &mut Context<'_>) -> Poll<()> {
            self.0.poll_broken(cx)
        }
    }
    let explorer = Arc::new(Explorer::default());
    let refuse = Arc::new(AtomicBool::new(true));
    let (send, windows) = channel();
    let tray = Tray::with_backend(config(), |_| {}, {
        let explorer = explorer.clone();
        move |desired, sink| {
            send.send(WindowId::current()).unwrap();
            let shell = FakeShell(explorer.clone());
            Ok(Refusing(
                IconBackend::with_shell(desired, sink, shell)?,
                refuse.clone(),
            ))
        }
    })
    .unwrap();
    tray.set_tooltip("second").unwrap();
    let [first, second] = [(); 2].map(|()| windows.recv_timeout(LIMIT).unwrap());
    assert_eq!(first, second);
    assert!(first.exists());
    drop(tray);
    assert_eq!(
        explorer.calls(),
        ["add first", "delete", "add second", "delete"]
    );
}

#[test]
fn the_tray_thread_is_per_monitor_dpi_aware_and_the_caller_is_not_changed() {
    let before = testing::is_per_monitor_v2();
    let (send, aware) = channel();
    let rig = rig_with(Explorer::default(), move |_| {
        send.send(testing::is_per_monitor_v2()).unwrap();
    });
    rig.settle();
    assert!(aware.recv_timeout(LIMIT).unwrap());
    assert_eq!(testing::is_per_monitor_v2(), before);
}

#[test]
fn waking_from_many_threads_while_closing_is_safe() {
    for _ in 0..20 {
        let rig = rig(Explorer::default());
        let stop = AtomicBool::new(false);
        let sent = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    while !stop.load(Ordering::SeqCst) {
                        rig.sink
                            .available(sent.fetch_add(1, Ordering::SeqCst) % 2 == 0);
                    }
                });
            }
            while sent.load(Ordering::SeqCst) < 50 {
                std::thread::yield_now();
            }
            drop(rig.tray);
            stop.store(true, Ordering::SeqCst);
        });
        assert!(!rig.window.exists());
    }
}

/// Số hiệu cửa sổ có thể đã thuộc về cửa sổ khác: `Waker` còn sót không được gửi tới đó.
#[test]
fn a_waker_that_outlives_the_window_posts_nothing() {
    let (send, wakers) = channel();
    let run = move || {
        IconBackend::<FakeShell>::block_on(std::future::poll_fn(|cx| {
            send.send(cx.waker().clone()).unwrap();
            Poll::Ready(())
        }));
    };
    std::thread::spawn(run).join().unwrap();
    let before = testing::POSTS.get();
    wakers.recv_timeout(LIMIT).unwrap().wake();
    assert_eq!(testing::POSTS.get(), before);
}

/// Explorer thật, nếu máy có. Icon, menu và cửa sổ phải được huỷ hết. Test khác chạy cùng tiến trình cũng tạo handle, nên có khoảng dư.
#[test]
fn many_trays_leave_no_handles_behind() {
    const TRAYS: u32 = 100;
    let cycle = || {
        let tray = Tray::new(config(), |_| {}).unwrap();
        tray.set_icon(icon(32, 32)).unwrap();
        tray.set_menu(TrayMenu::new().item("a", "A")).unwrap();
    };
    cycle();
    let before = testing::handle_counts();
    (0..TRAYS).for_each(|_| cycle());
    let after = testing::handle_counts();
    for (before, after) in before.into_iter().zip(after) {
        assert!(after < before + TRAYS / 2, "{before} -> {after}");
    }
}

/// Explorer thật, nếu máy có: dựng, cập nhật, gỡ mà không có tin nào.
#[test]
fn a_real_icon_is_created_updated_and_removed() {
    let (on_event, events) = recorder();
    let tray = Tray::new(config(), on_event).unwrap();
    tray.set_icon(icon(256, 256)).unwrap();
    tray.set_menu(TrayMenu::new().item("other", "Other & more"))
        .unwrap();
    tray.set_tooltip("Đang chạy ".repeat(30)).unwrap();
    drop(tray);
    assert!(events.recv_timeout(LIMIT).is_err());
}
