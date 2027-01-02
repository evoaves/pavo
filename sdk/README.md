# Pavo SDK

The official SDK for building native applications with Pavo, in Rust.

The SDK is the single entry point for application developers. It sits on top of
[pavo-ui](../ui/README.md) (widgets, layout, themes, interaction), which sits on top of
[pavo-engine](../engine/README.md) (GPU rendering, platform, runtime).

**Status: 1.15.0.** The API follows Semantic Versioning, also where the documentation says "experimental" (see
[API-POLICY.md](API-POLICY.md#versioning)). Nothing is on crates.io. The SDK
offers a curated prelude, the first part of the fluent API (constructors, text roles, button tones and layout helpers) and the first part
of the application facade (window, title, shortcuts, start and close, error reports, several screens, the theme of the
system, and copy, cut and paste in text fields). The size limits and the icon of the window, and the theme of the system,
were checked in a real window on Windows 11 only, on an earlier development build. The clipboard has been tested without a window only, not with the
clipboard of an operating system, except that a screenshot was pasted on one Windows 11 machine. The dialogs of the system for files and folders are behind the Cargo feature `file-dialog`
([how to use them](docs/GUIDE.md#choosing-files-and-folders)), the icon in the system tray behind `tray`
([how to use it](docs/GUIDE.md#an-icon-in-the-system-tray)), notifications of the system behind `notifications`
([how to use them](docs/GUIDE.md#a-notification-of-the-system)), one running copy behind `single-instance`
([how to use it](docs/GUIDE.md#one-running-copy)), and opening a file in the default application or a link in the browser behind `open-file`
([files](docs/GUIDE.md#opening-a-file-in-another-application), [links](docs/GUIDE.md#opening-a-link-in-the-browser)). See [ROADMAP.md](ROADMAP.md).

## Requirements

- Rust 1.101.0 or newer, with edition 2024. Only 1.101.0 is tested, and Cargo refuses an older one.
- A GPU driver for Vulkan, DirectX 12 or Metal, or a software adapter, and fonts of the system. For Linux without a GPU,
  [the guide](docs/GUIDE.md#before-you-start) lists the packages that CI installs.

## Quick start

New here? [docs/GUIDE.md](docs/GUIDE.md) goes from `cargo new` to an application with tabs, a list that scrolls, a dialog,
a timer and a thread.

Add the SDK from the repository. It is the only dependency that you need:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.15.0" }
```

The package is called `pavo-sdk`. The library inside it is called `pavo`, so that is the name you write in code:

```rust,no_run
use pavo::prelude::*;

#[derive(Clone)]
enum Msg {
    Increment,
}

struct Counter {
    count: u32,
}

impl Ui for Counter {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Increment => self.count += 1,
        }
    }

    fn view(&self) -> Element<Msg> {
        column([
            label(format!("Count: {}", self.count)).title(),
            button("Increment", Msg::Increment)
                .primary()
                .with_key("increment"),
        ])
        .padding(Insets::all(16.0))
        .gap(8.0)
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Counter", Counter { count: 0 })
        .size(480.0, 320.0)
        .run()
}
```

- The state lives in your type, widgets emit a `Msg`, `update` changes the state, and `view` describes the
  whole interface again from it.
- Give interactive elements a key with `with_key`: focus and other widget state follow the key when the tree
  changes.

- `column`, `label`, `.title()` and `.primary()` are short forms of pavo-ui constructors and builders. They build the
  same tree, so the long forms, such as `.padding(Insets::all(16.0))`, mix with them.

## Examples

In the directory `sdk` of a copy of this repository, for example `cargo run -p pavo-sdk --example form`:

| Example | What it shows |
|---|---|
| [`hello`](crates/pavo-sdk/examples/hello.rs) | The smallest application, with the long forms of pavo-ui |
| [`counter`](crates/pavo-sdk/examples/counter.rs) | Buttons, and the fluent API |
| [`form`](crates/pavo-sdk/examples/form.rs) | Text fields, Ctrl+S, a title that shows unsaved changes, and a question before the window closes |
| [`screens`](crates/pavo-sdk/examples/screens.rs) | Two screens, reached with buttons and shortcuts, and a theme that the user changes |
| [`fonts`](crates/pavo-sdk/examples/fonts.rs) | A box to pick a font of the system, at first only the monospaced ones, and a preview with Vietnamese text |
| [`header`](crates/pavo-sdk/examples/header.rs) | A title bar that the application draws |
| [`window`](crates/pavo-sdk/examples/window.rs) | An icon and a smallest size for the window, and the light or dark mode of the system |
| [`single`](crates/pavo-sdk/examples/single.rs) | One running copy: a second start gives its files to the open window. Needs `--features single-instance` |
| [`settings`](crates/pavo-sdk/examples/settings.rs) | Checkboxes, one of them for all others, and a picture that follows them |
| [`meter`](crates/pavo-sdk/examples/meter.rs) | A meter that the application draws itself, in a `Canvas` |
| [`chart`](crates/pavo-sdk/examples/chart.rs) | A line chart with an icon, drawn with paths in a `Canvas` |
| [`model`](crates/pavo-sdk/examples/model.rs) | A cube and a ball in 3D with a picture on them, which the user turns and zooms |
| [`files`](crates/pavo-sdk/examples/files.rs) | A table of 5000 files with columns that the user sizes and sorts, beside a pane with details |
| [`chat`](crates/pavo-sdk/examples/chat.rs) | Messages of different heights that stay at the newest one, text that can be selected, a context menu and a tooltip |
| [`markdown`](crates/pavo-sdk/examples/markdown.rs) | A conversation in Markdown whose newest answer arrives in parts, with links, code blocks, a table and a button that copies a message; with `--features open-file` its web links open in the browser |
| [`workspace`](crates/pavo-sdk/examples/workspace.rs) | Panels in tabs that the user drags, splits and closes, and a layout that is saved and reset |
| [`open`](crates/pavo-sdk/examples/open.rs) | A button that opens a film or a document in the application of the system for it, and refuses every kind that is not in its list; run it with `--features open-file` |
| [`tray`](crates/pavo-sdk/examples/tray.rs) | A timer whose window hides in the system tray; run it with `--features tray` |
| [`notify`](crates/pavo-sdk/examples/notify.rs) | A reminder that comes as a notification of the system; run it with `--features notifications` |
| [`tree`](crates/pavo-sdk/examples/tree.rs) | A tree of files whose rows act as buttons, with icon buttons inside. A file can be dragged into another folder |
| [`todo`](crates/pavo-sdk/examples/todo.rs) | The application of [the guide](docs/GUIDE.md): tabs, a list that scrolls, a dialog, a timer, a thread and the clipboard |

The tests run all of them but `hello` without a window. `window` and `workspace` were checked by hand in a real window on
Windows 11, on an earlier development build, and so was the question of `form` in a minimized window
([steps 1 to 3](docs/CHECK-RAISE.md)). The others were not checked.

## Application

`Application` opens the window of a `Ui` and takes care of what surrounds it. Its title can follow the state:

```rust,no_run
# use pavo::prelude::*;
# struct Counter { count: u32 }
# impl Ui for Counter { type Msg = (); fn update(&mut self, (): ()) {} fn view(&self) -> Element<()> { label("") } }
fn main() -> Result<(), pavo::Error> {
    Application::new("Counter", Counter { count: 0 })
        .size(480.0, 320.0)
        .title(|counter| format!("Counter: {}", counter.count))
        .run()
}
```

Without any of this, `run(WindowConfig::new("Counter", Size::new(480.0, 320.0)), counter)` opens a window for the same
`Ui` and does nothing else.

Shortcuts, the start and the close button send a message, like a widget does:

```rust,no_run
use pavo::app::UiCx;
use pavo::prelude::*;

#[derive(Clone)]
enum Msg {
    Open,
    Save,
    Close,
}

#[derive(Default)]
struct Notes {
    status: &'static str,
}

impl Ui for Notes {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Open => self.status = "Opened",
            Msg::Save => self.status = "Saved",
            Msg::Close => {} // handled in `on_message`
        }
    }

    // Only for messages that need the window; the others go to `update`.
    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Close => cx.exit(), // or ask about unsaved work first
            msg => self.update(msg),
        }
    }

    fn view(&self) -> Element<Msg> {
        column([label(self.status), button("Save", Msg::Save)])
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Notes", Notes::default())
        .on_start(Msg::Open)
        .shortcut("Ctrl+S", Msg::Save)
        .on_close(Msg::Close)
        .run()
}
```

- `on_start` sends its message once, before the first `view`.
- A shortcut works wherever the focus is, also in a text field. A single letter, such as `"N"`, is rejected, because it
  could not be typed any more. `run` returns an error for a chord that is wrong or used twice.
- `.focus_escape("Ctrl+Shift+F7")`, experimental, changes the chord that takes the focus out of a widget that keeps Tab, such
  as a terminal. The default is Ctrl+Shift+F6.
- With `on_close` the window stays open until the application calls `cx.exit()`. A minimized window draws nothing, so when
  you ask about unsaved work, also call `cx.window_command(WindowCommand::Raise)`, with `pavo::app::WindowCommand`: it opens
  the window. Not every system allows that, and Wayland never does, so let the `.title(..)` ask too: the task bar shows it.
  The examples `form` and `header` do both. Checked by hand with `form` on one Windows 11 machine, closing from the preview in the task bar; `header` was not checked.

`Application` reports a view that cannot be shown, for example because two children have the same key, on standard error.
`.on_error(..)` sends the reports somewhere else, which
[a release for Windows](docs/GUIDE.md#a-release-for-windows) needs. With `run` they are lost. To tell rejected views apart,
match on the `pavo::app::UiError` (experimental) in `pavo::Error::View`, not on the text.

### Several screens

Keep the current screen in the state, and put each one into `screen` with a key of its own:

```rust,no_run
# use pavo::prelude::*;
# enum Screen { Home, Settings }
# struct App { screen: Screen }
# impl App { fn home(&self) -> Element<()> { label("") } fn settings(&self) -> Element<()> { label("") } }
# impl Ui for App { type Msg = (); fn update(&mut self, (): ()) {}
fn view(&self) -> Element<()> {
    match self.screen {
        Screen::Home => screen("home", self.home()),
        Screen::Settings => screen("settings", self.settings()),
    }
}
# }
```

Without it, a screen of the same shape inherits the focus and the scroll position of the one before, so the user types
into a field that nobody chose. The key is part of the path to a widget: `cx.focus` takes
`WidgetId::from_keys(["settings", "name"])` for the field `"name"` of the settings.

### Window options and the theme of the system

`.min_size(320.0, 200.0)` stops the user from making the window smaller, `.resizable(false)` keeps its size fixed, and
`.icon(image)` takes a square `DecodedImage` of 16 to 256 pixels. `.msaa(Msaa::Auto)` smooths the
[paths in a canvas](#drawing-of-your-own). `.material(WindowMaterial::Mica)`, with `pavo::app::WindowMaterial`, shows the
material of Windows 11 behind the view, if the theme has the light or dark mode of the system; elsewhere the window keeps its background. All five are experimental. A value that cannot be used is an error of `run`.

`cx.system_theme()` returns the light or dark mode of the system. Keep it in the state, and let `theme` answer with it:

```rust,no_run
use pavo::app::{EventFlow, PlatformEvent, SystemTheme, UiCx};
use pavo::prelude::*;

#[derive(Default)]
struct App {
    dark: bool,
}

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    // `Resized` comes before the first view, and `SystemThemeChanged` when the user changes the mode.
    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if let PlatformEvent::Resized { .. } | PlatformEvent::SystemThemeChanged { .. } = event {
            self.dark = cx.system_theme() == Some(SystemTheme::Dark);
            cx.request_redraw();
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<()> {
        label("Hello")
    }

    fn theme(&self) -> Theme {
        if self.dark { Theme::dark() } else { Theme::light() }
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("App", App::default()).min_size(320.0, 200.0).run()
}
```

`None` means that the system does not tell its mode, as always on Linux. The example
[`window`](crates/pavo-sdk/examples/window.rs) adds an icon.

### A title bar of your own

`WindowFrame::Custom` opens a window without the title bar of the system. The application draws one with ordinary widgets.
Two of them, both experimental, know the window: `window_drag` turns a `row` or a `column` into a title bar, and
`Element::window_buttons` makes the three buttons:

```rust,no_run
use pavo::app::{UiCx, WindowFrame};
use pavo::prelude::*;
use pavo::widgets::WindowButtons;

#[derive(Clone)]
enum Msg {
    Close,
}

struct App;

impl Ui for App {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Close => cx.exit(), // or ask about unsaved work first
        }
    }

    fn view(&self) -> Element<Msg> {
        let title_bar = row([
            label("App").fill_width(),
            Element::window_buttons(WindowButtons::new()).with_key("buttons"),
        ])
        .fill_width()
        .height(Length::Fixed(40.0))
        .align_center()
        .window_drag(true);
        column([title_bar.with_key("title-bar"), label("Hello")]).fill()
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("App", App)
        .size(640.0, 400.0)
        .frame(WindowFrame::Custom)
        .on_close(Msg::Close)
        .run()
}
```

- The bar moves the window once the pointer has gone 4 dp with the button held. A double click maximizes the window or
  restores it, and the right button opens the menu of the system, where there is one: on Windows and Wayland. A button, a
  field or another widget with its own input inside the bar keeps its clicks.
- The three buttons need no message. The close button asks like the system does, for example with Alt+F4: the application gets
  the message of `on_close`, and without `on_close` the window closes. `cx.exit()` closes at once and asks nobody. When you ask
  about unsaved work, send `WindowCommand::Raise` with the question.
- Both work while an `Element::modal` is open, except where the dialog itself covers them. An open menu or popup takes the
  click first.
- A screen reader says "Minimize", "Maximize" or "Restore", and "Close"; `WindowButtons::with_names` takes other words.
- **On macOS** the system keeps its own three buttons at the top left, over the view, and `window_buttons` is empty. Leave about
  80 dp free there. This was not checked on a Mac.
- The Snap Layouts panel of Windows 11 does not appear over the maximize button.
- `.title(..)` still sets the title that the task bar shows. Your title bar draws its own text.
- On Windows and Linux the outer 4 logical pixels of the window change its size, also at the top of the title bar, so keep
  small buttons out of them.
- For a title bar that works in another way, send the commands yourself with `cx.window_command`.

The example [`header`](crates/pavo-sdk/examples/header.rs) has such a title bar and asks about unsaved changes. None of this was
tried in a real window yet.

### Asking for attention

`cx.window_command(WindowCommand::RequestAttention)`, experimental, tells the user that something is ready while another
application is in use, for example at the end of a long task. It does not take the focus:

```rust
use pavo::app::{EventFlow, PlatformEvent, UiCx, WindowCommand};

/// For `Ui::on_platform_event`: a thread woke the application because its work is done.
fn work_is_done(event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
    if let PlatformEvent::Woken = event {
        cx.window_command(WindowCommand::RequestAttention);
        cx.request_redraw();
    }
    EventFlow::Continue
}
```

The system shows it in its own way: Windows and most desktops with X11 mark the button in the task bar, macOS bounces the icon
in the Dock once, and on Wayland it depends on the desktop. It ends when the window gets the focus. In a window that has
the focus already, and on Android, iOS and the web, nothing happens. None of this was tried on a real desktop yet.

### Tables and split panes

`Element::table` and `Element::split_pane` have no short form. The application keeps the sizes, and gets all of them in one
message when the user has moved a splitter:

```rust
use std::sync::Arc;

use pavo::prelude::*;
use pavo::widgets::{Pane, RowHeight, SplitPane, Table, TableColumn, TableRow, VirtualList, VirtualRow};

#[derive(Clone)]
enum Msg {
    Panes(Vec<f32>),
    Columns(Vec<f32>),
    Select(usize),
}

fn files(panes: &[f32; 2], columns: &[f32; 2], names: &Arc<[String]>) -> Element<Msg> {
    let (keys, names) = (Arc::clone(names), Arc::clone(names));
    let rows = VirtualList::new(
        names.len(),
        RowHeight::Fixed(28.0),
        move |i| keys[i].as_str().into(),
        move |i| VirtualRow::Cells(TableRow::new(names[i].as_str(), [names[i].as_str(), "2 KB"], Msg::Select(i))),
    );
    let columns = vec![
        TableColumn::fill("Name", columns[0]),
        TableColumn::fixed("Size", columns[1]),
    ];
    let table = Element::table(Table::new(columns, rows, Msg::Columns));
    let panes = vec![Pane::fixed(label("Folders"), panes[0]), Pane::fill(table, panes[1])];
    Element::split_pane(SplitPane::row(panes, Msg::Panes))
}
```

Only the rows near the visible part are built. Keep the data in an `Arc`: the two closures own what they read, and `view`
only borrows the state, so a `Vec` would be copied in full each time the view is built. `splitter_key` and `table_rows_id`
lead to the splitters and to the rows, for `cx.focus`. `cx.scroll_to_row` shows a row that you choose; see
[the guide](docs/GUIDE.md#scrolling-to-a-row).

### Chats and logs

Rows as tall as their content come from `RowHeight::Estimated` with `VirtualRow::content`. A scroll area with `follow_end` stays
at its end while rows are added, until the user scrolls back:

```rust
use std::sync::Arc;

use pavo::app::{UiCx, WidgetId};
use pavo::prelude::*;
use pavo::widgets::{RichText, RowHeight, VirtualList, VirtualRow};

#[derive(Clone)]
enum Msg {
    AtEnd(bool), // keep it in the state, to show a button "Latest"
}

struct Message {
    id: u64, // never used again
    text: RichText,
}

fn chat(messages: &Arc<Vec<Message>>) -> Element<Msg> {
    let key = |message: &Message| message.id.to_string();
    let (keys, rows) = (Arc::clone(messages), Arc::clone(messages));
    let list = VirtualList::new(
        rows.len(),
        RowHeight::Estimated(40.0), // a guess, for rows that were never in view
        move |i| key(&keys[i]).into(),
        move |i| VirtualRow::content(key(&rows[i]), Element::rich_text(rows[i].text.clone())),
    );
    Element::scroll_view(vec![Element::virtual_list(list).with_key("messages")])
        .fill()
        .follow_end(true)
        .on_end_change(Msg::AtEnd)
        .with_key("chat")
}

// For the button, and for a message that the user sends.
fn show_latest(cx: &mut UiCx<'_>) {
    cx.scroll_to_end(&WidgetId::from_keys(["chat"]));
}
```

- Take the key of a row from the data, not from its position. Then the row that the user reads stays in place when others are
  added above it.
- The user can select and copy the text of an `Element::rich_text`. `Element::on_context_menu` and `Element::menu` make a menu
  for it, with `cx.selected_text` and `cx.select_all_text`.
- `Element::markdown` shows a message written in Markdown, also while it is still arriving; see
  [the guide](docs/GUIDE.md#markdown).
- `on_press` makes a whole `row` or `column` act as one button, and `selected` shows the choice; see
  [the guide](docs/GUIDE.md#rows-that-act-as-buttons).
- `Element::icon_button` is a button that shows only an icon, one of `Icon` or a path of your own, and `IconButton::copying` one
  that copies a text; see [the guide](docs/GUIDE.md#buttons-with-only-an-icon).
- `Element::on_drag` (or `on_drag_filter_map`, which sends a message only when you want one) lets the user drag an
  element, and `Element::drop_target` marks where to. `ListItem::on_drag` and `TableRow::on_drag` do it for a row of a list or
  a table; see [the guide](docs/GUIDE.md#dragging-an-element).
- `Element::tooltip("..")` shows a short text when the pointer rests on an element. Touch users do not see it.

The example [`chat`](crates/pavo-sdk/examples/chat.rs) has the parts of a conversation. The names are experimental. Pressing
rows, columns and icon buttons and dragging a file onto a folder were tried with a mouse in a real window, on one Windows 11
machine. The rest was not checked on a real window.

### Docks

`Element::dock` has no short form. A dock is nested splits whose cells are groups of tabs. The application keeps the
layout, a `DockTree`, and applies what the user asks for, or ignores it to refuse:

```rust
use pavo::prelude::*;
use pavo::widgets::{Dock, DockAction, DockError, DockSide, DockTab, DockTarget, DockTree, WidgetKey};

#[derive(Clone)]
enum Msg {
    Dock(DockAction),
}

/// Two files in one group, and a log below them.
fn layout() -> Result<DockTree, DockError> {
    let mut tree = DockTree::new(["main.rs", "lib.rs"].map(WidgetKey::new))?;
    tree.insert(WidgetKey::new("log"), DockTarget::Edge(DockSide::Bottom))?;
    Ok(tree)
}

fn update(tree: &mut DockTree, Msg::Dock(action): Msg) -> Result<(), DockError> {
    tree.apply(action).map(|_| ())
}

fn view(tree: &DockTree) -> Element<Msg> {
    let tab = |panel: &WidgetKey| DockTab::new(panel.as_str()).closable(true);
    Element::dock(Dock::new(tree, tab, |panel| label(panel.as_str()), Msg::Dock))
}
```

The user selects and closes tabs, moves splitters, and moves a tab to another place, by dragging it or, with a tab bar
focused, with Ctrl+Shift+Left/Right or Alt+Shift+arrow. A move arrives as `DockAction::Move`, and `apply` does it like the
others. Dragging was checked in a real window on Windows 11, moving tabs with the keyboard was not. `to_spec` and
`from_spec` of the tree save and read the layout, and `dock_tabs_key` and `dock_panel_key` lead to the tabs and panels, for
`cx.focus`.

### Status badges

A tab of a tab bar or of a dock can show its state: an icon, an optional short text and a colour of the theme. The last
argument of `StatusBadge::new` is the name of the state. It is not drawn; a screen reader says it after the title of the tab. Give
different states different icons, because colour alone does not tell them apart:

```rust
use pavo::prelude::*;
use pavo::theme::ColorRole;
use pavo::widgets::{DockTab, Icon, StatusBadge, Tab, TabBar};

fn failed() -> StatusBadge {
    StatusBadge::new(Icon::StatusError, ColorRole::Error, "Failed").text("3")
}

fn bar() -> Element<()> {
    Element::tab_bar(TabBar::new(vec![Tab::new("build", "Build", ()).status(failed())]))
}

fn dock_tab() -> DockTab {
    DockTab::new("Build").status(failed())
}
```

### Checkboxes

`Element::checkbox` has no short form. The application keeps the state, and the message says that the user wants to change
it:

```rust
use pavo::prelude::*;
use pavo::widgets::{CheckState, Checkbox};

#[derive(Clone)]
enum Msg {
    ToggleAll,
    ToggleSound,
}

fn settings(sound: bool, all: CheckState) -> Element<Msg> {
    column([
        Element::checkbox(Checkbox::new("All", all, Msg::ToggleAll)).with_key("all"),
        Element::checkbox(Checkbox::new("Sound", sound, Msg::ToggleSound)).with_key("sound"),
    ])
    .align(Align::Start)
}
```

- The state is a `bool` or a `CheckState`. `CheckState::Mixed` is for a box that stands for several others, when only some
  of them are on.
- Send a message that says "change it", without the new value: two clicks before the next `view` send the same message.
- The whole element can be clicked, not only the box and its text. `Align::Start` keeps it as wide as its text.

### Switches, sliders, radio groups and progress bars

These have no short form either, and their names are experimental. The application keeps every value:

```rust
use pavo::prelude::*;
use pavo::widgets::{ProgressBar, RadioGroup, Slider, Switch};

#[derive(Clone)]
enum Msg {
    ToggleWifi,
    Volume(f64),
    Quality(usize),
}

fn settings(wifi: bool, volume: f64, quality: Option<usize>, done: f32) -> Element<Msg> {
    column([
        Element::switch(Switch::new("Wi-Fi", wifi, Msg::ToggleWifi)).with_key("wifi"),
        Element::slider(Slider::new(volume, Msg::Volume).range(0.0, 100.0).step(5.0)).with_key("volume"),
        Element::radio_group(RadioGroup::new(["Low", "High"], quality, Msg::Quality)).with_key("quality"),
        Element::progress_bar(ProgressBar::new(done)), // from 0.0 to 1.0
    ])
    .align(Align::Start)
}
```

- A `Switch` is for a setting that takes effect at once, a `Checkbox` for a choice that is sent with a form. Its message says
  "change it", like that of a checkbox.
- A `Slider` sends each new value while the user drags, not only at the end, so do heavy work later.
- A `Slider` and a `ProgressBar` draw no number and have no label. Put one beside them.
- A `ProgressBar` does not move by itself. Say it in a label when you do not know how long a task takes.

### Select boxes and popups

A `Select` makes two elements: a button for the form, and a menu that goes last into the `stack` at the root, while it is
open. The application keeps the choice and whether the menu is open:

```rust
use pavo::prelude::*;
use pavo::widgets::{MenuItem, Select};

#[derive(Clone)]
enum Msg {
    Open,
    Dismiss,
    Pick(usize), // sets the choice and closes the menu
}

fn view(picked: Option<usize>, open: bool) -> Element<Msg> {
    let mut colour = Select::new("colour", Msg::Open, Msg::Dismiss).placeholder("Pick a colour");
    for (i, name) in ["Red", "Green"].into_iter().enumerate() {
        colour = colour.option(MenuItem::new(name, name, Msg::Pick(i)).selected(picked == Some(i)));
    }
    let mut layers = vec![column([label("Colour"), colour.button()]).align(Align::Start)];
    if open {
        layers.push(colour.menu());
    }
    stack(layers)
}
```

- The key, here `"colour"`, must be the only one of its name in the whole tree: the menu finds its button by it.
- `Element::popup` takes a `Popup::new(anchor, content)` with any element in it, for example a few filters. It goes last into
  the root `stack` too, and `Anchor::Widget` or `Anchor::Point` says where it opens. `Popup::on_dismiss` is the message for
  Escape and a click outside; without it neither closes the popup.

### Fonts and raised cards

`cx.load_font(bytes)` loads a font file and returns a `FontId`, and `cx.system_font("Consolas")` finds a font of the system.
`cx.font_families()` lists all of them [for a font picker](docs/GUIDE.md#let-the-user-pick-a-font).
The theme names the font, with `pavo::theme::FontFamily`. `Element::elevation` raises a card, and `theme.elevation` says what
each level looks like:

```rust
use pavo::prelude::*;
use pavo::theme::{Elevation, FontFamily, FontId, FontWeight};

// `font` comes from `cx.load_font`, for the message of `on_start`.
fn theme(font: Option<FontId>) -> Theme {
    let mut theme = Theme::light();
    if let Some(font) = font {
        theme.typography.family = FontFamily::Font(font);
    }
    theme.typography.title_weight = FontWeight::BOLD;
    theme
}

fn card() -> Element<()> {
    panel([label("Total").title(), label("12")]).elevation(Elevation::Low)
}
```

The guide shows [how to load a font](docs/GUIDE.md#a-font-of-your-own) and
[how to change a level](docs/GUIDE.md#raised-cards). These names are experimental. Not checked on a real window.

### Images

A picture is a texture that the application creates, keeps and destroys. `Element::image` draws it:

```rust
use pavo::app::{DecodeLimits, TextureHandle, UiCx, decode_png};
use pavo::prelude::*;
use pavo::widgets::{Image, ImageFit, ImageSource};

struct Picture {
    texture: TextureHandle,
    width: u32,
    height: u32,
}

// Call it from `on_message`, for example for the message of `on_start`.
fn load(png: &[u8], cx: &mut UiCx<'_>) -> Result<Picture, pavo::Error> {
    let image = decode_png(png, &DecodeLimits::default()).map_err(pavo::Error::Platform)?;
    let texture = cx.create_texture(&image).map_err(pavo::Error::Platform)?;
    Ok(Picture { texture, width: image.width(), height: image.height() })
}

fn show(picture: Option<&Picture>) -> Element<()> {
    let source = match picture {
        Some(picture) => ImageSource::new(picture.texture, picture.width, picture.height),
        None => ImageSource::placeholder(320, 200), // keeps the place while the picture loads
    };
    Element::image(Image::new(source).fit(ImageFit::Cover)).size(320.0, 200.0)
}
```

- The texture can be drawn at once. Whether the GPU accepted it comes later, in `Ui::on_platform_event` as
  `PlatformEvent::TextureStatus`. A texture that failed is not drawn: destroy it, change the state, and call
  `cx.request_redraw()`.
- A window that loses its GPU device creates a new one and sends `PlatformEvent::GpuRestored`. Every earlier
  `TextureHandle` is then invalid: create your textures again there.
- `cx.destroy_texture` gives the memory back, in a window after at least two more frames; dropping the handle does not. `cx.update_texture` changes a part of the picture.
  Neither asks for a frame, so call `cx.request_redraw()` after them.
- A texture call or `decode_png` that fails returns a `pavo::app::EngineError` (experimental). Match on it to tell the
  failures apart, for example `EngineError::InvalidSize(_)` for a picture that is wider than the GPU allows and
  `EngineError::Budget(_)` for a picture that is over the resource budget of the engine, or over the `DecodeLimits` given
  to `decode_png`. A `match` needs an arm for the other variants.
- Decode a large picture on a thread of its own, and wake the application with `cx.proxy()`.
- Only PNG files can be decoded here. For other formats, give the pixels of your decoder to `DecodedImage::from_rgba8`.

### Drawing of your own

For a chart or a meter, `Element::canvas` takes a function that draws rectangles, lines, paths and text with the names of
`pavo::drawing`:

```rust
use pavo::drawing::{DisplayList, Point, Rect, RectPrimitive};
use pavo::prelude::*;
use pavo::widgets::Canvas;

/// One bar for each value, from 0 to 100.
fn chart(values: [u8; 4]) -> Element<()> {
    let canvas = Canvas::new(move |canvas| {
        let Rect { origin, size } = canvas.rect;
        let step = size.width / values.len() as f32;
        let mut list = DisplayList::new();
        for (i, value) in values.into_iter().enumerate() {
            let height = size.height * f32::from(value) / 100.0;
            let corner = Point::new(origin.x + i as f32 * step, origin.y + size.height - height);
            let bar = Rect::new(corner, Size::new(step - 4.0, height));
            list.push_rect(RectPrimitive::new(bar, canvas.theme.colors.primary));
        }
        list
    });
    Element::canvas(canvas.paint_key(u32::from_be_bytes(values).into())).height(Length::Fixed(120.0))
}
```

- Coordinates belong to the window, so start from `canvas.rect.origin`.
- **Give `paint_key` a number that changes with the state you draw.** The function does not run for each frame, and without
  a new key the old picture stays. When the state does not fit into a `u64`, use a `std::hash::DefaultHasher`, as the example
  [`chart`](crates/pavo-sdk/examples/chart.rs) does. It runs by itself when the size, the place or the theme changes, for example.
- A 3D model is drawn in a canvas too, with `DisplayList::push_scene3d` (experimental):
  [the guide](docs/GUIDE.md#a-3d-model) shows how, and what to do when the window lost its GPU device.
- `PathBuilder` makes slanted lines, curves and icons, as the example [`chart`](crates/pavo-sdk/examples/chart.rs) shows. **A path
  that cannot be built is an error**, for example with a value that is not a number: leave it out and draw the rest.
- The edges of a path are jagged. `Application::msaa` with `pavo::app::Msaa::Auto` makes them smooth. While a path is
  drawn, that costs memory of the GPU for the whole window: 31.6 MiB at 1920 x 1080, 56.3 MiB at 2560 x 1440, and twice as
  much where a pixel has 8 bytes instead of 4. Not checked on a real window. The check mark of a checked `Checkbox` is a
  path too, so with `Auto` a window that shows one pays this memory even without a canvas.
- [ARCHITECTURE.md](docs/ARCHITECTURE.md#what-a-canvas-can-draw) says what is left out, and why.
- To zoom or move the picture with the wheel, match on the `pavo::app::ScrollDelta` (experimental) in
  `CanvasEvent::Scroll`: `Lines { x, y }` from a mouse wheel, `Points { x, y }` from a touchpad.
- `canvas.text_size(text, &style)` measures a text, to centre it or align it to the right, and `canvas.cell_size(&style)` one
  character, for a grid of characters.
- A canvas that can have the focus gets a focus ring from Pavo. To draw your own, turn that one off and ask
  `canvas.focus_visible` (experimental). It is true after the Tab key and false after a click (a focus set with `cx.focus` is visible unless the last input was the pointer, so also at the start), by the rules of all other
  widgets, and the function runs again when it changes, without a new `paint_key`. Outside a painter, for example in
  `on_message`, `cx.focus_visible()` (experimental) answers the same for the widget that has the focus:

  ```rust
  use pavo::drawing::{DisplayList, RectPrimitive};
  use pavo::prelude::*;
  use pavo::theme::Color;
  use pavo::widgets::Canvas;

  fn dial() -> Element<()> {
      let canvas = Canvas::new(|canvas| {
          let mut list = DisplayList::new();
          if canvas.focus_visible {
              let ring = RectPrimitive::new(canvas.rect, Color::new(0.0, 0.0, 0.0, 0.0));
              list.push_rect(ring.rounded(12.0).bordered(2.0, canvas.theme.colors.focus_ring));
          }
          list
      });
      Element::canvas(canvas.focusable(true)).focus_ring(false).with_key("dial")
  }
  ```
- A screen reader does not find what a canvas draws, only the name that `accessible_name` gives it. Say what matters in a
  label too, as the example
  [`meter`](crates/pavo-sdk/examples/meter.rs) does.

### Screen readers

On Windows, a screen reader finds the controls of the window with their state, their text and the focus, without any code of
yours. Give a name to what shows no words of its own, because the label beside it is another element:

```rust
use pavo::prelude::*;

fn name_field(name: &str) -> Element<String> {
    column([
        label("Name"),
        input(name, |text| text).accessible_name("Name"),
    ])
}
```

- Name text fields, select boxes, sliders, progress bars, lists, tables and dialogs, and an image or a canvas that says something.
  A button has its label as its name; an `Element::icon_button` has the name it was made with.
- `accessible_description` adds a sentence that is read after the name.
- **No one has listened to it with a real screen reader yet**, except to a trial version for a short time with Narrator. The
  [steps](../engine/docs/CHECK-ACCESSIBILITY.md) say what to try. On other systems a screen reader finds nothing.
- Other programs of the user can read what a screen reader can read. A masked text field gives them dots only.
- Every program contains data of Unicode and lists of fonts, a program for Windows also parts of AccessKit and Chromium, and a
  program for macOS with the feature `file-dialog` also `rfd`: ship [`THIRD_PARTY_NOTICES.md`](../engine/THIRD_PARTY_NOTICES.md)
  with it. That file covers only those parts; the notices of all other crates are yours to collect, on every system, for example
  with `cargo about`.

## Fluent API

| Group | Short forms |
|---|---|
| Constructors | `column`, `row`, `stack`, `panel`, `label`, `button`, `input`, `textarea`, and [`screen`](#several-screens) |
| Text roles | `.headline()`, `.title()`, `.body()`, `.caption()`, `.mono()` |
| Button tones | `.primary()`, `.secondary()`, `.danger()`, `.ghost()` |
| Layout | `.size(w, h)`, `.fill_width()`, `.fill_height()`, `.padding_xy(x, y)`, `.align_center()`, `.justify_center()`, `.justify_between()` |

Containers take their children as an array, a `Vec` or an iterator: `column(self.names.iter().map(label))`.

Not there yet: `.width(320.0)`, `.height(48.0)`, `.padding(16.0)` and `.center()`. [docs/FLUENT-GAP.md](docs/FLUENT-GAP.md)
says what each is waiting for and what to write today.

## Platforms

CI builds and tests on Windows and Linux, and checks that the code compiles for macOS, where it was never run. macOS and
Android are a direction, not a commitment.

## Documents

- [docs/GUIDE.md](docs/GUIDE.md): your first application, step by step.
- [ROADMAP.md](ROADMAP.md): milestones and their state.
- [API-POLICY.md](API-POLICY.md): stability, deprecation, re-exports, upstream crates and the compatibility table.
- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md): the layers and what belongs in each.
- [docs/FLUENT-GAP.md](docs/FLUENT-GAP.md): what the fluent API needs from each layer, and the state of each method.
- [docs/P2-DESIGN.md](docs/P2-DESIGN.md): the design of the application facade.
- [docs/MUTATIONS.md](docs/MUTATIONS.md): deliberate mistakes in the SDK and the tests that catch them.
- [CHANGELOG.md](CHANGELOG.md)

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your
option, like pavo-ui and pavo-engine. The crate is still `publish = false`: nothing is published
to crates.io yet.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in this repository by you,
as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
