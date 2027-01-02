# pavo-ui

A declarative UI framework in Rust, built on pavo-engine. An application is a type that implements `Ui`: it owns its state, changes that state in `update` when a widget sends a message (`Msg`), and describes the whole widget tree from the state in `view`, in the style of the Elm architecture. pavo-ui keeps the state of each widget between frames (focus, hover, scroll position, text being edited), lays the tree out, paints it into the engine's display list and routes input to the widgets. Its only dependency is pavo-engine: there is no egui, web view or browser terminal underneath.

Where it sits:

- [pavo-engine](../engine/README.md): window loop, headless runtime, GPU rendering (wgpu), text. It knows nothing about widgets.
- **pavo-ui** (this directory): elements, layout, themes, interaction, widgets. Its module `pavo_ui::engine` holds the engine items that an application needs, by name.
- [pavo-sdk](../sdk/README.md): the entry point for application developers, a curated API on top of pavo-ui. **If you are building an application, start there.**

## Status

Version `1.16.0` (tag `v1.16.0`), on pavo-engine `1.16.0`. The main limits are in the [release notes](../RELEASE_NOTES.md). The API follows Semantic Versioning ([policy](../sdk/API-POLICY.md#versioning)). Most items are documented as experimental: little tried, but covered by the same promise. It is **not published to crates.io** (`publish = false`), and the crate name has not been checked for availability or trademark conflicts, so nothing here promises a published name.

## Requirements

- Rust `1.101.0` with rustfmt and clippy, pinned in [`rust-toolchain.toml`](rust-toolchain.toml); edition 2024.
- pavo-engine, from the directory `engine` of this repository. Opening a window or rendering offscreen needs what the engine needs: a GPU with a Vulkan, DX12 or Metal driver, or a software adapter, and system fonts. On headless Linux, CI installs `mesa-vulkan-drivers`, `libvulkan1`, `fonts-dejavu-core` and `fonts-noto-core`.
- Most tests need neither a GPU nor fonts (see [Testing without a window](#testing-without-a-window)).

Platforms checked so far, and how far:

- Linux and Windows: CI builds the workspace, runs clippy and runs the test suite on `ubuntu-latest` and `windows-latest`. Tests that need a GPU adapter or system fonts print `SKIPPED` and pass when none is found, unless `PAVO_REQUIRE_GPU=1` is set. Two exceptions: the clipboard tests on the engine's headless loop in `tests/clipboard.rs`, `copy_and_paste_go_through_the_real_engine_loop` and `handle_then_post_in_one_engine_event_share_one_answer`, fail when no system font is found, whatever `PAVO_REQUIRE_GPU` says, so the suite needs system fonts to pass.
- Linux with a software GPU: a CI job runs the suite on lavapipe with `PAVO_REQUIRE_GPU=1`, including the offscreen rendering tests (`offscreen_*`), and fails if any test is skipped.
- Real windows: the examples `hello`, `focus_demo`, `form`, `checkbox`, `menu`, `split`, `dock`, `table`, `custom_header`, `canvas_grid`, `chat` and `image` open a window. CI only compiles them. The table and the dock were checked by hand on Windows 11 on a development build. For 1.3.0 an application for testing was tried with a mouse on one Windows 11 machine: pressing a whole row and a whole column, pressing an icon button, dragging a file onto a folder, choosing in the file dialogs, and pasting a screenshot. No other manual check is recorded. Input method editors (Telex, Unikey, Japanese IME) were tested only with simulated events, not with a real IME.
- Web (`wasm32-unknown-unknown`): CI only type-checks the library. The tests and examples are not built for this target, and nothing has been run in a browser.
- macOS: CI checks that the library and the tests compile. Never run.

## Use it

From a copy of the repository beside your project:

```toml
[dependencies]
pavo-ui = { path = "../pavo/ui/crates/pavo-ui" }
```

The Cargo feature `file-dialog`, off by default, adds `UiCx::open_file_dialog`: the dialogs of the system for files and folders. On macOS it needs the crate `rfd`. The feature `single-instance`, also off by default, turns on `pavo_ui::engine::platform::instance`.

The Cargo feature `tray`, off by default, adds an icon in the system tray, described by `Ui::tray`, and `UiCx::hide_to_tray`, which hides the window while the desktop shows the icon. The window opens by itself when the icon goes away. See the module `pavo_ui::tray` for what works on which system. Not checked with a real tray.

The Cargo feature `open-file`, off by default, adds `UiCx::open_with_default_app`: it opens an existing file in the application that the system uses for it. Opening a program runs it, and Pavo does not look at the kind of the file, so the application needs a list of the kinds that it opens. Not checked with a real application. The same feature adds `UiCx::open_in_browser`, which opens a link that starts with `http://` or `https://` and refuses everything else, for the links of a text that the application does not trust. Not checked with a real browser.

The Cargo feature `notifications`, off by default, adds `UiCx::notify`, which sends a notification of the system, and `Ui::on_notification`, which hears what became of it. Windows and Linux only; see the module `pavo_ui::notifications`. Not checked with a real notification.

`WindowConfig::with_material` shows Mica or Acrylic of Windows 11 behind the view: the background of the theme is then left out, and surfaces are painted as usual. The background stays when the theme does not have the light or dark mode of the system, because the material follows the system. Not checked in a real window.

Reach the engine through `pavo_ui::engine` instead of adding pavo-engine as a second dependency. Quads and profiling are not there; if you add pavo-engine for them, it must come from the same copy, or Cargo builds two engines whose types do not match.

## A first look

A window with two labels and a button. This is [`crates/pavo-ui/examples/hello.rs`](crates/pavo-ui/examples/hello.rs) with its comments removed and its strings translated:

```rust
use pavo_ui::app::run;
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::platform::WindowConfig;
use pavo_ui::layouts::Insets;
use pavo_ui::runtime::Ui;
use pavo_ui::themes::Theme;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Pressed,
}

struct Hello {
    presses: u32,
}

impl Ui for Hello {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Pressed => self.presses += 1,
        }
    }

    fn view(&self) -> Element<Msg> {
        Element::panel(vec![
            Element::label("Hello, Pavo UI"),
            Element::label(format!("Presses: {}", self.presses)),
            Element::button("Press", Msg::Pressed).with_key("press"),
        ])
        .padding(Insets::all(16.0))
        .gap(8.0)
    }

    fn theme(&self) -> Theme {
        Theme::dark()
    }
}

fn main() -> Result<(), pavo_ui::engine::Error> {
    run(
        WindowConfig::new("Pavo UI: hello", Size::new(640.0, 360.0)),
        Hello { presses: 0 },
    )
}
```

Run the original with `cargo run -p pavo-ui --example hello`.

The same `Hello` type (without `main`) runs without a window, a GPU or fonts under `testing::Harness`, which drives the app with virtual time and real input events. The button is found by its key:

```rust
use pavo_ui::engine::geometry::Size;
use pavo_ui::id::WidgetId;
use pavo_ui::testing::Harness;

#[test]
fn pressing_the_button_counts() {
    let mut h = Harness::new(Hello { presses: 0 }, Size::new(640.0, 360.0));
    h.click(&WidgetId::from_keys(["press"]));
    h.click(&WidgetId::from_keys(["press"]));
    assert_eq!(h.app().presses, 2);
}
```

## What is in it

The crate is `crates/pavo-ui`. Everything below is in the code at the current commit; [`docs/CODEMAP.md`](docs/CODEMAP.md) lists every module, public item and test file.

- **Elements** (`components`): `Element<Msg>` is an immutable description of the tree, built with `Element::label`, `button`, `panel`, `row`, `column`, `stack`, `scroll_view` and `scroll_row`, plus one constructor per widget below. Each element carries layout properties (`width`, `height`, `fill`, `padding`, `gap`, `align`, `justify`, `min_size`, `max_size`), style properties (text role, font weight and italic style, colour role, surface, border, radius, button tone, wrapping, disabled) and interaction properties (focusable, key capture, cursor icon). Keys (`with_key`) give widgets a stable identity, so their state survives reordering.
- **Widgets** (`widgets`), 26 modules:
  - `button`, `label`, `panel`: painting of buttons, labels and container backgrounds and borders (`Panel`, `Row`, `Column`, `Stack`, `ScrollView`);
  - `rich_text`: `RichText`, a text of bold, italic, code and coloured runs that wrap as one paragraph; the user selects it with the mouse (drag, double and triple click, Shift+click) and copies it with `Ctrl+C`, and the application adds a context menu with `UiCx::selected_text`;
  - `markdown`: `Markdown`, a text in Markdown shown as headings, paragraphs, lists, quotes, tables, links and code blocks that the user can copy; it can grow while it arrives, and the application receives the target of a pressed link and decides what to do with it;
  - `checkbox`: `Checkbox`, a box with a one-line label that is unchecked, checked or mixed, toggled by a click or Space; the application keeps the state;
  - `switch`: `Switch`, an on/off switch with a one-line label, for settings that take effect at once; same keys as `Checkbox`;
  - `progress`: `ProgressBar`, a determinate progress bar from 0 to 1; it takes no input;
  - `radio`: `RadioGroup`, a column of options of which one is selected; one Tab stop, the arrow keys move and select;
  - `slider`: `Slider`, a number in a range with an optional step, set by dragging or with the keyboard; it reports the value while the thumb is being dragged;
  - `image`: `Image`, a texture the application created, fitted into a box, with a source region, sampling and opacity;
  - `scroll`: vertical `ScrollView` and horizontal `ScrollRow` with a scrollbar and "scroll into view"; a scroll area can stay at its end while content is added, and then keeps what the user is reading in place when older content loads above (`Element::follow_end`);
  - `list`: `ListView`, a list with groups and an active row, driven by the arrow keys;
  - `virtual_list`: `VirtualList`, the same list for thousands of rows, of equal height or as tall as their content (`RowHeight::Estimated`), such as chat messages; it builds only the rows around the viewport, and `UiCx::scroll_to_row` shows any row by its index;
  - `tabs`: `TabBar`, tabs with status badges;
  - `dock`: `Dock`, nested splits whose cells are groups of tabs; the user moves tabs by dragging (an overflowing tab bar scrolls while a tab is held at its end) or with the keyboard; the application keeps the layout (`DockTree`) and applies the actions it receives;
  - `split`: `SplitPane`, columns or rows separated by splitters the user drags or moves with the arrow keys; the application keeps the sizes;
  - `table`: `Table`, a header with resizable columns over a virtualised list of rows; a cell holds one line of text or a widget;
  - `modal`: `Modal`, an overlay that traps focus (confirmation dialog, command palette);
  - `popup`: `Popup`, an overlay placed next to a widget or a point; it flips and stays inside the window, and a click outside or Escape asks the application to close it;
  - `menu`: `Menu`, a popup with a list of commands (disabled items, separators), driven by the arrow keys, Home, End, Enter and Space, or by typing the first letter of an item; it scrolls when it is taller than the window;
  - context menus: `Element::on_context_menu` on any element, and on the rows of lists and tables, sends a message with the position of a right click, or of the ContextMenu key or Shift+F10; the application opens a `Menu` there;
  - pressable rows: `Element::on_press` makes a whole `row` or `column` act as one button (mouse, Enter, Space, screen reader; `Element::press_keys` chooses the keys and lets the others through to the application), and `Element::selected` gives it the selection background; a button inside keeps its own clicks;
  - dragging: `Element::on_drag` tells the application where the pointer is while the user drags an element and when the user lets go, and which element marked with `Element::drop_target` is under it; Escape, a lost window focus and a cancelled touch cancel it; `Element::on_drag_filter_map` does the same and lets the application send no message, so `view` is not built again, while the place to drop stays; `ListItem::on_drag` and `TableRow::on_drag` make a row of a list, a virtual list or a table draggable, and the drag goes on when the row is scrolled away;
  - `icon_button`: `IconButton`, a button that shows only an icon, with a required name for screen readers; the icon is one of `Icon` or a path of the application (`PathIcon`); `IconButton::copying` copies a text and shows a tick for one second once it has arrived;
  - title bars that the application draws: `Element::window_drag` makes a `row` or `column` move, maximize and show the menu of the window, and `window_buttons` (`WindowButtons`) adds the minimize, maximize and close buttons with names for screen readers; both work under an open `Modal`, and the close button asks the application like the system does; empty on macOS, where the system keeps its buttons;
  - `tooltip`: `Element::tooltip` on any element, a short text shown next to it after the pointer rests on it or Tab focuses it; it takes no focus and blocks no click;
  - `select`: `Select`, a button that shows the current value and opens a menu to change it (also with the Down key); the application keeps the value;
  - `canvas`: `Canvas`, an area the application paints itself; the painter runs only when one of its inputs changes, not every frame, can measure text (`CanvasPaint::text_size`) to centre or right-align it, and knows when to show the focus (`CanvasPaint::focus_visible`);
  - `text_input`: `TextInput`, a single-line controlled text field with IME preedit, and copy, cut and paste (`Ctrl+C`, `Ctrl+X`, `Ctrl+V`, `Ctrl+Insert`, `Shift+Insert`, `Shift+Delete`), and undo and redo (`Ctrl+Z`, `Ctrl+Y`, `Ctrl+Shift+Z`); `TextInput::masked` hides the text for passwords;
  - `text_area`: `TextArea`, a multi-line controlled text field with soft wrapping and the same clipboard and undo keys.
- **Layout** (`layouts`): a one-axis flex layout over `Length`, `Insets`, `Align` and `Justify`, with text measured through the `TextMeasure` trait.
- **Themes and styles** (`themes`, `styles`): `Theme::light()` and `Theme::dark()`, with tokens for colour, radius, elevation, spacing, typography, controls and motion; WCAG contrast computation and an audit of text contrast in a display list. An application loads its own fonts with `UiCx::load_font`, or finds one of the system with `UiCx::system_font`, and names them in the theme. `Element::elevation` raises an element by one of three levels; the theme says what a level looks like (shadows, background, border). `Element::clip_children` cuts the children of a card at its rounded corners. `StateLayers::row_hover` makes rows under the pointer fainter or stronger than buttons. `Theme::with_density` gives a compact or a comfortable version of a theme.
- **Interaction** (`shortcuts`, `text_edit`): hit-testing, hover, press, click and double click, pointer capture, focus with Tab and Shift+Tab, widgets that keep every key (with `Ctrl+Shift+F6` as the default way out), application shortcuts parsed from strings such as `"Ctrl+Shift+T"`, and a text editing core (`TextEditState`) that does not depend on layout, fonts or a GPU.
- **Icons** (`icons`): a small set of 21 icons, drawn as a Unicode glyph, a few rectangles or a path, and `PathIcon` for an icon of the application.

### Testing without a window

The `testing` module is how the crate tests itself, and it is public:

- `FakeHost` stands in for the window and the engine, with a clipboard in memory that follows the engine's rule (reading only during a key or mouse button event); `Harness` runs a whole application on it with virtual time (`click`, `press`, `type_text`, `scroll_at`, `advance`, `put_clipboard`, `put_clipboard_files`, `put_clipboard_image`, ...), measuring text with `FixedAdvanceMeasure`, so no fonts and no GPU are needed. Textures and 3D meshes are refused unless `Harness::builder(..).simulated_gpu(true)` turns on a GPU that only gives out handles; `lose_gpu` and `restore_gpu` then play the loss of a real one.
- `dump_display_list` turns a frame into text, and `assert_golden` compares it with a file under `tests/golden/` (rewrite the files with `PAVO_UI_UPDATE_GOLDEN=1`).
- `audit_targets` and `audit_text_sizes` check minimum hit targets and text sizes.
- `run_scripted` runs an application on the engine's real headless runtime with scripted input; it measures text with system fonts.

Examples in [`crates/pavo-ui/examples`](crates/pavo-ui/examples):

- `hello`;
- `focus_demo`: focus and shortcuts;
- `form`: text fields, a checkbox, a switch, a group of options, a slider, a progress bar and a dialog;
- `checkbox`: a panel of settings with a three-state "all" box;
- `menu`: a command menu, also opened with a right click, a select, and tooltips;
- `chat`: messages of mixed styles that can be selected and copied, also from a context menu;
- `split`: resizable columns and rows, and a table with resizable columns;
- `dock`: a workspace of tab groups that can be split, moved and closed;
- `table`: a `Table` of 10,000 rows with resizable columns, a button that restores the default widths and a semibold status line;
- `custom_header`: a title bar drawn by the application;
- `image`: an image decoded on a background thread, with loading and error states;
- `canvas_grid`: a monospace character grid on a `Canvas`;
- `gallery_render`: renders widget scenes, among them text fields, a sorted table, image fits and a dock, offscreen to PNG files with a software adapter and the fonts bundled next to it.

## Known limits

- `ListView` is not virtualised: every row is a node in the tree, so building a frame costs time in proportion to the number of rows. Use `VirtualList` for long lists.
- A `VirtualList` or `Table` inside a row of another `VirtualList` or `Table` shows no rows; `UiApp::last_error` reports it.
- A scroll area has one axis: `ScrollView` scrolls vertically and `Element::scroll_row` horizontally; nest them for both. Content added or resized above what the user is reading moves it.
- `SplitPane`: a splitter is 8 dp thick by default, less than the 24 dp of WCAG 2.5.8; `audit_targets` accepts that as an exception of this project, and an application that needs 2.5.8 raises `Theme::controls.splitter_size` to 24. Splitters show the column or row resize cursor of the engine (experimental), not yet checked in a real window.
- `Dock`: the user moves tabs by dragging them or with Ctrl+Shift+Left/Right, Alt+Shift+arrow and Ctrl+Alt+Shift+arrow (to an outer edge of the dock) on a focused tab bar, and the application receives `DockAction::Move`. Some desktops keep Ctrl+Alt+Shift+arrow for themselves; the application can then offer its own command. A panel in a tab that is not selected is not in the tree, so it loses its scroll position and other widget state. Its splitters follow the limits of `SplitPane` above.
- `Table` does not sort its rows (the application does) and scrolls sideways only inside `Element::scroll_row`. Tab reaches only the cell widgets of the active row. Its header splitters follow the limits of `SplitPane` above; for a way to resize without dragging (WCAG 2.5.7), the application provides a control such as a "default widths" button, as the example `table` does.
- `Switch` has no animation and keeps its label on one line. `ProgressBar` is determinate only: there is no animated form for work of unknown length. `RadioGroup` lays its options out in a column only and cannot disable a single option. `Slider` is horizontal only, has one thumb and draws no tick marks.
- `Popup`, `Menu` and `Select`: the overlay must be the last child of the root `Stack`, not a child of the widget it belongs to, and it finds that widget by key, so the key should be unique in the tree. There are no submenus, and no shortcuts shown in items. Typing a letter goes to the next item that starts with it; letters typed in a row do not form a word, and Vietnamese diacritics must match. A right click outside an open menu does nothing: it neither closes the menu nor opens another one. The arrow on a `Select` button is a character (`▾`), so it depends on the fonts of the machine.
- Tooltips hold plain text in one style, with a fixed delay of 500 ms. Rows of `ListView`, `VirtualList` and `Table` cannot have their own (a widget in a table cell can), and touch users do not see them.
- `RichText`: a selection stays inside one element, dragging does not scroll, and the keyboard selects everything or nothing. Runs are not links: those come only from `Element::markdown`. Inline code can sit slightly higher or lower than the text beside it. Not checked in a real window.
- `Markdown`: a selection stays inside one block and cannot start on a link, Tab does not stop at blocks of text, and a table cell is one line. Reference links, footnotes, strikethrough, task lists, HTML entities and indented code blocks are not read, and code has no colours. Screen readers and Tab go through a table column by column. The focus ring of a link on two lines surrounds both lines. Not checked in a real window or with a screen reader.
- `Image` draws textures that the application creates and destroys; it does not load files, cache or animate. An image shown at less than half its size is aliased, because the engine has no mipmaps.
- Undo in `TextInput` and `TextArea` keeps at most 256 steps and 2 MiB of text per field. The history is cleared when the application sets a `value` other than the text of the field, so a field whose application rewrites every change (for example to upper case) has nothing to undo. There is no way yet to trigger undo from outside the field, such as from a menu.
- A masked `TextInput` draws one `•` per character, so the number of characters shows. It has no undo, copy or cut, and the window's input method is off while it has the focus, so a password cannot be composed with one. The text itself stays in ordinary memory: the application receives it through `on_change`, and it is not wiped when dropped.
- `Element::font_weight` and `font_style` act on the elements that read `text_role`: labels, buttons, checkbox and switch labels, and text fields. Containers do not pass them to their children, and the text of `ListView`, `VirtualList`, `TabBar`, `RadioGroup` options, plain `Table` cells and `Table` column titles is always drawn in the theme's style; for a bold table cell, put a label in it with `TableRow::widget`. A font family without a bold face draws bold text as regular, with no error.
- `Element::text_overflow` shortens labels, buttons and the labels of a `TabBar` with "…", and `TableCell::text_overflow` the text of a table cell. Rows of `ListView` and `VirtualList`, menu items, tabs of a `Dock`, column titles of a `Table`, and the labels of checkboxes, switches and radio buttons are cut off without a mark. Nothing shows the hidden part by itself. Not checked in a real window.
- `UiCx::cell_size` and `CanvasPaint::cell_size` give the size of one character. Wide characters and characters from a fallback font have another width.
- `CanvasPaint::text_size` and `UiCx::measure_text` give the width and height of a text, not its baseline or the position of each character. Without a host, as in some tests of this crate, it returns nominal sizes.
- The scenes of `gallery_render` are still pictures of one state each, in one size; they do not cover `VirtualList` on its own or `Canvas`. Its bundled fonts have no glyph for the ascending sort mark, so its table is sorted in descending order.
- Fonts loaded with `UiCx::load_font` stay loaded until the application ends. The list of fallback fonts, and the font of a part of a text, cannot be set from the UI.
- A level of elevation has at most one outer and one inner shadow. Scroll areas and panes cut the shadows of what they contain, so leave padding around a raised card near an edge. An element that lies fully outside the visible area draws no shadow into it. `testing::audit_text_contrast` ignores shadows.
- `Element::clip_children` and an image with a `radius` cut what is drawn, not the hit area: the corners count as square for the pointer. At most four rounded cuts work inside each other; beyond that the outermost ones cut a square edge. A line of the card's own colour, up to one pixel wide, can show along a rounded edge that a child covers.
- `Theme::with_density` changes the spacing tokens and the control heights of the whole application. Spacing that the application or a widget sets as a fixed number stays, and text sizes stay.
- The icon set is small, and whether a glyph icon shows depends on the fonts of the machine. The edges of a path icon are jagged unless the window uses `Msaa::Auto`.
- Few widgets have a recorded check in a real window, and real input methods have none (see [Requirements](#requirements)). The clipboard, also for files (`UiCx::request_clipboard_files`), has been tested with `FakeHost` and the engine's headless runtime, not with the clipboard of an operating system. Of images (`UiCx::request_clipboard_image`), a screenshot was pasted on one Windows 11 machine.
- Cut deletes the selection only after reading the clipboard back in the same event and finding exactly the bytes it wrote, because the engine reports neither a write that the operating system refuses nor a write dropped while the window has no focus. The read-back confirms what the clipboard holds at the time of the read, not that this write succeeded: if the write is dropped while the clipboard already holds exactly the selected text, the cut still deletes, and the text is still in the clipboard. Any other answer turns the cut into a copy: if the operating system rewrites line breaks (for example `\n` to `\r\n`), cutting text with line breaks only copies it, and a host that does not answer clipboard reads never deletes on cut.
- A custom `UiHost` must implement both clipboard methods and, as the engine does, answer an event's reads once, right after that event and before any other event. One event is one call of `UiApp::handle` together with the `UiApp::post` calls given the `EventScope` that this `handle` returned, as in one `App::event` of the engine; `post` never starts an event, and reads made while handling a `ClipboardText` (in `handle` or in a `post` after it) get no answer. The same holds for reads of any kind made while handling a `ClipboardFiles` or a `ClipboardImage`: a host must drop them. An image may arrive after other events. A read made in a `post` whose scope is not the one of the latest `handle` of the same `UiApp` (an older scope, or a scope of another `UiApp`) is not waited for: the messages still run, but the app gets no answer for that read. Reading the clipboard from a `post` in an `App::event` that does not call `handle` is not supported, and keeping a scope for a later `App::event` breaks the contract in a way that `UiApp` cannot detect. In `Harness`, `Harness::post` runs after the host has closed the last event, so a read made there is outside any gesture and gets `Err(NotAllowed)`; to read in the same event as a key or a click, drive `UiApp` with `FakeHost` directly (`begin_event`, `handle`, `post`, `end_event`, then `take_clipboard_answer`). `UiApp` does not support hosts that answer late: an answer that comes after another event (input, timer, focus change, IME) is dropped, so the paste does not happen and the cut only copies. A host that never answers one read but answers later ones makes every later answer count as late, until the host changes. Changing the host (running again on a new engine) and `exit` forget the waiting read.
- A `ListView` row draws nothing when the host returns an invalid text measurement for its main text.

## Documentation

- [`docs/CODEMAP.md`](docs/CODEMAP.md): generated map of modules, public items, widgets, traits, tests and examples, with a machine-readable copy in [`docs/CODEMAP.json`](docs/CODEMAP.json). The text is in Vietnamese.
- [`docs/research/`](docs/research): performance measurements of the UI (baseline and invalidation cost). The text is in Vietnamese.
- API reference: `cargo doc -p pavo-ui --no-deps --open`. The doc comments of public items are in English.

## Layout of this directory

- `crates/pavo-ui`: the library (`src/`), integration tests and golden files (`tests/`), examples (`examples/`).
- `tools`: Python scripts (standard library only) that check architecture boundaries (`check_boundaries.py`), generate the code map (`generate_codemap.py`) and compare the public API between two commits (`api_surface.py`, `rustdoc_surface.py`), with their tests.
- `docs`: see [Documentation](#documentation).
- [`deny.toml`](deny.toml): `cargo-deny` configuration (advisories, licences, allowed sources).

## Development

The commands of the CI jobs `ui-check` and `ui-boundaries` (see [`.github/workflows/ci.yml`](../.github/workflows/ci.yml)), run in the directory `ui`:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo check --workspace --locked
# needs: rustup target add wasm32-unknown-unknown
cargo check -p pavo-ui --target wasm32-unknown-unknown --locked
# job `macos`; needs: rustup target add aarch64-apple-darwin
cargo check --workspace --tests --target aarch64-apple-darwin --locked
cargo test --workspace --locked
python -m unittest discover -s tools -p "test_*.py"
python tools/check_boundaries.py
python tools/generate_codemap.py --check
```

CI also runs `cargo-deny`, and a separate job (`ui-gpu`) runs the tests on lavapipe with `PAVO_REQUIRE_GPU=1`.

Conventions (from [`CONTRIBUTING.md`](CONTRIBUTING.md)):

- `docs/CODEMAP.md` and `docs/CODEMAP.json` are generated together by `tools/generate_codemap.py`. Do not edit them by hand: after changing modules, widgets, public items, traits, module docs, tests or examples, run `python tools/generate_codemap.py`, then `python tools/generate_codemap.py --check`, and commit both files.
- `tools/rust_scan.py` and some other scripts are copied from pavo-engine, and a change on one side has to be carried to the other by hand.

## License

Licensed under either of

- Apache License, Version 2.0 ([`LICENSE-APACHE`](LICENSE-APACHE))
- MIT license ([`LICENSE-MIT`](LICENSE-MIT))

at your option.

The font `BeVietnamPro-Regular.ttf` used by the `gallery_render` example is under the SIL Open Font License 1.1 ([`crates/pavo-ui/examples/gallery_render/fonts/OFL.txt`](crates/pavo-ui/examples/gallery_render/fonts/OFL.txt)); the library does not load it.

### Contribution

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
