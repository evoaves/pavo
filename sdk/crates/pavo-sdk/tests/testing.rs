//! `pavo::testing` is enough to test an application. This file uses names of the SDK only, like the tests of an
//! application, and checks what the documentation of the module says.

use std::time::Duration;

use pavo::app::{
    ButtonState, EventFlow, Key, LayoutError, MemoryPressure, Modifiers, NamedKey, PhysicalKey,
    PlatformEvent, ReconcileError, ScrollDelta, TimerId, UiCx, UiError, VirtualListError, WidgetId,
};
use pavo::drawing::Point;
use pavo::prelude::*;
use pavo::testing::{FakeClipboardWrite, Harness, dump_display_list};
use pavo::widgets::{Canvas, CanvasEvent};

const WINDOW: Size = Size::new(480.0, 320.0);

#[derive(Clone)]
enum Msg {
    Draft(String),
    Save,
    Close,
}

#[derive(Default)]
struct Notes {
    draft: String,
    saved: Vec<String>,
    notice: Option<TimerId>,
    /// Whether the last message found an event loop to wake.
    proxy: Option<bool>,
    /// Gives two children the same key.
    broken: bool,
}

impl Ui for Notes {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Draft(text) => self.draft = text,
            Msg::Save => self.saved.push(std::mem::take(&mut self.draft)),
            Msg::Close => {}
        }
    }

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        self.proxy = Some(cx.proxy().is_some());
        match msg {
            Msg::Save => self.notice = cx.set_timer_after(Duration::from_secs(4)).ok(),
            Msg::Close => cx.exit(),
            Msg::Draft(_) => {}
        }
        self.update(msg);
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        match event {
            PlatformEvent::Timer(id) if Some(*id) == self.notice => {
                self.notice = None;
                cx.request_redraw();
                EventFlow::Handled
            }
            _ => EventFlow::Continue,
        }
    }

    fn view(&self) -> Element<Msg> {
        let save = if self.broken { "draft" } else { "save" };
        column([
            input(&self.draft, Msg::Draft).with_key("draft"),
            button("Save", Msg::Save).with_key(save),
            label(if self.notice.is_some() { "Saved" } else { "" }),
            column(self.saved.iter().map(label)),
            label("abcd").with_key("four"),
        ])
        .align(Align::Start)
    }
}

fn start() -> Harness<Notes> {
    Harness::new(Notes::default(), WINDOW)
}

fn shows(ui: &mut Harness<Notes>, text: &str) -> bool {
    dump_display_list(ui.render()).contains(&format!("{text:?}"))
}

#[test]
fn a_test_types_clicks_and_reads_the_state_and_the_picture() {
    let mut ui = start();
    ui.click(&WidgetId::from_keys(["draft"]))
        .type_text("Buy milk");
    assert_eq!(ui.app().draft, "Buy milk");
    ui.click(&WidgetId::from_keys(["save"]));
    assert_eq!(ui.app().saved, ["Buy milk"]);
    assert!(shows(&mut ui, "Buy milk"));
}

#[test]
fn a_test_uses_the_keyboard_and_reads_the_focus() {
    let mut ui = start();
    ui.key(NamedKey::Tab).type_text("Tea").press("Tab");
    assert_eq!(ui.focused(), Some(WidgetId::from_keys(["save"])));
    ui.press("Enter");
    assert_eq!(ui.app().saved, ["Tea"]);
}

#[test]
fn a_test_lets_time_pass() {
    let mut ui = start();
    ui.post([Msg::Save]).advance(Duration::from_millis(3999));
    assert!(shows(&mut ui, "Saved"));
    ui.advance(Duration::from_millis(1));
    assert!(!shows(&mut ui, "Saved"));
}

#[test]
fn a_test_sends_messages_without_an_event_loop() {
    let mut ui = start();
    ui.post([Msg::Draft("Tea".to_owned())]);
    assert_eq!(ui.app().draft, "Tea");
    assert_eq!(ui.app().proxy, Some(false));
    assert!(!ui.exited());
    ui.post([Msg::Close]);
    assert!(ui.exited());
}

#[test]
fn a_test_finds_a_rejected_view() {
    let mut ui = start();
    assert!(ui.ui_app().last_error().is_none());
    ui.app_mut().broken = true;
    ui.send(PlatformEvent::RedrawRequested);
    assert!(ui.ui_app().last_error().is_some());
}

/// What an application does with the error in `pavo::Error::View`, instead of comparing texts.
#[test]
fn an_application_can_tell_rejected_views_apart() {
    fn explain(error: &pavo::Error) -> String {
        match error {
            pavo::Error::View(
                UiError::Reconcile(ReconcileError::DuplicateKey { key, .. })
                | UiError::Layout(LayoutError::Reconcile(ReconcileError::DuplicateKey {
                    key, ..
                })),
            ) => format!("duplicate key {}", key.as_str()),
            pavo::Error::View(UiError::Layout(LayoutError::InvalidViewport(_))) => "size".into(),
            pavo::Error::View(UiError::VirtualList(VirtualListError::KeyMismatch { index })) => {
                format!("row {index}")
            }
            _ => "other".into(),
        }
    }
    let explain_last = |ui: &Harness<Notes>| {
        let error = ui.ui_app().last_error().expect("a rejected view");
        explain(&pavo::Error::View(error.clone()))
    };

    let mut ui = start();
    ui.app_mut().broken = true;
    ui.send(PlatformEvent::RedrawRequested);
    assert_eq!(explain_last(&ui), "duplicate key draft");

    let mut ui = start();
    ui.send(PlatformEvent::resized(Size::new(f32::NAN, 100.0), 1.0));
    ui.send(PlatformEvent::RedrawRequested);
    assert_eq!(explain_last(&ui), "size");

    let row = UiError::VirtualList(VirtualListError::KeyMismatch { index: 3 });
    assert_eq!(explain(&pavo::Error::View(row)), "row 3");
}

/// A map that the wheel and the touchpad move.
#[derive(Default)]
struct Map {
    moved: (f32, f32),
}

impl Ui for Map {
    type Msg = (f32, f32);

    fn update(&mut self, (x, y): (f32, f32)) {
        self.moved = (self.moved.0 + x, self.moved.1 + y);
    }

    fn view(&self) -> Element<(f32, f32)> {
        let canvas = Canvas::new(|_| Default::default()).on_event(|event| match event {
            CanvasEvent::Scroll { delta, .. } => Some(match delta {
                ScrollDelta::Lines { x, y } => (x * 40.0, y * 40.0),
                ScrollDelta::Points { x, y } => (x, y),
                _ => (0.0, 0.0),
            }),
            _ => None,
        });
        Element::canvas(canvas).fill()
    }
}

#[test]
fn a_canvas_reads_the_distance_and_the_direction_of_a_scroll() {
    let mut ui = Harness::new(Map::default(), WINDOW);
    let position = Point::new(100.0, 100.0);
    let delta = ScrollDelta::Lines { x: -1.0, y: 2.0 };
    ui.send(PlatformEvent::scroll(delta, position));
    assert_eq!(ui.app().moved, (-40.0, 80.0));
    let delta = ScrollDelta::Points { x: 5.0, y: -30.0 };
    ui.send(PlatformEvent::scroll(delta, position));
    assert_eq!(ui.app().moved, (-35.0, 50.0));
}

/// Copies a text, and counts what reaches it beside the widgets.
#[derive(Default)]
struct Cache {
    pictures: Vec<u8>,
    forward: u32,
}

impl Ui for Cache {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        cx.set_clipboard_text("one\ntwo").expect("a clipboard");
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, _: &mut UiCx<'_>) -> EventFlow {
        match event {
            PlatformEvent::MemoryPressure(MemoryPressure::Hidden | MemoryPressure::Low) => {
                self.pictures.clear();
            }
            PlatformEvent::Key {
                physical: PhysicalKey::KeyW,
                state: ButtonState::Pressed,
                ..
            } => self.forward += 1,
            _ => return EventFlow::Continue,
        }
        EventFlow::Handled
    }

    fn view(&self) -> Element<()> {
        column([
            button("Copy", ()).with_key("copy"),
            label("Game").focusable(true).with_key("game"),
        ])
    }
}

#[test]
fn an_application_reads_the_memory_level_and_the_place_of_a_key() {
    let app = Cache {
        pictures: vec![0; 64],
        forward: 0,
    };
    let mut ui = Harness::new(app, WINDOW);
    ui.send(PlatformEvent::MemoryPressure(MemoryPressure::Normal));
    assert_eq!(ui.app().pictures.len(), 64);
    ui.send(PlatformEvent::MemoryPressure(MemoryPressure::Hidden));
    assert!(ui.app().pictures.is_empty());

    // The key above S types `z` on a French keyboard. Keys reach the application through an element that only has the focus.
    let key = |physical| {
        let (z, none) = (Key::Character("z".into()), Modifiers::default());
        PlatformEvent::key_with_physical(z, physical, ButtonState::Pressed, false, none)
    };
    ui.send(key(PhysicalKey::KeyW));
    assert_eq!(ui.app().forward, 0);
    ui.click(&WidgetId::from_keys(["game"]));
    ui.send(key(PhysicalKey::KeyW));
    ui.send(key(PhysicalKey::KeyZ));
    assert_eq!(ui.app().forward, 1);
}

#[test]
fn a_test_has_a_clipboard_that_drops_or_changes_what_is_copied() {
    let mut ui = Harness::new(Cache::default(), WINDOW);
    let copy = WidgetId::from_keys(["copy"]);
    ui.put_clipboard("before");
    ui.set_clipboard_write(FakeClipboardWrite::Ignore)
        .click(&copy);
    assert_eq!(ui.host().clipboard(), Some("before"));
    ui.set_clipboard_write(FakeClipboardWrite::CrLf)
        .click(&copy);
    assert_eq!(ui.host().clipboard(), Some("one\r\ntwo"));
    ui.set_clipboard_write(FakeClipboardWrite::Store)
        .click(&copy);
    assert_eq!(ui.host().clipboard(), Some("one\ntwo"));
}

#[test]
fn every_character_is_half_as_wide_as_the_text_is_high() {
    let ui = start();
    let label = ui.rect_of(&WidgetId::from_keys(["four"]));
    let high = Theme::light().typography.body;
    assert_eq!(label.expect("the label").size.width, 4.0 * high / 2.0);
}
