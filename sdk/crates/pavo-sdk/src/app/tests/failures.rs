//! Which failures are reported, and how often.

use pavo_ui::app::{UiCx, UiError};
use pavo_ui::components::Element;
use pavo_ui::engine::display_list::DisplayList;
use pavo_ui::engine::geometry::{Point, Size};
use pavo_ui::engine::input::{ButtonState, Key, Modifiers, NamedKey};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::engine::{self, FrameOutcome};
use pavo_ui::id::WidgetId;
use pavo_ui::layouts::LayoutError;
use pavo_ui::runtime::Ui;
use pavo_ui::widgets::canvas::{Canvas, CanvasEvent};
use pavo_ui::widgets::list::ListItem;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualListError, VirtualRow};

use super::support::{DUPLICATE_K, Form, Stage, WINDOW, form, reporting, resized, texts};
use crate::app::application::Runner;
use crate::app::{Application, Error};

#[test]
fn a_rejected_view_is_reported_once() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    assert_eq!(texts(&reports), [""; 0]);

    stage.state().duplicate = Some("k");
    stage.send(PlatformEvent::RedrawRequested);
    assert_eq!(texts(&reports), [DUPLICATE_K]);
    assert!(matches!(
        reports.borrow()[0],
        Error::View(UiError::Reconcile(_))
    ));

    // The view is still rejected, at more frames and at events without one.
    stage.rebuild().rebuild();
    stage.send(PlatformEvent::Woken);
    stage.deliver(PlatformEvent::pointer_moved(Point::new(1.0, 1.0)));
    assert_eq!(texts(&reports), [DUPLICATE_K]);
    assert!(!stage.window.host.exited());
}

#[test]
fn a_failure_after_a_good_frame_is_reported_again() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    for duplicate in [Some("k"), None, Some("k")] {
        stage.state().duplicate = duplicate;
        stage.send(PlatformEvent::RedrawRequested);
    }
    assert_eq!(texts(&reports), [DUPLICATE_K, DUPLICATE_K]);
}

#[test]
fn a_different_failure_is_reported_without_a_good_frame_between() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    for duplicate in ["k", "other"] {
        stage.state().duplicate = Some(duplicate);
        stage.send(PlatformEvent::RedrawRequested);
    }
    let other = DUPLICATE_K.replace("`k`", "`other`");
    assert_eq!(texts(&reports), [DUPLICATE_K, &other]);
}

/// NaN is not equal to itself, so comparing the errors alone would report this at every event.
#[test]
fn an_invalid_window_size_is_reported_once() {
    let (mut stage, reports) = reporting(form());
    stage.send(resized(Size::new(f32::NAN, 300.0)));
    stage.rebuild().rebuild();
    assert_eq!(
        texts(&reports),
        ["the window size NaN x 300 is not valid; the window keeps the last good frame"]
    );
    assert!(matches!(
        reports.borrow()[0],
        Error::View(UiError::Layout(LayoutError::InvalidViewport(_)))
    ));
}

/// A virtual list whose `key_of` can disagree with the keys of its rows.
struct Log {
    mismatched: bool,
}

impl Ui for Log {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> Element<()> {
        let mismatched = self.mismatched;
        let list = VirtualList::new(
            3,
            RowHeight::Fixed(28.0),
            move |row| format!("{row}-{}", mismatched && row == 1).into(),
            |row| VirtualRow::Item {
                item: ListItem::new(format!("{row}-false"), "line", ()),
                header: None,
            },
        );
        Element::scroll_view(vec![Element::virtual_list(list).with_key("lines")]).fill()
    }
}

#[test]
fn a_key_of_that_differs_from_its_row_is_reported_in_english() {
    let (mut stage, reports) = reporting(Application::new("Log", Log { mismatched: false }));
    stage.open();
    assert_eq!(texts(&reports), [""; 0]);

    stage.state().mismatched = true;
    stage.send(PlatformEvent::RedrawRequested);
    assert_eq!(
        texts(&reports),
        [
            "in a virtual list, `key_of(1)` differs from the key of `row(1)`; the window keeps the last good frame or \
          leaves rows of the list empty"
        ]
    );
}

/// A virtual list in a row of another one, which pavo-ui leaves empty while it draws the rest.
struct Nested;

impl Ui for Nested {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> Element<()> {
        const HEIGHT: RowHeight = RowHeight::Estimated(28.0);
        let outer = VirtualList::new(
            1,
            HEIGHT,
            |_| "row".into(),
            |_| {
                let row = |_| VirtualRow::content("row", Element::label("in"));
                let inner = VirtualList::new(1, HEIGHT, |_| "row".into(), row);
                VirtualRow::content("row", Element::virtual_list(inner))
            },
        );
        Element::scroll_view(vec![Element::virtual_list(outer).with_key("outer")]).fill()
    }
}

#[test]
fn a_virtual_list_inside_a_row_of_another_is_reported_once() {
    let (mut stage, reports) = reporting(Application::new("Nested", Nested));
    stage.open().rebuild().rebuild();
    let reports = reports.borrow();
    assert!(
        matches!(
            reports[..],
            [Error::View(UiError::VirtualList(
                VirtualListError::Nested { .. }
            ))]
        ),
        "{reports:?}"
    );
}

/// Two canvases that hand the focus to each other for ever, which pavo-ui stops after some rounds.
struct PingPong;

impl Ui for PingPong {
    type Msg = &'static str;

    fn update(&mut self, _: &'static str) {}

    fn view(&self) -> Element<&'static str> {
        let canvas = |key: &'static str, other: &'static str| {
            let canvas = Canvas::new(|_| DisplayList::new())
                .focusable(true)
                .on_event(move |event| (event == CanvasEvent::FocusGained).then_some(other));
            Element::canvas(canvas).fill().with_key(key)
        };
        Element::column(vec![canvas("a", "b"), canvas("b", "a")]).fill()
    }

    fn on_message(&mut self, other: &'static str, cx: &mut UiCx<'_>) {
        cx.focus(&WidgetId::from_keys([other]));
    }
}

#[test]
fn a_focus_loop_is_reported_once() {
    let (mut stage, reports) = reporting(Application::new("Ping pong", PingPong));
    stage.deliver(resized(WINDOW));
    stage.deliver(PlatformEvent::RedrawRequested);
    assert_eq!(*reports.borrow(), []);
    let tab = |state| {
        PlatformEvent::key(
            Key::Named(NamedKey::Tab),
            state,
            false,
            Modifiers::default(),
        )
    };
    stage.deliver(tab(ButtonState::Pressed));
    assert!(stage.driver.ui.settle_error().is_some(), "no focus loop");
    stage.deliver(tab(ButtonState::Released));
    assert!(stage.driver.ui.settle_error().is_some(), "no focus loop");
    assert!(
        matches!(
            reports.borrow()[..],
            [Error::View(UiError::SettleLimit { .. })]
        ),
        "{reports:?}"
    );
    assert_eq!(
        texts(&reports),
        [
            "`Ui::on_message` keeps moving the focus between canvases; pavo-ui stopped after 8 rounds"
        ]
    );
}

#[test]
fn a_gpu_error_is_reported_once_and_the_application_keeps_running() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    let lost = || engine::Error::Device("lost".to_owned());
    // The engine sends `Frame` right after the frame, and nothing after a frame without a problem.
    let failed = |stage: &mut Stage<Runner<Form>>| {
        stage.send(PlatformEvent::RedrawRequested);
        stage.send(PlatformEvent::Frame(FrameOutcome::GpuError(lost())));
    };
    failed(&mut stage);
    assert_eq!(*reports.borrow(), [Error::Platform(lost())]);
    failed(&mut stage);
    failed(&mut stage);
    assert_eq!(reports.borrow().len(), 1, "reported at every frame");
    assert!(!stage.window.host.exited());

    stage.send(PlatformEvent::RedrawRequested);
    failed(&mut stage);
    assert_eq!(reports.borrow().len(), 2, "not reported after a good frame");
}

/// The engine sends this instead of a GPU error for a frame that runs out of GPU memory, also when it then fails
/// validation.
#[test]
fn a_frame_with_exhausted_resources_is_reported_once() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    let exhausted = |stage: &mut Stage<Runner<Form>>| {
        stage.send(PlatformEvent::RedrawRequested);
        stage.send(PlatformEvent::Frame(FrameOutcome::ResourceExhausted));
    };
    exhausted(&mut stage);
    assert_eq!(*reports.borrow(), [Error::ResourceExhausted]);
    assert_eq!(
        texts(&reports),
        ["a frame ran out of GPU memory or did not fit the resource limits"]
    );
    exhausted(&mut stage);
    exhausted(&mut stage);
    assert_eq!(reports.borrow().len(), 1, "reported at every frame");
    assert!(!stage.window.host.exited());

    stage.send(PlatformEvent::RedrawRequested);
    exhausted(&mut stage);
    assert_eq!(reports.borrow().len(), 2, "not reported after a good frame");
}

/// The engine is silent after a good frame, and also when it tries a refused frame again. The two look the same here, so
/// one long shortage can be reported twice. The other way round a new shortage would be lost.
#[test]
fn exhausted_resources_after_silent_frames_are_reported_again() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    let exhausted = PlatformEvent::Frame(FrameOutcome::ResourceExhausted);
    stage.send(PlatformEvent::RedrawRequested);
    stage.send(exhausted.clone());
    for _ in 0..2 {
        stage.send(PlatformEvent::RedrawRequested);
    }
    assert_eq!(reports.borrow().len(), 1, "reported without an outcome");
    stage.send(PlatformEvent::RedrawRequested);
    stage.send(exhausted);
    assert_eq!(reports.borrow().len(), 2, "a new shortage is lost");
}

/// The engine repeats an error after a frame that was not drawn well: one from a resize waits for the retried frame,
/// and a lost device is noticed again when a hidden window comes back.
#[test]
fn only_a_good_frame_ends_a_gpu_error() {
    let lost = || engine::Error::Device("lost".to_owned());
    for outcome in [
        FrameOutcome::NeedsRetry(engine::RetryReason::SurfaceReconfigured),
        FrameOutcome::ResourceExhausted,
        FrameOutcome::Success { presented: false },
    ] {
        let (mut stage, reports) = reporting(form());
        stage.open();
        for outcome in [
            FrameOutcome::GpuError(lost()),
            outcome.clone(),
            outcome.clone(),
            FrameOutcome::GpuError(lost()),
        ] {
            stage.send(PlatformEvent::RedrawRequested);
            stage.send(PlatformEvent::Frame(outcome));
        }
        // Exhausted resources are a failure of their own, reported once, and do not end the GPU error.
        let own = usize::from(outcome == FrameOutcome::ResourceExhausted);
        assert_eq!(reports.borrow().len(), 1 + own, "after {outcome:?}");
        assert_eq!(reports.borrow()[0], Error::Platform(lost()));
    }
}

/// The engine reports the loss in a frame, tries to replace the device and, when it stops trying, says so once. An
/// application that only has `on_error` must hear of that too, and apart from the loss. A window that is focused or shown
/// again gets one more attempt, so the device can come back and be given up again.
#[test]
fn giving_up_on_the_gpu_is_reported_apart_from_the_loss() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    let lost = || engine::Error::DeviceLost("gone".to_owned());
    stage.send(PlatformEvent::RedrawRequested);
    stage.send(PlatformEvent::Frame(FrameOutcome::GpuError(lost())));
    stage.send(PlatformEvent::GpuUnavailable(lost()));
    assert_eq!(reports.borrow().len(), 2, "{reports:?}");
    assert_eq!(reports.borrow()[1], Error::GpuUnavailable(lost()));
    assert!(!stage.window.host.exited());

    stage.send(PlatformEvent::GpuRestored);
    stage.send(PlatformEvent::GpuUnavailable(lost()));
    assert_eq!(reports.borrow().len(), 3, "{reports:?}");
}

/// The engine replaces a lost device and says so. A loss it notices outside a frame comes with no `RedrawRequested`,
/// so an application that stayed idle after one frame on the new device has nothing else that ends the old error.
#[test]
fn a_loss_of_the_new_device_is_reported_again() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    let lost = || engine::Error::DeviceLost("gone".to_owned());
    stage.send(PlatformEvent::RedrawRequested);
    stage.send(PlatformEvent::Frame(FrameOutcome::GpuError(lost())));
    stage.send(PlatformEvent::GpuRestored);
    stage.send(PlatformEvent::RedrawRequested);
    stage.send(PlatformEvent::Frame(FrameOutcome::GpuError(lost())));
    assert_eq!(*reports.borrow(), [lost(), lost()].map(Error::Platform));
}

/// The text of a surface error counts the failed frames, so comparing the errors alone would report every one.
#[test]
fn an_unusable_surface_is_reported_once() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    for failed in 3..6 {
        let text = format!("surface unusable after {failed} failed frames: timeout");
        stage.send(PlatformEvent::RedrawRequested);
        stage.send(PlatformEvent::Frame(FrameOutcome::GpuError(
            engine::Error::Surface(text),
        )));
    }
    assert_eq!(
        texts(&reports),
        ["surface: surface unusable after 3 failed frames: timeout"]
    );

    // A different error is a failure of its own.
    let lost = engine::Error::Device("lost".to_owned());
    stage.send(PlatformEvent::RedrawRequested);
    stage.send(PlatformEvent::Frame(FrameOutcome::GpuError(lost.clone())));
    assert_eq!(reports.borrow()[1..], [Error::Platform(lost)]);
}

#[test]
fn other_outcomes_of_a_frame_are_not_errors() {
    let (mut stage, reports) = reporting(form());
    stage.open();
    for outcome in [
        FrameOutcome::Success { presented: false },
        FrameOutcome::NeedsRetry(engine::RetryReason::AtlasReset),
    ] {
        stage.send(PlatformEvent::Frame(outcome));
    }
    assert_eq!(*reports.borrow(), []);
}

#[test]
fn the_text_of_a_platform_error_is_the_text_of_the_engine() {
    let error = Error::Platform(engine::Error::NoAdapter("none".to_owned()));
    assert_eq!(error.to_string(), "no suitable GPU adapter: none");
}
