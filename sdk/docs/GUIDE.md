# Your first application

This guide builds a list of tasks: a field and a button, checkboxes, a list that scrolls, tabs, a question before
something is removed, a light and a dark theme, a timer, work on a thread and the clipboard. The finished program is
the example [`todo`](../crates/pavo-sdk/examples/todo.rs). It uses only the standard library and the SDK, so you can also
copy it into `src/main.rs` and change it from there.

Every Rust block here is compiled by the tests, and other tests click and type in `todo` without a window. Nobody has
checked it in a real window yet.

- [Before you start](#before-you-start)
- [A new project](#a-new-project)
- [Step 1: a field, a button and a list](#step-1-a-field-a-button-and-a-list)
- [Step 2: checkboxes with keys](#step-2-checkboxes-with-keys)
- [Step 3: a list that scrolls](#step-3-a-list-that-scrolls)
- [Step 4: tabs](#step-4-tabs)
- [Step 5: a question in front of the page](#step-5-a-question-in-front-of-the-page)
- [Step 6: a light and a dark theme](#step-6-a-light-and-a-dark-theme)
- [Outside the view](#outside-the-view): timers, threads and the clipboard
- [Test your application](#test-your-application)
- [A release for Windows](#a-release-for-windows)
- [Build settings](#build-settings)
- [When something goes wrong](#when-something-goes-wrong)

## Before you start

- **Rust 1.101.0**, with edition 2024. It is the only version that is tested. A later one probably works; Cargo refuses
  an older one. `rustup toolchain install 1.101.0` installs it.
- **A GPU driver** for Vulkan, DirectX 12 or Metal, or an adapter in software: WARP, which is part of Windows, or
  lavapipe on Linux.
- **Fonts of the system.** Windows and desktop Linux have them. A container or a server often has none.

CI builds the SDK on Ubuntu without installing more packages. To draw, on a machine without a GPU, it installs these:

```sh
sudo apt-get install mesa-vulkan-drivers libvulkan1 fonts-dejavu-core fonts-noto-core
```

CI opens no window. macOS is not tested.

## A new project

```sh
cargo new tasks
cd tasks
rustup override set 1.101.0
```

The SDK is not on crates.io. Name its repository and the tag of a release in `Cargo.toml`, so that the file ends like
this:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.17.0" }
```

The package is `pavo-sdk`, and the name in code is `pavo`. A later 1.x release does not break your program:
the versions follow [Semantic Versioning](../API-POLICY.md#versioning). The [changelog](../CHANGELOG.md) says what changed when
you move to another tag.

`cargo run` builds and starts the program. The first build compiles the renderer and all it needs, which took about
two minutes on one Linux machine. Later builds compile your own code only. Keep the `Cargo.lock` that Cargo writes: it
holds the versions that worked.

## Step 1: a field, a button and a list

An application is a type that implements `Ui`. It has four parts:

- **the state**: the fields of your type. All that the window shows comes from it;
- **`Msg`**: what the user can do. A widget does not change the state, it sends a message;
- **`update`**: changes the state for a message;
- **`view`**: describes the whole window from the state. It runs again after every message, so there is nothing to
  keep up to date by hand.

Put this into `src/main.rs`:

```rust,no_run
use pavo::prelude::*;
use pavo::widgets::TextInput;

#[derive(Clone)]
enum Msg {
    Draft(String),
    Add,
}

#[derive(Default)]
struct Todo {
    draft: String,
    tasks: Vec<String>,
}

impl Ui for Todo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Draft(text) => self.draft = text,
            Msg::Add => {
                let text = std::mem::take(&mut self.draft);
                if !text.trim().is_empty() {
                    self.tasks.push(text);
                }
            }
        }
    }

    fn view(&self) -> Element<Msg> {
        let field = TextInput::new(&self.draft, Msg::Draft)
            .placeholder("What is there to do?")
            .on_submit(Msg::Add); // Enter
        column([
            row([
                Element::text_input(field).fill_width().with_key("draft"),
                button("Add", Msg::Add).primary().with_key("add"),
            ])
            .fill_width()
            .gap(8.0)
            .with_key("new"),
            column(self.tasks.iter().map(label)).with_key("list"),
        ])
        .fill()
        .padding(Insets::all(16.0))
        .gap(8.0)
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Tasks", Todo::default())
        .size(560.0, 480.0)
        .run()
}
```

The text of the field is in the state too. Each change arrives as `Msg::Draft` with the new text, and the field shows
what `view` gives it. That is why taking `draft` out of the state empties the field.

`input(&self.draft, Msg::Draft)` is the short form of a field without a placeholder and without `on_submit`.

## Step 2: checkboxes with keys

From here on each block shows only the new part and can be read alone; pasted one after another they are not a
program. [`todo`](../crates/pavo-sdk/examples/todo.rs) has them put together.

A task gets a state of its own, and an id that no other task ever has:

```rust
use pavo::prelude::*;
use pavo::widgets::Checkbox;

#[derive(Clone)]
enum Msg {
    Toggle(u64),
}

struct Task {
    id: u64,
    text: String,
    done: bool,
}

fn toggle(tasks: &mut [Task], Msg::Toggle(id): Msg) {
    if let Some(task) = tasks.iter_mut().find(|task| task.id == id) {
        task.done = !task.done;
    }
}

fn checkbox(task: &Task) -> Element<Msg> {
    Element::checkbox(Checkbox::new(&task.text, task.done, Msg::Toggle(task.id))).with_key(task.id.to_string())
}
```

`with_key` names the widget. The library keeps the focus, the caret and the scroll position of a widget under its key
and the keys of the elements around it. Without a key it counts the position instead. When the first of three tasks
goes away, the second one then takes its position, and the focus with it.

So take a key from something that belongs to the task, not from its index in the list. Keys must differ between the
children of one element; two elements in different places can have the same key.

## Step 3: a list that scrolls

`Element::scroll_view` puts its children below each other and scrolls them:

```rust
use pavo::prelude::*;

fn page(new_task: Element<()>, tasks: Vec<Element<()>>, buttons: Element<()>) -> Element<()> {
    column([
        new_task,
        Element::scroll_view(tasks).fill().with_key("list"),
        buttons,
    ])
    .fill()
}
```

**A scroll view needs a height that does not come from its content.** An element is as high as its content unless you
say something else, and then there is nothing to scroll: the list grows out of the window and pushes the buttons out
too. Three ways to give it a height:

- `.fill()`, as above: what the other children leave. The column around it needs a height as well, so it has `.fill()`
  too. This goes on up to the element that `view` returns;
- `.height(Length::Fixed(200.0))`: always the same;
- `.max_size(Size::new(f32::INFINITY, 200.0))`: as high as the content, up to a limit.

The wheel and the scroll bar work at once. Tab reaches the widgets that are scrolled out and brings them into view. A
scroll view that holds only text needs `.focusable(true)` to scroll with the keyboard.

All rows are built each time. For thousands of them there is `VirtualList` in `pavo::widgets`, which builds only
those near the visible part; the [README](../README.md#tables-and-split-panes) shows it in a table.

## Step 4: tabs

A `TabBar` shows the tabs and tells you which one the user wants. The application keeps the selected one and decides
what is below:

```rust
use pavo::prelude::*;
use pavo::widgets::{Tab, TabBar};

#[derive(Clone)]
enum Msg {
    Show(Filter),
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Open,
}

fn tabs(selected: Filter) -> Element<Msg> {
    let selected = match selected {
        Filter::All => "all",
        Filter::Open => "open",
    };
    Element::tab_bar(
        TabBar::new(vec![
            Tab::new("all", "All", Msg::Show(Filter::All)),
            Tab::new("open", "Open", Msg::Show(Filter::Open)),
        ])
        .selected(selected),
    )
    .with_key("tabs")
}
```

The first argument of `Tab::new` is the key of the tab, and `.selected(..)` takes the same key. `.closable(msg)` gives
a tab a button that sends `msg`.

Here the tabs filter one list. For pages that have nothing in common, put each into
[`screen`](../README.md#several-screens), so that the focus of one page does not go to the next.

## Step 5: a question in front of the page

A dialog is part of the view, not a window of its own. Put it as the last child of a `stack` while the state says that
it is open:

```rust
use pavo::prelude::*;
use pavo::widgets::Modal;

#[derive(Clone)]
enum Msg {
    Keep,
    Clear,
}

fn view(page: Element<Msg>, asking: bool) -> Element<Msg> {
    let mut layers = vec![page.with_key("page")];
    if asking {
        layers.push(question().with_key("question"));
    }
    stack(layers)
}

fn question() -> Element<Msg> {
    let content = column([
        label("Remove the tasks that are done?").title(),
        row([
            button("Keep", Msg::Keep).with_key("keep"),
            button("Remove", Msg::Clear).danger().with_key("remove"),
        ])
        .gap(8.0),
    ])
    .padding(Insets::all(16.0))
    .gap(16.0);
    Element::modal(Modal::new(content).on_dismiss(Msg::Keep))
}
```

- While it is there, clicks and Tab do not reach the page behind it. Shortcuts of the application still work.
- `on_dismiss` is the message for Escape and for a click beside the dialog. Without it, both do nothing.
- Nothing closes by itself: `update` has to set `asking` to `false` for both messages.
- The focus goes to the first widget of the dialog, or to the one named with `.initial_focus("remove")`, and back to
  where it was when the dialog closes.
- It stands in the middle. `.placement(Placement::TopCenter { offset: 48.0 })`, with `pavo::widgets::Placement`, puts
  it near the top.

## Step 6: a light and a dark theme

`Ui::theme` is asked each time the view is built, so a theme is one more thing in the state:

```rust
use pavo::prelude::*;

struct Todo {
    dark: bool,
}

impl Ui for Todo {
    type Msg = ();

    fn update(&mut self, (): ()) {
        self.dark = !self.dark;
    }

    fn view(&self) -> Element<()> {
        button(if self.dark { "Light" } else { "Dark" }, ()).with_key("theme")
    }

    fn theme(&self) -> Theme {
        if self.dark { Theme::dark() } else { Theme::light() }
    }
}
```

Without `theme` an application is light. `UiCx::system_theme` tells which one the system uses, except on Linux; the example
[`window`](../crates/pavo-sdk/examples/window.rs) follows it. For colours, name a role
and not a colour, and it is right in both themes: `.color(ColorRole::Error)` for text,
`.surface(SurfaceRole::Surface)` and `.border(BorderRole::Outline)` for an element. These names are in `pavo::theme`.

### A colour of your own

Start from one of the two themes and set the fields of `theme.colors` that you want to change:

```rust
use pavo::prelude::*;
use pavo::theme::hex;

// Call it from `Ui::theme`.
fn theme(dark: bool) -> Theme {
    let mut theme = if dark { Theme::dark() } else { Theme::light() };
    theme.colors.primary = if dark { hex(0x6FDDB6) } else { hex(0x0B6E4F) };
    theme.colors.focus_ring = theme.colors.primary;
    theme
}

// Put this into a test.
for dark in [false, true] {
    for check in theme(dark).colors.contrast_checks() {
        assert!(check.passes(), "{}: {:.2} instead of {}", check.name, check.ratio(), check.min);
    }
}
```

- `hex(0x0B6E4F)` is the colour `#0B6E4F` of a design tool or a web page. `Color::rgb(0.04, 0.43, 0.31)` takes the same
  sRGB values from 0 to 1, and `Color::new` also the opacity. Do not convert them to linear values; the renderer does.
- `primary` is the background of a primary button and `on_primary` the text on it. The outline of the focus is a
  colour of its own, `focus_ring`, and stays blue unless you change it.
- `contrast_checks` compares the main pairs of colours with the limits of WCAG AA: 4.5 for text, 3 for icons and
  outlines. `primary` on `selection` is not among them, and a selected row of a list has it. The name of a pair is
  `"on_primary/primary"`: the colour in front, then the one behind it. `"icon:primary/surface"` is the same for icons.
- Keep the colours opaque when you rely on these checks: they ignore the opacity of the colour behind.
- One colour is rarely right for both themes. `#0B6E4F` is too dark for the dark one, as text on a surface and below the
  dark `on_primary`. Take a lighter one there, as above, or change `on_primary` too.

### Leaving a list or a button with Escape

A list, a button and most widgets do not use Escape, and they do not pass it on to `Ui::on_platform_event`. Handle it in
`Ui::on_key`: every key press goes there first, before the focused widget. Return `Handled` only when you used the key, so
that Escape still closes a dialog:

```rust,ignore
fn on_key(&mut self, key: &KeyPress, cx: &mut UiCx<'_>) -> EventFlow {
    let list = WidgetId::from_keys(["files"]);
    if key.key == Key::Named(NamedKey::Escape) && cx.focused() == Some(&list) {
        cx.focus(&WidgetId::from_keys(["terminal"]));
        return EventFlow::Handled;
    }
    EventFlow::Continue
}
```

The keys are those of `with_key`, from the root down to the widget.

### Lines between panes and scrollbars

The line of a splitter and the thumb of a scrollbar take `colors.outline`, as the borders of fields, checkboxes and radio
buttons do. To change the lines and keep the borders, set their own colours, which are experimental:

```rust,ignore
theme.colors.divider = Some(hex(0xDDDDDD));
theme.colors.scrollbar = Some(hex(0x8A8A8A));
```

Both show where to drag, so keep them at 3:1 against the backgrounds where you can; `contrast_checks` does not look at them.

### Rows under the pointer

A row is much larger than a button, so the same layer under the pointer catches the eye more. When a row under the pointer
stands out more than the selected one, give rows a fainter layer:

```rust
use pavo::prelude::*;

// Call it from `Ui::theme`.
fn theme(dark: bool) -> Theme {
    let mut theme = if dark { Theme::dark() } else { Theme::light() };
    if dark {
        theme.colors.state_layers.row_hover = Some(0.015);
    }
    theme
}
```

- It applies to the rows of lists, tables and menus and to a `row` or `column` with `on_press`. Buttons, tabs and all others
  keep `state_layers.hover`, and a pressed row keeps `state_layers.pressed`.
- The value is an opacity from 0 to 1. `None`, as in both themes, is the same as `state_layers.hover`: 0.08 in the light theme
  and 0.03 in the dark one. With 0 the user does not see which row is under the pointer.

`row_hover` is experimental. Changing its strength was tried on one Windows 11 machine.

### A font of your own

Load the font file once, for the message of `on_start`, which comes before the first view. Keep the `FontId` that you get,
and name it in the theme:

```rust,no_run
use pavo::app::UiCx;
use pavo::prelude::*;
use pavo::theme::{FontFamily, FontId, FontWeight};

#[derive(Default)]
struct App {
    font: Option<FontId>,
}

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {} // handled in `on_message`

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        match std::fs::read("assets/Brand-Regular.ttf").map(|file| cx.load_font(file)) {
            Ok(Ok(font)) => self.font = Some(font),
            Ok(Err(error)) => eprintln!("the font cannot be used: {error}"),
            Err(error) => eprintln!("the font cannot be read: {error}"),
        }
    }

    fn view(&self) -> Element<()> {
        column([label("Welcome").headline(), label("In the font of the brand")])
    }

    fn theme(&self) -> Theme {
        let mut theme = Theme::light();
        if let Some(font) = self.font {
            theme.typography.family = FontFamily::Font(font);
        }
        theme.typography.headline_weight = FontWeight::BOLD;
        theme
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Brand", App::default()).on_start(()).run()
}
```

- `include_bytes!("../assets/Brand-Regular.ttf").to_vec()` puts the file into the program instead. Look at the licence of a
  font before you ship it.
- `cx.system_font("Consolas")` finds a font of the system by its exact name, or `None`. `theme.typography.mono` is the
  family of code.
- `cx.set_generic(FontFamily::SansSerif, font)` changes all text of that family, also text in a canvas that does not follow
  the theme.
- A bold text needs a bold file of the same family. Load it too, and the weight picks it. Without one the text is not bold,
  and nothing says so.
- A font stays loaded until the application ends, so load each one once.
- The window needs a font of the system to open, also when the application brings its own.
- In [a test](#test-your-application), `load_font` reads a real file, `system_font` finds nothing, and the widths of texts
  stay those of the harness. `on_start` does not run there: send its message with `ui.post([()])`.

Not checked on a real window.

### Let the user pick a font

`cx.font_families()` lists the fonts of the system and those that the application loaded, and `cx.find_font(name)` turns a
name of that list into the `FontId` for the theme. A code editor or a terminal shows the monospaced ones:

```rust
use pavo::app::UiCx;
use pavo::prelude::*;
use pavo::theme::{FontFamily, FontId};

/// The names for the list.
fn code_fonts(cx: &UiCx<'_>) -> Vec<String> {
    let families = cx.font_families().into_iter();
    families.filter(|family| family.monospace).map(|family| family.name).collect()
}

/// The font that the user picked, also when `name` comes from a file of settings. `None`: it is not installed any more.
fn pick(cx: &mut UiCx<'_>, name: &str) -> Option<FontId> {
    cx.find_font(name)
}

fn theme(code: Option<FontId>) -> Theme {
    let mut theme = Theme::light();
    if let Some(font) = code {
        theme.typography.mono = FontFamily::Font(font);
    }
    theme
}
```

- Save the name, not the `FontId`: the id is valid only until the application ends.
- `monospace` is what the font says about itself. A font can leave it out, and an emoji font can say it, so give the user a
  way to see all fonts.
- `faces` are the weights and slants that have a file of their own. A variable font shows only its default weight there, but
  it can be drawn in the others, so do not take `faces` as the limit of what works.
- The list is made when you call it, from what was found when the window opened. A font installed later is there after the
  next start.
- On the web there are no fonts of the system, so the list has only those that the application loaded. The same holds in
  [a test](#test-your-application).

These names are experimental. The example [`fonts`](../crates/pavo-sdk/examples/fonts.rs) shows a box with the list and a
preview. Not checked on a real window.

### Rows that act as buttons

`on_press` makes a whole `row` or `column` act as one button. Use it for a row with two lines of text, a row of a file tree or
the title of a pane:

```rust
use pavo::prelude::*;

#[derive(Clone)]
enum Msg {
    Open,
    Remove,
}

fn file(chosen: bool) -> Element<Msg> {
    let words = column([label("guide.md"), label("Changed today").caption()]);
    row([words.fill_width(), button("Remove", Msg::Remove).with_key("remove")])
        .padding_xy(12.0, 4.0)
        .with_key("guide.md")
        .on_press(Msg::Open)
        .selected(chosen)
}
```

- A click, Enter and Space send the message. Releasing the mouse button outside the row sends nothing.
- A button inside the row takes its own clicks, and the row does not get them.
- The row shows by itself that the pointer is on it, that it is pressed and that it has the focus. `selected` gives it the
  background of a selection; the application keeps that state.
- A screen reader finds a button with the words of its labels as the name. `accessible_name` replaces them.
- Each such row is a stop of the Tab key. For a long list with arrow keys use `Element::list` or `Element::virtual_list`.

`press_keys` chooses the keys. In the frame of a terminal the space belongs to the terminal, so only Enter may press the
button there:

```rust
use pavo::app::{EventFlow, PlatformEvent, UiCx};
use pavo::prelude::*;
use pavo::widgets::PressKeys;

#[derive(Default)]
struct Pane {
    restarts: usize,
    /// What the terminal gets.
    typed: String,
}

impl Ui for Pane {
    type Msg = ();

    fn update(&mut self, (): ()) {
        self.restarts += 1;
    }

    fn view(&self) -> Element<()> {
        row([label("Restart")])
            .with_key("restart")
            .on_press(())
            .press_keys(PressKeys::NONE.with_enter(true))
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, _cx: &mut UiCx<'_>) -> EventFlow {
        if let PlatformEvent::TextInput(text) = event {
            self.typed.push_str(text);
        }
        EventFlow::Continue
    }
}
```

- After this call every other key goes on to the application, as from an element that only has `focusable(true)`: Space,
  letters, pasted text and input methods. `cx.event_target()` says which element had the focus. Tab, Escape, the arrows and an
  Enter that is not chosen need `key_capture` too.
- Without the call Enter and Space press the row, and it keeps the other characters to itself, like a button.
- The mouse and a screen reader press the row whatever the keys are.

`press_keys` for Enter only was tried on one Windows 11 machine, with keys sent by a program.

The example `tree` has the rest. Pressing a whole row and a whole column was tried with a mouse in a real window, on one
Windows 11 machine. A button inside such a row, the keyboard, touch and a screen reader were not tried there.

### Scrolling to a row

A `VirtualList` builds only the rows near the visible part, so a row far away is not a widget yet and
`cx.scroll_into_view` cannot find it. `cx.scroll_to_row` takes the id of the list and the index of the row, for example for
the next match of a search or for the row that was just added:

```rust
use std::sync::Arc;

use pavo::app::{UiCx, WidgetId};
use pavo::prelude::*;
use pavo::widgets::{ListItem, RowHeight, VirtualList, VirtualRow};

#[derive(Clone)]
enum Msg {
    Select(usize),
    Add,
}

struct Files {
    names: Arc<Vec<String>>,
}

impl Ui for Files {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    // Instead of `update`, because it needs `cx`.
    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        if let Msg::Add = msg {
            let names = Arc::make_mut(&mut self.names);
            names.push(format!("file {}", names.len()));
            cx.scroll_to_row(&WidgetId::from_keys(["page", "files"]), names.len() - 1);
        }
    }

    fn view(&self) -> Element<Msg> {
        let (keys, rows) = (Arc::clone(&self.names), Arc::clone(&self.names));
        let list = VirtualList::new(
            rows.len(),
            RowHeight::Fixed(28.0),
            move |i| keys[i].as_str().into(),
            move |i| VirtualRow::Item {
                item: ListItem::new(rows[i].as_str(), rows[i].as_str(), Msg::Select(i)),
                header: None,
            },
        );
        column([
            button("Add", Msg::Add),
            Element::scroll_view(vec![Element::virtual_list(list).with_key("files")])
                .fill()
                .with_key("page"),
        ])
        .fill()
    }
}

let names = (0..1000).map(|i| format!("file {i}")).collect();
let mut h = pavo::testing::Harness::new(Files { names: Arc::new(names) }, Size::new(300.0, 400.0));
h.post([Msg::Add]);
let row = WidgetId::from_keys(["page", "files", "file 1000"]);
let rect = h.rect_of(&row).expect("the new row is built");
assert!(rect.origin.y + rect.size.height <= 400.0);
```

- The index is that of the data that the next `view` shows, so a row added or a filter changed by the same message counts. An
  index that the list does not have, and an id that is not one of a virtual list, do nothing.
- For a `Table` pass `table_rows_id(..)` with the id of the table.
- It scrolls as little as possible: a row that is already visible does not move. Rows with `RowHeight::Estimated` work too.
- It does not select the row or move the focus.
- One frame does one such request, the last one. If the user scrolls before that frame, the user wins.
- In a scroll area with `follow_end`, showing an older row stops the following.

This was tested without a window only.

### Buttons with only an icon

`Element::icon_button` is a button without words, border or background, for a toolbar, the title of a pane or the end of a
row. The name is not shown, but a screen reader needs it:

```rust
use pavo::app::EngineError;
use pavo::drawing::{PathBuilder, Point, StrokeStyle};
use pavo::prelude::*;
use pavo::widgets::{Icon, IconButton, PathIcon};

#[derive(Clone)]
enum Msg {
    Reload,
    Check,
}

/// A check mark in a box of 24 x 24. Make it once and keep it in the state of the application.
fn check_mark() -> Result<PathIcon, EngineError> {
    let path = PathBuilder::new()
        .move_to(Point::new(5.0, 13.0))
        .line_to(Point::new(10.0, 18.0))
        .line_to(Point::new(19.0, 7.0))
        .finish()?;
    Ok(PathIcon::stroke(path, StrokeStyle::new(2.0)?, 24.0))
}

fn tools(check: &PathIcon) -> Element<Msg> {
    row([
        Element::icon_button(IconButton::new(Icon::Reload, "Reload", Msg::Reload))
            .with_key("reload")
            .tooltip("Reload"),
        Element::icon_button(IconButton::with_path(check.clone(), "Check", Msg::Check))
            .with_key("check")
            .tooltip("Check"),
    ])
}
```

- `Icon` has a folder, plus, minus, three dots, reload, run, split, Git and arrows, among others. `Icon::all()` lists them.
- An icon of your own is one path in a square box, in one colour. It is scaled to the size of the icon and is sharp at every
  scale of the window. Leave room for half of a stroke at the edges.
- The icon has the colour of a text in the same place, so it follows the theme. `Element::color` gives it another one.
- The edges of a path are jagged without [`Msaa::Auto`](../README.md#drawing-of-your-own), which costs memory of the GPU.
- Give it a tooltip with the same words, for users who see the icon and do not know it.
- `IconButton::copying(text, "Copy the answer")` is a button that copies `text`. It has its own icon and sends no message. Keep a long
  text that is no `Markdown` as an `Arc<str>` in the state: a `String` is copied for each `view`.
- After a copy, the icon of that button is a tick for one second; so is the icon of the button on a code block. The button reads
  the clipboard back before it shows the tick, so there is none when the text did not arrive. A press by a screen reader copies
  without a tick, because the clipboard cannot be read then, and a screen reader is not told that the text was copied.

The example `tree` has both kinds. Pressing an icon button was tried with a mouse in a real window, on one Windows 11 machine.
The keyboard, touch and a screen reader were not tried there.

### Dragging an element

`on_drag` lets the user drag an element with the mouse or a finger, and `drop_target` marks where it can go. The application
is told where the pointer is and over which target. It draws what it wants to show, and does the change itself:

```rust
use pavo::prelude::*;
use pavo::widgets::DragEvent;

#[derive(Clone)]
enum Msg {
    Drag(DragEvent),
}

#[derive(Default)]
struct Files {
    /// The folder under the dragged file.
    over: Option<String>,
    /// The folder that has the file now.
    folder: String,
}

impl Ui for Files {
    type Msg = Msg;

    fn update(&mut self, Msg::Drag(event): Msg) {
        let (dropped, target) = match event {
            DragEvent::Moved { target, .. } => (false, target),
            DragEvent::Dropped { target, .. } => (true, target),
            // Cancelled: forget what was shown.
            _ => (false, None),
        };
        // The key that `with_key` gave to the element under the pointer.
        let folder = target.and_then(|target| Some(target.key()?.as_str().to_owned()));
        self.over = folder.clone().filter(|_| !dropped);
        if let Some(folder) = folder.filter(|_| dropped) {
            self.folder = folder;
        }
    }

    fn view(&self) -> Element<Msg> {
        let folder = |name: &str| {
            row([label(name)])
                .with_key(name)
                .selected(self.over.as_deref() == Some(name))
                .drop_target(true)
        };
        column([
            row([label("notes.txt")]).with_key("file").on_drag(Msg::Drag),
            folder("docs"),
            folder("src"),
        ])
    }
}
```

- It starts when the pointer moves more than 6 dp with the button down. Until then it is a click, so `on_press` on the same
  element works as before.
- Every drag ends with one `Dropped` or one `Cancelled`. Escape cancels it, and so do a window that loses the focus, a touch
  that the system cancels, another mouse button, and an element that is gone or disabled.
- `position` is in the window. To show something next to the pointer, put it into the last child of a `stack`, moved by its
  padding. Do not use a popup: opening one cancels the drag.
- `DropTarget` has the id, the key and the rectangle of the element. It stays right while the wheel scrolls.
- Each message builds the view again, and with `on_drag` there is one for every move of the pointer.
  `on_drag_filter_map` takes a function that returns an `Option`: return `None` while the place to drop stays the same.
  The function still gets every event, also the last one. Here `over` is what the view shows now:

  ```rust
  use pavo::prelude::*;
  use pavo::widgets::DragEvent;

  #[derive(Clone)]
  enum Msg {
      Over(Option<String>),
      Move(Option<String>),
  }

  fn file(over: Option<String>) -> Element<Msg> {
      row([label("notes.txt")]).with_key("file").on_drag_filter_map(move |event| {
          let key = |target: Option<pavo::widgets::DropTarget>| {
              target.and_then(|target| Some(target.key()?.as_str().to_owned()))
          };
          match event {
              DragEvent::Moved { target, .. } => {
                  let now = key(target);
                  (now != over).then(|| Msg::Over(now))
              }
              DragEvent::Dropped { target, .. } => Some(Msg::Move(key(target))),
              _ => Some(Msg::Over(None)),
          }
      })
  }
  ```
- **Offer the same change without dragging**, for the keyboard and for screen readers. The example `tree` has a context menu
  for it.

The rows of a list, a `VirtualList` and a `Table` have the same method: `ListItem::on_drag` and `TableRow::on_drag`. Here a
file goes from a long list into a pane beside it:

```rust
use std::sync::Arc;

use pavo::prelude::*;
use pavo::widgets::{DragEvent, ListItem, RowHeight, VirtualList, VirtualRow};

#[derive(Clone)]
enum Msg {
    Select(usize),
    /// The name of the file, not its position: the list can change during the drag.
    Drag(Arc<str>, DragEvent),
}

fn view(files: &Arc<[Arc<str>]>) -> Element<Msg> {
    let (keys, rows) = (Arc::clone(files), Arc::clone(files));
    let list = VirtualList::new(
        files.len(),
        RowHeight::Fixed(28.0),
        move |i| (&*keys[i]).into(),
        move |i| {
            let name = Arc::clone(&rows[i]);
            VirtualRow::Item {
                item: ListItem::new(&*name, &*name, Msg::Select(i))
                    .on_drag(move |event| Msg::Drag(Arc::clone(&name), event)),
                header: None,
            }
        },
    );
    row([
        Element::scroll_view(vec![Element::virtual_list(list).with_key("files")]).fill(),
        column([label("Drop a file here")])
            .with_key("pane")
            .fill()
            .drop_target(true),
    ])
}
```

- Clicks, double clicks, the context menu and the keys of the row work as before. Dragging a row does not select it.
- The row is known by its key. The drag goes on when the row is scrolled away or moves in the data, and is cancelled when no row
  has its key any more. Give a long list `VirtualList::index_of`.
- The wheel scrolls during the drag. The list does not scroll by itself when the pointer is at its edge.
- There is no `on_drag_filter_map` for these rows.

Dragging a file onto a folder was tried with a mouse in a real window, on one Windows 11 machine. Escape and Alt+Tab during a
drag, and a real finger, were not tried there. Dragging a row of a list was tested without a window only.

### Markdown

`Element::markdown` shows a text in Markdown: an answer in a chat, release notes, a page of help. Keep a `Markdown` in the
state for each text. It reads the text once, `push_str` adds what arrives later, and `finish` says that nothing more comes:

```rust
use pavo::prelude::*;
use pavo::widgets::Markdown;

#[derive(Clone)]
enum Msg {
    Received(String),
    Complete,
    Link(String),
}

#[derive(Default)]
struct Answer {
    text: Markdown,
}

impl Ui for Answer {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Received(part) => self.text.push_str(&part),
            Msg::Complete => self.text.finish(),
            // "src/main.rs#L10" or "https://...", as written. Nothing is opened by itself.
            Msg::Link(target) => println!("{target}"),
        }
    }

    fn view(&self) -> Element<Msg> {
        Element::scroll_view(vec![Element::markdown(&self.text, Msg::Link)]).fill()
    }
}
```

- It reads headings, paragraphs, bold, italic, inline code, code blocks with a fence, lists with lists inside, quotes,
  horizontal rules, tables as on GitHub and links. An image shows its alternative text and HTML shows as it is written. Other
  parts of Markdown, such as `~~strikethrough~~` and task lists, show as they are written too.
- **The target of a link is not checked.** It can be a path, a page or anything else that the author of the text wrote. Look at
  it before you open it. For pages, [`cx.open_in_browser`](#opening-a-link-in-the-browser) does that.
- A link is pressed with the mouse or with Tab and Enter, and a screen reader announces it. Tab goes past blocks without a link.
  Screen readers and Tab go through a table column by column.
- A code block has a button that copies it. `Markdown::with_copy_label` names it in the language of the application. Long lines
  and wide tables scroll sideways.
- `Element::icon_button(IconButton::copying(text.text(), "Copy the answer"))` copies the whole Markdown, as it was written.
- The user can select text inside one block, not across blocks.
- While a text arrives, a code block without its closing fence is already a code block, and `**bold` without its end is bold.
  **Call `finish` after the last part**, also when the answer was cut off: marks that were never closed, as in `2**10`, then show
  as they are written. Without it, the end of a complete text can look wrong or lack characters. `Markdown::new` takes a complete
  text and needs no `finish`.
- **Cost:** `push_str` reads only the last block again, not the whole text. `Element::markdown` makes the elements of the whole
  text in each `view`. Put a long conversation in a `VirtualList` as in
  [Chats and logs](../README.md#chats-and-logs), with `VirtualRow::content(key, Element::markdown(..))`: messages out of view then
  cost nothing. A very long message in view does: on a shared Linux computer a new part took about 5 ms while a message of 30 KB
  grew, and 0.6 ms for a short one. A slower computer needs more. When parts arrive faster than that, add several at once.
- In a test, `Harness::accessible_text("part of the text")` finds the block or the link with that text. It needs a harness made with
  `Harness::builder(app, size).accessibility(true)`.

The example `markdown` shows an answer that arrives in parts. Not checked on a real window or with a screen reader.

### Text that is too long

A label without `wrap` is drawn whole, also where it does not fit. `text_overflow` shortens it with "…":

```rust
use pavo::prelude::*;
use pavo::widgets::TextOverflow;

fn file(name: &str, path: &str) -> Element<()> {
    row([
        // "Annual rep…"
        label(name).text_overflow(TextOverflow::Ellipsis).fill_width(),
        // "…/2026/report.pdf"
        label(path)
            .caption()
            .text_overflow(TextOverflow::EllipsisStart)
            .fill_width()
            .tooltip(path),
    ])
    .gap(8.0)
}
```

- `Ellipsis` keeps the start. `EllipsisStart` keeps the end, for a path, whose last part says the most.
- It works on labels, on buttons, and on `Element::tab_bar` for the labels of its tabs. A cell of a table has a method of its
  own: `TableCell::new(path).text_overflow(TextOverflow::EllipsisStart)`. The rows of `Element::list`, menus and the titles of
  a table do not have it.
- A character with several parts, such as `ế` or an emoji of a family, stays whole.
- Only the picture is shorter. A screen reader reads the whole text. Other users see the rest only where the application shows
  it, for example in a `tooltip`.

Not checked on a real window.

### Right-to-left text

Hebrew and Arabic are read from the right. Pavo sees it from the first letter of a line, so most text needs nothing. A text that
starts with a brand, a file name or a number does not show its direction. Set it with `text_direction`:

```rust
use pavo::prelude::*;
use pavo::theme::TextDirection;

fn news() -> Element<()> {
    label("Pavo 2.0 יצא!").text_direction(TextDirection::Rtl)
}
```

- It decides the order of words, numbers and punctuation. The letters inside a word keep their own direction.
- It works on labels, buttons, the labels of check boxes and switches, text fields and `RichText`. Child elements do not inherit
  it.
- In a text field the placeholder, the caret, the selection and the arrow keys follow it. With `Auto`, a `text_input` keeps its text
  at the left edge and a `text_area` that wraps puts each right-to-left paragraph at the right edge. Set `Rtl` on a field for
  Hebrew or Arabic, so that the text starts at the right while the field is still empty.
- In a line with both directions, ← and → move the caret the way they point, and a selection can be drawn as separate boxes.
- With `Rtl`, a label that is wider than its text shows the text at its right edge.
- It does not turn the layout around: a `row` still starts at the left.
- In a canvas, use `TextStyle::with_direction`.

Checked with test fonts, not on a real window. Input methods were only simulated.

### Raised cards

`Element::elevation` lifts an element above what is behind it. The element says how far, and the theme says what that looks
like:

```rust
use pavo::prelude::*;
use pavo::theme::{BorderRole, BoxShadow, Color, Elevation, ElevationLevel, SurfaceRole};

fn card() -> Element<()> {
    panel([label("Total"), label("12").title()]).elevation(Elevation::Low)
}

/// Sharp shadows, instead of the soft ones of the built-in themes.
fn theme() -> Theme {
    let mut theme = Theme::light();
    let shadow = BoxShadow::css(4.0, 4.0, 0.0, 0.0, Color::BLACK); // right, down, blur, spread
    theme.elevation.low =
        ElevationLevel::new(Some(shadow), None, SurfaceRole::Surface, BorderRole::Outline);
    theme
}
```

- There are three levels: `Low` for a card, `Medium` for a floating toolbar, `High` for something above the page. Without a
  call nothing is raised, and menus and dialogs are not raised by themselves.
- A level is a shadow outside, one inside, a background and a border. In the dark theme shadows are hard to see, so its levels
  have a border, and the upper two a lighter background.
- The shadow lies outside the element and takes no room in the layout. A scroll area or a pane cuts it off at its edge, so
  give the content some padding.
- Do not let the shadow alone show where a button or a field is: keep its outline.

Not checked on a real window.

## Outside the view

`update` sees only the state. For anything that needs the window there are two more methods of `Ui`, and both get a
`UiCx`:

- `on_message` gets each message first. Handle the ones that need the window, and pass the others to `update`;
- `on_platform_event` gets what does not come from a widget: a timer, a wake-up, the answer of the clipboard.

**After an event in `on_platform_event` call `cx.request_redraw()` when the state changed.** A message from a widget
draws a new frame by itself. These events do not.

### The size of a text

`UiCx::measure_text` gives the width and height of a text, and `UiCx::cell_size` those of one character, for a grid of
characters such as a terminal. `view` has no `UiCx`, so measure before it and keep the result in the state:

```rust
use pavo::app::{EventFlow, PlatformEvent, UiCx};
use pavo::prelude::*;
use pavo::theme::TextStyle;

#[derive(Default)]
struct Terminal {
    cell: Option<Size>,
}

fn mono() -> TextStyle {
    Theme::light().typography.style_for(TextRole::Mono)
}

impl Ui for Terminal {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if matches!(event, PlatformEvent::Resized { .. }) {
            self.cell = Some(cx.cell_size(&mono()));
            cx.request_redraw();
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<()> {
        // Room for 80 characters.
        let width = self.cell.map_or(0.0, |cell| cell.width * 80.0);
        column([label("$ cargo test").mono()]).width(Length::Fixed(width))
    }
}
```

- The style comes from the theme, and `TextStyle` names it. The layout of labels uses the same numbers.
- Measure again after the application loads a font or changes the style.
- In a monospaced font each character has the width of one cell, except wide ones, such as Chinese characters and most emoji,
  and those that come from another font.
- The painter of a `Canvas` asks its `CanvasPaint`: `canvas.text_size(text, &style)` and `canvas.cell_size(&style)`.
- In a test with `pavo::testing` each character is half as wide as the font size.

Not checked on a real window.

### A timer

`cx.set_timer_after` sends one `PlatformEvent::Timer`. Keep the id that it returns, to know your timer when it
arrives:

```rust
use std::time::Duration;

use pavo::app::{EventFlow, PlatformEvent, TimerId, UiCx};
use pavo::prelude::*;

#[derive(Default)]
struct App {
    notice: String,
    timer: Option<TimerId>,
}

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {} // handled in `on_message`

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        if let Some(old) = self.timer.take() {
            cx.cancel_timer(old);
        }
        self.notice = "Saved".to_owned();
        self.timer = cx.set_timer_after(Duration::from_secs(4)).ok();
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        match event {
            PlatformEvent::Timer(id) if Some(*id) == self.timer => {
                self.timer = None;
                self.notice.clear();
                cx.request_redraw();
                EventFlow::Handled
            }
            _ => EventFlow::Continue,
        }
    }

    fn view(&self) -> Element<()> {
        column([button("Save", ()).with_key("save"), label(&self.notice)])
    }
}
```

It fires once. For something that repeats, set the next timer when one arrives. Return `EventFlow::Continue` for every
event that you do not handle: `Handled` for `PlatformEvent::CloseRequested`, for example, keeps the window open.

### Work on a thread

`update`, `on_message` and `view` run on the thread of the window, and nothing is drawn while they run. Do slow work,
such as reading a large file or a request over the network, on a thread of its own. It sends the result through a
channel and wakes the application with a `Proxy`:

```rust
use std::sync::mpsc::{Receiver, channel};
use std::{io, thread};

use pavo::app::{EventFlow, PlatformEvent, UiCx};
use pavo::prelude::*;

#[derive(Default)]
struct App {
    text: String,
    import: Option<Receiver<io::Result<String>>>,
}

impl App {
    fn show(&mut self, result: io::Result<String>) {
        self.text = result.unwrap_or_else(|error| format!("Cannot read the file: {error}"));
    }
}

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {} // handled in `on_message`

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        let read = || std::fs::read_to_string("todo.txt");
        let Some(proxy) = cx.proxy() else {
            return self.show(read()); // there is no event loop to wake
        };
        let (sender, receiver) = channel();
        self.import = Some(receiver);
        thread::spawn(move || {
            // First send, then wake.
            if sender.send(read()).is_ok() {
                let _ = proxy.wake();
            }
        });
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if *event != PlatformEvent::Woken {
            return EventFlow::Continue;
        }
        while let Some(result) = self.import.as_ref().and_then(|import| import.try_recv().ok()) {
            self.show(result);
            cx.request_redraw();
        }
        EventFlow::Handled
    }

    fn view(&self) -> Element<()> {
        column([button("Import", ()).with_key("import"), label(&self.text)])
    }
}
```

- `Woken` carries no data and does not say who sent it, so look into the channel. Several calls of `wake` can arrive
  as one `Woken`: take everything that is there, as the `while let` does.
- `cx.proxy()` is `None` when the application does not run on the engine, for example [in a test](#test-your-application).
  In a window it is always there.
- `wake` returns an error when the application has ended. A thread can ignore that.
- To start threads later, keep the proxy in the state. Its type is `pavo::app::Proxy`, and it can be cloned.
- `Application::on_start(msg)` sends a message at the start, for work that should begin at once.

### The clipboard

Text fields copy, cut and paste by themselves. For a button of your own:

```rust
use pavo::app::{ClipboardError, EventFlow, PlatformEvent, UiCx};
use pavo::prelude::*;

#[derive(Clone)]
enum Msg {
    Copy,
    Paste,
}

struct App {
    text: String,
}

impl Ui for App {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {} // handled in `on_message`

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Copy => {
                if let Err(error) = cx.set_clipboard_text(&self.text) {
                    self.text = format!("Cannot copy: {error}");
                }
            }
            Msg::Paste => cx.request_clipboard_text(),
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        let PlatformEvent::ClipboardText(answer) = event else {
            return EventFlow::Continue;
        };
        self.text = match answer {
            Ok(text) => text.clone(),
            Err(ClipboardError::NotText) => "There is no text to paste".to_owned(),
            Err(error) => format!("Cannot paste: {error}"),
        };
        cx.request_redraw();
        EventFlow::Handled
    }

    fn view(&self) -> Element<Msg> {
        column([
            label(&self.text),
            button("Copy", Msg::Copy).with_key("copy"),
            button("Paste", Msg::Paste).with_key("paste"),
        ])
    }
}
```

The text comes later, as an event. You can ask for it only while a key or a mouse button is handled, so the message of
a button or a shortcut works, and that of a timer or of `on_start` gets `ClipboardError::NotAllowed`. The clipboard
was tested without a window only, not with that of an operating system.

In a Wayland session, text is copied and pasted through Wayland itself when the compositor has the protocol
`ext-data-control-v1` or the older `zwlr_data_control_manager_v1`. Nothing has to be turned on, and XWayland is not needed.
Other compositors, such as that of GNOME, are asked through XWayland, and without XWayland the answer is
`ClipboardError::Unavailable`. Up to 1.7.0 this guide advised to depend on `arboard` with its feature `wayland-data-control`
for this. That has no effect any more, so take it out, unless your application uses `arboard` itself.

Files always go through X11 or XWayland.

What was copied on Linux is gone when the window closes, unless the desktop has a clipboard manager that keeps it.

### Files and pictures from the clipboard

This is experimental. `cx.request_clipboard_files()` asks for the files that the user copied in a file manager, and
`cx.request_clipboard_image(limits)` for a picture, such as a screenshot. The rules are those of the text: ask while a key
or a mouse button is handled.

```rust
use pavo::app::{ClipboardError, DecodeLimits, EventFlow, PlatformEvent, TextureHandle, UiCx, WidgetId};
use pavo::prelude::*;
use pavo::testing::Harness;

#[derive(Clone)]
struct Paste;

#[derive(Default)]
struct Album {
    picture: Option<TextureHandle>,
    status: String,
}

impl Ui for Album {
    type Msg = Paste;

    fn update(&mut self, _: Paste) {} // handled in `on_message`

    fn on_message(&mut self, _: Paste, cx: &mut UiCx<'_>) {
        cx.request_clipboard_files();
        // At most 64 MiB of pixels, and 8192 pixels for each side.
        cx.request_clipboard_image(DecodeLimits::new(64 << 20, 8192));
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        match event {
            PlatformEvent::ClipboardFiles(Ok(paths)) => self.status = format!("{} files", paths.len()),
            PlatformEvent::ClipboardImage(Ok(image)) => match cx.create_texture(image) {
                Ok(texture) => {
                    if let Some(old) = self.picture.replace(texture) {
                        let _ = cx.destroy_texture(old);
                    }
                }
                Err(error) => self.status = format!("Cannot show the picture: {error}"),
            },
            // Both were asked for, so one of them is usually missing.
            PlatformEvent::ClipboardFiles(Err(ClipboardError::NoFiles))
            | PlatformEvent::ClipboardImage(Err(ClipboardError::NoImage | ClipboardError::Unavailable)) => {}
            PlatformEvent::ClipboardFiles(Err(error)) | PlatformEvent::ClipboardImage(Err(error)) => {
                self.status = format!("Cannot paste: {error}");
            }
            _ => return EventFlow::Continue,
        }
        cx.request_redraw();
        EventFlow::Handled
    }

    fn view(&self) -> Element<Paste> {
        column([label(&self.status), button("Paste", Paste).with_key("paste")])
    }
}

let mut ui = Harness::new(Album::default(), Size::new(320.0, 200.0));
ui.put_clipboard_files(["/home/ada/notes.txt"]);
ui.click(&WidgetId::from_keys(["paste"]));
assert_eq!(ui.app().status, "1 files");
```

- **A picture arrives later**, after other events, because it is decoded on another thread. It works on Windows,
  Linux and macOS; on Linux and macOS it must be a PNG, which screenshots and browsers normally offer.
- On Linux the window never waits for the other application. If that sends nothing for 10 seconds, or closes in the middle, the
  answer is an error. In a Wayland session a compositor with neither the protocol `ext-data-control-v1` nor the older
  `zwlr_data_control_manager_v1`, such as that of GNOME, is asked through XWayland. Nothing has to be turned on.
- A request that you make while you handle an answer is dropped. Ask for everything at once, as above.
- **Only one picture is on its way at a time.** While the answer to `request_clipboard_image` has not arrived, asking
  again does nothing: the new request gets no answer, not even an error, and its limits are not used. The one answer that
  comes does not say which request it is for; it is for the earlier one. On Windows and macOS this holds only while a
  picture is decoded; an error such as "no picture" comes at once. On Linux every allowed request takes this way, also one
  that finds no picture.
- The clipboard does not say whether the files were copied or cut, so never delete the originals. A path may no longer exist.
- Pasting a screenshot was tried on one Windows 11 machine, not on a Linux desktop or a Mac. Pasting files was not tried with a real clipboard.

### Choosing files and folders

This is experimental and behind a Cargo feature, because it needs `unsafe` code in the engine on
Windows and Linux, and one more crate on macOS:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", features = ["file-dialog"] }
```

`cx.open_file_dialog(FileDialog::open_file())` opens the dialog of the system; `open_files`, `open_folder` and `save_file`
are the other kinds. The answer arrives in `on_platform_event` as `PlatformEvent::FileDialogClosed`, with the paths,
`FileDialogError::Cancelled`, or another error if the dialog did not open. The documentation of `pavo::app::FileDialog` has a
complete example with its test.

- The call returns `false` when no dialog opens, for example because one is open already. Then no event follows.
- The window keeps drawing while the dialog is open, and timers still run.
- The folder of `with_directory` may be written with `/` on Windows too.
- `save_file` only returns a path. Your application writes the file.
- On Linux the dialog comes from the portal of the desktop, or from `zenity`. The one of the portal
  belongs to your window and stays in front of it. On Wayland that needs a compositor with the protocol `xdg-foreign`; without
  it, and with `zenity`, the dialog can be behind your window, which still takes keys and clicks. Tried only with a simulated
  desktop.
- Choosing a folder, several files and a place to save was tried on one Windows 11 machine. Cancelling was not tried by hand.
  That was before the engine opened the dialogs of Windows and Linux itself: the new code was not tried with a real dialog on any
  system.

### Opening a file in another application

Your application shows pictures and text, and the user picks a film. This is experimental and behind a Cargo feature that is off by
default. It is not in a release yet:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", features = ["open-file"] }
```

`cx.open_with_default_app(path)` opens the file as if the user had opened it in the file manager.

**Opening a program runs it.** On Windows that is so for `.exe`, `.bat`, `.cmd`, `.msi`, `.lnk`, `.js` and many more, and other systems have
such kinds too. Pavo does not look at the kind of the file, so your application decides:

- Keep a list of the kinds that you **allow**, as below. A list of dangerous kinds is never complete.
- Never pass a path that you cannot trust, such as one from a document, a message, an archive or the network. The list does not
  make such a file safe: Windows goes by the extension, but Linux desktops also look at the content, and a `film.mp4` that
  holds something else can open in another application than a player.

```rust
# #[cfg(feature = "open-file")]
# mod open {
use std::path::{Path, PathBuf};

use pavo::app::{EventFlow, OpenFileError, PlatformEvent, UiCx};
use pavo::prelude::*;

fn may_open(path: &Path) -> bool {
    let kind = path.extension().and_then(|kind| kind.to_str());
    kind.is_some_and(|kind| ["mp4", "mp3", "pdf"].contains(&kind.to_ascii_lowercase().as_str()))
}

struct Viewer {
    file: PathBuf,
    status: String,
}

#[derive(Clone)]
struct Open;

impl Ui for Viewer {
    type Msg = Open;

    fn update(&mut self, _: Open) {} // handled in `on_message`

    fn on_message(&mut self, _: Open, cx: &mut UiCx<'_>) {
        if !may_open(&self.file) {
            self.status = "This kind of file is not opened".to_owned();
        } else if let Err(error) = cx.open_with_default_app(&self.file) {
            self.status = error.to_string();
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        let PlatformEvent::FileOpened { result, .. } = event else {
            return EventFlow::Continue;
        };
        self.status = match result {
            Ok(()) => String::new(),
            Err(OpenFileError::NoApplication) => "Install an application for it first".to_owned(),
            Err(error) => error.to_string(),
        };
        cx.request_redraw();
        EventFlow::Handled
    }

    fn view(&self) -> Element<Open> {
        column([
            button("Open in the default application", Open),
            label(self.status.clone()),
        ])
    }
}
# }
```

- **Every call that returns `Ok` is answered once**, with the same path. `Ok` in the answer means that the system took the file, not
  that the other application can show it. If your application closes before the answer, the file may not open.
- A call that returns an error gets no event: `Unsupported` where there is no such service, `Busy` while eight files and links are being opened.
- The path must be that of an existing file. An address such as `https://...` is `NotFound`, and a folder is refused. There is no way
  to pass arguments.
- The window never waits, even when the system asks the user something.
- Windows can ask the user which application to use when it does not know the kind, and that counts as opened. Linux needs the program
  `xdg-open`, which every usual desktop has, and refuses a path with a line break or a backslash.
  Windows refuses a file or a folder whose name ends in a dot or a space.
- In a test, look at `host().opened_files()` and answer with `ui.send(PlatformEvent::FileOpened { path, result })`.
  `Harness::refuse_open_file` is a system that cannot do it.
- By hand, on one Windows 11 machine, a text file, a PDF and a file with an unknown ending were handed to the system.
  Nothing real was opened on Linux or macOS.

The example [`open`](../crates/pavo-sdk/examples/open.rs) is complete.

### Opening a link in the browser

The Cargo feature `open-file` also has `cx.open_in_browser(url)`, experimental. It is made for the links of a text that you did not
write, such as an answer in a chat:

```rust
# #[cfg(feature = "open-file")]
# mod link {
use pavo::app::{EventFlow, OpenLinkError, PlatformEvent, UiCx};
use pavo::prelude::*;
use pavo::widgets::Markdown;

struct Answer {
    text: Markdown,
    status: String,
}

#[derive(Clone)]
struct Link(String);

impl Ui for Answer {
    type Msg = Link;

    fn update(&mut self, _: Link) {} // handled in `on_message`

    fn on_message(&mut self, Link(target): Link, cx: &mut UiCx<'_>) {
        self.status = match cx.open_in_browser(&target) {
            Ok(()) => target,
            Err(OpenLinkError::NotWeb) => format!("{target} is not a page"),
            Err(error) => format!("{target}: {error}"),
        };
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        let PlatformEvent::LinkOpened { url, result, .. } = event else {
            return EventFlow::Continue;
        };
        if let Err(error) = result {
            self.status = format!("{url}: {error}");
            cx.request_redraw();
        }
        EventFlow::Handled
    }

    fn view(&self) -> Element<Link> {
        column([
            Element::markdown(&self.text, Link),
            label(self.status.clone()),
        ])
    }
}
# }
```

- **Only `http://` and `https://` are opened**, in capital or small letters. A path, `file:`, `javascript:` or the address of another
  application is `NotWeb`.
- **A link is refused, not repaired**, when it contains a space, a control character, a character that changes the direction of text
  or does not show, or one of `"`, `<`, `>`, `\`, `^`, `` ` ``, `{`, `|` and `}`. In an address they are written as `%20`, `%22` and so
  on. It is also refused without the name of a computer, and when it is longer than 2048 bytes.
- **A link that hides its computer is refused.** `https://bank.example@other.example/` leads to `other.example`, so an `@` before the
  path is `UserName`; `https://example.com/@user` is fine. The name of a computer has letters and digits of any alphabet, `-`, `.` and
  `_`, but no `%`, no symbols and no full-width characters.
- **The page can still be a bad one.** What a link says and where it leads are two things, and letters of other alphabets can look like
  Latin ones. Show the whole target, and open a link only when the user pressed it. Pavo never opens one by itself.
- Every call that returns `Ok` is answered once, with the same link. `Ok` in the answer means that the system took the link, not that the
  page shows. The window never waits.
- The user can have chosen another application than a browser for web addresses, and that one opens then.
- In a test nothing opens. Look at `host().opened_links()` and answer with `ui.send(PlatformEvent::link_opened(url, result))`. Links are
  checked as in a window. `Harness::refuse_open_link` is a system that cannot do it.
- Not tried with a real browser on any system.

The example [`markdown`](../crates/pavo-sdk/examples/markdown.rs) opens the links of a conversation when it runs with
`--features open-file`.

### Asking for attention

A long task is done and the user is in another application: `cx.window_command(WindowCommand::RequestAttention)`, with
`pavo::app::WindowCommand`, marks the button in the task bar without taking the focus. Send it from `on_platform_event`, for example at
`PlatformEvent::Woken`. It ends when the window gets the focus; see
[the README](../README.md#asking-for-attention).

### One running copy

The user opens a second file from the file manager, and it should appear in the window that is open. This is experimental and
behind a Cargo feature, because the engine needs `unsafe` code for it on Windows:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.17.0", features = ["single-instance"] }
```

Give the application an id and a message that holds a `Launch`:

```rust,ignore
#[derive(Clone)]
enum Msg {
    StartedAgain(Launch),
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Viewer", Viewer::default())
        .single_instance("org.example.Viewer", Msg::StartedAgain)
        .run()
}
```

A second start gives its arguments to the first copy, and its `run` returns `Ok(())` without a window. The first copy gets the
message in `on_message`:

```rust,ignore
Msg::StartedAgain(launch) => {
    let names = launch.arguments().iter();
    // The other process ran in a directory of its own, so a relative name needs it.
    self.files.extend(names.map(|name| launch.directory().join(name)));
    cx.window_command(WindowCommand::Raise);
}
```

- Load files in the message of `on_start`, not before `run`: a second copy would load them for nothing.
- When the state itself is slow to build, take the claim first with `InstanceClaim::claim`, and give it to
  `single_instance_claimed`. A later start waits for the window for 10 seconds at most, so what comes between the claim and
  `run` has to be shorter than that:

  ```rust,ignore
  let Some(claim) = InstanceClaim::claim("org.example.Viewer")? else {
      return Ok(()); // the running copy has the arguments
  };
  let viewer = Viewer::load();
  Application::new("Viewer", viewer)
      .single_instance_claimed(claim, Msg::StartedAgain)
      .run()
  ```
- The arguments of the first start do not arrive as a message. Read them in `main`, with `Launch::of_this_process()`.
- The second process waits until the first one has the message. After 10 seconds it gives up, and `run` returns
  `Error::SingleInstance`: the first copy may hang.
- Only processes of the same user reach the application. Another program of that user can, so check the arguments as you check
  those of a command line.
- An administrator and a normal copy on Windows are two applications, and so are copies on two displays on Linux.
- On macOS the Finder shows the running copy itself, and the files opened that way do not arrive. On Wayland the window does not
  come to the front. On other systems than Windows, Linux and macOS the option does nothing.
- To test it, send the message yourself with `Launch::new(["notes.txt"], "/home/ada")`.
- The automatic tests ran on Linux, with two processes. A second start was tried by hand on one Windows 11 machine, and
  the code for macOS was only compiled.

The example [`single`](../crates/pavo-sdk/examples/single.rs) is complete.

### An icon in the system tray

This is experimental and behind a Cargo feature that is off by default:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.17.0", features = ["tray"] }
```

`Ui::tray` describes the icon from the state, like `view` describes the window. Closing the window can then hide it, while the
application goes on:

```rust
# #[cfg(feature = "tray")]
# mod tray {
use pavo::app::{DecodedImage, UiCx, WindowCommand};
use pavo::prelude::*;
use pavo::tray::{TrayIcon, TrayMenu};

struct Backup {
    icon: DecodedImage, // square, 32 pixels or more
    paused: bool,
}

#[derive(Clone)]
enum Msg {
    Open,
    Pause,
    Close,
    Quit,
}

impl Ui for Backup {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {} // handled in `on_message`

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Open => cx.window_command(WindowCommand::Raise),
            Msg::Pause => self.paused = !self.paused,
            Msg::Close => {
                if !cx.hide_to_tray() {
                    cx.exit(); // no icon to come back with
                }
            }
            Msg::Quit => cx.exit(),
        }
    }

    fn tray(&self) -> Option<TrayIcon<Msg>> {
        let menu = TrayMenu::new()
            .disabled_item("Backup")
            .separator()
            .item("open", "Open", Msg::Open)
            .check_item("pause", "Paused", self.paused, Msg::Pause)
            .item("quit", "Quit", Msg::Quit);
        let icon = TrayIcon::new("org.example.Backup", self.icon.clone());
        Some(icon.tooltip("Backup").menu(menu))
    }

    fn view(&self) -> Element<Msg> {
        label(if self.paused { "Paused" } else { "Running" })
    }
}

fn application(icon: DecodedImage) -> Application<Backup> {
    Application::new("Backup", Backup { icon, paused: false }).on_close(Msg::Close)
}
# }
```

- **The window always has a way back.** `hide_to_tray` hides it only while the desktop shows the icon, and returns `false` otherwise:
  then close the window as here, or minimize it. If the icon goes away later, the window opens by itself.
- **What works where:** Windows shows the icon and hides the window. So does Linux with X11, if the desktop has a tray; GNOME needs an
  extension. With Wayland there can be an icon, but no window can be hidden, so `hide_to_tray` is always `false`. macOS has no
  icon yet, so it is `false` there too.
- **Keep an "Open" item in the menu.** A click on the icon opens the window, but some Linux desktops open the menu instead.
- With [one running copy](#one-running-copy) as well, a later start is another way back: the `WindowCommand::Raise` that answers it
  opens the hidden window. A start that comes while the user quits is not lost: it opens a window of its own.
- A hidden window draws nothing. Timers and threads still wake the application, and the icon follows the state.
- To show whether the window can hide, take the status with `TrayIcon::on_status`. The example `tray` does.
- Offer a button that hides the window only where `UiCx::can_hide_window` is `true` (experimental) and the icon is shown.
  The first is `false` with Wayland.
- An icon that cannot be shown is reported to `Application::on_error`, once.
- When Explorer ends on Windows, nobody tells the application. A hidden window then waits until Explorer runs again.
- A test has a tray of its own: `Harness::set_tray_shown(true)` first, then `activate_tray()`, `choose_tray("pause")` and
  `host().window_hidden()`.
- On one Windows 11 machine the icon appeared, and the window hid to the tray and came back. The tooltip and the choices of the
  menu were not tried there, and nothing was tried on a Linux desktop.

### A notification of the system

A long task is done and the user is in another application. This is experimental and behind a Cargo feature that is off by default.
It is not in a release yet:

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", features = ["notifications"] }
```

`UiCx::notify` sends the notification under a key that you choose. What becomes of it comes to `Ui::on_notification`, which turns it
into a message:

```rust
# #[cfg(feature = "notifications")]
# mod notify {
use pavo::app::{UiCx, WindowCommand};
use pavo::notifications::{Notification, NotificationEvent};
use pavo::prelude::*;

struct Export {
    status: String,
}

#[derive(Clone)]
enum Msg {
    Finished(String),
    Open,
    NotShown(String),
}

impl Ui for Export {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {} // handled in `on_message`

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Finished(file) => {
                let done = Notification::new("Export finished", file).with_app_name("Export");
                cx.notify("export", done.with_click(true));
            }
            Msg::Open => cx.window_command(WindowCommand::Raise),
            Msg::NotShown(why) => self.status = why,
        }
    }

    fn on_notification(&self, _key: &str, event: &NotificationEvent) -> Option<Msg> {
        match event {
            NotificationEvent::Clicked { .. } => Some(Msg::Open),
            NotificationEvent::Failed { error, .. } => Some(Msg::NotShown(error.to_string())),
            _ => None,
        }
    }

    fn view(&self) -> Element<Msg> {
        label(self.status.clone())
    }
}
# }
```

- **Every `notify` is answered once**, with `Sent` or `Failed`. "Sent" means that the system took it. No system tells whether the user
  saw it, so show the result in the window too.
- **What works where:** Windows, and Linux if the desktop has a notification server. Elsewhere the answer is `Failed` with
  `NotificationError::Unsupported`.
- **A click may never come.** The user can dismiss the notification, some Linux desktops report no clicks (`Sent { click: false, .. }`),
  and on Windows it can be clicked for at most a minute. On Wayland the click does not bring the window to the front.
- The text is plain: `<b>` in a file name is shown as it is. A title longer than 63 UTF-16 units and a body longer than 255 are cut.
- The window never waits for the system. A notification server that hangs gives `NotificationError::TimedOut` after a few seconds.
- On Windows the notification has the name of the executable and a plain icon, comes with a temporary icon in the system tray, and goes
  away when the application ends. Nothing is written to the registry.
- In a test, look at `host().notifications()` and answer with `Harness::send_notification_event(0, NotificationEvent::clicked())`.
  `Harness::refuse_notifications` is a system without them.
- A real notification was seen on one Windows 11 machine only; no Linux desktop was tried.

The example [`notify`](../crates/pavo-sdk/examples/notify.rs) is complete.

### A 3D model

This is experimental. A model is a mesh, which your application creates, keeps and destroys like a texture, and the painter
of a `Canvas` puts it into a scene with a camera and a light:

```rust
use std::hash::{DefaultHasher, Hash, Hasher};

use pavo::app::{EngineError, EventFlow, PlatformEvent, UiCx};
use pavo::drawing::{Camera3d, DisplayList, Light3d, MeshData, MeshHandle, Object3d, Scene3dPrimitive};
use pavo::prelude::*;
use pavo::testing::Harness;
use pavo::theme::Color;
use pavo::widgets::Canvas;

#[derive(Clone)]
enum Msg {
    Load,
    Turn,
}

#[derive(Default)]
struct Viewer {
    mesh: Option<MeshHandle>,
    angle: f32,
}

/// A pyramid without a floor: the corners and normals of its sides, and three numbers of corners for each triangle.
fn pyramid() -> Result<MeshData, EngineError> {
    let (mut corners, mut normals) = (vec![], vec![]);
    for (x, z) in [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)] {
        corners.extend([[x - z, -1.0, z + x], [x + z, -1.0, z - x], [0.0, 1.0, 0.0]]);
        normals.extend([[x, 0.5, z]; 3]);
    }
    MeshData::new(corners, normals, (0..12).collect())
}

impl Viewer {
    fn load(&mut self, cx: &mut UiCx<'_>) {
        // A real application shows the error.
        self.mesh = pyramid().and_then(|data| cx.create_mesh(&data)).ok();
    }
}

impl Ui for Viewer {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        if let Msg::Turn = msg {
            self.angle += 0.3;
        }
    }

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Load => self.load(cx), // the message of `Application::on_start`
            msg => self.update(msg),
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        // The window has a new GPU device, and the old mesh is gone.
        if let PlatformEvent::GpuRestored = event {
            self.load(cx);
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<Msg> {
        let (mesh, angle) = (self.mesh, self.angle);
        let mut key = DefaultHasher::new();
        (mesh, angle.to_bits()).hash(&mut key);
        let canvas = Canvas::new(move |canvas| {
            let mut list = DisplayList::new();
            let eye = [4.0 * angle.sin(), 1.5, 4.0 * angle.cos()];
            let camera = Camera3d::new(eye, [0.0; 3], [0.0, 1.0, 0.0], 0.8, 0.1, 100.0);
            if let (Some(mesh), Ok(camera)) = (mesh, camera) {
                let object = Object3d::new(mesh, Color::rgb(0.9, 0.5, 0.2));
                let light = Light3d::new(eye, 0.8, 0.2);
                list.push_scene3d(Scene3dPrimitive::new(canvas.rect, camera, light, [object]));
            }
            list
        });
        column([
            Element::canvas(canvas.paint_key(key.finish())).fill(),
            button("Turn", Msg::Turn).with_key("turn"),
        ])
        .fill()
    }
}

// The test, with a GPU that gives out handles and draws nothing:
let mut ui = Harness::builder(Viewer::default(), Size::new(320.0, 240.0)).simulated_gpu(true).start();
ui.post([Msg::Load]);
let old = ui.app().mesh;
ui.lose_gpu().restore_gpu();
assert!(ui.app().mesh.is_some() && ui.app().mesh != old);
assert_eq!(ui.host().live_meshes(), 1);
```

- **Put the handle and the camera into `paint_key`.** The painter runs again only when the key changes. After
  `GpuRestored` the handle is all that is new, and without it in the key the canvas keeps the scene with the dead mesh.
- **After `GpuRestored` create every mesh and every texture again.** Keep what they are made from, or build it again as above;
  a clone of a `MeshData` shares its numbers. Between the loss and this event, creating fails with `EngineError::DeviceLost`. A
  frame follows by itself. A dead mesh is left out of the picture without an error or an event; only `mesh_draws_skipped` of
  `cx.diagnostics()` counts it.
- A mesh does not change. For another model, create the new one and call `cx.destroy_mesh` with the old one: dropping the
  handle gives nothing back. After that call `cx.request_redraw()` if no message of a widget brought you there.
- `cx.mesh_status` says whether the GPU took the mesh. In a window the answer is there when `create_mesh` returns; no event
  brings it.
- For a picture on the model, give each corner its place in the picture with `MeshData::with_uvs`, and the object a texture
  with `Object3d::with_texture(ObjectTexture::new(texture))`.
- The edges are jagged without `Application::msaa(Msaa::Auto)`.
- Pavo reads no model files. Build a large `MeshData` on a thread and wake the application with `cx.proxy()`.
- The example [`model`](../crates/pavo-sdk/examples/model.rs) has a picture on the model, the mouse and the wheel. All of this
  was tested with a software renderer and a simulated loss, not in a real window or on a real GPU.

## Test your application

`pavo::testing` runs an application without a window, a GPU or fonts, so its tests run with `cargo test` on any machine.
A `Harness` clicks and types like a user, and you look at the state and at the picture:

```rust
use pavo::app::WidgetId;
use pavo::prelude::*;
use pavo::testing::{Harness, dump_display_list};

#[derive(Clone)]
enum Msg {
    Draft(String),
    Add,
}

#[derive(Default)]
struct Todo {
    draft: String,
    tasks: Vec<String>,
}

impl Ui for Todo {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Draft(text) => self.draft = text,
            Msg::Add => self.tasks.push(std::mem::take(&mut self.draft)),
        }
    }

    fn view(&self) -> Element<Msg> {
        column([
            row([
                input(&self.draft, Msg::Draft).with_key("draft"),
                button("Add", Msg::Add).with_key("add"),
            ])
            .with_key("new"),
            column(self.tasks.iter().map(label)),
        ])
    }
}

// The test:
let mut ui = Harness::new(Todo::default(), Size::new(560.0, 480.0));
ui.click(&WidgetId::from_keys(["new", "draft"]));
ui.type_text("Buy milk");
ui.click(&WidgetId::from_keys(["new", "add"]));

assert_eq!(ui.app().tasks, ["Buy milk"]);
assert_eq!(ui.app().draft, "");
let picture = dump_display_list(ui.render());
assert!(picture.contains("\"Buy milk\""), "not in the picture:\n{picture}");
```

In your project the lines below `// The test:` go into a function with `#[test]`, for example at the end of `src/main.rs`.

- `WidgetId::from_keys` takes the keys on the way from the root to the widget. The element that `view` returns has none.
  `click` fails the test when the widget is not there or cannot be seen.
- `ui.press("Ctrl+S")` presses keys, `ui.advance(Duration::from_secs(4))` lets a timer fire without waiting, and
  `ui.focused()` is the widget with the focus.
- **The harness runs your `Ui`, not the `Application` around it.** There are no shortcuts, no `on_start` and `on_close`, no
  title and no error reports. Send the message of a shortcut yourself, `ui.post([Msg::Add])`, and check with
  `ui.ui_app().last_error()` that no view was rejected.
- Every character has the same width, so positions that depend on text differ from those in a window. `cx.proxy()` is
  `None`: test the function that takes the result of a thread, not the thread.
- Creating a texture or a mesh fails, because a harness has no GPU. `Harness::builder(app, size).simulated_gpu(true).start()`
  has one that gives out handles and draws nothing, and `ui.lose_gpu().restore_gpu()` plays its loss, as in
  [A 3D model](#a-3d-model).
- Look in the picture for a text or a colour, and do not compare all of it: the form of `dump_display_list` can change.

This part of the SDK is experimental.

## A release for Windows

A Rust program for Windows opens a console window beside its own. An attribute at the top of `src/main.rs` turns the console off,
here for release builds only:

```rust,no_run
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::fs::OpenOptions;
use std::io::Write;

use pavo::prelude::*;

struct App;

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> Element<()> {
        label("Hello")
    }
}

/// Adds a line to a file. There is nothing left to tell the user with when that fails too.
fn log(error: &pavo::Error) {
    let path = std::env::temp_dir().join("my-app.log");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{error}");
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("App", App)
        .on_error(log) // failures while it runs
        .run()
        .inspect_err(log) // the reason why it did not start
}
```

**Without the console there is usually no standard error either.** What `main` returns and the default reports of `Application`
are then lost: on a machine without a graphics adapter that fits, the user double-clicks the program and sees nothing. So write
both to a file, as above, in a folder that you can ask the user for.

Not tried on a machine without an adapter.

Two more things before you hand the program to others:

- **Ship the licence notices.** Put [`THIRD_PARTY_NOTICES.md`](../../engine/THIRD_PARTY_NOTICES.md) next to the program, on
  every system: it covers the Unicode data and the lists of fonts, which every program contains, the parts of AccessKit that come
  from Chromium, and `rfd`, which the feature `file-dialog` adds on macOS. The notices of all other
  crates are not in it; collect them from your own `Cargo.lock`, for example with `cargo about`.
- **Keep the paths of your computer out of the program.** By default a release build contains the full paths of the files it was
  built from, often with your user name. In the `Cargo.toml` at the root of your workspace:

  ```toml
  [profile.release]
  trim-paths = "object"
  ```

  This needs cargo 1.101 or newer. It does not hide a path that the code puts in itself, for example with
  `env!("CARGO_MANIFEST_DIR")`: search the finished program for your user name.

## Build settings

Cargo takes the profiles from the `Cargo.toml` at the root of **your** workspace, not from a dependency, so Pavo cannot set
them for you. Both blocks below are optional. The numbers were measured with Pavo 1.11.0 on Linux, on one application (a list
of 10,000 rows, a search field, an editor of 40 lines and 6 buttons). Expect other numbers on your machine and application;
Windows and macOS were not measured.

**A smaller program to hand out:**

```toml
[profile.release]
lto = "fat"
codegen-units = 1
strip = true
```

| Release profile | Size of the program |
|---|---|
| Cargo's default | 21.2 MB |
| `strip = true` | 15.9 MB |
| `lto = "fat"`, `codegen-units = 1`, `strip = true` | 12.7 MB |

The price:

- A clean release build took about 2.6 times as long with `lto = "fat"` and `codegen-units = 1`. The rebuild after a change to
  your code was not measured with them; expect it to be slower too, because the whole program is optimised again.
- `strip = true` removes the names of functions, so the backtrace of a crash no longer says where it happened. Keep an
  unstripped build of what you hand out if you need to read such a report.
- No clear gain in the time of a frame was measured. These settings are for the size.

`lto = "thin"` was measured too: it took longer to build and the stripped program was not smaller.

**Faster development builds:**

```toml
[profile.dev]
debug = "line-tables-only"
```

A clean build took 69 s instead of 115 s, and the `target` directory had 1.4 GB instead of 2.3 GB (one build each). The
rebuild after a change took as long as before. The price: a backtrace still names files and lines, but a debugger can no
longer show the values of variables. Remove the line when you need a debugger.

**Do not set `panic = "abort"`**, although it makes the program smaller. The engine catches a panic of the graphics driver
when it gives GPU resources back, for example after the device was lost. With `abort` nothing can be caught, and such a panic
ends your whole application.

## When something goes wrong

**The window does not change any more, and standard error says `two children of .. have the key ..`.** Two children of
one element have the same key. The view is rejected and the window keeps the last good frame. `Application` prints
this line, and `.on_error(..)` sends it somewhere else. The plain `run` function says nothing, so prefer
`Application`.

**The focus jumps to another row when a row is added or removed.** The rows have no key, or their key is their index.
See [step 2](#step-2-checkboxes-with-keys).

**A result of a timer, a thread or the clipboard shows only after the mouse moves or a key is pressed.** The state
changed, but nothing asked for a frame. Call `cx.request_redraw()` in `on_platform_event`.

**A list does not scroll and pushes other widgets out of the window.** Its height comes from its content. See [step
3](#step-3-a-list-that-scrolls), and look for a column around it that has no `.fill()`.

**The program ends at once with an error.** `run` returns the error, and a `main` that returns `Result<(),
pavo::Error>` prints it. The word inside `Platform(..)` says which part failed:

| Output | Meaning | What to do |
|---|---|---|
| `Error: Platform(NoAdapter(".."))` | No graphics adapter was found, or the environment variable `WGPU_BACKEND` names one that is not there | Install a GPU driver, or on Linux `mesa-vulkan-drivers`. Remove `WGPU_BACKEND` |
| `Error: Platform(Font("no system fonts found"))` | The system has no fonts | Install some, for example `fonts-dejavu-core` |
| `Error: Platform(EventLoop(".."))` or `Window(..)` | The system gave no window, for example because there is no display | Start it in a desktop session |
| `Error: Platform(Device(".."))`, `Surface(..)` or `Budget(..)` | The GPU was found but could not be set up for the window | Update the driver |
| `Error: Shortcut { .. }` or `PlainShortcut { .. }` | A chord of `Application::shortcut` or `focus_escape` cannot be read, is used twice, or is a single character | Correct the chord |

To show the user a sentence and not this, handle the error yourself: `println!("{error}")` prints a text in English.

**A name from an error message or from a signature is not in `pavo`.** The SDK exports names one by one. The modules
are `pavo::app`, `pavo::widgets`, `pavo::layout`, `pavo::theme` and `pavo::drawing`; the prelude has only the most
common ones. If a type that you need is in none of them, please open an issue. For tests there is `pavo::testing`.

The documentation of names that come from pavo-engine, such as those of `pavo::drawing`, `PlatformEvent` and
`TextureHandle`, is in English like that of the SDK. Only the [manual of the engine](../../engine/docs/SDK.md) is in Vietnamese; the
[examples](../README.md#examples) and the [README](../README.md) show how to use these names from the SDK.
