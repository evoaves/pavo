//! Khay trên Linux (`platform/tray/linux.rs`) với một desktop giả trên D-Bus riêng (`dbus-run-session`), không chạm desktop của máy.
//!
//! Máy thiếu `dbus-run-session` thì test ĐỎ, không bỏ qua.
#![cfg(all(feature = "tray", target_os = "linux"))]

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::pin::Pin;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::platform::tray::{Tray, TrayConfig, TrayError, TrayEvent, TrayMenu};
use pollster::block_on;
use zbus::export::futures_core::Stream;
use zbus::proxy::SignalStream;
use zbus::{OwnedVariant, Variant};

mod common;

const LIMIT: Duration = Duration::from_secs(10);
const ITEM: (&str, &str) = ("/StatusNotifierItem", "org.kde.StatusNotifierItem");
const MENU: (&str, &str) = ("/MenuBar", "com.canonical.dbusmenu");

/// Chạy test `name` (bị `#[ignore]`) của chính tệp này trong một tiến trình con.
fn run_child(command: &mut Command, name: &str) {
    let output = command
        .args([name, "--exact", "--ignored", "--nocapture"])
        .output()
        .expect("không chạy được tiến trình con (thiếu dbus-run-session?)");
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && text.contains("1 passed"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Như [`run_child`], trong một bus riêng.
fn run_session(name: &str) {
    let own = std::env::current_exe().unwrap();
    let mut command = Command::new("dbus-run-session");
    run_child(command.arg("--").arg(own), name);
}

#[test]
fn the_tray_talks_to_a_desktop_over_dbus() {
    let _watchdog = common::watchdog!();
    run_session("desktop_session");
}

#[test]
fn a_watcher_without_a_host_does_not_show_the_icon() {
    let _watchdog = common::watchdog!();
    run_session("host_session");
}

#[test]
fn a_changed_menu_is_announced_and_old_clicks_are_dropped() {
    let _watchdog = common::watchdog!();
    run_session("menu_session");
}

#[test]
fn activation_tokens_belong_to_the_next_click() {
    let _watchdog = common::watchdog!();
    run_session("token_session");
}

/// Bus riêng mà test tắt được; `dbus-run-session` thì không.
#[test]
fn a_lost_bus_stops_the_tray_once() {
    let _watchdog = common::watchdog!();
    let mut bus = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("không chạy được dbus-daemon");
    let mut address = String::new();
    BufReader::new(bus.stdout.take().unwrap())
        .read_line(&mut address)
        .unwrap();
    let pid = bus.id().to_string();
    // Test đỏ thì vẫn phải tắt bus.
    let result = std::panic::catch_unwind(|| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .env("DBUS_SESSION_BUS_ADDRESS", address.trim())
            .env("PAVO_TEST_BUS_PID", &pid);
        run_child(&mut command, "lost_bus");
    });
    let _ = bus.kill();
    bus.wait().unwrap();
    if let Err(panic) = result {
        std::panic::resume_unwind(panic);
    }
}

#[test]
fn no_session_bus_is_an_error() {
    let _watchdog = common::watchdog!();
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/bus");
    run_child(&mut command, "without_a_bus");
}

#[test]
#[ignore = "chạy trong tiến trình con của no_session_bus_is_an_error"]
fn without_a_bus() {
    let result = Tray::new(config(), |_| {}).map(|_| ());
    assert!(
        matches!(result, Err(TrayError::Unavailable(_))),
        "{result:?}"
    );
}

/// Khay của desktop: ghi lại tên D-Bus của icon đăng ký, và có nơi hiển thị hay không.
struct Watcher {
    items: Arc<Mutex<Vec<String>>>,
    host: Arc<AtomicBool>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(&self, service: &str) {
        self.items.lock().unwrap().push(service.to_owned());
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        self.host.load(Ordering::SeqCst)
    }
}

struct Desktop {
    connection: zbus::Connection,
    items: Arc<Mutex<Vec<String>>>,
    host: Arc<AtomicBool>,
}

impl Desktop {
    fn start() -> Self {
        Self::with_host(true)
    }

    fn with_host(host: bool) -> Self {
        let items = Arc::<Mutex<Vec<String>>>::default();
        let host = Arc::new(AtomicBool::new(host));
        let watcher = Watcher {
            items: items.clone(),
            host: host.clone(),
        };
        let connection = block_on(
            zbus::connection::Builder::session()
                .serve_at("/StatusNotifierWatcher", watcher)
                .name("org.kde.StatusNotifierWatcher")
                .build(),
        )
        .unwrap();
        Self {
            connection,
            items,
            host,
        }
    }

    /// Nơi hiển thị xuất hiện hoặc biến mất; watcher vẫn còn.
    fn set_host(&self, host: bool) {
        self.host.store(host, Ordering::SeqCst);
        let signal = if host {
            "StatusNotifierHostRegistered"
        } else {
            "StatusNotifierHostUnregistered"
        };
        let watcher = "org.kde.StatusNotifierWatcher";
        block_on(self.connection.emit_signal(
            None::<&str>,
            "/StatusNotifierWatcher",
            watcher,
            signal,
            &(),
        ))
        .unwrap();
    }

    fn item(&self) -> String {
        wait("icon đăng ký", || {
            self.items.lock().unwrap().last().cloned()
        })
    }

    fn proxy(&self, (path, interface): (&'static str, &'static str)) -> zbus::Proxy<'static> {
        block_on(zbus::Proxy::new(
            &self.connection,
            self.item(),
            path,
            interface,
        ))
        .unwrap()
    }

    fn tooltip(&self) -> (String, String) {
        type ToolTip = (String, Vec<(i32, i32, Vec<u8>)>, String, String);
        let tip: ToolTip = block_on(self.proxy(ITEM).get_property("ToolTip")).unwrap();
        (tip.2, tip.3)
    }

    fn rows(&self) -> Vec<Row> {
        type Layout = (i32, HashMap<String, OwnedVariant>, Vec<OwnedVariant>);
        let query = (0i32, -1i32, Vec::<String>::new());
        let (_revision, root): (u32, Layout) =
            block_on(self.proxy(MENU).call("GetLayout", &query)).unwrap();
        let row = |value: OwnedVariant| {
            let (id, properties, _): Layout = value.try_into().unwrap();
            let text = |key: &str| {
                let value = properties.get(key)?.clone();
                String::try_from(value).ok()
            };
            let number = |key: &str| i32::try_from(properties.get(key)?.clone()).ok();
            let enabled = properties
                .get("enabled")
                .and_then(|value| bool::try_from(value.clone()).ok());
            Row {
                id,
                label: text("label").unwrap_or_default(),
                separator: text("type").as_deref() == Some("separator"),
                enabled: enabled.unwrap_or(true),
                checked: number("toggle-state") == Some(1),
            }
        };
        root.2.into_iter().map(row).collect()
    }

    fn give_token(&self, token: &str) {
        let call = self.proxy(ITEM);
        let _: () = block_on(call.call("ProvideXdgActivationToken", &(token,))).unwrap();
    }

    fn activate(&self) {
        let _: () = block_on(self.proxy(ITEM).call("Activate", &(0i32, 0i32))).unwrap();
    }

    fn number(&self, label: &str) -> i32 {
        let rows = self.rows();
        rows.iter().find(|row| row.label == label).unwrap().id
    }

    fn click(&self, label: &str) {
        self.click_number(self.number(label)).unwrap();
    }

    fn click_number(&self, number: i32) -> zbus::Result<()> {
        let event = (number, "clicked", Variant::from(0i32), 0u32);
        block_on(self.proxy(MENU).call("Event", &event))
    }

    /// Bấm nhiều mục trong một lời gọi; trả các số không có trong menu.
    fn click_group(&self, numbers: &[i32]) -> zbus::Result<Vec<i32>> {
        let clicked = |number: &i32| (*number, "clicked", Variant::from(0i32), 0u32);
        let events: Vec<_> = numbers.iter().map(clicked).collect();
        block_on(self.proxy(MENU).call("EventGroup", &(events,)))
    }

    fn signals(&self, name: &'static str) -> SignalStream<'static> {
        block_on(self.proxy(MENU).receive_signal(name)).unwrap()
    }

    fn stop(self) {
        block_on(self.connection.close()).unwrap();
    }
}

#[derive(Debug)]
struct Row {
    id: i32,
    label: String,
    separator: bool,
    enabled: bool,
    checked: bool,
}

fn wait<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    for _ in 0..LIMIT.as_millis() / 5 {
        if let Some(value) = ready() {
            return value;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("chờ mãi không thấy: {what}");
}

fn config() -> TrayConfig {
    let icon = DecodedImage::from_rgba8(16, 16, [1, 2, 3, 4].repeat(256)).unwrap();
    let menu = TrayMenu::new()
        .item("open", "Mở _tệp")
        .check_item("mute", "Tắt tiếng", true)
        .separator()
        .disabled_item("Đang chạy");
    TrayConfig::new("org.example.App", icon)
        .with_tooltip("<b>đậm</b>")
        .with_menu(menu)
}

fn next(events: &Receiver<TrayEvent>) -> TrayEvent {
    events.recv_timeout(LIMIT).expect("thiếu sự kiện")
}

fn expect_available(events: &Receiver<TrayEvent>, expected: bool) {
    let event = next(events);
    assert!(
        matches!(event, TrayEvent::AvailabilityChanged { available, .. } if available == expected),
        "chờ {expected}, có {event:?}"
    );
}

fn expect_choice(events: &Receiver<TrayEvent>, expected: &str) {
    let event = next(events);
    assert!(
        matches!(&event, TrayEvent::MenuItem { id, activation_token: None, .. } if id == expected),
        "chờ {expected}, có {event:?}"
    );
}

fn expect_activated(events: &Receiver<TrayEvent>, expected: Option<&str>) {
    let event = next(events);
    assert!(
        matches!(&event, TrayEvent::Activated { activation_token, .. } if activation_token.as_deref() == expected),
        "chờ {expected:?}, có {event:?}"
    );
}

fn next_signal(stream: &mut SignalStream<'static>) -> zbus::Message {
    let mut cx = Context::from_waker(Waker::noop());
    wait("tín hiệu", || {
        match Pin::new(&mut *stream).poll_next(&mut cx) {
            Poll::Ready(message) => Some(message.expect("hết tín hiệu")),
            Poll::Pending => None,
        }
    })
}

fn tray() -> (Tray, Receiver<TrayEvent>) {
    let (send, events) = channel();
    let tray = Tray::new(config(), move |event| send.send(event).unwrap()).unwrap();
    (tray, events)
}

#[test]
#[ignore = "chạy trong dbus-run-session của a_watcher_without_a_host_does_not_show_the_icon"]
fn host_session() {
    let desktop = Desktop::with_host(false);
    let (tray, events) = tray();
    desktop.item();
    expect_available(&events, false);
    desktop.set_host(true);
    expect_available(&events, true);
    desktop.set_host(false);
    expect_available(&events, false);

    // Watcher mới vẫn không có nơi hiển thị: không báo `true`.
    desktop.stop();
    let desktop = Desktop::with_host(false);
    desktop.item();
    desktop.activate();
    expect_activated(&events, None);
    desktop.set_host(true);
    expect_available(&events, true);
    drop(tray);

    // Đủ cả hai từ đầu: không có tin nào về khay.
    let (_tray, events) = self::tray();
    wait("icon thứ hai", || {
        (desktop.items.lock().unwrap().len() == 2).then_some(())
    });
    desktop.activate();
    expect_activated(&events, None);
}

#[test]
#[ignore = "chạy trong dbus-run-session của a_changed_menu_is_announced_and_old_clicks_are_dropped"]
fn menu_session() {
    type Updated = (
        Vec<(i32, HashMap<String, OwnedVariant>)>,
        Vec<(i32, Vec<String>)>,
    );
    let desktop = Desktop::start();
    let (tray, events) = tray();
    let mut properties = desktop.signals("ItemsPropertiesUpdated");
    let mut layout = desktop.signals("LayoutUpdated");

    // Desktop có thể đã tự đảo dấu khi bấm: engine gửi lại dấu của ứng dụng.
    let mute = desktop.number("Tắt tiếng");
    desktop.click("Tắt tiếng");
    expect_choice(&events, "mute");
    let (updated, removed): Updated = next_signal(&mut properties).body().deserialize().unwrap();
    let state = |(number, values): &(i32, HashMap<String, OwnedVariant>)| {
        let state = values.get("toggle-state")?.clone();
        Some((*number, i32::try_from(state).ok()?))
    };
    assert_eq!(
        updated.iter().filter_map(state).collect::<Vec<_>>(),
        [(mute, 1)]
    );
    assert!(removed.is_empty());

    // Cùng các mục, chỉ đổi chữ và dấu: giữ mã số.
    let old = desktop.rows();
    let renamed = TrayMenu::new()
        .item("open", "Mở lại")
        .check_item("mute", "Tắt tiếng", false)
        .separator()
        .disabled_item("Đã dừng");
    tray.set_menu(renamed).unwrap();
    next_signal(&mut properties);
    let rows = desktop.rows();
    let numbers = |rows: &[Row]| rows.iter().map(|row| row.id).collect::<Vec<_>>();
    assert_eq!(numbers(&rows), numbers(&old));
    assert_eq!((rows[0].label.as_str(), rows[1].checked), ("Mở lại", false));

    // Mục khác ở đúng chỗ cũ: mã số mới, và cú bấm vào menu cũ bị bỏ.
    let other = TrayMenu::new()
        .item("delete", "Xoá hết")
        .check_item("mute", "Tắt tiếng", false)
        .separator()
        .disabled_item("Đã dừng");
    tray.set_menu(other).unwrap();
    let (_revision, parent): (u32, i32) = next_signal(&mut layout).body().deserialize().unwrap();
    assert_eq!(parent, 0);
    let new = numbers(&desktop.rows());
    assert!(
        new.iter().all(|number| !numbers(&old).contains(number)),
        "{new:?}"
    );
    for row in &old {
        assert!(desktop.click_number(row.id).is_err(), "{row:?}");
    }
    // Mục mờ và đường kẻ có trong menu nhưng không chọn được.
    desktop.click_number(new[2]).unwrap();
    desktop.click_number(new[3]).unwrap();
    assert_eq!(
        desktop.click_group(&[old[0].id, new[0]]).unwrap(),
        [old[0].id]
    );
    assert!(desktop.click_group(&[old[0].id]).is_err());
    expect_choice(&events, "delete");

    // Các lời gọi còn lại mà desktop dùng để đọc menu.
    let menu = desktop.proxy(MENU);
    let label: OwnedVariant = block_on(menu.call("GetProperty", &(new[0], "label"))).unwrap();
    assert_eq!(String::try_from(label).unwrap(), "Xoá hết");
    let group: Vec<(i32, HashMap<String, OwnedVariant>)> =
        block_on(menu.call("GetGroupProperties", &(vec![new[1]], vec!["label"]))).unwrap();
    assert_eq!(group.len(), 1);
    assert_eq!((group[0].0, group[0].1.len()), (new[1], 1));
    let show: bool = block_on(menu.call("AboutToShow", &(0i32,))).unwrap();
    assert!(!show);
    let shown: (Vec<i32>, Vec<i32>) =
        block_on(menu.call("AboutToShowGroup", &(vec![0, old[0].id],))).unwrap();
    assert_eq!(shown, (vec![], vec![old[0].id]));
    assert!(events.try_recv().is_err());
}

#[test]
#[ignore = "chạy trong dbus-run-session của activation_tokens_belong_to_the_next_click"]
fn token_session() {
    let desktop = Desktop::start();
    let (_tray, events) = tray();
    let choice = |expected_id: &str, expected: Option<&str>| {
        let event = next(&events);
        assert!(
            matches!(&event, TrayEvent::MenuItem { id, activation_token, .. }
                if id == expected_id && activation_token.as_deref() == expected),
            "chờ {expected_id} {expected:?}, có {event:?}"
        );
    };
    let (open, mute) = (desktop.number("Mở __tệp"), desktop.number("Tắt tiếng"));

    desktop.give_token("menu");
    desktop.click_number(open).unwrap();
    choice("open", Some("menu"));
    for token in ["a", "b"] {
        desktop.give_token(token);
    }
    desktop.click_group(&[open, mute]).unwrap();
    choice("open", Some("a"));
    choice("mute", Some("b"));

    // Token của cú bấm không tới được thì không rơi sang cú bấm sau.
    desktop.give_token("mồ côi");
    assert!(desktop.click_number(9999).is_err());
    desktop.activate();
    expect_activated(&events, None);
    desktop.give_token("quá cũ");
    std::thread::sleep(Duration::from_millis(1100));
    desktop.activate();
    expect_activated(&events, None);
}

#[test]
#[ignore = "chạy trong bus riêng của a_lost_bus_stops_the_tray_once"]
fn lost_bus() {
    let (tray, events) = tray();
    expect_available(&events, false);
    let bus = std::env::var("PAVO_TEST_BUS_PID").unwrap();
    let kill = Command::new("sh")
        .args(["-c", "kill \"$0\"", &bus])
        .status();
    assert!(kill.unwrap().success());
    let lost = std::time::Instant::now();
    let event = next(&events);
    println!("Stopped sau {:?}", lost.elapsed());
    assert!(
        matches!(
            &event,
            TrayEvent::Stopped {
                error: TrayError::Unavailable(_),
                ..
            }
        ),
        "{event:?}"
    );
    assert_eq!(tray.set_tooltip("x"), Err(TrayError::Closed));
    // Tin cuối cùng: hàm của ứng dụng bị thả, kênh đóng.
    assert_eq!(
        events.recv_timeout(LIMIT),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
#[ignore = "chạy trong dbus-run-session của the_tray_talks_to_a_desktop_over_dbus"]
fn desktop_session() {
    let (send, events) = channel();
    let tray = Tray::new(config(), move |event| send.send(event).unwrap()).unwrap();

    // Desktop chưa có khay: không phải lỗi, và icon hiện khi khay tới.
    expect_available(&events, false);
    let desktop = Desktop::start();
    expect_available(&events, true);

    let item = desktop.proxy(ITEM);
    let id: String = block_on(item.get_property("Id")).unwrap();
    assert_eq!(id, "org.example.App");
    let icons: Vec<(i32, i32, Vec<u8>)> = block_on(item.get_property("IconPixmap")).unwrap();
    assert_eq!(icons, [(16, 16, [4, 1, 2, 3].repeat(256))]);
    // Chữ thuần: không nằm ở phần mô tả, nơi desktop đọc thẻ HTML.
    assert_eq!(desktop.tooltip(), ("<b>đậm</b>".into(), String::new()));

    let rows = desktop.rows();
    assert_eq!(rows.len(), 4, "{rows:?}");
    assert_eq!(rows[0].label, "Mở __tệp");
    assert!(rows[0].enabled && !rows[0].checked);
    assert_eq!(rows[1].label, "Tắt tiếng");
    assert!(rows[1].checked);
    assert!(rows[2].separator);
    assert_eq!(rows[3].label, "Đang chạy");
    assert!(!rows[3].enabled);

    desktop.activate();
    let event = next(&events);
    assert!(
        matches!(
            event,
            TrayEvent::Activated {
                activation_token: None,
                ..
            }
        ),
        "{event:?}"
    );
    desktop.give_token("token-1");
    desktop.activate();
    let event = next(&events);
    assert!(
        matches!(&event, TrayEvent::Activated { activation_token: Some(token), .. } if token == "token-1"),
        "{event:?}"
    );
    desktop.click("Mở __tệp");
    expect_choice(&events, "open");
    desktop.click("Tắt tiếng");
    expect_choice(&events, "mute");
    assert!(desktop.rows()[1].checked, "dấu là của ứng dụng");

    tray.set_tooltip("mới").unwrap();
    wait("tooltip mới", || {
        (desktop.tooltip().0 == "mới").then_some(())
    });
    tray.set_menu(TrayMenu::new().item("quit", "Thoát"))
        .unwrap();
    wait("menu mới", || (desktop.rows().len() == 1).then_some(()));
    desktop.click("Thoát");
    expect_choice(&events, "quit");

    // Khay khởi động lại: icon tự đăng ký lại, với trạng thái mới nhất.
    desktop.stop();
    expect_available(&events, false);
    tray.set_tooltip("đổi lúc vắng").unwrap();
    let desktop = Desktop::start();
    expect_available(&events, true);
    wait("tooltip sau khi trở lại", || {
        (desktop.tooltip().0 == "đổi lúc vắng").then_some(())
    });

    let item = desktop.proxy(ITEM);
    drop(tray);
    let gone: zbus::Result<String> = block_on(item.get_property("Id"));
    assert!(gone.is_err(), "icon còn trên D-Bus sau khi thả: {gone:?}");
    assert!(events.try_recv().is_err());
}
