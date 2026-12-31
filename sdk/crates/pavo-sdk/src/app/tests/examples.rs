//! The examples.

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::{Point, Size};
use pavo_ui::engine::input::{Key, NamedKey};
use pavo_ui::engine::platform::{PlatformEvent, SystemTheme, WindowCommand, WindowFrame};
use pavo_ui::id::WidgetId;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::dump_display_list;
use pavo_ui::themes::Theme;

use super::support::{CTRL, Order, Stage, WINDOW, character, editor, parts, pointer, resized};
use super::{form_example, header_example, screens_example, window_example, workspace_example};
use crate::app::Application;
use crate::app::application::Runner;

/// `tests/examples.rs` tests the rest of the examples. Here it is what `Application` adds to them.
#[test]
fn the_form_example_saves_with_ctrl_s_and_asks_when_the_window_closes() {
    let save = |stage: &mut Stage<Runner<form_example::Form>>| {
        // The engine finds no text in Ctrl with a letter.
        stage.chord(character("s"), CTRL);
    };
    let mut stage = Stage::of(form_example::application());
    stage.open().key(Key::Named(NamedKey::Tab)).type_text("Ada");
    assert_eq!(stage.window.titles, ["Ada *"]);
    save(&mut stage);
    assert_eq!(stage.window.titles, ["Ada *", "Ada"]);
    assert!(!stage.state().unsaved, "not saved");
    assert_eq!(stage.state().name, "Ada", "the shortcut typed a letter");

    stage.type_text("!").send(PlatformEvent::CloseRequested);
    assert!(!stage.window.host.exited(), "the changes are lost");
    assert!(stage.state().asking, "no question");
    save(&mut stage);
    assert!(!stage.state().asking, "still asks after saving");
    stage.send(PlatformEvent::CloseRequested);
    assert!(stage.window.host.exited(), "nothing to lose, still open");
}

/// A minimized window draws no frame, so the question is only in the title. `deliver` draws none either.
#[test]
fn the_titles_of_the_form_and_the_header_example_ask_while_the_window_draws_no_frames() {
    let mut form = Stage::of(form_example::application());
    form.open().key(Key::Named(NamedKey::Tab)).type_text("Ada");
    form.deliver(PlatformEvent::CloseRequested);
    assert_eq!(
        form.window.titles,
        ["Ada *", "Discard the changes? - Ada *"]
    );
    form.chord(character("s"), CTRL);
    assert_eq!(form.window.titles.last().unwrap(), "Ada");

    let mut header = Stage::of(header_example::application());
    header.open().state().unsaved = true;
    header.deliver(PlatformEvent::CloseRequested);
    assert_eq!(header.window.titles, ["Discard the changes? - Header"]);
}

/// The question is not drawn while the window is minimized, so the examples open the window, and only when they ask.
#[test]
fn the_form_and_the_header_example_open_their_window_to_ask() {
    let mut form = Stage::of(form_example::application());
    form.open().key(Key::Named(NamedKey::Tab)).type_text("Ada");
    assert_eq!(form.window.host.commands, []);
    form.deliver(PlatformEvent::CloseRequested);
    assert_eq!(form.window.host.commands, [WindowCommand::Raise]);
    // The user minimized the window again without an answer.
    form.deliver(PlatformEvent::CloseRequested);
    assert_eq!(form.window.host.commands, [WindowCommand::Raise; 2]);

    let mut header = Stage::of(header_example::application());
    header.open().state().unsaved = true;
    header.deliver(PlatformEvent::CloseRequested);
    assert_eq!(header.window.host.commands, [WindowCommand::Raise]);
}

#[test]
fn a_close_request_without_a_question_opens_no_window() {
    let mut form = Stage::of(form_example::application());
    form.open().send(PlatformEvent::CloseRequested);
    assert!(form.window.host.exited());
    assert_eq!(form.window.host.commands, []);

    let mut header = Stage::of(header_example::application());
    header.open().send(PlatformEvent::CloseRequested);
    assert!(header.window.host.exited());
    assert_eq!(header.window.host.commands, []);

    // `on_close` alone sends no command: the application did not ask for one.
    let mut editor = Stage::of(editor().on_close(Order::Close));
    editor.open().send(PlatformEvent::CloseRequested);
    assert_eq!(editor.received(), [Order::Close]);
    assert_eq!(editor.window.host.commands, []);
}

#[test]
fn the_header_example_opens_a_window_without_the_title_bar_of_the_system() {
    let (config, _) = parts(header_example::application());
    assert_eq!(config.title, "Header");
    assert_eq!(config.size, Size::new(640.0, 400.0));
    assert_eq!(config.frame, WindowFrame::Custom);
}

/// The button in the title bar and the request of the system end in the same message.
#[test]
fn both_ways_to_close_the_header_example_ask_about_changes() {
    type Header = Stage<Runner<header_example::Header>>;
    type Close = fn(&mut Header);
    fn click(stage: &mut Header, path: &[&str]) {
        let id = WidgetId::from_keys(path.iter().copied());
        let node = stage.driver.ui.layout().get(&id);
        let rect = node.unwrap_or_else(|| panic!("no widget {path:?}")).rect;
        let middle = Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        for event in pointer(middle) {
            stage.send(event);
        }
    }
    let ways: [(&str, Close); 2] = [
        ("the button", |stage| {
            click(stage, &["window", "title-bar", "buttons", "close"]);
        }),
        ("the system", |stage| {
            stage.send(PlatformEvent::CloseRequested);
        }),
    ];
    // The system draws the buttons on macOS.
    let first = usize::from(cfg!(target_os = "macos"));
    for (way, close) in ways.into_iter().skip(first) {
        let mut stage = Stage::of(header_example::application());
        close(stage.open());
        assert!(stage.window.host.exited(), "{way}: nothing to lose");

        let mut stage = Stage::of(header_example::application());
        click(stage.open(), &["window", "content", "edit"]);
        assert!(stage.state().unsaved);
        close(&mut stage);
        assert!(!stage.window.host.exited(), "{way}: the changes are lost");
        let painted = dump_display_list(stage.painted.as_ref().expect("a frame"));
        assert!(painted.contains("Discard the changes?"), "{way}");
        click(&mut stage, &["question", "body", "answers", "keep"]);
        assert!(!stage.state().asking && !stage.window.host.exited());

        // It asks again, and the answer closes the window.
        close(&mut stage);
        assert!(stage.state().asking && !stage.window.host.exited(), "{way}");
        click(&mut stage, &["question", "body", "answers", "discard"]);
        assert!(stage.window.host.exited(), "{way}: not discarded");
    }
}

fn window_example() -> Application<window_example::Window> {
    window_example::application().expect("a valid icon")
}

#[test]
fn the_window_example_opens_with_a_minimum_and_an_icon() {
    let (config, _) = parts(window_example());
    assert_eq!(config.min_size, Some(Size::new(320.0, 200.0)));
    let icon = config.icon.expect("an icon");
    assert_eq!((icon.width(), icon.height()), (64, 64));
    let pixel = |x: usize, y: usize| &icon.rgba()[(y * 64 + x) * 4..][..4];
    assert_eq!(pixel(0, 0), [0; 4], "the corner is not transparent");
    assert_eq!(pixel(32, 32), [11, 110, 79, 255]);
}

/// The first view already has the theme of the system, and a change paints the same as a start in that mode.
#[test]
fn the_window_example_follows_the_theme_of_the_system() {
    let start = |system| {
        let mut stage = Stage::of(window_example());
        stage.window.host.set_system_theme(system);
        stage.deliver(resized(WINDOW));
        stage.deliver(PlatformEvent::RedrawRequested);
        stage
    };
    let shown = |stage: &Stage<Runner<window_example::Window>>| {
        let theme = stage.driver.ui.app().theme();
        (theme, stage.painted.clone().expect("a frame"))
    };
    let light = shown(&start(Some(SystemTheme::Light)));
    let dark = shown(&start(Some(SystemTheme::Dark)));
    assert_eq!(light.0, Theme::light());
    assert_eq!(dark.0, Theme::dark());
    assert_ne!(light.1, dark.1, "the first frame ignores the theme");

    let mut stage = start(None);
    assert_eq!(shown(&stage).0, Theme::light(), "no answer is not dark");
    for (theme, expected) in [
        (SystemTheme::Dark, &dark),
        (SystemTheme::Light, &light),
        (SystemTheme::Dark, &dark),
    ] {
        stage.send(PlatformEvent::system_theme_changed(theme));
        assert!(shown(&stage) == *expected, "after a change to {theme:?}");
    }
}

/// Keeps what `UiCx::system_theme` said in the start message.
#[derive(Default)]
struct AsksAtStart(Option<SystemTheme>);

impl Ui for AsksAtStart {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        self.0 = cx.system_theme();
    }

    fn view(&self) -> Element<()> {
        Element::label("theme")
    }
}

#[test]
fn the_start_message_can_read_the_theme_of_the_system() {
    let mut stage = Stage::of(Application::new("Asks", AsksAtStart::default()).on_start(()));
    stage.window.host.set_system_theme(Some(SystemTheme::Dark));
    stage.open();
    assert_eq!(stage.state().0, Some(SystemTheme::Dark));
}

#[test]
fn the_screens_example_has_a_shortcut_for_each_screen_and_for_the_theme() {
    use screens_example::Screen::{Home, Settings};
    let mut stage = Stage::of(screens_example::application());
    stage.open();
    for (text, screen) in [("2", Settings), ("1", Home), ("2", Settings)] {
        stage.chord(character(text), CTRL);
        assert_eq!(stage.state().screen, screen, "after Ctrl+{text}");
    }
    stage.key(Key::Named(NamedKey::F2));
    assert!(stage.state().dark, "F2 changed nothing");
    assert_eq!(stage.state().screen, Settings);
}

#[test]
fn the_workspace_example_has_a_shortcut_to_save_reset_and_load_the_layout() {
    use crate::widgets::DockAction::Close;
    let application = workspace_example::application().expect("the first layout");
    let mut stage = Stage::of(application);
    stage.open();
    let first = stage.state().tree.to_spec();
    let close = workspace_example::Msg::Dock(Close("build".into()));
    stage.state().update(close);
    let changed = stage.state().tree.to_spec();
    assert_ne!(changed, first);

    stage.chord(character("s"), CTRL);
    stage.chord(character("r"), CTRL);
    assert_eq!(stage.state().tree.to_spec(), first, "after Ctrl+R");
    stage.chord(character("l"), CTRL);
    assert_eq!(stage.state().tree.to_spec(), changed, "after Ctrl+L");
}
