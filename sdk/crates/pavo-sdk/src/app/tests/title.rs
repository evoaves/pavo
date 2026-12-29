//! The title that follows the state.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::Point;
use pavo_ui::engine::input::{Key, NamedKey};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::FiredTimer;

use super::support::{CTRL, Editor, NONE, Order, Stage, editor, form, name_in_title};
use crate::app::Application;
use crate::app::application::Runner;

#[test]
fn the_title_follows_the_state() {
    let mut stage = Stage::of(form().title(name_in_title));
    stage.open();
    assert_eq!(stage.window.titles, ["Form: "]);
    stage.key(Key::Named(NamedKey::Tab)).type_text("A");
    assert_eq!(stage.window.titles, ["Form: ", "Form: A"]);
    stage.type_text("da");
    assert_eq!(stage.window.titles, ["Form: ", "Form: A", "Form: Ada"]);
}

#[test]
fn an_unchanged_title_is_not_set_again() {
    let mut stage = Stage::of(form().title(name_in_title));
    stage.open();
    for _ in 0..3 {
        stage.state().saved += 1;
        stage.rebuild();
    }
    assert_eq!(stage.window.titles, ["Form: "]);

    // The window already opened with the title given to `new`.
    let mut stage = Stage::of(form().title(|_| "Form".to_owned()));
    stage.open().rebuild();
    assert_eq!(stage.window.titles, [""; 0]);
}

#[test]
fn the_title_is_computed_once_per_rebuild() {
    let computed = Rc::new(Cell::new(0));
    let count = Rc::clone(&computed);
    let mut stage = Stage::of(form().title(move |form| {
        count.set(count.get() + 1);
        name_in_title(form)
    }));
    stage.open();
    let opened = computed.get();
    let views = stage.driver.ui.view_count();
    assert_eq!(opened, 1 + views, "the first size, then each view");
    for x in 0..5 {
        let position = Point::new(x as f32, 1.0);
        stage.deliver(PlatformEvent::pointer_moved(position));
        stage.deliver(PlatformEvent::RedrawRequested);
    }
    assert_eq!(computed.get(), opened, "computed without a rebuild");
    stage.rebuild();
    assert_eq!(computed.get(), opened + 1);
}

/// Counts the platform events that it received. A wake-up starts a timer.
#[derive(Default)]
struct Inbox {
    unread: usize,
}

impl Ui for Inbox {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> Element<()> {
        Element::label("")
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        self.unread += 1;
        if *event == PlatformEvent::Woken {
            cx.set_timer_after(Duration::from_secs(1)).expect("a timer");
        }
        EventFlow::Handled
    }
}

/// The engine sends no `RedrawRequested` while the window is minimized or covered, so no view is built.
#[test]
fn the_title_follows_the_state_while_the_window_draws_no_frames() {
    let inbox = Application::new("Chat", Inbox::default());
    let mut stage = Stage::of(inbox.title(|inbox| format!("Chat ({})", inbox.unread)));
    stage.open();
    let views = stage.driver.ui.view_count();
    let check = |stage: &Stage<Runner<Inbox>>, what: &str| {
        let unread = stage.driver.ui.app().state.unread;
        let shown = stage.window.titles.last().cloned();
        assert_eq!(shown, Some(format!("Chat ({unread})")), "after {what}");
    };

    stage.deliver(PlatformEvent::Woken);
    check(&stage, "a wake-up");
    let fired = stage.window.host.advance(Duration::from_secs(1));
    let [FiredTimer::Notify(id)] = fired[..] else {
        panic!("not one timer: {fired:?}");
    };
    stage.deliver(PlatformEvent::Timer(id));
    check(&stage, "a timer");
    stage.deliver(PlatformEvent::FocusChanged(false));
    check(&stage, "the loss of the focus");
    stage.deliver(PlatformEvent::CloseRequested);
    check(&stage, "a request to close");
    assert_eq!(stage.driver.ui.app().state.unread, 5, "with the first size");
    assert_eq!(stage.driver.ui.view_count(), views, "a view was built");
}

#[test]
fn the_title_can_ask_before_closing_while_the_window_draws_no_frames() {
    let asks = |editor: &Editor| if editor.asking { "Quit?" } else { "Editor" }.to_owned();
    let mut stage = Stage::of(editor().on_close(Order::Close).title(asks));
    stage.open().deliver(PlatformEvent::CloseRequested);
    assert_eq!(stage.window.titles, ["Quit?"]);
}

/// The timer of the caret belongs to pavo-ui, and the application does not see it.
#[test]
fn a_blinking_caret_does_not_compute_the_title() {
    let computed = Rc::new(Cell::new(0));
    let count = Rc::clone(&computed);
    let mut stage = Stage::editing(editor().title(move |_| {
        count.set(count.get() + 1);
        "Editor".to_owned()
    }));
    let before = computed.get();
    let mut ticks = 0;
    for _ in 0..4 {
        for timer in stage.window.host.advance(Duration::from_millis(400)) {
            if let FiredTimer::Notify(id) = timer {
                ticks += 1;
                stage.send(PlatformEvent::Timer(id));
            }
        }
    }
    assert!(ticks > 0, "no timer ran");
    assert_eq!(computed.get(), before);
}

/// A held modifier key reaches the application at every change, and marks the view for a rebuild.
#[test]
fn input_does_not_compute_the_title_before_the_view() {
    let computed = Rc::new(Cell::new(0));
    let count = Rc::clone(&computed);
    let mut stage = Stage::of(form().title(move |form| {
        count.set(count.get() + 1);
        name_in_title(form)
    }));
    stage.open();
    let before = computed.get();
    for modifiers in [CTRL, NONE] {
        stage.deliver(PlatformEvent::ModifiersChanged(modifiers));
    }
    assert_eq!(computed.get(), before, "computed without a view");
    stage.deliver(PlatformEvent::RedrawRequested);
    assert_eq!(computed.get(), before + 1, "not computed with the view");
}

#[test]
fn without_a_title_function_the_title_is_never_set() {
    let mut stage = Stage::of(form());
    stage.open().key(Key::Named(NamedKey::Tab)).type_text("Ada");
    assert_eq!(stage.window.titles, [""; 0]);
}
