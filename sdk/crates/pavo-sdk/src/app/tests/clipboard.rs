//! The clipboard.
//!
//! pavo-ui has the rules of the clipboard and tests them. These tests check that the facade passes the keys and the
//! answers on, and gives pavo-ui the clipboard of the window.

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::clipboard::{ClipboardError, MAX_CLIPBOARD_TEXT_BYTES};
use pavo_ui::engine::input::{Key, NamedKey};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::FakeClipboardWrite;

use super::form_example;
use super::support::{CTRL, CTRL_SHIFT, Stage, character};
use crate::app::Application;
use crate::app::application::Runner;

/// The form example, with the focus in its name field.
fn form_example_in_the_name_field() -> Stage<Runner<form_example::Form>> {
    let mut stage = Stage::of(form_example::application());
    stage.open().key(Key::Named(NamedKey::Tab));
    stage
}

#[test]
fn the_form_example_copies_cuts_and_pastes_through_the_facade() {
    let mut stage = form_example_in_the_name_field();
    stage.type_text("Ada");
    stage
        .chord(character("a"), CTRL)
        .chord(character("c"), CTRL);
    assert_eq!(stage.window.host.clipboard(), Some("Ada"), "not copied");
    assert_eq!(stage.state().name, "Ada", "the copy changed the field");

    // The notes are a `TextArea`.
    stage.key(Key::Named(NamedKey::Tab));
    stage
        .chord(character("v"), CTRL)
        .chord(character("v"), CTRL);
    assert_eq!(stage.state().notes, "AdaAda", "not pasted");

    stage
        .chord(character("a"), CTRL)
        .chord(character("x"), CTRL);
    assert_eq!(stage.state().notes, "", "the cut deleted nothing");
    assert_eq!(stage.window.host.clipboard(), Some("AdaAda"), "not cut");
    assert_eq!(
        stage.window.titles.last().map(String::as_str),
        Some("Ada *")
    );
}

/// pavo-ui deletes the text of a cut only when it reads back what it wrote, in the same event. The runner has to give
/// it the answer for that.
#[test]
fn a_cut_in_the_form_example_deletes_only_what_the_clipboard_took() {
    let mut stage = form_example_in_the_name_field();
    stage.type_text("Ada").chord(character("a"), CTRL);
    stage.window.host.put_clipboard("Grace");
    // The system drops the write and says nothing.
    stage
        .window
        .host
        .set_clipboard_write(FakeClipboardWrite::Ignore);
    stage.chord(character("x"), CTRL);
    assert_eq!(
        stage.state().name,
        "Ada",
        "deleted what the clipboard does not have"
    );
    assert_eq!(stage.window.host.clipboard(), Some("Grace"));

    stage
        .window
        .host
        .set_clipboard_write(FakeClipboardWrite::Store);
    stage.window.host.set_clipboard_available(false);
    stage.chord(character("x"), CTRL);
    assert_eq!(stage.state().name, "Ada", "deleted without a clipboard");

    stage.window.host.set_clipboard_available(true);
    stage.chord(character("x"), CTRL);
    assert_eq!(stage.state().name, "", "the cut deleted nothing");
    assert_eq!(stage.window.host.clipboard(), Some("Ada"));
}

/// Pasted text takes the way of typed text, through the filter of each field.
#[test]
fn text_pasted_into_the_form_example_is_what_typing_it_gives() {
    let text = "Ada\tLovelace\r\nByron";
    let enter = |stage: &mut Stage<Runner<form_example::Form>>, paste: bool| {
        if paste {
            stage.window.host.put_clipboard(text);
            stage.chord(character("v"), CTRL);
        } else {
            stage.type_text(text);
        }
    };
    let fill = |paste: bool| {
        let mut stage = form_example_in_the_name_field();
        enter(&mut stage, paste);
        stage.key(Key::Named(NamedKey::Tab));
        enter(&mut stage, paste);
        (stage.state().name.clone(), stage.state().notes.clone())
    };
    let (name, notes) = fill(true);
    assert_eq!((name.clone(), notes.clone()), fill(false));
    assert!(
        !name.contains('\n') && notes.contains('\n'),
        "{name:?}, {notes:?}"
    );
}

#[test]
fn text_over_the_limit_of_the_clipboard_is_not_pasted_into_the_form_example() {
    let mut stage = form_example_in_the_name_field();
    stage
        .window
        .host
        .put_clipboard("x".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1));
    stage.chord(character("v"), CTRL);
    assert_eq!(stage.state().name, "", "pasted");
    assert!(!stage.state().unsaved);
}

/// The application's shortcuts come before the field with the focus, also for a key of the clipboard.
#[test]
fn a_shortcut_on_a_key_of_the_clipboard_takes_it_from_the_text_fields() {
    let application = form_example::application().shortcut("Ctrl+V", form_example::Msg::Save);
    let mut stage = Stage::of(application);
    stage.open().key(Key::Named(NamedKey::Tab)).type_text("Ada");
    stage.window.host.put_clipboard("Grace");
    stage.chord(character("v"), CTRL);
    assert!(!stage.state().unsaved, "the shortcut did not save");
    assert_eq!(stage.state().name, "Ada", "the field pasted as well");
}

#[derive(Clone)]
enum Clip {
    Copy,
    Read,
}

/// An application that uses the clipboard itself, through `UiCx`.
#[derive(Default)]
struct Clipper {
    copied: Vec<Result<(), ClipboardError>>,
    answers: Vec<Result<String, ClipboardError>>,
}

impl Ui for Clipper {
    type Msg = Clip;

    fn update(&mut self, _: Clip) {}

    fn view(&self) -> Element<Clip> {
        Element::label("clipboard")
    }

    fn on_message(&mut self, clip: Clip, cx: &mut UiCx<'_>) {
        match clip {
            Clip::Copy => self.copied.push(cx.set_clipboard_text("Grace")),
            Clip::Read => cx.request_clipboard_text(),
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, _: &mut UiCx<'_>) -> EventFlow {
        if let PlatformEvent::ClipboardText(answer) = event {
            self.answers.push(answer.clone());
        }
        EventFlow::Continue
    }
}

/// The message of a shortcut is sent while its key is handled, so it may read the clipboard. The start and close
/// messages are not sent during a key or a click, and the engine refuses to read then.
#[test]
fn application_code_uses_the_clipboard_through_the_context() {
    use ClipboardError::NotAllowed;
    let application = Application::new("Clipper", Clipper::default())
        .shortcut("Ctrl+Shift+C", Clip::Copy)
        .shortcut("Ctrl+Shift+V", Clip::Read)
        .on_start(Clip::Read)
        .on_close(Clip::Read);
    let mut stage = Stage::of(application);
    stage.open();
    assert_eq!(stage.state().answers, [Err(NotAllowed)]);

    stage.window.host.put_clipboard("Ada");
    stage.chord(character("v"), CTRL_SHIFT);
    stage.chord(character("c"), CTRL_SHIFT);
    assert_eq!(stage.state().copied, [Ok(())]);
    assert_eq!(stage.window.host.clipboard(), Some("Grace"));
    stage
        .chord(character("v"), CTRL_SHIFT)
        .send(PlatformEvent::CloseRequested);
    let expected = [
        Err(NotAllowed),
        Ok("Ada".to_owned()),
        Ok("Grace".to_owned()),
        Err(NotAllowed),
    ];
    assert_eq!(stage.state().answers, expected);
}
