//! Khay với phần nối giả: không cần khay thật, chạy ở mọi máy.

use std::pin::pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use super::rules::{Presence, Shell};
use super::worker::{Alarm, Backend, CLOSE_LIMIT, Changes, Desired, Refused, Shared, Sink, drive};
use super::*;

#[cfg(windows)]
mod windows;

const LIMIT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq)]
enum Call {
    Create(String, TrayMenu),
    Apply(String, TrayMenu, Changes),
    ShowMenu,
    MenuClosed,
    Remove,
}

/// Hệ điều hành giả: ghi lại mọi lời gọi.
#[derive(Default)]
struct World {
    calls: Mutex<Vec<Call>>,
    sink: Mutex<Option<Sink>>,
    /// Số lần cập nhật kế tiếp bị từ chối.
    refuse: Mutex<usize>,
    /// Lần dựng kế tiếp hỏng.
    broken: Mutex<bool>,
    /// Phần nối đang hỏng; lần dựng lại sửa nó. Kèm `Waker` của luồng khay.
    lost: Mutex<(bool, Option<Waker>)>,
    /// Xem [`Backend::loss_limit`].
    loss_limit: Option<Duration>,
    /// Có thì menu mở tới khi nhận được một tin.
    menu: Mutex<Option<Receiver<()>>>,
}

impl World {
    fn log(&self, call: Call) {
        self.calls.lock().unwrap().push(call);
    }

    fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    fn sink(&self) -> Sink {
        self.sink.lock().unwrap().clone().unwrap()
    }

    /// Phần nối hỏng từ lúc này.
    fn lose(&self) {
        let mut lost = self.lost.lock().unwrap();
        lost.0 = true;
        let waker = lost.1.take();
        drop(lost);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Chờ tới khi các lời gọi thoả `ready`, rồi trả chúng.
    fn wait(&self, what: &str, ready: impl Fn(&[Call]) -> bool) -> Vec<Call> {
        for _ in 0..LIMIT.as_millis() {
            let calls = self.calls();
            if ready(&calls) {
                return calls;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("chờ mãi không thấy: {what}; có {:?}", self.calls());
    }

    fn create(self: &Arc<Self>, desired: &Desired, sink: Sink) -> Result<Fake, TrayError> {
        if *self.broken.lock().unwrap() {
            return Err(TrayError::Unavailable("broken".into()));
        }
        *self.sink.lock().unwrap() = Some(sink);
        self.log(Call::Create(desired.tooltip.clone(), desired.menu.clone()));
        Ok(Fake(self.clone()))
    }

    fn tray(self: &Arc<Self>, on_event: impl FnMut(TrayEvent) + Send + 'static) -> Tray {
        self.try_tray(config(), on_event).unwrap()
    }

    fn try_tray(
        self: &Arc<Self>,
        config: TrayConfig,
        on_event: impl FnMut(TrayEvent) + Send + 'static,
    ) -> Result<Tray, TrayError> {
        let world = self.clone();
        Tray::with_backend(config, on_event, move |desired, sink| {
            world.create(desired, sink)
        })
    }
}

struct Fake(Arc<World>);

impl Backend for Fake {
    fn block_on(future: impl Future<Output = ()>) {
        pollster::block_on(future);
    }

    fn apply(&mut self, desired: &Desired, changes: Changes) -> Result<(), Refused> {
        let mut refuse = self.0.refuse.lock().unwrap();
        if *refuse > 0 {
            *refuse -= 1;
            return Err(Refused);
        }
        self.0.log(Call::Apply(
            desired.tooltip.clone(),
            desired.menu.clone(),
            changes,
        ));
        Ok(())
    }

    fn poll_broken(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        let mut lost = self.0.lost.lock().unwrap();
        if std::mem::take(&mut lost.0) {
            return Poll::Ready(());
        }
        lost.1 = Some(cx.waker().clone());
        Poll::Pending
    }

    fn loss_limit(&self) -> Option<Duration> {
        self.0.loss_limit
    }

    fn show_menu(&mut self) {
        self.0.log(Call::ShowMenu);
        if let Some(open) = &*self.0.menu.lock().unwrap() {
            open.recv_timeout(LIMIT).unwrap();
        }
        self.0.log(Call::MenuClosed);
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.0.log(Call::Remove);
    }
}

fn icon(width: u32, height: u32) -> DecodedImage {
    let bytes = width as usize * height as usize * 4;
    DecodedImage::from_rgba8(width, height, vec![0x80; bytes]).unwrap()
}

fn menu() -> TrayMenu {
    TrayMenu::new()
        .item("open", "Open")
        .check_item("mute", "Mute", false)
        .separator()
        .disabled_item("Running")
}

fn config() -> TrayConfig {
    TrayConfig::new("org.example.App", icon(16, 16))
        .with_tooltip("first")
        .with_menu(menu())
}

fn chosen(id: &str) -> TrayEvent {
    TrayEvent::MenuItem {
        id: id.into(),
        activation_token: None,
    }
}

const ACTIVATED: TrayEvent = TrayEvent::Activated {
    activation_token: None,
};

const TOOLTIP: Changes = Changes {
    icon: false,
    tooltip: true,
    menu: false,
};

const MENU: Changes = Changes {
    icon: false,
    tooltip: false,
    menu: true,
};

fn removals(calls: &[Call]) -> usize {
    calls.iter().filter(|call| **call == Call::Remove).count()
}

/// Hàm gọi lại gửi mọi sự kiện vào kênh.
fn recorder() -> (impl FnMut(TrayEvent) + Send + 'static, Receiver<TrayEvent>) {
    let (send, receive) = channel();
    (move |event| send.send(event).unwrap(), receive)
}

/// Hàm gọi lại dừng ở mỗi sự kiện tới khi test cho đi tiếp.
struct Gate {
    entered: Receiver<TrayEvent>,
    go: Sender<()>,
}

fn gate() -> (impl FnMut(TrayEvent) + Send + 'static, Gate) {
    let (enter, entered) = channel();
    let (go, wait) = channel();
    let on_event = move |event| {
        enter.send(event).unwrap();
        wait.recv_timeout(LIMIT).unwrap();
    };
    (on_event, Gate { entered, go })
}

fn invalid<T: std::fmt::Debug>(result: Result<T, TrayError>) -> bool {
    matches!(result, Err(TrayError::InvalidConfig(_)))
}

#[test]
fn a_bad_config_is_refused_before_the_thread_starts() {
    let bad_icon = |w, h| TrayConfig::new("org.example.App", icon(w, h));
    for config in [
        TrayConfig::new("", icon(16, 16)),
        TrayConfig::new("Trình xem", icon(16, 16)),
        bad_icon(15, 15),
        bad_icon(257, 257),
        bad_icon(32, 16),
        config().with_menu(TrayMenu::new().item("", "Open")),
        config().with_menu(TrayMenu::new().item("a", "A").check_item("a", "B", true)),
    ] {
        let world = Arc::new(World::default());
        let result = world.try_tray(config.clone(), |_| {});
        assert!(invalid(result.map(|_| ())), "{config:?}");
        assert_eq!(world.calls(), []);
        // Cùng lỗi ở hàm công khai, trên mọi nền tảng.
        assert!(invalid(Tray::new(config, |_| {}).map(|_| ())));
    }
}

#[test]
fn good_configs_are_accepted() {
    for edge in [16, 17, 256] {
        let world = Arc::new(World::default());
        let config = TrayConfig::new("org.example.App", icon(edge, edge));
        assert!(world.try_tray(config, |_| {}).is_ok(), "{edge}");
    }
}

#[test]
fn a_bad_update_is_refused_and_changes_nothing() {
    let world = Arc::new(World::default());
    let tray = world.tray(|_| {});
    assert!(invalid(tray.set_icon(icon(15, 15))));
    assert!(invalid(tray.set_menu(TrayMenu::new().item("", "x"))));
    tray.set_tooltip("next").unwrap();
    let calls = world.wait("cập nhật", |calls| calls.len() > 1);
    assert_eq!(calls[1], Call::Apply("next".into(), menu(), TOOLTIP));
}

#[test]
fn the_icon_appears_with_the_config_and_goes_away_on_drop() {
    let world = Arc::new(World::default());
    let tray = world.tray(|_| {});
    assert_eq!(world.calls(), [Call::Create("first".into(), menu())]);
    drop(tray);
    assert_eq!(world.calls()[1..], [Call::Remove]);
}

#[test]
fn a_failed_start_is_reported() {
    let world = Arc::new(World::default());
    *world.broken.lock().unwrap() = true;
    let result = world.try_tray(config(), |_| {}).map(|_| ());
    assert_eq!(result, Err(TrayError::Unavailable("broken".into())));

    let create = |_: &Desired, _: Sink| -> Result<Fake, TrayError> { panic!("cố ý") };
    let result = Tray::with_backend(config(), |_| {}, create).map(|_| ());
    assert!(
        matches!(result, Err(TrayError::Unavailable(_))),
        "{result:?}"
    );
}

#[test]
fn many_updates_apply_only_the_last_value() {
    let world = Arc::new(World::default());
    let (on_event, gate) = gate();
    let tray = world.tray(on_event);
    world.sink().event(ACTIVATED);
    gate.entered.recv_timeout(LIMIT).unwrap();
    for i in 1..=1000 {
        tray.set_tooltip(format!("{i}")).unwrap();
    }
    gate.go.send(()).unwrap();
    world.wait("cập nhật", |calls| calls.len() > 1);
    drop(tray);
    assert_eq!(
        world.calls()[1..],
        [Call::Apply("1000".into(), menu(), TOOLTIP), Call::Remove]
    );
}

#[test]
fn events_arrive_in_order_and_none_is_lost() {
    let world = Arc::new(World::default());
    let (on_event, events) = recorder();
    let _tray = world.tray(on_event);
    let sink = world.sink();
    let sent: Vec<_> = (0..100).map(|i| chosen(&i.to_string())).collect();
    for event in &sent {
        sink.event(event.clone());
    }
    let got: Vec<_> = sent
        .iter()
        .map(|_| events.recv_timeout(LIMIT).unwrap())
        .collect();
    assert_eq!(got, sent);
}

#[test]
fn an_open_menu_is_never_replaced() {
    let world = Arc::new(World::default());
    let (close, open) = channel();
    *world.menu.lock().unwrap() = Some(open);
    let tray = world.tray(|_| {});
    world.sink().request_menu();
    world.wait("menu mở", |calls| calls.contains(&Call::ShowMenu));
    let next = TrayMenu::new().item("other", "Other");
    tray.set_menu(next.clone()).unwrap();
    tray.set_tooltip("later").unwrap();
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(world.calls().last(), Some(&Call::ShowMenu));
    close.send(()).unwrap();
    let calls = world.wait("áp menu mới", |calls| calls.len() > 3);
    let both = Changes {
        tooltip: true,
        ..MENU
    };
    assert_eq!(
        calls[1..],
        [
            Call::ShowMenu,
            Call::MenuClosed,
            Call::Apply("later".into(), next, both)
        ]
    );
}

/// Vòng thông điệp được chạy giữa hai việc liền nhau: ứng dụng cập nhật liên tục cũng không chặn cú bấm và tin của Explorer.
#[test]
fn the_message_loop_runs_between_closing_the_menu_and_replacing_it() {
    let world = Arc::new(World::default());
    let desired = Desired {
        id: "a".into(),
        icon: icon(16, 16),
        tooltip: String::new(),
        menu: menu(),
    };
    let shared = Shared::new(desired.clone());
    let backend = world.create(&desired, shared.sink()).unwrap();
    let create = |desired: &Desired, sink: Sink| world.create(desired, sink);
    let mut on_event = |_| {};
    let mut run = pin!(drive(&shared, backend, &create, &mut on_event));
    let mut poll = || run.as_mut().poll(&mut Context::from_waker(Waker::noop()));

    let (close, open) = channel();
    *world.menu.lock().unwrap() = Some(open);
    shared.sink().request_menu();
    let updater = {
        let (world, shared) = (world.clone(), shared.clone());
        std::thread::spawn(move || {
            world.wait("menu mở", |calls| calls.contains(&Call::ShowMenu));
            shared.update(|_, changes| changes.menu = true).unwrap();
            close.send(()).unwrap();
        })
    };
    assert!(poll().is_pending());
    updater.join().unwrap();
    assert_eq!(world.calls().last(), Some(&Call::MenuClosed));
    assert!(poll().is_pending());
    assert_eq!(
        world.calls().last(),
        Some(&Call::Apply(String::new(), menu(), MENU))
    );
}

/// Trên Windows một lời đánh thức có thể không gửi được; lần sau phải thử lại, nên không được coi `Waker` là đã dùng xong.
#[test]
fn every_update_wakes_the_thread_until_it_runs() {
    struct Count(AtomicUsize);
    impl std::task::Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }
    let world = Arc::new(World::default());
    let desired = Desired {
        id: "a".into(),
        icon: icon(16, 16),
        tooltip: String::new(),
        menu: menu(),
    };
    let shared = Shared::new(desired.clone());
    let backend = world.create(&desired, shared.sink()).unwrap();
    let create = |desired: &Desired, sink: Sink| world.create(desired, sink);
    let mut on_event = |_| {};
    let mut run = pin!(drive(&shared, backend, &create, &mut on_event));
    let count = Arc::new(Count(AtomicUsize::new(0)));
    let waker = Waker::from(count.clone());
    assert!(
        run.as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending()
    );
    for sent in 1..=3 {
        shared.update(|_, changes| changes.tooltip = true).unwrap();
        assert_eq!(count.0.load(Ordering::SeqCst), sent);
    }
}

#[test]
fn the_menu_opens_with_the_latest_items() {
    let world = Arc::new(World::default());
    let (on_event, gate) = gate();
    let tray = world.tray(on_event);
    world.sink().event(ACTIVATED);
    gate.entered.recv_timeout(LIMIT).unwrap();
    world.sink().request_menu();
    let next = TrayMenu::new().item("other", "Other");
    tray.set_menu(next.clone()).unwrap();
    gate.go.send(()).unwrap();
    let calls = world.wait("menu mở", |calls| calls.contains(&Call::ShowMenu));
    assert_eq!(calls[1], Call::Apply("first".into(), next, MENU));
}

#[test]
fn an_empty_menu_does_not_open() {
    let world = Arc::new(World::default());
    let (on_event, events) = recorder();
    let tray = world
        .try_tray(config().with_menu(TrayMenu::new()), on_event)
        .unwrap();
    world.sink().request_menu();
    world.sink().event(ACTIVATED);
    events.recv_timeout(LIMIT).unwrap();
    drop(tray);
    assert_eq!(world.calls()[1..], [Call::Remove]);
}

/// Desktop có thể tự đảo dấu khi bấm; dấu là của ứng dụng.
#[test]
fn choosing_a_check_item_restores_the_mark_of_the_application() {
    let world = Arc::new(World::default());
    let (on_event, events) = recorder();
    let tray = world.tray(on_event);
    world.sink().event(chosen("mute"));
    assert_eq!(events.recv_timeout(LIMIT).unwrap(), chosen("mute"));
    let calls = world.wait("đặt lại dấu", |calls| calls.len() > 1);
    assert_eq!(calls[1], Call::Apply("first".into(), menu(), MENU));

    // Mục thường không có dấu: không dựng lại menu.
    world.sink().event(chosen("open"));
    events.recv_timeout(LIMIT).unwrap();
    drop(tray);
    assert_eq!(world.calls()[2..], [Call::Remove]);
}

#[test]
fn a_new_mark_set_while_handling_the_click_applies_once() {
    let world = Arc::new(World::default());
    let (on_event, gate) = gate();
    let tray = world.tray(on_event);
    world.sink().event(chosen("mute"));
    gate.entered.recv_timeout(LIMIT).unwrap();
    let next = TrayMenu::new().check_item("mute", "Mute", true);
    tray.set_menu(next.clone()).unwrap();
    gate.go.send(()).unwrap();
    world.wait("áp menu", |calls| calls.len() > 1);
    drop(tray);
    assert_eq!(
        world.calls()[1..],
        [Call::Apply("first".into(), next, MENU), Call::Remove]
    );
}

#[test]
fn a_refused_update_rebuilds_the_icon_once_from_the_latest_state() {
    let world = Arc::new(World::default());
    let tray = world.tray(|_| {});
    *world.refuse.lock().unwrap() = 1;
    tray.set_tooltip("second").unwrap();
    world.wait("dựng lại", |calls| calls.len() > 2);
    tray.set_tooltip("third").unwrap();
    let calls = world.wait("cập nhật", |calls| calls.len() > 3);
    assert_eq!(
        calls[1..],
        [
            Call::Remove,
            Call::Create("second".into(), menu()),
            Call::Apply("third".into(), menu(), TOOLTIP),
        ]
    );
}

#[test]
fn a_tray_that_cannot_be_rebuilt_is_closed() {
    let world = Arc::new(World::default());
    let (on_event, gate) = gate();
    let tray = world.tray(on_event);
    *world.refuse.lock().unwrap() = 1;
    *world.broken.lock().unwrap() = true;
    tray.set_tooltip("second").unwrap();
    let stopped = TrayEvent::Stopped {
        error: TrayError::Unavailable("broken".into()),
    };
    assert_eq!(gate.entered.recv_timeout(LIMIT).unwrap(), stopped);
    // Ứng dụng còn đang xử lý tin đó: icon đã gỡ, và khay đã đóng.
    assert_eq!(removals(&world.calls()), 1);
    assert_eq!(tray.set_tooltip("third"), Err(TrayError::Closed));
    world.sink().event(ACTIVATED);
    gate.go.send(()).unwrap();
    // Tin cuối cùng: hàm của ứng dụng bị thả, kênh đóng.
    assert!(gate.entered.recv_timeout(LIMIT).is_err());
    wait_closed(&tray);
}

#[test]
fn a_panic_while_handling_the_stop_stays_in_the_tray() {
    let world = Arc::new(World::default());
    let tray = world.tray(|_| panic!("cố ý"));
    *world.refuse.lock().unwrap() = 1;
    *world.broken.lock().unwrap() = true;
    tray.set_tooltip("second").unwrap();
    wait_closed(&tray);
    drop(tray);
    assert_eq!(removals(&world.calls()), 1);
}

#[test]
fn a_broken_connection_is_rebuilt_from_the_latest_state() {
    let world = Arc::new(World::default());
    let (on_event, events) = recorder();
    let tray = world.tray(on_event);
    tray.set_tooltip("second").unwrap();
    world.wait("cập nhật", |calls| calls.len() > 1);
    world.lose();
    world.wait("dựng lại", |calls| calls.len() > 3);
    tray.set_tooltip("third").unwrap();
    let calls = world.wait("cập nhật", |calls| calls.len() > 4);
    assert_eq!(
        calls[2..],
        [
            Call::Remove,
            Call::Create("second".into(), menu()),
            Call::Apply("third".into(), menu(), TOOLTIP),
        ]
    );
    drop(tray);
    assert!(events.recv_timeout(LIMIT).is_err(), "không có tin nào");
}

#[test]
fn a_broken_connection_that_cannot_be_rebuilt_stops_the_tray_once() {
    let world = Arc::new(World::default());
    let (on_event, gate) = gate();
    let tray = world.tray(on_event);
    // Sự kiện đã tới trước lúc hỏng thì ứng dụng vẫn nhận, và nhận trước.
    world.sink().event(ACTIVATED);
    assert_eq!(gate.entered.recv_timeout(LIMIT).unwrap(), ACTIVATED);
    world.sink().event(chosen("open"));
    *world.broken.lock().unwrap() = true;
    world.lose();
    gate.go.send(()).unwrap();
    assert_eq!(gate.entered.recv_timeout(LIMIT).unwrap(), chosen("open"));
    gate.go.send(()).unwrap();
    let stopped = TrayEvent::Stopped {
        error: TrayError::Unavailable("broken".into()),
    };
    assert_eq!(gate.entered.recv_timeout(LIMIT).unwrap(), stopped);
    assert_eq!(tray.set_tooltip("x"), Err(TrayError::Closed));
    gate.go.send(()).unwrap();
    assert!(gate.entered.recv_timeout(LIMIT).is_err());
    wait_closed(&tray);
}

fn creations(calls: &[Call]) -> usize {
    let created = |call: &&Call| matches!(call, Call::Create(..));
    calls.iter().filter(created).count()
}

#[test]
fn a_connection_lost_again_too_soon_stops_the_tray() {
    let world = Arc::new(World {
        loss_limit: Some(LIMIT * 60),
        ..World::default()
    });
    let (on_event, events) = recorder();
    let tray = world.tray(on_event);
    world.lose();
    world.wait("dựng lại", |calls| creations(calls) == 2);
    // Dựng lại vì một cập nhật bị từ chối không phải là mất kết nối: không tính.
    *world.refuse.lock().unwrap() = 1;
    tray.set_tooltip("second").unwrap();
    world.wait("dựng lại lần nữa", |calls| creations(calls) == 3);
    world.lose();
    let event = events.recv_timeout(LIMIT).unwrap();
    assert!(
        matches!(
            event,
            TrayEvent::Stopped {
                error: TrayError::Unavailable(_)
            }
        ),
        "{event:?}"
    );
    assert!(events.recv_timeout(LIMIT).is_err(), "tin cuối cùng");
    wait_closed(&tray);
    let calls = world.calls();
    assert_eq!((creations(&calls), removals(&calls)), (3, 3));
}

#[test]
fn a_connection_lost_again_much_later_is_rebuilt() {
    // Không có giới hạn (Windows), và giới hạn đã qua.
    for loss_limit in [None, Some(Duration::ZERO)] {
        let world = Arc::new(World {
            loss_limit,
            ..World::default()
        });
        let (on_event, events) = recorder();
        let tray = world.tray(on_event);
        for created in 2..=4 {
            world.lose();
            world.wait("dựng lại", |calls| creations(calls) == created);
        }
        drop(tray);
        assert!(events.recv_timeout(LIMIT).is_err(), "không có tin nào");
    }
}

/// Chờ luồng khay kết thúc hẳn.
fn wait_closed(tray: &Tray) {
    for _ in 0..LIMIT.as_millis() {
        if tray.set_tooltip("x") == Err(TrayError::Closed) {
            assert_eq!(tray.set_menu(menu()), Err(TrayError::Closed));
            assert_eq!(tray.set_icon(icon(16, 16)), Err(TrayError::Closed));
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("khay không đóng");
}

#[test]
fn the_callback_may_update_and_drop_the_tray() {
    let world = Arc::new(World::default());
    let slot: Arc<Mutex<Option<Tray>>> = Arc::default();
    let (done, finished) = channel();
    let tray = world.tray({
        let slot = slot.clone();
        move |_| {
            let tray = slot.lock().unwrap().take().unwrap();
            tray.set_tooltip("from the callback").unwrap();
            tray.set_menu(TrayMenu::new()).unwrap();
            tray.set_icon(icon(32, 32)).unwrap();
            drop(tray); // chờ chính mình thì hết 1 giây mới về
            done.send(()).unwrap();
        }
    });
    *slot.lock().unwrap() = Some(tray);
    world.sink().event(ACTIVATED);
    finished
        .recv_timeout(super::worker::CLOSE_LIMIT / 2)
        .expect("thả trong hàm gọi lại không được chờ");
    world.wait("gỡ", |calls| removals(calls) == 1);
}

#[test]
fn a_panicking_callback_closes_only_the_tray() {
    let world = Arc::new(World::default());
    let tray = world.tray(|_| panic!("cố ý"));
    world.sink().event(ACTIVATED);
    world.wait("gỡ", |calls| removals(calls) == 1);
    wait_closed(&tray);
    drop(tray);
    assert_eq!(removals(&world.calls()), 1);
}

#[test]
fn dropping_with_an_open_menu_returns_and_the_icon_goes_later() {
    let world = Arc::new(World::default());
    let (close, open) = channel();
    *world.menu.lock().unwrap() = Some(open);
    let (on_event, events) = recorder();
    let tray = world.tray(on_event);
    world.sink().request_menu();
    world.wait("menu mở", |calls| calls.contains(&Call::ShowMenu));
    world.sink().event(chosen("open"));
    drop(tray);
    assert_eq!(removals(&world.calls()), 0);
    close.send(()).unwrap();
    world.wait("gỡ", |calls| removals(calls) == 1);
    // Khay đã thả: lựa chọn còn trong hàng không tới ứng dụng nữa (kênh đóng, không có tin).
    assert!(events.recv_timeout(LIMIT).is_err());
}

#[test]
fn two_trays_keep_their_events_apart() {
    let worlds = [Arc::new(World::default()), Arc::new(World::default())];
    let (first, first_events) = recorder();
    let (second, second_events) = recorder();
    let one = worlds[0].tray(first);
    let two = worlds[1].tray(second);
    worlds[1].sink().event(chosen("two"));
    worlds[0].sink().event(chosen("one"));
    assert_eq!(first_events.recv_timeout(LIMIT).unwrap(), chosen("one"));
    assert_eq!(second_events.recv_timeout(LIMIT).unwrap(), chosen("two"));
    drop(one);
    two.set_tooltip("still here").unwrap();
    worlds[1].wait("cập nhật", |calls| calls.len() > 1);
    assert_eq!(removals(&worlds[1].calls()), 0);
}

#[test]
fn availability_is_reported_only_when_it_changes() {
    let world = Arc::new(World::default());
    let (on_event, events) = recorder();
    let _tray = world.tray(on_event);
    let sink = world.sink();
    for available in [true, false, false, true, true] {
        sink.available(available);
    }
    sink.event(ACTIVATED);
    let got: Vec<_> = (0..3)
        .map(|_| events.recv_timeout(LIMIT).unwrap())
        .collect();
    assert_eq!(
        got,
        [
            TrayEvent::AvailabilityChanged { available: false },
            TrayEvent::AvailabilityChanged { available: true },
            ACTIVATED
        ]
    );
}

/// Hàm của ứng dụng đứng yên trong lúc sự kiện tới dồn dập: hàng có trần, và tin cuối về khay của desktop vẫn tới.
#[test]
fn events_that_nobody_takes_do_not_pile_up() {
    let world = Arc::new(World::default());
    let (enter, entered) = channel();
    let (go, wait) = channel::<()>();
    let tray = world.tray(move |event| {
        enter.send(event).unwrap();
        let _ = wait.recv();
    });
    let sink = world.sink();
    sink.event(ACTIVATED);
    entered.recv_timeout(LIMIT).unwrap();
    for i in 0..5000 {
        sink.event(ACTIVATED);
        sink.available(i % 2 == 1);
    }
    sink.available(false);
    drop(go);
    let mut events = Vec::new();
    while let Ok(event) = entered.recv_timeout(Duration::from_millis(300)) {
        events.push(event);
    }
    assert!(events.len() <= 1100, "{}", events.len());
    let last = TrayEvent::AvailabilityChanged { available: false };
    assert_eq!(events.last(), Some(&last));
    drop(tray);
}

#[test]
fn nul_never_reaches_the_system() {
    let world = Arc::new(World::default());
    let tray = world
        .try_tray(config().with_tooltip("a\0b"), |_| {})
        .unwrap();
    tray.set_tooltip("c\0d").unwrap();
    let calls = world.wait("cập nhật", |calls| calls.len() > 1);
    assert_eq!(calls[0], Call::Create("ab".into(), menu()));
    assert_eq!(calls[1], Call::Apply("cd".into(), menu(), TOOLTIP));
}

/// Khay Windows không có Windows: luật và hẹn giờ thật, Explorer giả.
#[derive(Default)]
struct Taskbar {
    busy: AtomicBool,
    calls: Mutex<Vec<String>>,
}

impl Taskbar {
    fn call(&self, call: String) -> bool {
        self.calls.lock().unwrap().push(call);
        !self.busy.load(Ordering::SeqCst)
    }

    fn wait(&self, wanted: &[&str]) {
        let start = Instant::now();
        while *self.calls.lock().unwrap() != wanted {
            assert!(start.elapsed() < LIMIT, "{:?}", self.calls);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn tray(self: &Arc<Self>, on_event: impl FnMut(TrayEvent) + Send + 'static) -> Tray {
        self.tray_with(config(), on_event)
    }

    fn tray_with(
        self: &Arc<Self>,
        config: TrayConfig,
        on_event: impl FnMut(TrayEvent) + Send + 'static,
    ) -> Tray {
        let taskbar = self.clone();
        Tray::with_backend(config, on_event, move |desired, sink| {
            Ok(TaskbarIcon {
                presence: Presence::new(TaskbarShell(taskbar.clone()), &desired.tooltip),
                look: desired.tooltip.clone(),
                alarm: Alarm::default(),
                sink,
            })
        })
        .unwrap()
    }
}

struct TaskbarShell(Arc<Taskbar>);

impl Shell for TaskbarShell {
    type Look = String;

    fn add(&mut self, look: &String) -> bool {
        self.0.call(format!("add {look}"))
    }

    fn modify(&mut self, look: &String) -> bool {
        self.0.call(format!("modify {look}"))
    }

    fn delete(&mut self) {
        self.0.call("delete".into());
    }
}

struct TaskbarIcon {
    presence: Presence<TaskbarShell>,
    look: String,
    alarm: Alarm,
    sink: Sink,
}

impl Backend for TaskbarIcon {
    fn block_on(future: impl Future<Output = ()>) {
        pollster::block_on(future);
    }

    fn apply(&mut self, desired: &Desired, _: Changes) -> Result<(), Refused> {
        self.look.clone_from(&desired.tooltip);
        self.presence.update(&self.look);
        Ok(())
    }

    fn poll_broken(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        self.alarm
            .tend(&mut self.presence, &self.look, false, cx.waker());
        self.sink.icon(self.presence.is_visible());
        Poll::Pending
    }
}

#[test]
fn an_icon_that_was_refused_at_first_appears_by_itself() {
    let taskbar = Arc::new(Taskbar::default());
    taskbar.busy.store(true, Ordering::SeqCst);
    let (on_event, events) = recorder();
    let tray = taskbar.tray(on_event);
    taskbar.wait(&["add first"]);
    taskbar.busy.store(false, Ordering::SeqCst);
    taskbar.wait(&["add first", "delete", "add first"]);
    // Được rồi thì thôi thử, và ứng dụng không nhận sự kiện nào.
    std::thread::sleep(Duration::from_millis(1500));
    drop(tray);
    taskbar.wait(&["add first", "delete", "add first", "delete"]);
    assert!(events.recv_timeout(LIMIT).is_err());
}

#[test]
fn icon_events_say_when_explorer_takes_the_icon() {
    let taskbar = Arc::new(Taskbar::default());
    taskbar.busy.store(true, Ordering::SeqCst);
    let (on_event, events) = recorder();
    let tray = taskbar.tray_with(config().with_icon_events(true), on_event);
    let next = || events.recv_timeout(LIMIT).unwrap();
    assert_eq!(next(), TrayEvent::IconChanged { shown: false });
    taskbar.busy.store(false, Ordering::SeqCst);
    assert_eq!(next(), TrayEvent::IconChanged { shown: true });
    drop(tray);
    assert!(events.recv_timeout(LIMIT).is_err(), "chỉ báo khi đổi");
}

#[test]
fn icon_events_replace_the_availability_events() {
    let world = Arc::new(World::default());
    let (on_event, events) = recorder();
    let _tray = world
        .try_tray(config().with_icon_events(true), on_event)
        .unwrap();
    let sink = world.sink();
    for available in [true, true, false, false, true] {
        sink.available(available);
    }
    sink.event(ACTIVATED);
    let got: Vec<_> = (0..4)
        .map(|_| events.recv_timeout(LIMIT).unwrap())
        .collect();
    assert_eq!(
        got,
        [
            TrayEvent::IconChanged { shown: true },
            TrayEvent::IconChanged { shown: false },
            TrayEvent::IconChanged { shown: true },
            ACTIVATED
        ]
    );
}

/// Dựng lại xong chưa phải là desktop đã nhận icon: phần nối mới phải nói lại.
#[test]
fn a_lost_connection_takes_the_icon_away_until_the_desktop_answers() {
    let world = Arc::new(World::default());
    let (on_event, events) = recorder();
    let _tray = world
        .try_tray(config().with_icon_events(true), on_event)
        .unwrap();
    let next = || events.recv_timeout(LIMIT).unwrap();
    world.sink().icon(true);
    assert_eq!(next(), TrayEvent::IconChanged { shown: true });
    world.lose();
    assert_eq!(next(), TrayEvent::IconChanged { shown: false });
    world.sink().icon(true);
    assert_eq!(next(), TrayEvent::IconChanged { shown: true });
}

#[test]
fn a_config_can_be_checked_without_a_tray() {
    assert_eq!(config().validate(), Ok(()));
    let twice = TrayMenu::new().item("a", "A").item("a", "B");
    assert!(invalid(config().with_menu(twice).validate()));
    assert!(invalid(TrayConfig::new("", icon(16, 16)).validate()));
}

#[test]
fn a_tooltip_that_was_refused_arrives_by_itself() {
    let taskbar = Arc::new(Taskbar::default());
    let tray = taskbar.tray(|_| {});
    taskbar.busy.store(true, Ordering::SeqCst);
    tray.set_tooltip("second").unwrap();
    taskbar.wait(&["add first", "modify second", "add second"]);
    taskbar.busy.store(false, Ordering::SeqCst);
    taskbar.wait(&["add first", "modify second", "add second", "modify second"]);
}

#[test]
fn a_tray_that_waits_to_try_again_closes_at_once() {
    let taskbar = Arc::new(Taskbar::default());
    taskbar.busy.store(true, Ordering::SeqCst);
    let tray = taskbar.tray(|_| {});
    // Qua lần thử thứ hai: đang chờ 2 giây.
    taskbar.wait(&["add first", "delete", "add first"]);
    let start = Instant::now();
    drop(tray);
    assert!(start.elapsed() < CLOSE_LIMIT / 2);
    taskbar.wait(&["add first", "delete", "add first", "delete"]);
}

#[test]
fn a_tray_can_be_shared_between_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Tray>();
}
