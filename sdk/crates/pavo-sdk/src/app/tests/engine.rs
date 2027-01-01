//! The event loop of the engine, without a window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine;
use pavo_ui::engine::geometry::Rect;
use pavo_ui::engine::headless::{HeadlessConfig, HeadlessRunner, InputScript, TimeMode};
use pavo_ui::engine::input::{ButtonState, Key, Modifiers, NamedKey};
use pavo_ui::engine::platform::{App, Context, PlatformEvent};
use pavo_ui::engine::text::{FontFamily, FontId};
use pavo_ui::id::WidgetId;
use pavo_ui::runtime::Ui;
use pavo_ui::themes::Theme;

use super::support::{
    CTRL, NONE, Order, Reports, Stage, WINDOW, character, editor, form, name_in_title, parts,
};
use super::{form_example, screens_example, settings_example, todo_example};
use crate::app::application::Runner;
use crate::app::{Application, Error};

/// For a test whose machine lacks something it needs: fails when `PAVO_REQUIRE_GPU` is set, and else says why the test
/// is skipped.
pub(super) fn skip(missing: &str, reason: &str) {
    let required = std::env::var_os("PAVO_REQUIRE_GPU").is_some();
    assert!(!required, "PAVO_REQUIRE_GPU is set, but: {reason}");
    println!("SKIPPED: {missing} ({reason})");
}

/// The real event loop and `Context` of the engine, without a window and without drawing. It measures text with the
/// fonts of the system, so it is skipped on a machine that has none, unless `PAVO_REQUIRE_GPU` is set.
#[test]
fn the_runner_runs_on_the_event_loop_of_the_engine() {
    let titles = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&titles);
    let (_, mut runner) = parts(form().title(move |form| {
        let title = name_in_title(form);
        log.borrow_mut().push(title.clone());
        title
    }));
    runner.ui = runner.ui.with_draw(false);

    let at = Duration::from_millis;
    let tab = PlatformEvent::key(
        Key::Named(NamedKey::Tab),
        ButtonState::Pressed,
        false,
        Modifiers::default(),
    );
    let script = InputScript::new()
        .with(at(100), tab)
        .and_then(|script| script.with(at(200), PlatformEvent::TextInput("Ada".to_owned())))
        .and_then(|script| script.with(at(300), PlatformEvent::CloseRequested))
        .expect("a valid script");
    // Without a duration, only the exit of the application ends the loop.
    let config = HeadlessConfig::new(WINDOW)
        .with_time(TimeMode::Virtual)
        .with_max_events(1000);
    let ended = HeadlessRunner::new(config)
        .with_script(script)
        .run(runner, |_| {});
    if let Err(engine::Error::Font(reason)) = &ended {
        skip("no system fonts", reason);
        return;
    }
    assert_eq!(ended, Ok(()));
    let titles = titles.borrow();
    assert_eq!(titles.first().map(String::as_str), Some("Form: "));
    assert_eq!(titles.last().map(String::as_str), Some("Form: Ada"));
}

/// Start, typing, a shortcut, the close request and the exit, on the event loop of the engine. Skipped like the test
/// above.
#[test]
fn messages_of_the_facade_arrive_on_the_event_loop_of_the_engine() {
    let received = Rc::new(RefCell::new(Vec::new()));
    let log = Rc::clone(&received);
    let application = editor()
        .shortcut("Ctrl+S", Order::Save)
        .shortcut("Ctrl+Q", Order::Quit)
        .on_start(Order::Start)
        .on_close(Order::Close)
        .title(move |editor| {
            log.borrow_mut().clone_from(&editor.received);
            String::new()
        });
    let (_, mut runner) = parts(application);
    runner.ui = runner.ui.with_draw(false);

    let at = Duration::from_millis;
    let ctrl = |text| PlatformEvent::key(character(text), ButtonState::Pressed, false, CTRL);
    let script = [
        (100, PlatformEvent::TextInput("Ada".to_owned())),
        (200, ctrl("s")),
        (300, PlatformEvent::CloseRequested),
        (400, ctrl("q")),
    ]
    .into_iter()
    .try_fold(InputScript::new(), |script, (time, event)| {
        script.with(at(time), event)
    })
    .expect("a valid script");
    let config = HeadlessConfig::new(WINDOW)
        .with_time(TimeMode::Virtual)
        .with_max_events(1000);
    let ended = HeadlessRunner::new(config)
        .with_script(script)
        .run(runner, |_| {});
    if let Err(engine::Error::Font(reason)) = &ended {
        skip("no system fonts", reason);
        return;
    }
    assert_eq!(ended, Ok(()));
    let text = Order::Text("Ada".to_owned());
    let expected = [Order::Start, text, Order::Save, Order::Close];
    assert_eq!(*received.borrow(), expected);
}

/// Loads a font for the start message, and keeps the family that each view is built with.
#[derive(Default)]
struct Branded {
    font: Option<Result<FontId, engine::Error>>,
    views: RefCell<Vec<FontFamily>>,
}

impl Ui for Branded {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        let file = include_bytes!("../../../tests/fonts/PavoGallerySymbols.ttf");
        self.font = Some(cx.load_font(file.to_vec()));
    }

    fn view(&self) -> Element<()> {
        self.views.borrow_mut().push(self.theme().typography.family);
        Element::label("Text")
    }

    fn theme(&self) -> Theme {
        let mut theme = Theme::light();
        if let Some(Ok(font)) = self.font {
            theme.typography.family = FontFamily::Font(font);
        }
        theme
    }
}

/// The start message comes before the first view, so no frame has the font of the system. On the event loop of the engine,
/// whose `Context` loads the font. Skipped like the tests above.
#[test]
fn a_font_loaded_for_the_start_message_is_in_the_first_view() {
    let seen = run_on_the_engine(
        Application::new("Branded", Branded::default()).on_start(()),
        |app| (app.font.clone(), app.views.borrow().clone()),
        [],
    );
    let Some(seen) = seen else { return };
    let (font, views) = &seen[0];
    let Some(Ok(font)) = font else {
        panic!("no font: {font:?}")
    };
    assert!(!views.is_empty(), "no view was built");
    assert!(
        views
            .iter()
            .all(|family| *family == FontFamily::Font(*font)),
        "{views:?}"
    );
}

/// A runner that shows the state of its application after each event of a script. The frames and timers that the engine
/// adds are left out.
struct Watched<A: Ui, F>
where
    A::Msg: Clone,
{
    runner: Runner<A>,
    look: F,
}

impl<A: Ui, F: FnMut(&A)> App for Watched<A, F>
where
    A::Msg: Clone + 'static,
{
    fn event(&mut self, event: PlatformEvent, cx: &mut Context<'_>) {
        use PlatformEvent::{CloseRequested, FocusChanged, Key, TextInput};
        let scripted = matches!(
            event,
            Key { .. } | TextInput(_) | CloseRequested | FocusChanged(_)
        );
        self.runner.event(event, cx);
        if scripted {
            (self.look)(&self.runner.ui.app().state);
        }
    }
}

/// Runs `application` on the event loop of the engine, with an event each 100 ms. Returns what `look` sees after each
/// event, up to the one that ends the application. An application that does not end gets one more event, so the list is
/// longer than `events`. None without system fonts.
fn run_on_the_engine<A: Ui + 'static, S>(
    application: Application<A>,
    look: impl Fn(&A) -> S,
    events: impl IntoIterator<Item = PlatformEvent>,
) -> Option<Vec<S>>
where
    A::Msg: Clone + 'static,
{
    let (_, mut runner) = parts(application);
    runner.ui = runner.ui.with_draw(false);
    let mut seen = Vec::new();
    let watched = Watched {
        runner,
        look: |state: &A| seen.push(look(state)),
    };
    let script = (1..)
        .zip(
            events
                .into_iter()
                .chain([PlatformEvent::FocusChanged(true)]),
        )
        .try_fold(InputScript::new(), |script, (i, event)| {
            script.with(Duration::from_millis(100) * i, event)
        })
        .expect("a valid script");
    let config = HeadlessConfig::new(WINDOW)
        .with_time(TimeMode::Virtual)
        .with_duration(Some(Duration::from_secs(10)))
        .with_max_events(1000);
    let ended = HeadlessRunner::new(config)
        .with_script(script)
        .run(watched, |_| {});
    if let Err(engine::Error::Font(reason)) = &ended {
        skip("no system fonts", reason);
        return None;
    }
    assert_eq!(ended, Ok(()));
    Some(seen)
}

/// The window of these tests has no renderer, so the example learns at the start that it gets no texture.
#[test]
fn the_settings_example_loads_its_picture_at_the_start() {
    let mut stage = Stage::of(settings_example::application());
    assert_eq!(
        stage.state().picture,
        settings_example::Picture::Loading,
        "loaded before the start"
    );
    stage.open();
    let picture = &stage.state().picture;
    let failed = matches!(picture, settings_example::Picture::Failed(_));
    assert!(failed, "{picture:?}");
}

/// The first close request of the form opens its question, Ctrl+S saves, and the second one closes the window.
#[test]
fn the_examples_run_on_the_event_loop_of_the_engine() {
    use screens_example::Screen::{Home, Settings};

    let press = |key, modifiers| PlatformEvent::key(key, ButtonState::Pressed, false, modifiers);
    let reports = Reports::default();
    let log = || {
        let reports = Rc::clone(&reports);
        move |error: &Error| reports.borrow_mut().push(error.clone())
    };
    let form = run_on_the_engine(
        form_example::application().on_error(log()),
        |form| (form.name.clone(), form.unsaved, form.asking),
        [
            press(Key::Named(NamedKey::Tab), NONE),
            PlatformEvent::TextInput("Ada".to_owned()),
            PlatformEvent::CloseRequested,
            press(character("s"), CTRL),
            PlatformEvent::CloseRequested,
        ],
    );
    let screens = run_on_the_engine(
        screens_example::application().on_error(log()),
        |screens| (screens.screen, screens.theme() == Theme::dark()),
        [
            press(character("2"), CTRL),
            press(Key::Named(NamedKey::F2), NONE),
            press(character("1"), CTRL),
            PlatformEvent::CloseRequested,
        ],
    );
    let (Some(form), Some(screens)) = (form, screens) else {
        return;
    };
    let expected = [
        ("", false, false),
        ("Ada", true, false),
        ("Ada", true, true),
        ("Ada", false, false),
        ("Ada", false, false),
    ];
    assert_eq!(
        form,
        expected.map(|(name, unsaved, asking)| (name.to_owned(), unsaved, asking))
    );
    let expected = [
        (Settings, false),
        (Settings, true),
        (Home, true),
        (Home, true),
    ];
    assert_eq!(screens, expected);
    assert_eq!(*reports.borrow(), []);
}

/// A runner that ends the event loop when its list has tasks, and counts the wake-ups.
struct UntilImported<'a> {
    runner: Runner<todo_example::Todo>,
    woken: &'a mut usize,
    notice: &'a mut String,
}

impl App for UntilImported<'_> {
    fn event(&mut self, event: PlatformEvent, cx: &mut Context<'_>) {
        *self.woken += usize::from(event == PlatformEvent::Woken);
        self.runner.event(event, cx);
        let state = &self.runner.ui.app().state;
        if !state.tasks.is_empty() {
            state.notice.clone_into(self.notice);
            cx.exit();
        }
    }
}

/// The `todo` example reads its file on a thread, which wakes the event loop of the engine. In real time, because virtual
/// time does not wait for a thread. Skipped like the tests above.
#[test]
fn the_todo_example_imports_a_file_on_a_thread() {
    let file = std::env::temp_dir().join(format!("pavo-sdk-todo-{}.txt", std::process::id()));
    std::fs::write(&file, "Milk\n\nBread\n").expect("a temporary file");
    let import = todo_example::application(&file).on_start(todo_example::Msg::Import);
    let (_, mut runner) = parts(import);
    runner.ui = runner.ui.with_draw(false);
    let (mut woken, mut notice) = (0, String::new());
    let app = UntilImported {
        runner,
        woken: &mut woken,
        notice: &mut notice,
    };
    let config = HeadlessConfig::new(WINDOW)
        .with_time(TimeMode::Real)
        .with_duration(Some(Duration::from_secs(30)));
    let ended = HeadlessRunner::new(config).run(app, |_| {});
    std::fs::remove_file(&file).expect("the temporary file");
    if let Err(engine::Error::Font(reason)) = &ended {
        return skip("no system fonts", reason);
    }
    assert_eq!(ended, Ok(()));
    assert_eq!((woken, notice.as_str()), (1, "New tasks: 2"));
}

/// The clipboard of the engine's headless loop is in memory and starts empty. Each answer to a read comes right after
/// the key that asked, so what it changes shows at the next event of the script. Skipped like the tests above.
#[test]
fn the_form_example_copies_cuts_and_pastes_on_the_event_loop_of_the_engine() {
    let press = |key, modifiers| PlatformEvent::key(key, ButtonState::Pressed, false, modifiers);
    let ctrl = |letter| press(character(letter), CTRL);
    let tab = || press(Key::Named(NamedKey::Tab), NONE);
    let seen = run_on_the_engine(
        form_example::application(),
        |form| (form.name.clone(), form.notes.clone()),
        [
            tab(),
            PlatformEvent::TextInput("Ada".to_owned()),
            ctrl("a"),
            ctrl("c"),
            tab(),
            ctrl("v"),
            ctrl("v"),
            ctrl("a"),
            ctrl("x"),
            ctrl("v"),
        ],
    );
    let Some(seen) = seen else {
        return;
    };
    let expected = [
        ("", ""),
        ("Ada", ""),
        ("Ada", ""),
        ("Ada", ""),
        ("Ada", ""),
        ("Ada", ""),
        ("Ada", "Ada"),
        ("Ada", "AdaAda"),
        ("Ada", "AdaAda"),
        // The cut deleted the notes, and the clipboard has them.
        ("Ada", ""),
        ("Ada", "AdaAda"),
    ];
    let expected = expected.map(|(name, notes)| (name.to_owned(), notes.to_owned()));
    assert_eq!(seen, expected);
}

/// Runs the example `settings` until the GPU confirmed its picture and a frame was drawn after that.
struct UntilReady {
    runner: Runner<settings_example::Settings>,
    /// The picture and its place.
    outcome: Rc<RefCell<Option<(settings_example::Picture, Rect)>>>,
}

impl App for UntilReady {
    fn event(&mut self, event: PlatformEvent, cx: &mut Context<'_>) {
        use settings_example::Picture;

        let drew = matches!(event, PlatformEvent::RedrawRequested);
        self.runner.event(event, cx);
        let picture = &self.runner.ui.app().state.picture;
        let ended = match picture {
            Picture::Loading => false,
            Picture::Shown { ready, .. } => *ready,
            Picture::Failed(_) => true,
        };
        if ended && drew {
            let id = WidgetId::from_keys(["frame", "picture"]);
            let place = self.runner.ui.layout().get(&id).expect("a place").rect;
            *self.outcome.borrow_mut() = Some((picture.clone(), place));
            cx.exit();
        }
    }
}

/// The start message creates a texture, the answer of the GPU passes through the facade, and the picture is in the
/// frame. It needs a GPU adapter (one in software is enough) and system fonts, and is skipped without them, unless
/// `PAVO_REQUIRE_GPU` is set.
#[test]
fn offscreen_the_settings_example_shows_its_picture() {
    let outcome = Rc::new(RefCell::new(None));
    let (window, runner) = parts(settings_example::application());
    let app = UntilReady {
        runner,
        outcome: Rc::clone(&outcome),
    };
    let config = HeadlessConfig::new(window.size)
        .with_prefer_software(true)
        .with_time(TimeMode::Real)
        .with_duration(Some(Duration::from_secs(30)));
    let mut last = None;
    let ended = HeadlessRunner::new(config).run(app, |frame| last = Some(frame.clone()));
    if let Err(engine::Error::NoAdapter(reason) | engine::Error::Font(reason)) = &ended {
        skip("no GPU adapter or no system fonts", reason);
        return;
    }
    assert_eq!(ended, Ok(()));

    let (picture, place) = outcome.take().expect("an answer of the GPU");
    let ready = matches!(
        picture,
        settings_example::Picture::Shown { ready: true, .. }
    );
    assert!(ready, "{picture:?}");
    // The middle of the picture: half of the red and green, and the blue that all of it has inside its border.
    let x = place.origin.x + place.size.width / 2.0;
    let y = place.origin.y + place.size.height / 2.0;
    let [red, green, blue, _] = last.expect("a frame").pixel(x as u32, y as u32);
    let near = |channel: u8, expected: u8| channel.abs_diff(expected) <= 12;
    assert!(
        near(red, 127) && near(green, 127) && near(blue, 160),
        "{red} {green} {blue}"
    );
}
