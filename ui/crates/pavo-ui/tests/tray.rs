//! Icon khay của app (`Ui::tray`): mô tả tới khay giả, sự kiện về app, và cửa sổ ẩn luôn có đường mở lại. Khay và cửa sổ thật chỉ
//! kiểm được bằng tay.

#![cfg(feature = "tray")]

use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx};
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::graphics::image::DecodedImage;
use pavo_ui::engine::platform::tray::TrayMenu as EngineMenu;
use pavo_ui::engine::platform::{PlatformEvent, WindowCommand};
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::{FakeHost, Harness, run_scripted_app};
use pavo_ui::tray::{TrayError, TrayIcon, TrayMenu, TrayStatus};

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Mute,
    Remove(&'static str),
    Clicked,
    Status(TrayStatus),
    HideThen(WindowCommand),
    Send(WindowCommand),
    Quit,
}

struct App {
    id: Option<&'static str>,
    color: u8,
    /// Cạnh của icon; 0 là ảnh sai luật (không vuông).
    side: u32,
    tooltip: String,
    muted: bool,
    items: Vec<&'static str>,
    own_click: bool,
    seen: Vec<Msg>,
    hides: Vec<bool>,
    status: Option<TrayStatus>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            id: Some("org.example.App"),
            color: 1,
            side: 32,
            tooltip: "one".into(),
            muted: false,
            items: vec!["a", "b"],
            own_click: false,
            seen: Vec::new(),
            hides: Vec::new(),
            status: None,
        }
    }
}

fn image(width: u32, height: u32, color: u8) -> DecodedImage {
    let pixels = [color; 4].repeat((width * height) as usize);
    DecodedImage::from_rgba8(width, height, pixels).unwrap()
}

impl Ui for App {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        self.seen.push(msg.clone());
        match msg {
            Msg::Mute => self.muted = !self.muted,
            Msg::Remove(key) => self.items.retain(|item| *item != key),
            Msg::Clicked | Msg::Status(_) => {}
            Msg::HideThen(command) => {
                self.hides.push(cx.hide_to_tray());
                cx.window_command(command);
            }
            Msg::Send(command) => cx.window_command(command),
            Msg::Quit => cx.exit(),
        }
        self.status = cx.tray_status().cloned();
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if *event == PlatformEvent::CloseRequested {
            let hidden = cx.hide_to_tray();
            self.hides.push(hidden);
            if hidden {
                return EventFlow::Handled;
            }
        }
        EventFlow::Continue
    }

    fn tray(&self) -> Option<TrayIcon<Msg>> {
        let mut menu = TrayMenu::new()
            .check_item("mute", "Mute", self.muted, Msg::Mute)
            .disabled_item("Items")
            .separator();
        for item in &self.items {
            menu = menu.item(*item, *item, Msg::Remove(item));
        }
        let icon = if self.side == 0 {
            image(32, 16, self.color)
        } else {
            image(self.side, self.side, self.color)
        };
        let icon = TrayIcon::new(self.id?, icon)
            .tooltip(self.tooltip.clone())
            .menu(menu)
            .on_status(Msg::Status);
        Some(if self.own_click {
            icon.on_activate(Msg::Clicked)
        } else {
            icon
        })
    }

    fn view(&self) -> Element<Msg> {
        Element::label("app")
    }
}

const SIZE: Size = Size::new(200.0, 100.0);

fn start(app: App) -> Harness<App> {
    Harness::new(app, SIZE)
}

fn shown(app: App) -> Harness<App> {
    let mut harness = start(app);
    harness.set_tray_shown(true);
    harness
}

fn hidden(app: App) -> Harness<App> {
    let mut harness = shown(app);
    harness.send(PlatformEvent::CloseRequested);
    assert!(harness.host().window_hidden(), "the close button hides");
    assert!(!harness.exited());
    harness
}

fn statuses(harness: &Harness<App>) -> Vec<TrayStatus> {
    let status = |msg: &Msg| match msg {
        Msg::Status(status) => Some(status.clone()),
        _ => None,
    };
    harness.app().seen.iter().filter_map(status).collect()
}

fn menu(muted: bool, items: &[&str]) -> EngineMenu {
    let menu = EngineMenu::new()
        .check_item("mute", "Mute", muted)
        .disabled_item("Items")
        .separator();
    items
        .iter()
        .fold(menu, |menu, item| menu.item(*item, *item))
}

#[test]
fn the_icon_is_described_by_the_application() {
    let harness = start(App::default());
    let icon = harness.host().tray().expect("an icon");
    assert_eq!(icon.id, "org.example.App");
    assert_eq!(icon.tooltip, "one");
    assert_eq!(icon.menu, menu(false, &["a", "b"]));
    assert_eq!(icon.icon, image(32, 32, 1));
    assert!(
        icon.icon_events,
        "pavo-ui has to know when the icon is gone"
    );
}

/// Bật một cờ không được bớt gì: không có `tray` thì `UiApp` là `Send` và `Sync`.
#[test]
fn the_feature_keeps_ui_app_send_and_sync() {
    fn check<T: Send + Sync>() {}
    check::<UiApp<App>>();
}

#[test]
fn an_application_without_an_icon_opens_none() {
    let harness = start(App {
        id: None,
        ..App::default()
    });
    assert!(harness.host().tray().is_none());
    assert_eq!(harness.host().trays_opened(), 0);
}

#[test]
fn the_icon_follows_the_state() {
    let mut harness = start(App::default());
    harness.choose_tray("mute");
    assert_eq!(harness.app().seen, [Msg::Mute]);
    assert_eq!(harness.host().tray().unwrap().menu, menu(true, &["a", "b"]));

    harness.app_mut().tooltip = "two".into();
    harness.app_mut().color = 9;
    harness.render();
    let icon = harness.host().tray().unwrap();
    assert_eq!(icon.tooltip, "two");
    assert_eq!(icon.icon, image(32, 32, 9));
    assert_eq!(harness.host().trays_opened(), 1, "the same icon, changed");
}

#[test]
fn the_menu_changes_while_the_window_is_hidden() {
    let mut harness = hidden(App::default());
    let frames = harness.redraw_count();
    harness.choose_tray("mute");
    assert_eq!(harness.host().tray().unwrap().menu, menu(true, &["a", "b"]));
    assert_eq!(
        harness.redraw_count(),
        frames,
        "a hidden window draws nothing"
    );
}

#[test]
fn a_click_on_an_item_that_is_gone_reaches_nothing() {
    let mut harness = start(App::default());
    harness.choose_tray("a");
    harness.choose_tray("a");
    harness.choose_tray("b");
    assert_eq!(harness.app().seen, [Msg::Remove("a"), Msg::Remove("b")]);
}

#[test]
fn a_click_on_the_icon_opens_the_window() {
    let mut harness = hidden(App::default());
    let frames = harness.redraw_count();
    harness.activate_tray();
    assert!(!harness.host().window_hidden());
    assert_eq!(
        harness.redraw_count(),
        frames + 1,
        "it draws what it missed"
    );
}

#[test]
fn on_activate_replaces_the_opening() {
    let mut harness = hidden(App {
        own_click: true,
        ..App::default()
    });
    harness.activate_tray();
    assert_eq!(harness.app().seen.last(), Some(&Msg::Clicked));
    assert!(harness.host().window_hidden());
    harness.post([Msg::Send(WindowCommand::Raise)]);
    assert!(!harness.host().window_hidden());
}

#[test]
fn a_window_hides_only_while_the_icon_is_shown() {
    let mut harness = start(App::default());
    harness.post([Msg::HideThen(WindowCommand::Minimize)]);
    assert_eq!(harness.app().status, Some(TrayStatus::Waiting));
    harness.set_tray_shown(false);
    harness.post([Msg::HideThen(WindowCommand::Minimize)]);
    assert_eq!(harness.app().status, Some(TrayStatus::Missing));
    assert!(!harness.host().window_hidden());
    harness.set_tray_shown(true);
    harness.post([Msg::HideThen(WindowCommand::Minimize)]);
    assert_eq!(harness.app().status, Some(TrayStatus::Shown));
    assert!(harness.host().window_hidden());
    assert_eq!(harness.app().hides, [false, false, true]);
}

#[test]
fn closing_without_a_tray_closes() {
    let mut harness = start(App::default());
    harness.send(PlatformEvent::CloseRequested);
    assert_eq!(harness.app().hides, [false]);
    assert!(harness.exited());
}

#[test]
fn a_window_that_cannot_hide_stays() {
    let mut host = FakeHost::new();
    host.set_can_hide_window(false);
    let mut app = UiApp::new(App::default());
    app.handle(PlatformEvent::resized(SIZE, 1.0), &mut host);
    assert!(
        host.send_tray_event(pavo_ui::engine::platform::tray::TrayEvent::icon_changed(
            true
        ))
    );
    app.handle(PlatformEvent::Woken, &mut host);
    app.handle(PlatformEvent::CloseRequested, &mut host);
    assert_eq!(app.app().hides, [false]);
    assert!(host.exited());
}

#[test]
fn the_window_opens_when_the_icon_goes_away() {
    let mut harness = hidden(App::default());
    harness.set_tray_shown(false);
    assert!(!harness.host().window_hidden());
    assert_eq!(statuses(&harness), [TrayStatus::Shown, TrayStatus::Missing]);
    harness.set_tray_shown(true);
    assert!(!harness.host().window_hidden(), "it stays open");
}

#[test]
fn the_window_opens_when_the_tray_stops() {
    let mut harness = hidden(App::default());
    let error = TrayError::Unavailable("lost".into());
    harness.stop_tray(error.clone());
    assert!(!harness.host().window_hidden());
    assert_eq!(
        statuses(&harness),
        [TrayStatus::Shown, TrayStatus::Failed(error.clone())]
    );
    assert_eq!(harness.ui_app().tray_error(), Some(&error));
    harness.post([Msg::Mute]);
    assert_eq!(harness.host().trays_opened(), 1, "no new attempt by itself");
}

#[test]
fn the_window_opens_when_the_application_drops_its_icon() {
    let mut harness = hidden(App::default());
    harness.app_mut().id = None;
    harness.send(PlatformEvent::Woken);
    assert!(harness.host().tray().is_none());
    assert!(!harness.host().window_hidden());
}

#[test]
fn another_id_is_another_icon() {
    let mut harness = hidden(App::default());
    harness.app_mut().id = Some("org.example.Other");
    harness.send(PlatformEvent::Woken);
    assert_eq!(harness.host().tray().unwrap().id, "org.example.Other");
    assert_eq!(harness.host().trays_opened(), 2);
    assert!(
        !harness.host().window_hidden(),
        "nobody knows yet whether the new icon shows"
    );
}

#[test]
fn a_failed_icon_is_tried_again_only_when_asked() {
    let mut host = FakeHost::new();
    host.refuse_tray(Some(TrayError::Unsupported));
    let mut app = UiApp::new(App::default());
    app.handle(PlatformEvent::resized(SIZE, 1.0), &mut host);
    let failed = Msg::Status(TrayStatus::Failed(TrayError::Unsupported));
    assert_eq!(app.app().seen, std::slice::from_ref(&failed));
    assert_eq!(app.tray_error(), Some(&TrayError::Unsupported));

    host.refuse_tray(None);
    app.handle(PlatformEvent::Woken, &mut host);
    assert_eq!(host.trays_opened(), 0, "the same description");
    app.app_mut().id = None;
    app.handle(PlatformEvent::Woken, &mut host);
    assert_eq!(app.tray_error(), None);
    app.app_mut().id = Some("org.example.App");
    app.handle(PlatformEvent::Woken, &mut host);
    assert_eq!(host.trays_opened(), 1);
    assert_eq!(app.app().seen, [failed], "waiting sends nothing");
}

#[test]
fn a_wrong_description_at_the_start_fails() {
    let harness = start(App {
        items: vec!["a", "a"],
        ..App::default()
    });
    assert!(matches!(
        statuses(&harness)[..],
        [TrayStatus::Failed(TrayError::InvalidConfig(_))]
    ));
}

#[test]
fn a_wrong_change_keeps_the_last_good_one() {
    let mut harness = hidden(App::default());
    harness.app_mut().items = vec!["b", "b"];
    harness.app_mut().side = 0;
    harness.send(PlatformEvent::Woken);
    let icon = harness.host().tray().unwrap();
    assert_eq!(icon.menu, menu(false, &["a", "b"]));
    assert_eq!(icon.icon, image(32, 32, 1));
    assert!(matches!(
        harness.ui_app().tray_error(),
        Some(TrayError::InvalidConfig(_))
    ));
    assert!(harness.host().window_hidden(), "the icon is still there");

    // Menu người dùng thấy vẫn là menu cũ, nên mục của nó vẫn chạy.
    harness.choose_tray("a");
    assert_eq!(harness.app().seen.last(), Some(&Msg::Remove("a")));

    harness.app_mut().items = vec!["b"];
    harness.app_mut().side = 32;
    harness.send(PlatformEvent::Woken);
    assert_eq!(harness.host().tray().unwrap().menu, menu(false, &["b"]));
    assert_eq!(harness.ui_app().tray_error(), None);
}

#[test]
fn hide_as_a_window_command_follows_the_same_rules() {
    let mut harness = start(App::default());
    harness.post([Msg::Send(WindowCommand::Hide)]);
    assert!(!harness.host().window_hidden());
    harness.set_tray_shown(true);
    harness.post([Msg::Send(WindowCommand::Hide)]);
    assert!(harness.host().window_hidden());
    harness.post([Msg::Send(WindowCommand::Raise)]);
    assert!(!harness.host().window_hidden());
}

#[test]
fn a_raise_after_hiding_wins() {
    let mut harness = shown(App::default());
    harness.post([Msg::HideThen(WindowCommand::Raise)]);
    assert!(!harness.host().window_hidden());
    harness.send(PlatformEvent::CloseRequested);
    assert!(harness.host().window_hidden(), "it can hide again");
}

#[test]
fn the_icon_leaves_with_the_application() {
    let mut harness = shown(App::default());
    harness.post([Msg::Quit]);
    assert!(harness.exited());
    assert!(harness.host().tray().is_none());
}

#[test]
fn moving_the_pointer_does_not_ask_for_the_icon() {
    use std::cell::Cell;

    struct Counting(Cell<usize>);
    impl Ui for Counting {
        type Msg = ();
        fn update(&mut self, (): ()) {}
        fn tray(&self) -> Option<TrayIcon<()>> {
            self.0.set(self.0.get() + 1);
            None
        }
        fn view(&self) -> Element<()> {
            Element::label("app")
        }
    }

    let mut harness = Harness::new(Counting(Cell::new(0)), SIZE);
    let asked = harness.app().0.get();
    assert!(asked > 0);
    for x in 0..10 {
        harness.hover(pavo_ui::engine::geometry::Point::new(x as f32, 5.0));
    }
    assert_eq!(harness.app().0.get(), asked);
}

/// Chạy headless không được để icon trên màn hình của người dùng.
#[test]
fn a_headless_run_has_no_tray() {
    let mut app = UiApp::new(App::default()).with_draw(false);
    run_scripted_app(&mut app, SIZE, Vec::new(), Duration::from_millis(50)).unwrap();
    assert_eq!(
        app.app().seen,
        [Msg::Status(TrayStatus::Failed(TrayError::Unsupported))]
    );
}
