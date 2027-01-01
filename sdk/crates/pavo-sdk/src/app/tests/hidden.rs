//! The features `tray` and `single-instance` together: a later start while the window is hidden, and while the user quits.

use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::graphics::image::DecodedImage;
use pavo_ui::engine::platform::instance::{Claim, InstanceError, Launch, claim};
use pavo_ui::engine::platform::tray::TrayEvent;
use pavo_ui::engine::platform::{PlatformEvent, WindowCommand};
use pavo_ui::runtime::Ui;
use pavo_ui::tray::{TrayIcon, TrayMenu};

use super::support::Stage;
use crate::app::Application;
use crate::app::application::Runner;

#[derive(Clone)]
enum Msg {
    StartedAgain,
    Close,
    Quit,
}

/// Hides when the user closes it, and opens when the user starts it again.
struct Resident;

impl Ui for Resident {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::StartedAgain => cx.window_command(WindowCommand::Raise),
            Msg::Close => assert!(cx.hide_to_tray()),
            Msg::Quit => cx.exit(),
        }
    }

    fn tray(&self) -> Option<TrayIcon<Msg>> {
        let icon = DecodedImage::from_rgba8(32, 32, vec![255; 32 * 32 * 4]).unwrap();
        let menu = TrayMenu::new().item("quit", "Quit", Msg::Quit);
        Some(TrayIcon::new("org.example.Resident", icon).menu(menu))
    }

    fn view(&self) -> Element<Msg> {
        Element::label("resident")
    }
}

/// The first copy, with its window hidden in the tray, and its id.
fn hidden(test: &str) -> (Stage<Runner<Resident>>, String) {
    let id = format!("pavo.sdk.{test}.{}", std::process::id());
    let application = Application::new("Resident", Resident)
        .on_close(Msg::Close)
        .single_instance(id.clone(), |_| Msg::StartedAgain);
    let mut stage = Stage::of(application.claim().unwrap().expect("no other copy"));
    stage.open();
    assert!(
        stage
            .window
            .host
            .send_tray_event(TrayEvent::icon_changed(true))
    );
    stage
        .send(PlatformEvent::Woken)
        .send(PlatformEvent::CloseRequested);
    assert!(stage.window.host.window_hidden());
    (stage, id)
}

fn start_again(id: &str) -> JoinHandle<Result<Claim, InstanceError>> {
    let id = id.to_owned();
    thread::spawn(move || claim(&id, &Launch::new(["a.txt"], "")))
}

#[test]
fn a_later_start_opens_the_hidden_window() {
    let (mut stage, id) = hidden("open");
    let later = start_again(&id);
    let deadline = Instant::now() + Duration::from_secs(10);
    while stage.window.host.window_hidden() {
        assert!(Instant::now() < deadline, "the window stays hidden");
        stage.send(PlatformEvent::Woken);
        thread::sleep(Duration::from_millis(5));
    }
    assert!(matches!(later.join().unwrap(), Ok(Claim::Forwarded)));
    // The icon hides it again.
    stage.send(PlatformEvent::CloseRequested);
    assert!(stage.window.host.window_hidden());
}

/// One `Woken` stands for all wake-ups that came before it: here the choice in the menu, and the later start.
#[test]
fn a_start_that_waits_when_the_user_quits_is_not_lost() {
    let (mut stage, id) = hidden("quit");
    let later = start_again(&id);
    // It waits then. On a machine that is too slow for it the test proves less, and still passes.
    thread::sleep(Duration::from_millis(500));
    assert!(
        stage
            .window
            .host
            .send_tray_event(TrayEvent::menu_item("quit"))
    );
    stage.send(PlatformEvent::Woken);
    assert!(stage.window.host.exited());
    assert_eq!(stage.window.host.tray(), None, "the icon stays");
    drop(stage);
    let answer = later.join().unwrap();
    assert!(matches!(answer, Ok(Claim::First(_))), "{answer:?}");
}
