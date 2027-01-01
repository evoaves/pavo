//! The icon in the system tray: what `Application` adds to it, and the example.

use std::time::Duration;

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::graphics::image::DecodedImage;
use pavo_ui::engine::platform::tray::{TrayEvent, TrayMenu as EngineMenu};
use pavo_ui::engine::platform::{PlatformEvent, WindowCommand};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::FiredTimer;
use pavo_ui::tray::{TrayError, TrayIcon, TrayMenu};

use super::support::{Driver, Stage, reporting, texts};
use super::tray_example;
use crate::app::application::Runner;
use crate::app::{Application, Error};

/// An application whose close request hides the window.
struct Hiding {
    id: &'static str,
}

impl Ui for Hiding {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        if !cx.hide_to_tray() {
            cx.exit();
        }
    }

    fn tray(&self) -> Option<TrayIcon<()>> {
        let icon = DecodedImage::from_rgba8(32, 32, vec![255; 32 * 32 * 4]).unwrap();
        let menu = TrayMenu::new().item("close", "Close", ());
        Some(TrayIcon::new(self.id, icon).menu(menu))
    }

    fn view(&self) -> Element<()> {
        Element::label("hiding")
    }
}

fn hiding() -> Application<Hiding> {
    let id = "org.example.Hiding";
    Application::new("Hiding", Hiding { id }).on_close(())
}

impl<D: Driver> Stage<D> {
    /// Sends an event of the tray, and the `Woken` that the engine sends for it.
    fn tray(&mut self, event: TrayEvent) -> &mut Self {
        assert!(self.window.host.send_tray_event(event), "no icon");
        self.send(PlatformEvent::Woken)
    }
}

#[test]
fn on_close_can_hide_the_window() {
    let mut stage = Stage::of(hiding());
    stage.open().tray(TrayEvent::icon_changed(true));
    stage.send(PlatformEvent::CloseRequested);
    assert!(!stage.window.host.exited());
    assert_eq!(stage.window.host.commands, [WindowCommand::Hide]);
    stage.tray(TrayEvent::activated());
    assert_eq!(
        stage.window.host.commands,
        [WindowCommand::Hide, WindowCommand::Raise]
    );
}

#[test]
fn on_close_without_an_icon_can_close_the_window() {
    let mut stage = Stage::of(hiding());
    stage.open().tray(TrayEvent::icon_changed(false));
    stage.send(PlatformEvent::CloseRequested);
    assert!(stage.window.host.exited());
    assert_eq!(stage.window.host.commands, []);
}

#[test]
fn a_failed_icon_is_reported_once() {
    let (mut stage, reports) = reporting(hiding());
    stage.window.host.refuse_tray(Some(TrayError::Unsupported));
    stage.open().send(PlatformEvent::Woken);
    assert_eq!(*reports.borrow(), [Error::Tray(TrayError::Unsupported)]);
    assert_eq!(
        texts(&reports),
        ["the tray icon failed: the system tray is not supported on this system"]
    );
}

#[test]
fn an_icon_that_stops_is_reported_and_a_missing_tray_is_not() {
    let (mut stage, reports) = reporting(hiding());
    stage.open().tray(TrayEvent::icon_changed(false));
    assert_eq!(*reports.borrow(), []);
    let lost = TrayError::Unavailable("lost".to_owned());
    stage.tray(TrayEvent::stopped(lost.clone()));
    assert_eq!(*reports.borrow(), [Error::Tray(lost.clone())]);

    // Another icon that fails in the same way is a new failure.
    stage.state().id = "org.example.Other";
    stage.send(PlatformEvent::Woken);
    stage.tray(TrayEvent::stopped(lost.clone()));
    assert_eq!(
        *reports.borrow(),
        [Error::Tray(lost.clone()), Error::Tray(lost)]
    );
}

fn menu(time: &str, paused: bool) -> EngineMenu {
    EngineMenu::new()
        .disabled_item(time)
        .separator()
        .item("open", "Open")
        .check_item("pause", "Paused", paused)
        .item("quit", "Quit")
}

fn second(stage: &mut Stage<Runner<tray_example::Clock>>) {
    let fired = stage.window.host.advance(Duration::from_secs(1));
    let timers: Vec<_> = fired
        .into_iter()
        .filter_map(|timer| match timer {
            FiredTimer::Notify(id) => Some(PlatformEvent::Timer(id)),
            _ => None,
        })
        .collect();
    assert_eq!(timers.len(), 1, "one timer");
    for timer in timers {
        stage.send(timer);
    }
}

#[test]
fn the_tray_example_goes_on_while_its_window_is_hidden() {
    let mut stage = Stage::of(tray_example::application().unwrap());
    stage.open();
    let closing = |stage: &mut Stage<Runner<tray_example::Clock>>| stage.state().hint;
    assert!(closing(&mut stage).contains("ends"));
    stage.tray(TrayEvent::icon_changed(true));
    assert!(closing(&mut stage).contains("keeps"));

    stage.send(PlatformEvent::CloseRequested);
    assert!(stage.window.host.window_hidden());
    second(&mut stage);
    let icon = stage.window.host.tray().unwrap();
    assert_eq!(icon.tooltip, "Timer: 0:01");
    assert_eq!(icon.menu, menu("0:01", false));

    stage.tray(TrayEvent::menu_item("pause"));
    second(&mut stage);
    assert_eq!(stage.window.host.tray().unwrap().menu, menu("0:01", true));

    stage.tray(TrayEvent::menu_item("open"));
    assert!(!stage.window.host.window_hidden());
    stage.tray(TrayEvent::menu_item("quit"));
    assert!(stage.window.host.exited());
}

#[test]
fn the_tray_example_closes_where_it_cannot_hide() {
    let mut stage = Stage::of(tray_example::application().unwrap());
    stage.window.host.set_can_hide_window(false);
    stage.open().tray(TrayEvent::icon_changed(true));
    stage.send(PlatformEvent::CloseRequested);
    assert!(stage.window.host.exited());
}
