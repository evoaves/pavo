//! The contract of `Ui`: every method is forwarded, and nothing else changes.

use std::cell::RefCell;
use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx};
use pavo_ui::components::Element;
use pavo_ui::engine::display_list::DisplayList;
use pavo_ui::engine::geometry::{Point, Size};
use pavo_ui::engine::input::{ButtonState, Key, Modifiers, NamedKey, ScrollDelta};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::WidgetId;
use pavo_ui::runtime::{EventFlow, KeyPress, Ui};
use pavo_ui::testing::{FiredTimer, dump_display_list};
use pavo_ui::themes::Theme;

use super::support::{
    CTRL, CTRL_ALT, CTRL_SHIFT, Driver, FakeWindow, Form, Msg, NONE, Stage, WINDOW, character,
    form, pointer, resized,
};
use crate::app::Application;
use crate::app::application::Runner;

/// A theme of an application, which is none of pavo-ui.
fn own_theme() -> Theme {
    let mut theme = Theme::dark();
    theme.spacing.md += 1.0;
    theme
}

/// Records which methods of `Ui` ran. Every method answers something that the default body does not.
#[derive(Default)]
struct Recorder {
    calls: RefCell<Vec<&'static str>>,
}

impl Recorder {
    fn call(&self, name: &'static str) {
        self.calls.borrow_mut().push(name);
    }
}

impl Ui for Recorder {
    type Msg = ();

    fn update(&mut self, (): ()) {
        self.call("update");
    }

    fn view(&self) -> Element<()> {
        self.call("view");
        Element::button("press", ())
    }

    fn theme(&self) -> Theme {
        self.call("theme");
        own_theme()
    }

    #[cfg(feature = "tray")]
    fn tray(&self) -> Option<pavo_ui::tray::TrayIcon<()>> {
        self.call("tray");
        None
    }

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        self.call("on_message");
        cx.exit();
    }

    fn on_key(&mut self, _: &KeyPress, _: &mut UiCx<'_>) -> EventFlow {
        self.call("on_key");
        EventFlow::Handled
    }

    fn on_platform_event(&mut self, _: &PlatformEvent, _: &mut UiCx<'_>) -> EventFlow {
        self.call("on_platform_event");
        EventFlow::Handled
    }
}

#[test]
fn every_method_of_ui_is_forwarded() {
    let mut stage = Stage::of(Application::new("Recorder", Recorder::default()));
    let mut calls_of = |event: PlatformEvent| {
        stage.deliver(event);
        let mut calls = stage.driver.ui.app().state.calls.take();
        // `the_icon_of_the_application_is_forwarded` looks at it.
        calls.retain(|call| *call != "tray");
        (
            calls,
            stage.window.host.take_redraw_request(),
            stage.window.host.exited(),
        )
    };

    let (calls, _, _) = calls_of(resized(WINDOW));
    assert_eq!(calls, ["on_platform_event"]);
    let (calls, _, _) = calls_of(PlatformEvent::RedrawRequested);
    assert_eq!(calls, ["theme", "view"]);

    // The answers come back too: a handled key asks for a frame, and a handled close keeps the window open.
    let key = Key::Character("x".to_owned());
    let (calls, redraw, _) = calls_of(PlatformEvent::key(
        key,
        ButtonState::Pressed,
        false,
        Modifiers::default(),
    ));
    assert_eq!(calls, ["on_key"]);
    assert!(redraw, "the answer of `on_key` was lost");
    let (calls, _, exited) = calls_of(PlatformEvent::CloseRequested);
    assert_eq!(calls, ["on_platform_event"]);
    assert!(!exited, "the answer of `on_platform_event` was lost");

    // `on_message` does not call `update` here, so `update` would only run if the shell called it itself.
    let mut calls = Vec::new();
    for event in pointer(Point::new(200.0, 150.0)) {
        calls.extend(calls_of(event).0);
    }
    assert_eq!(calls, ["on_message"]);
    assert!(stage.window.host.exited(), "`on_message` had no context");
    let theme = stage.driver.ui.app().theme();
    assert_eq!(theme, own_theme(), "the answer of `theme` was lost");
}

#[cfg(feature = "tray")]
#[test]
fn the_icon_of_the_application_is_forwarded() {
    let mut stage = Stage::of(Application::new("Recorder", Recorder::default()));
    stage.deliver(resized(WINDOW));
    let calls = stage.driver.ui.app().state.calls.take();
    assert_eq!(calls, ["on_platform_event", "tray"]);
}

#[test]
fn messages_reach_update_without_an_on_message() {
    let mut stage = Stage::of(form());
    stage.open().key(Key::Named(NamedKey::Tab)).type_text("Ada");
    assert_eq!(stage.state().name, "Ada");
}

/// Everything an application or its user can see after an event.
#[derive(Debug, PartialEq)]
struct Seen {
    state: Form,
    layout: pavo_ui::layouts::LayoutTree,
    painted: Option<DisplayList>,
    focused: Option<WidgetId>,
    reachable: Vec<WidgetId>,
    views: usize,
    host: String,
}

fn seen<A: Ui>(ui: &UiApp<A>, state: &Form, stage: &Stage<impl Driver>) -> Seen
where
    A::Msg: Clone + 'static,
{
    assert_eq!(ui.last_error(), None, "two rejected views are always equal");
    Seen {
        state: state.clone(),
        layout: ui.layout().clone(),
        painted: stage.painted.clone(),
        focused: ui.runtime().focused().cloned(),
        reachable: ui.interactive_ids(),
        views: ui.view_count(),
        // Cursor, input method area, timers, redraw mode, exit.
        host: format!("{:?}", stage.window.host),
    }
}

#[test]
fn a_plain_application_behaves_like_the_ui_alone() {
    behaves_like_the_ui_alone(form());
}

/// None of the chords is in the script.
#[test]
fn shortcuts_that_are_not_pressed_change_nothing() {
    let chords = ["Ctrl+S", "Ctrl+Shift+F", "Alt+N", "F5", "Shift+Tab"];
    behaves_like_the_ui_alone(
        chords
            .into_iter()
            .fold(form(), |form, chord| form.shortcut(chord, Msg::Save)),
    );
}

/// Sends the same events to `application` and to its state in pavo-ui alone, and compares them after each.
fn behaves_like_the_ui_alone(application: Application<Form>) {
    let mut bare = Stage::new(UiApp::new(Form::default()));
    let mut facade = Stage::of(application);
    bare.open();
    let save = WidgetId::root().keyed_child("save".into());
    let rect = bare.driver.layout().get(&save).expect("the button").rect;
    let on_save = Point::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );

    let key = |key: Key, state| PlatformEvent::key(key, state, false, NONE);
    let chord = |key: Key, modifiers, repeat| {
        PlatformEvent::key(key, ButtonState::Pressed, repeat, modifiers)
    };
    let tab = Key::Named(NamedKey::Tab);
    let backspace = Key::Named(NamedKey::Backspace);
    let mut script = vec![resized(WINDOW)];
    script.extend(pointer(on_save));
    script.extend([
        key(tab.clone(), ButtonState::Pressed),
        key(tab, ButtonState::Released),
        key(Key::Character("A".to_owned()), ButtonState::Pressed),
        PlatformEvent::TextInput("A".to_owned()),
        key(Key::Character("A".to_owned()), ButtonState::Released),
        PlatformEvent::TextInput("dax".to_owned()),
        key(backspace.clone(), ButtonState::Pressed),
        key(backspace, ButtonState::Released),
        // Keys with modifiers and keys that are held, all of them next to the chords of the test with shortcuts.
        chord(character("b"), CTRL, false),
        chord(character("b"), CTRL, true),
        chord(character("s"), CTRL_SHIFT, false),
        chord(character("s"), CTRL_ALT, false),
        chord(character("ж"), CTRL, false),
        chord(character("n"), NONE, false),
        chord(Key::Named(NamedKey::F6), NONE, false),
        chord(Key::Named(NamedKey::F5), CTRL, false),
        chord(Key::Unidentified, CTRL, false),
        PlatformEvent::ImeEnabled,
        PlatformEvent::ime_preedit("q".to_owned(), Some((1, 1))),
        PlatformEvent::ImeDisabled,
        PlatformEvent::FocusChanged(false),
        PlatformEvent::FocusChanged(true),
        PlatformEvent::ModifiersChanged(Modifiers::default()),
        PlatformEvent::scroll(ScrollDelta::Lines { x: 0.0, y: -1.0 }, on_save),
        PlatformEvent::Woken,
        PlatformEvent::PointerLeft,
        PlatformEvent::resized(Size::new(333.0, 222.0), 1.5),
    ]);

    let check = |what: &str, bare: &Stage<UiApp<Form>>, facade: &Stage<Runner<Form>>| {
        let old = seen(&bare.driver, bare.driver.app(), bare);
        let ui = &facade.driver.ui;
        let new = seen(ui, &ui.app().state, facade);
        let dump = |seen: &Seen| seen.painted.as_ref().map(dump_display_list);
        assert!(
            old == new,
            "after {what}\nbare: {old:#?}\n{:?}\nfacade: {new:#?}\n{:?}",
            dump(&old),
            dump(&new)
        );
    };
    // `bare` was opened to find the button; opening it again is the first step of the script, so open both.
    facade.open();
    check("opening", &bare, &facade);
    for event in script {
        bare.send(event.clone());
        facade.send(event.clone());
        check(&format!("{event:?}"), &bare, &facade);
    }

    // The caret of the focused field blinks on a timer.
    let mut ticks = 0;
    for _ in 0..4 {
        let due = |stage: &mut FakeWindow| stage.host.advance(Duration::from_millis(400));
        let (old, new) = (due(&mut bare.window), due(&mut facade.window));
        assert_eq!(old, new);
        for timer in old {
            let FiredTimer::Notify(id) = timer else {
                continue;
            };
            ticks += 1;
            bare.send(PlatformEvent::Timer(id));
            facade.send(PlatformEvent::Timer(id));
            check("a timer", &bare, &facade);
        }
    }
    assert!(ticks > 0, "no timer ran");

    // The script did something, so equal means more than untouched.
    assert_eq!(facade.state().name, "Ada");
    assert_eq!(facade.state().saved, 1);
    bare.driver.app_mut();
    for exited in [false, true] {
        assert_eq!(bare.window.host.exited(), exited);
        assert_eq!(facade.window.host.exited(), exited);
        bare.send(PlatformEvent::CloseRequested);
        facade.send(PlatformEvent::CloseRequested);
    }
}
