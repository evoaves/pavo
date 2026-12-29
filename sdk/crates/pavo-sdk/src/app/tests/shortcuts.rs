//! Shortcuts, start and close.

use std::cell::Cell;
use std::rc::Rc;

use pavo_ui::app::UiCx;
use pavo_ui::components::{Element, KeyCapture};
use pavo_ui::engine::display_list::DisplayList;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::input::{ButtonState, Key, NamedKey};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::WidgetId;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::shortcuts::ChordParseError;
use pavo_ui::widgets::canvas::{Canvas, CanvasEvent};

use super::support::{
    ALT, CTRL, CTRL_ALT, CTRL_SHIFT, Editor, Msg, NONE, Order, SHIFT, Stage, WINDOW, character,
    editor, form, resized,
};
use crate::app::application::Runner;
use crate::app::{Application, Error};

#[test]
fn a_shortcut_sends_its_message_for_its_chord_alone() {
    use Order::{Find, Save, Start};
    let mut stage = Stage::of(
        editor()
            .shortcut("Ctrl+S", Save)
            .shortcut("shift + CONTROL + f", Find)
            .shortcut("F2", Start),
    );
    stage.open();
    let logo = CTRL.with_logo(true);
    let f2 = Key::Named(NamedKey::F2);
    for (key, modifiers, expected) in [
        (character("s"), CTRL, vec![Save]),
        // Caps Lock.
        (character("S"), CTRL, vec![Save]),
        (character("F"), CTRL_SHIFT, vec![Find]),
        (character("f"), CTRL_SHIFT, vec![Find]),
        (f2.clone(), NONE, vec![Start]),
        (character("s"), NONE, vec![]),
        (character("S"), SHIFT, vec![]),
        (character("S"), CTRL_SHIFT, vec![]),
        (character("s"), CTRL_ALT, vec![]),
        (character("s"), logo, vec![]),
        (character("t"), CTRL, vec![]),
        (character("ß"), CTRL, vec![]),
        (character("f"), CTRL, vec![]),
        (f2, CTRL, vec![]),
        (Key::Named(NamedKey::F3), NONE, vec![]),
        (Key::Unidentified, CTRL, vec![]),
    ] {
        stage.chord(key.clone(), modifiers);
        assert_eq!(stage.received(), expected, "{key:?} with {modifiers:?}");
    }
}

/// The lower case of a letter outside ASCII, which pavo-ui defines.
#[test]
fn a_shortcut_with_a_letter_of_another_script_works() {
    let mut stage = Stage::of(editor().shortcut("Ctrl+Ж", Order::Save));
    stage.open();
    for text in ["ж", "Ж", "ш", "z"] {
        stage.chord(character(text), CTRL);
    }
    assert_eq!(stage.received(), [Order::Save, Order::Save]);
}

#[test]
fn a_shortcut_works_in_a_text_field_and_types_nothing() {
    let mut stage = Stage::editing(
        editor()
            .shortcut("Ctrl+S", Order::Save)
            .shortcut("Alt+N", Order::Find),
    );
    stage.type_text("Ada").received();
    stage.chord(character("s"), CTRL);
    // Alt with a letter has a text, which is dropped with the key.
    stage.chord_with_text("n", ALT);
    assert_eq!(stage.received(), [Order::Save, Order::Find]);
    assert_eq!(stage.state().text, "Ada");
    assert!(stage.painted().contains("Find"), "no frame after the key");

    stage.chord_with_text("n", NONE);
    assert_eq!(stage.state().text, "Adan", "the field lost the focus");
}

/// AltGr is how some layouts type `@` or `ą`. Only what the engine reports is checked here, not a real layout.
#[test]
fn a_character_typed_with_alt_gr_is_no_shortcut_unless_it_is_bound() {
    let mut stage = Stage::editing(
        editor()
            .shortcut("Ctrl+Q", Order::Quit)
            .shortcut("Ctrl+Alt+A", Order::Save),
    );
    stage
        .chord_with_text("@", CTRL_ALT)
        .chord_with_text("q", CTRL_ALT)
        .chord_with_text("ą", CTRL_ALT);
    assert_eq!(stage.state().text, "@qą");
    assert!(!stage.window.host.exited());
    stage.received();

    // The limit: the same modifiers with the letter itself are the chord.
    stage.chord_with_text("a", CTRL_ALT);
    assert_eq!(stage.received(), [Order::Save]);
    assert_eq!(stage.state().text, "@qą");
}

#[test]
fn a_held_shortcut_fires_once() {
    let mut stage = Stage::editing(editor().shortcut("Ctrl+S", Order::Save));
    let press = |repeat, modifiers| {
        PlatformEvent::key(character("s"), ButtonState::Pressed, repeat, modifiers)
    };
    let release = PlatformEvent::key(character("s"), ButtonState::Released, false, CTRL);
    for pressed in 1..3 {
        for repeat in [false, true, true, true] {
            stage.send(press(repeat, CTRL));
        }
        stage.send(release.clone());
        assert_eq!(stage.state().received, vec![Order::Save; pressed]);
    }

    // The letter was held before Ctrl, so the chord was never pressed.
    stage.received();
    stage.send(press(false, NONE)).send(press(true, CTRL));
    assert_eq!(stage.received(), []);
}

#[test]
fn the_application_sees_a_key_before_the_shortcuts() {
    let mut stage = Stage::of(editor().shortcut("Ctrl+S", Order::Save));
    stage.open();
    stage.state().own_key = Some(character("s"));
    stage.chord(character("s"), CTRL);
    assert_eq!(stage.received(), [], "`on_key` had handled the key");
    stage.state().own_key = None;
    stage.chord(character("s"), CTRL);
    assert_eq!(stage.received(), [Order::Save]);
}

#[test]
fn shortcuts_fire_while_a_modal_is_open_and_can_take_its_escape() {
    let escape = || Key::Named(NamedKey::Escape);
    let mut stage = Stage::of(editor().shortcut("Ctrl+S", Order::Save));
    stage.open().state().asking = true;
    stage.rebuild().chord(character("s"), CTRL).key(escape());
    assert_eq!(stage.received(), [Order::Save, Order::Stay]);

    let mut stage = Stage::of(editor().shortcut("Escape", Order::Find));
    stage.open().state().asking = true;
    stage.rebuild().key(escape());
    assert_eq!(stage.received(), [Order::Find]);
    assert!(stage.state().asking, "the modal got the key as well");
}

/// A canvas that keeps every key, like a terminal, and a button after it.
#[derive(Default)]
struct Terminal {
    /// The keys that were pressed in the canvas.
    keys: Vec<Key>,
}

impl Ui for Terminal {
    type Msg = Key;

    fn update(&mut self, key: Key) {
        self.keys.push(key);
    }

    fn view(&self) -> Element<Key> {
        let canvas = Canvas::new(|_| DisplayList::new())
            .focusable(true)
            .key_capture(KeyCapture::ALL)
            .on_event(|event| match event {
                CanvasEvent::Key {
                    key,
                    state: ButtonState::Pressed,
                    ..
                } => Some(key),
                _ => None,
            });
        Element::column(vec![
            Element::canvas(canvas).fill().with_key("terminal"),
            Element::button("After", Key::Unidentified).with_key("after"),
        ])
        .fill()
    }
}

#[test]
fn focus_escape_changes_the_chord_that_leaves_a_widget() {
    let terminal = || Application::new("Terminal", Terminal::default());
    let (f6, f7) = (Key::Named(NamedKey::F6), Key::Named(NamedKey::F7));
    for (application, kept, leaves) in [
        (terminal(), &f7, &f6),
        (terminal().focus_escape("Ctrl+Shift+F7"), &f6, &f7),
        // The last call wins.
        (
            terminal()
                .focus_escape("Ctrl+F1")
                .focus_escape("Ctrl+Shift+F7"),
            &f6,
            &f7,
        ),
    ] {
        let mut stage = Stage::of(application);
        stage.open().key(Key::Named(NamedKey::Tab));
        let focused =
            |stage: &Stage<Runner<Terminal>>| stage.driver.ui.runtime().focused().cloned();
        let id = |key: &str| Some(WidgetId::from_keys([key]));
        assert_eq!(focused(&stage), id("terminal"));

        stage.chord(kept.clone(), CTRL_SHIFT);
        assert_eq!(focused(&stage), id("terminal"), "{kept:?} left it");
        assert_eq!(stage.state().keys, std::slice::from_ref(kept));
        stage.chord(leaves.clone(), CTRL_SHIFT);
        assert_eq!(focused(&stage), id("after"), "{leaves:?} did not leave it");
        assert_eq!(stage.state().keys, std::slice::from_ref(kept));
    }
}

#[test]
fn a_shortcut_comes_before_the_focus_escape() {
    let sent = Key::Named(NamedKey::Enter);
    let application = Application::new("Terminal", Terminal::default())
        .focus_escape("Ctrl+Shift+F7")
        .shortcut("Ctrl+Shift+F7", sent.clone());
    let mut stage = Stage::of(application);
    stage.open().key(Key::Named(NamedKey::Tab));
    stage.chord(Key::Named(NamedKey::F7), CTRL_SHIFT);
    assert_eq!(stage.state().keys, [sent]);
    let focused = stage.driver.ui.runtime().focused();
    assert_eq!(focused, Some(&WidgetId::from_keys(["terminal"])));
}

#[test]
fn a_focus_escape_that_cannot_be_used_is_an_error_like_a_shortcut() {
    for chord in ["", "Ctrl+Savee", "N", "Shift+N"] {
        let expected = form().shortcut(chord, Msg::Save).into_parts().err();
        assert!(expected.is_some(), "{chord}");
        let error = form().focus_escape(chord).into_parts().err();
        assert_eq!(error, expected, "{chord}");
    }
    // The first mistake counts, whichever method made it.
    let plain = |chord: &str| {
        let chord = chord.to_owned();
        Err(Error::PlainShortcut { chord })
    };
    let ended = form().focus_escape("N").shortcut("O", Msg::Save).run();
    assert_eq!(ended, plain("N"));
    let ended = form().shortcut("O", Msg::Save).focus_escape("N").run();
    assert_eq!(ended, plain("O"));
}

#[test]
fn the_message_of_a_shortcut_can_use_the_context() {
    let mut stage = Stage::of(editor().shortcut("Ctrl+Q", Order::Quit));
    stage.open().chord(character("q"), CTRL);
    assert!(stage.window.host.exited());
}

#[test]
fn a_chord_that_cannot_be_read_is_an_error() {
    for (chord, what) in [
        ("", "it names no key"),
        ("Ctrl+", "it names no key"),
        ("Ctrl++S", "there is nothing between two `+`"),
        ("Ctrl+Control+S", "`Control` is there twice"),
        ("Ctrl+Savee", "`Savee` is not a key or a modifier"),
        ("Strg+S", "`Strg` is not a key or a modifier"),
    ] {
        let error = form().shortcut(chord, Msg::Save).into_parts().err();
        assert!(
            matches!(&error, Some(Error::Shortcut { chord: c, .. }) if c == chord),
            "{chord}: {error:?}"
        );
        assert_eq!(
            error.map(|error| error.to_string()),
            Some(format!("the shortcut `{chord}` cannot be used: {what}"))
        );
    }
}

#[test]
fn a_chord_that_is_bound_twice_is_an_error() {
    let error = form()
        .shortcut("Ctrl+S", Msg::Save)
        .shortcut("F2", Msg::Save)
        .shortcut("control + s", Msg::Save)
        .into_parts()
        .err();
    let chord = "control + s".to_owned();
    let reason = ChordParseError::Duplicate("Ctrl+S".to_owned());
    assert_eq!(error, Some(Error::Shortcut { chord, reason }));
    assert_eq!(
        error.map(|error| error.to_string()).as_deref(),
        Some("the shortcut `control + s` cannot be used: `Ctrl+S` is bound already")
    );
}

#[test]
fn a_shortcut_of_one_plain_character_is_an_error() {
    for chord in ["N", "n", "Shift+N", "1", "+", "Shift+?", "ж"] {
        let error = form().shortcut(chord, Msg::Save).into_parts().err();
        let plain = Error::PlainShortcut {
            chord: chord.to_owned(),
        };
        assert_eq!(error, Some(plain), "{chord}");
    }
    let chord = "N".to_owned();
    assert_eq!(
        Error::PlainShortcut { chord }.to_string(),
        "the shortcut `N` cannot be used: text fields need this key; add Ctrl, Alt or the logo key, or handle it in \
         `Ui::on_key`"
    );

    for chord in [
        "Ctrl+N", "Alt+N", "Logo+N", "F2", "Shift+F2", "Escape", "Space",
    ] {
        let error = form().shortcut(chord, Msg::Save).into_parts().err();
        assert_eq!(error, None, "{chord}");
    }
}

#[test]
fn run_returns_the_first_mistake_in_a_shortcut() {
    let chord = "N".to_owned();
    let ended = form()
        .shortcut("Ctrl+S", Msg::Save)
        .shortcut("N", Msg::Save)
        .shortcut("Ctrl+", Msg::Save)
        .shortcut("Ctrl+O", Msg::Save)
        .run();
    assert_eq!(ended, Err(Error::PlainShortcut { chord }));
}

#[test]
fn the_start_message_is_sent_once_and_before_the_first_view() {
    let mut stage = Stage::of(editor().on_start(Order::Start));
    stage.deliver(resized(WINDOW));
    let ui = &stage.driver.ui;
    assert_eq!(ui.app().state.received, [Order::Start]);
    assert_eq!(ui.view_count(), 0);

    stage.deliver(PlatformEvent::RedrawRequested);
    assert_eq!(stage.driver.ui.view_count(), 1);
    assert!(stage.painted().contains("Start"), "not in the first frame");

    for width in [500.0, 600.0, 400.0] {
        stage.send(resized(Size::new(width, 300.0)));
    }
    stage.send(PlatformEvent::Woken).rebuild();
    assert_eq!(stage.received(), [Order::Start]);
}

/// Nothing is there to get the focus before the first view; pavo-ui remembers the request until then.
#[test]
fn the_start_message_can_give_the_focus() {
    let mut stage = Stage::of(editor().on_start(Order::Start));
    stage.open().type_text("Ada");
    assert_eq!(stage.state().text, "Ada");
}

#[test]
fn the_start_message_is_sent_when_the_application_handles_the_event() {
    let own_events = Editor {
        own_events: true,
        ..Editor::default()
    };
    let mut stage = Stage::of(Application::new("Editor", own_events).on_start(Order::Start));
    stage.open();
    assert_eq!(stage.received(), [Order::Start]);
}

/// Records the sizes of the window and the messages, in one list.
struct Arrivals {
    /// What `on_platform_event` answers.
    answer: EventFlow,
    seen: Vec<&'static str>,
}

impl Ui for Arrivals {
    type Msg = &'static str;

    fn update(&mut self, msg: &'static str) {
        self.seen.push(msg);
    }

    fn view(&self) -> Element<&'static str> {
        Element::label("")
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, _: &mut UiCx<'_>) -> EventFlow {
        if matches!(event, PlatformEvent::Resized { .. }) {
            self.seen.push("size");
        }
        self.answer
    }
}

#[test]
fn the_application_sees_the_first_size_before_the_start_message() {
    for answer in [EventFlow::Continue, EventFlow::Handled] {
        let seen = Vec::new();
        let application = Application::new("Arrivals", Arrivals { answer, seen });
        let mut stage = Stage::of(application.on_start("start"));
        stage.deliver(resized(WINDOW));
        assert_eq!(stage.state().seen, ["size", "start"], "{answer:?}");
    }
}

#[test]
fn the_start_message_can_end_the_application() {
    let mut stage = Stage::of(editor().on_start(Order::Quit));
    stage.open();
    assert!(stage.window.host.exited());
    assert_eq!(stage.driver.ui.view_count(), 0);
}

#[test]
fn the_close_message_is_sent_instead_of_closing_the_window() {
    let mut stage = Stage::of(
        editor()
            .on_close(Order::Close)
            .shortcut("Ctrl+Q", Order::Quit),
    );
    stage.open().send(PlatformEvent::CloseRequested);
    assert!(!stage.window.host.exited());
    assert!(stage.painted().contains("Quit?"), "no frame after closing");
    assert_eq!(stage.state().received, [Order::Close]);

    // Again at each request, until the application exits.
    stage.send(PlatformEvent::CloseRequested);
    assert_eq!(stage.received(), [Order::Close, Order::Close]);
    assert!(!stage.window.host.exited());
    stage.chord(character("q"), CTRL);
    assert!(stage.window.host.exited());
}

#[test]
fn the_close_message_can_end_the_application() {
    let mut stage = Stage::of(editor().on_close(Order::Quit));
    stage.open().send(PlatformEvent::CloseRequested);
    assert_eq!(stage.received(), [Order::Quit]);
    assert!(stage.window.host.exited());
}

#[test]
fn a_close_request_that_the_application_handled_sends_no_message() {
    let mut stage = Stage::of(editor().on_close(Order::Close));
    stage.open().state().own_events = true;
    stage.send(PlatformEvent::CloseRequested);
    assert_eq!(stage.received(), []);
    assert!(!stage.window.host.exited());
}

/// A message that counts its copies.
struct Counted(Rc<Cell<usize>>);

impl Clone for Counted {
    fn clone(&self) -> Self {
        self.0.set(self.0.get() + 1);
        Self(Rc::clone(&self.0))
    }
}

/// Counts the messages that it received.
#[derive(Default)]
struct Receiver {
    received: usize,
}

impl Ui for Receiver {
    type Msg = Counted;

    fn update(&mut self, _: Counted) {
        self.received += 1;
    }

    fn view(&self) -> Element<Counted> {
        Element::label("")
    }
}

#[test]
fn a_message_is_copied_only_when_it_is_sent_and_can_come_again() {
    let copies = Rc::new(Cell::new(0));
    let msg = || Counted(Rc::clone(&copies));
    let mut stage = Stage::of(
        Application::new("Receiver", Receiver::default())
            .on_start(msg())
            .on_close(msg())
            .shortcut("Ctrl+S", msg()),
    );
    let mut counts = |event: PlatformEvent| {
        stage.send(event);
        (stage.state().received, copies.get())
    };
    let key = |text, state| PlatformEvent::key(character(text), state, false, CTRL);

    assert_eq!(counts(resized(WINDOW)), (1, 0), "the start message");
    for event in [
        resized(Size::new(500.0, 300.0)),
        PlatformEvent::Woken,
        key("x", ButtonState::Pressed),
        key("x", ButtonState::Released),
    ] {
        assert_eq!(counts(event.clone()), (1, 0), "{event:?}");
    }
    assert_eq!(counts(PlatformEvent::CloseRequested), (2, 1));
    assert_eq!(counts(PlatformEvent::CloseRequested), (3, 2));
    assert_eq!(counts(key("s", ButtonState::Pressed)), (4, 3));
}
