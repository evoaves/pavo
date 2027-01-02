# Changelog

The versions of pavo-ui and pavo-engine that belong to each release are in [API-POLICY.md](API-POLICY.md#compatibility).

## 1.17.0 (2027-01-03)

- **The direction of a text**, experimental: `Element::text_direction` for labels, buttons, the labels of check boxes and
  switches, text fields and `RichText`, with `pavo::theme::TextDirection`: `Auto` follows the first letter as before, `Ltr` and `Rtl` set the direction. For text
  in a canvas there is `TextStyle::with_direction`. The type is not in the prelude. See
  [the guide](docs/GUIDE.md#right-to-left-text).
- **One running copy also works with a very long home directory** on Linux and macOS, from pavo-engine.
- **The caret, the selection and the mouse are right in Hebrew and Arabic text** in `TextInput`, `TextArea` and `RichText`, also
  where it is mixed with Latin letters. Left-to-right text does not change. See the [release notes](../RELEASE_NOTES.md).

## 1.16.0 (2027-01-02)

- **Names for arguments that an application could not write down**, all experimental. `pavo::drawing` has `Dash` (for
  `StrokeStyle::with_dash`), `Path` (what `PathBuilder::finish` returns), `Span` (for `TextPrimitive::with_spans`) and `Zoom` (for
  `with_zoom`). `pavo::theme` has `Density` (for `Theme::with_density`) and `TextAlign` (for `TextStyle::with_align`). `pavo::app` has
  `MemoryPressure` and `PhysicalKey`, which two variants of `PlatformEvent` hold. `pavo::testing` has `FakeClipboardWrite` (for
  `Harness::set_clipboard_write`). None of them is in the prelude.
- **Frames in which little text changes take less processor time**, from pavo-engine: see the
  [release notes](../RELEASE_NOTES.md). The API did not change.

## 1.15.0 (2027-01-02)

- **Scrolling to a row**, experimental: `UiCx::scroll_to_row` shows a row of a `VirtualList` or a `Table` by its index, also one that
  is not built yet. No new name in the SDK: it is a method of `pavo::app::UiCx`. Tested without a window only. See
  [the guide](docs/GUIDE.md#scrolling-to-a-row).
- **Gradients and line joins**, experimental: `pavo::drawing` has `LinearGradient`, `RadialGradient`, `GradientStop` and `Spread`, the
  arguments of `RectPrimitive::with_paint` and `PathPrimitive::with_paint`, and `LineJoin`, the argument of
  `StrokeStyle::with_join`. See the documentation of `pavo::drawing`.
- **The copy button says that it copied**: `IconButton::copying` and the button on a code block of Markdown show a tick for one
  second once the text is in the clipboard. The API did not change. The button reads the clipboard back while the press is handled,
  so a test with `FakeHost` sees that read; the application does not receive the answer. A press by a screen reader copies without
  a tick. See [the guide](docs/GUIDE.md#buttons-with-only-an-icon).
- **A long message that is still arriving costs about a third less CPU time per frame**, from pavo-ui: see the
  [release notes](../RELEASE_NOTES.md). The API did not change.

## 1.14.0 (2027-01-02)

The text is found, laid out and drawn by the engine's own code: see the [release notes](../RELEASE_NOTES.md).

## 1.13.0 (2027-01-02)

- **Opening a link in the browser**, experimental, behind the Cargo feature `open-file`: `UiCx::open_in_browser` opens a link that
  starts with `http://` or `https://` and refuses everything else, so it can take the links of a text that you do not trust.
  `PlatformEvent::LinkOpened` says what became of it. New name: `pavo::app::OpenLinkError`. In a test, `FakeHost::opened_links` lists
  what was asked for, and `Harness::refuse_open_link` is a system that cannot do it. Not tried with a real browser. See
  [the guide](docs/GUIDE.md#opening-a-link-in-the-browser) and the example `markdown`.
- **A button that copies a text**, experimental: `IconButton::copying`, the button of the code blocks in Markdown, for example to copy a
  whole answer. See [the guide](docs/GUIDE.md#buttons-with-only-an-icon).
- **`WidgetId` shares its path**: cloning and hashing an id no longer grow with its depth. No change of the API. See the
  [release notes](../RELEASE_NOTES.md#1130-2027-01-02).
- The guide has a section [Build settings](docs/GUIDE.md#build-settings).

## 1.12.0 (2027-01-02)

An application that compiles with 1.11.0 compiles with this version.

- **Markdown**, experimental: `Element::markdown` shows a `pavo::widgets::Markdown`, with links, tables and code blocks that
  the user can copy. The text can grow while it arrives (`Markdown::push_str`, then `Markdown::finish`), and the application receives the target of a
  pressed link. Tested without a window only. See [the guide](docs/GUIDE.md#markdown) and the example `markdown`.

## 1.11.0 (2027-01-02)

An application that compiles with 1.10.0 compiles with this version.

- **Dragging a row of a list**, experimental: `ListItem::on_drag` and `TableRow::on_drag` are `Element::on_drag` for a row of a
  list, a `VirtualList` or a `Table`. The row is known by its key, and the drag goes on when the row is scrolled away. Tested
  without a window only. See [the guide](docs/GUIDE.md#dragging-an-element).

## 1.10.0 (2027-01-02)

No change in the SDK itself. The engine opens the file dialogs of Linux and Windows with its own code: see the [release notes](../RELEASE_NOTES.md).

## 1.9.0 (2027-01-01)

No change in the SDK itself. The engine copies and pastes with its own code on Linux and Windows: see the [release notes](../RELEASE_NOTES.md).

## 1.8.0 (2027-01-01)

No change in the SDK itself. The engine reads and writes PNG images with its own code: see the [release notes](../RELEASE_NOTES.md).

## 1.7.2 (2027-01-01)

No change in the SDK itself. The engine has one dependency less and fixes keys on Android: see the [release notes](../RELEASE_NOTES.md).

## 1.7.1 (2027-01-01)

No change in the SDK itself. The engine has one dependency less: see the [release notes](../RELEASE_NOTES.md).

## 1.7.0 (2027-01-01)

An application that compiles with 1.6.0 compiles with this version.

- **JPEG images**, experimental: `pavo::app::decode_jpeg` makes a `DecodedImage` from a JPEG file, and `decode_jpeg_upright`
  also turns it as its EXIF orientation says. The same limits and error as `decode_png`. Not tried by hand, and not with a photo from a camera.
- **Opening a file in the default application**, experimental, behind the new Cargo feature `open-file`, which is off by default:
  `UiCx::open_with_default_app` opens an existing file in the application that the system uses for it, and
  `PlatformEvent::FileOpened` says what became of it. New name: `pavo::app::OpenFileError`. **Opening a program runs it**, and Pavo does
  not look at the kind of the file: your application needs a list of the kinds that it opens. In a test, `FakeHost::opened_files`
  lists what was asked for, and `Harness::refuse_open_file` is a system that cannot do it. See
  [the guide](docs/GUIDE.md#opening-a-file-in-another-application) and the example `open`. By hand, on one Windows 11 machine, a text file and a
  PDF opened; nothing real was opened on Linux or macOS.
- **Colours of their own for dividers and scrollbars**, experimental: `theme.colors.divider` colours the line of a splitter
  at rest and `theme.colors.scrollbar` the thumb of a scrollbar that is not pressed. Both are `None` by default, which draws
  them in `outline` as before. `ColorTokens::named` lists them when they are set. See
  [the guide](docs/GUIDE.md#lines-between-panes-and-scrollbars).
- **`InstanceClaim` and `Application::single_instance_claimed`**, experimental, with the Cargo feature `single-instance`:
  an application takes the claim of the one running copy before it does slow work, and ends early when another copy runs.
  `single_instance` is unchanged. See [the guide](docs/GUIDE.md#one-running-copy). New name: `pavo::app::InstanceClaim`.
- **`UiCx::can_hide_window`**, experimental: false where the window cannot be hidden, for example on Wayland.
- **3D models in a `Canvas`**, experimental: `UiCx::create_mesh` takes the corners and triangles of a model and returns a
  handle, like `create_texture` for a picture; `UiCx::destroy_mesh` and `UiCx::mesh_status` belong to it. The painter shows it
  with `DisplayList::push_scene3d`. New names in `pavo::drawing`: `Scene3dPrimitive`, `Camera3d`, `Light3d`, `Object3d`,
  `ObjectTexture`, `TextureWrap`, `MeshData`, `MeshHandle`, `MeshStatus` and `MeshFailure`. When a window lost its GPU
  device, create the meshes again at `PlatformEvent::GpuRestored`, like the textures. See
  [the guide](docs/GUIDE.md#a-3d-model) and the example `model`. Tested with a software renderer and a simulated loss, and by
  hand in a real window on one Windows 11 machine.
- **Tests of pictures and models without a GPU**, experimental: `Harness::builder(..).simulated_gpu(true)` gives out handles
  and draws nothing, and `Harness::lose_gpu` and `Harness::restore_gpu` play the loss of a GPU. `host().live_meshes()`,
  `live_textures()` and `mesh_draws_skipped()` find a model that was not destroyed or not created again. Without
  `simulated_gpu` a test refuses textures, as before. A scene is now a line `scene3d ..` in `dump_display_list`.

## 1.6.0 (2027-01-01)

An application that compiles with 1.5.0 compiles with this version.

- **Pasting images on older wlroots compositors**, experimental: on Wayland, `UiCx::request_clipboard_image` now also works where the
  compositor has only the protocol `zwlr_data_control_manager_v1`; before, the answer there could be `Err(NoImage)` although the
  clipboard had a PNG image. Tested with a simulated compositor, not on a Linux desktop. See
  [the guide](docs/GUIDE.md#files-and-pictures-from-the-clipboard).
- **`UiCx::focus_visible`**, experimental: true when Pavo draws its focus ring around the focused widget, by the rules of
  `CanvasPaint::focus_visible`. In `on_message` it tells whether the user works with the keyboard or with the pointer.
- **`Element::on_drag_filter_map`**, experimental: like `on_drag`, but the function returns `Option<Msg>`. With `None` no
  message is sent and the view is not built again. See [the guide](docs/GUIDE.md#dragging-an-element). `on_drag` is unchanged.
- **Documentation of `UiCx::request_clipboard_image`**: a request made while the image of an earlier one is still to come
  is ignored and gets no answer. The behaviour is unchanged.
- **A list of fonts for a font picker**, experimental: `UiCx::font_families` returns the families of the system and the loaded
  ones, each with its name, whether it is monospaced, and its weights and slants. `UiCx::find_font` turns a name of the list
  into a `FontId`. New names: `pavo::theme::FontFamilyInfo` and `pavo::theme::FontFace`. In `pavo::testing` the list has the
  loaded fonts only. Tested automatically on Linux, and tried by hand on one Windows 11 machine. See
  [the guide](docs/GUIDE.md#let-the-user-pick-a-font) and the example `fonts`.
- **Notifications of the system**, experimental, behind the new Cargo feature `notifications`, which is off by default: `UiCx::notify`
  sends a `pavo::notifications::Notification` under a key, and `Ui::on_notification` turns what becomes of it, a
  `NotificationEvent`, into a message. `NotificationError` says why nothing was sent. In a test, `FakeHost::notifications` lists
  what was sent, and `Harness::send_notification_event` and `Harness::refuse_notifications` play the system. See
  [the guide](docs/GUIDE.md#a-notification-of-the-system) and the example `notify`. Windows and Linux only; a notification was seen on one
  Windows 11 machine, and none on Linux.
- **Faster large paths and two fixes of curves** in the engine: see the [release notes](../RELEASE_NOTES.md).

## 1.5.0 (2027-01-01)

The tray icon, hiding the window and one running copy were tried in part on one Windows 11 machine; nothing was tried on Linux or
macOS. See the [release notes](../RELEASE_NOTES.md).
An application that compiles with 1.4.0 compiles with this version.

- **An icon in the system tray**, experimental, behind the new Cargo feature `tray`, which is off by default: `Ui::tray` describes
  it with `pavo::tray::TrayIcon` and `TrayMenu`, and clicks are messages. `UiCx::hide_to_tray` hides the window, for example for
  the message of `on_close`; it returns `false` and does nothing where the window would have no way back. The window opens by itself
  when the icon goes away. `UiCx::tray_status`, `pavo::tray::TrayStatus`, `pavo::tray::TrayError` and `Error::Tray` say what is
  wrong. `Harness` has a tray for tests: `set_tray_shown`, `activate_tray`, `choose_tray` and `stop_tray`. See
  [the guide](docs/GUIDE.md#an-icon-in-the-system-tray) and the example `tray`.
- **One running copy**, experimental, with the Cargo feature `single-instance`: `Application::single_instance` sends a message with a
  `pavo::app::Launch`, the arguments and the directory, when the user starts the application again; the second process ends.
  New: `pavo::app::InstanceError`, in the new `Error::SingleInstance`. Without the option nothing changes. See
  [the guide](docs/GUIDE.md#one-running-copy) and the example `single`. Tested automatically on Linux and by hand on Windows 11; the code
  for macOS was only compiled.
- **Pasting images on Linux and macOS**, experimental: `UiCx::request_clipboard_image` now reads PNG images on X11, Wayland and
  macOS; before, the answer there was always `Err(Unavailable)`. On Linux the window does not wait for the other application.
  Tested with a simulated X server and compositor, not on a Linux desktop; on macOS only compiled. See [the guide](docs/GUIDE.md#files-and-pictures-from-the-clipboard).

## 1.4.0 (2026-12-31)

Parts of it were tried on one Windows 11 machine, see the [release notes](../RELEASE_NOTES.md); the automatic tests cover the
rest without a window.
An application that compiles with 1.3.0 compiles with this version.

- **A canvas knows when to show the focus**, experimental: `CanvasPaint::focus_visible` is true when Pavo would draw its own
  focus ring, so after the Tab key and not after a click. See [the README](README.md#drawing-of-your-own).
- **The keys that press a row**, experimental: `Element::press_keys`, with `pavo::widgets::PressKeys`. The keys that are not
  chosen reach `Ui::on_platform_event`. Without it Enter and Space press the row, as before. See
  [the guide](docs/GUIDE.md#rows-that-act-as-buttons).
- **A hover layer of its own for rows**, experimental: `theme.colors.state_layers.row_hover`, for the rows of lists, tables and
  menus and for rows and columns with `on_press`. `None`, the default, is the layer of a button, as before. See
  [the guide](docs/GUIDE.md#rows-under-the-pointer).
- **The size of a text**, experimental: `UiCx::measure_text`, and `UiCx::cell_size` for one character of a grid.
  `CanvasPaint::cell_size` is the same for a painter. They work in `pavo::testing` too. See
  [the guide](docs/GUIDE.md#the-size-of-a-text).
- **Text shortened with "…"**, experimental: `Element::text_overflow` for labels, buttons and the labels of a tab bar, and
  `TableCell::text_overflow`, with `pavo::widgets::TextOverflow`: `Ellipsis` keeps the start, `EllipsisStart` the end. A screen
  reader reads the whole text. See [the guide](docs/GUIDE.md#text-that-is-too-long) and the example `tree`.
- New names for types that the API already used, experimental: `pavo::theme::TextStyle`, `pavo::theme::FontStyle` and
  `pavo::drawing::LineCap`.
- **A title bar of your own with less code**, experimental: `Element::window_drag` makes a `row` or `column` move the window,
  maximize it with a double click and open the menu of the system with the right button. `Element::window_buttons`, with
  `pavo::widgets::WindowButtons`, adds the minimize, maximize and close buttons, with names for screen readers. The close button
  goes through `on_close`. Both work while a `Modal` is open. On macOS the system keeps its own buttons, so the row is empty.
  The example `header` uses them; see [the README](README.md#a-title-bar-of-your-own).
- **Asking for attention**, experimental: `WindowCommand::RequestAttention` marks the button in the task bar, or bounces the icon in
  the Dock, without taking the focus. It ends when the window gets the focus. See
  [the README](README.md#asking-for-attention).
- On Windows, a folder given to `FileDialog::with_directory` may be written with `/`. The system could ignore such a folder.

## 1.3.0 (2026-12-31)

The new parts were tried with a mouse in a real window, on one Windows 11 machine: pressing a whole row and a whole column,
pressing an icon button, and dragging a file onto a folder. A button inside a pressable row, Escape and Alt+Tab during a drag,
the keyboard, touch and screen readers were tested without a window only. Nothing was tried on Linux or macOS.

Of the parts that came with 1.2.0, choosing a folder, several files and a place to save in the dialogs and pasting a screenshot
were tried on the same machine. Cancelling a dialog and pasting files were not. An application sent `WindowCommand::Raise` to
its minimized window, but nobody confirmed that the window came to the front.

- **Rows and columns that act as one button**, experimental: `Element::on_press` and `Element::selected`, for a `row` or
  `column`. See [the guide](docs/GUIDE.md#rows-that-act-as-buttons) and the example `tree`.
- **Buttons with only an icon**, experimental: `Element::icon_button`, with `pavo::widgets::IconButton`. The icon is one of
  `Icon`, or a path of the application as a `pavo::widgets::PathIcon`. `Icon` has eight new ones: `Folder`, `Minus`, `More`,
  `Reload`, `Play`, `Split`, `Git` and `ArrowUp`. `Icon::all()` lists every icon; `Icon::ALL` keeps the 13 of 1.0. See
  [the guide](docs/GUIDE.md#buttons-with-only-an-icon) and the example `tree`.
- **Dragging an element**, experimental: `Element::on_drag` tells the application where the pointer is, with
  `pavo::widgets::DragEvent`, and which element with `Element::drop_target` is under it, a `pavo::widgets::DropTarget`. See
  [the guide](docs/GUIDE.md#dragging-an-element) and the example `tree`.
- A screen reader no longer reads a tooltip that is the same as the name.

## 1.2.0 (2026-12-30)

The file dialogs, the pasted files and pictures, the window material and `Raise` on a minimized window have not been tried in a
real window.

- **Files and pictures from the clipboard**, experimental: `UiCx::request_clipboard_files` and
  `UiCx::request_clipboard_image`, answered with `PlatformEvent::ClipboardFiles` and `PlatformEvent::ClipboardImage`. Ask while
  a key or a mouse button is handled. Pictures work on Windows only. `Harness::put_clipboard_files` and
  `Harness::put_clipboard_image` are for tests. See [the guide](docs/GUIDE.md#files-and-pictures-from-the-clipboard).
- **Dialogs for files and folders**, experimental, behind the new Cargo feature `file-dialog`, which is off by default:
  `UiCx::open_file_dialog`, with `pavo::app::FileDialog` and `pavo::app::FileDialogError`. The answer is
  `PlatformEvent::FileDialogClosed`. See [the guide](docs/GUIDE.md#choosing-files-and-folders).
- **Mica and Acrylic on Windows 11**, experimental: `Application::material(WindowMaterial::Mica)`, with
  `pavo::app::WindowMaterial`, and `UiCx::window_material`. The background of the theme is left out when the material can show
  and the theme has the same light or dark mode as the system. Elsewhere nothing changes.
- `WindowCommand::Raise` now also asks for the focus of a window that was minimized: see
  [the steps to check it](docs/CHECK-RAISE.md).
- pavo-engine fills long charts, such as one of 10,000 points, that were left out before.
- Deprecated in pavo-engine: `TextStyle::family` and `TextStyle::wrapped`. Use `with_family` and `with_max_width`.

## 1.1.1 (2026-12-29)

Bug fixes, documentation and tests only. Nothing in the API of the SDK is new or changed.

- The documentation of `Application::size` said that a negative or infinite size is not checked. It is: such a size is an
  error of `Application::run`, before the window opens. A test now covers this.
- The documentation now says that `SystemTheme` is always `Light` with a high contrast theme on Windows, that
  `WindowCommand::ToggleMaximize` can still restore a window that cannot be resized, and that a checked `Checkbox` costs the
  memory of `Msaa::Auto`.
- The documentation of pavo-engine that the SDK shows for its re-exported types is now in English.
- The messages of the test harness when a test goes wrong are now in English.
- The fix of the tray icon is in pavo-engine only; the SDK does not offer the tray icon yet.
- The idle memory figures of 1.0.0 were measured without a window. They are corrected below.

## 1.1.0

- **Screen readers on Windows**, experimental. They find the controls of a window with their names, states, texts and the
  focus, and can press, set and select them. `Element::accessible_name` and `Element::accessible_description` give words to what
  shows none. Checked by automated tests and through UI Automation; not yet by listening, see the
  [steps](../engine/docs/CHECK-ACCESSIBILITY.md). Other systems have nothing yet.
- A program for Windows now contains AccessKit, which has parts from Chromium: ship
  [`THIRD_PARTY_NOTICES.md`](../engine/THIRD_PARTY_NOTICES.md) with it.
- Known limit: while a screen reader or a similar program is on, a program in the same login session that sets the value of a
  field to broken UTF-16 through UI Automation makes AccessKit panic, and the process ends. Found by reading the code, not
  tried.
- Known limits: a screen reader sees a `Canvas` as an image and cannot press it, and the table commands of Narrator do not
  work on a `Table`.
- File dialogs, pasting images, the tray icon, Mica and Acrylic are new in pavo-engine only. The SDK does not offer them yet.
- Scrolling a long list lays out only what moved, not the whole window.
- Dark text is drawn heavier and clearer in every application, so screenshots with dark text differ from 1.0.0. The SDK
  cannot turn this off yet.

## 1.0.0

The first release of Pavo: the engine, the UI framework and the SDK in one repository, with one version number. The SDK
depends on pavo-ui by its path in this repository. Rust 1.101.0 or newer; only 1.101.0 is tested. The
[release notes](../RELEASE_NOTES.md) have the known limits of the whole repository.

The API follows Semantic Versioning from this release on: [API-POLICY.md](API-POLICY.md#versioning). That includes the names
called experimental below, which are new or were tried little.

A question before closing is seen when the window is minimized: send `WindowCommand::Raise` with the question, as the
examples `form` and `header` do. It opens the window. The documentation of `Application::on_close` shows how.

**Only three examples were checked in a real window by hand**, on one Windows 11 machine with an NVIDIA GPU, on an earlier
development build and not again on 1.0.0: `window` (smallest size, fixed size, icon, light and dark mode, a scale of
150 %), `workspace` (a dock: moving tabs with the mouse, splitters, saving and resetting the layout) and, only for the
question in a minimized window, `form` ([steps 1 to 3](docs/CHECK-RAISE.md)). The other examples were not checked. The tests run without a window, with simulated events. The SDK is built and tested on Windows and Linux;
macOS and phones are not tested.

### Applications

- `Application` opens the window of a `Ui` and runs it: `new(title, state)`, `size`, `title(|state| ..)` for a title that
  follows the state, also while the window is minimized or covered, and `run`. `run(WindowConfig, app)` opens a window and adds nothing.
- `Application::shortcut("Ctrl+S", msg)` sends a message when a chord is pressed, also while a text field has the focus.
  A chord that cannot be read, is bound twice or is one plain character is an error of `run`. A shortcut on a key of the
  clipboard or of undo takes that key from the text fields.
- `Application::focus_escape("Ctrl+Shift+F7")`, experimental, changes the chord that takes the focus out of a widget that
  keeps Tab. The default is Ctrl+Shift+F6.
- `Application::on_start(msg)` sends a message before the first view. With `Application::on_close(msg)` the window stays
  open until the application calls `UiCx::exit`.
- `Application::on_error` hears of failures: a view with a duplicate key, a GPU error, a frame out of GPU memory, and
  `Error::GpuUnavailable` when the engine stops trying to get a lost GPU back. Without it each is one line on standard
  error, which a Windows program without a console does not have:
  [the guide](docs/GUIDE.md#a-release-for-windows) writes them to a file.
- `pavo::Error` is the error of `run`, with the variants `Platform`, `View`, `Shortcut`, `PlainShortcut`,
  `GpuUnavailable` and, experimental, `ResourceExhausted` for a frame out of GPU memory. `pavo::app::EngineError`
  names the error inside `Platform`, which the texture calls return too. `UiError`, with `LayoutError`, `ReconcileError` and
  `VirtualListError`, names the one inside `View`, so an application can tell a duplicate key from an invalid window size.
  These five names are experimental.
- Options of the window, experimental: `min_size`, `resizable`, `icon` and `msaa`. A value that cannot be used is an error
  of `run`. The icon does nothing on macOS and Wayland.
- `Application::frame(WindowFrame::Custom)` removes the title bar of the system, and `UiCx::window_command` takes a
  `WindowCommand` to minimize, drag or show the system menu from a title bar of your own.
- `UiCx::system_theme` returns the light or dark mode of the system, and `PlatformEvent::SystemThemeChanged` tells of a
  change. `Ui::theme` does not follow it by itself. Linux never tells it.
- `screen(key, content)` is one screen of an application that has several. Focus, caret and scroll position do not move
  from one to the next.
- For `Ui::on_key` and `Ui::on_platform_event`, in `pavo::app`: `KeyPress`, `Key`, `NamedKey`, `Modifiers`, `EventFlow`,
  `PlatformEvent`, `PointerButton`, `ButtonState`, `TimerId`, `Shortcuts`, `KeyChord` and `ChordParseError`. `WidgetId` is
  the argument of `UiCx::focus`, and `Proxy` wakes the application from a thread. `ScrollDelta`, experimental, is the
  distance in `PlatformEvent::Scroll` and `CanvasEvent::Scroll`. In patterns, the variants of `PlatformEvent` need `..`, and a
  `match` on `ScrollDelta` needs a `_` arm. Tests build events with functions, such as
  `PlatformEvent::pointer_moved(position)`, and keys with `Modifiers::new().with_ctrl(true)`.

### Views

- Constructors: `column`, `row`, `stack`, `panel`, `label`, `button`, `input` and `textarea`. Those with children take an
  array, a `Vec` or an iterator.
- Methods of `ElementExt`: `headline`, `title`, `body`, `caption` and `mono` for text; `primary`, `secondary`, `danger` and
  `ghost` for buttons; `size`, `fill_width`, `fill_height`, `padding_xy`, `align_center`, `justify_center` and
  `justify_between` for layout.
- They build the same tree as the constructors and builders of pavo-ui, and both can be mixed.

### Widgets

The names are in `pavo::widgets`:

- Lists and tables: `ListView`, `ListSection`, `ListItem`, `ListHeader`, `VirtualList`, `VirtualRow`, `RowHeight`,
  `Table`, `TableColumn`, `TableRow`, `TableCell`, `SortOrder` and `table_rows_id`. Only the rows near the visible part are
  built. The user sizes the columns and sorts by a click on a title; the application keeps the order.
  `TableRow::widget` puts any element into a cell, and `Element::scroll_row` scrolls a wide table sideways.
- Rows of different heights: `RowHeight::Estimated` with `VirtualRow::content`, which puts an element into a row of a
  `VirtualList`, but not another `VirtualList` or a `Table`: that one stays empty, and `Application::on_error` hears of it.
  Each row is as tall as its content, and the row that the user reads stays in place when rows above it are added, removed
  or change height. The keys of the rows have to follow the data, not the position. Rows of a `Table` are still equally tall.
- Scroll areas that stay at their end while content is added, for a chat or a log: `Element::follow_end`,
  `Element::on_end_change` and `UiCx::scroll_to_end`. The area stops following as soon as the user scrolls up, and then
  keeps what is read in place when content above it changes.
- Text in several styles that the user can select and copy: `Element::rich_text` with `RichText` and `TextRun`,
  experimental, and `UiCx::selected_text` and `UiCx::select_all_text` for a context menu of your own. A selection stays
  inside one element, and runs are not links.
- Split panes: `SplitPane`, `Pane` and `splitter_key`.
- Docks: `Dock`, `DockTab`, `DockTree`, `DockAction`, `DockTarget`, `DockSide`, `DockSpec`, `DockError`, `GroupId`,
  `SplitId`, `SplitAxis`, `WidgetKey`, `dock_tabs_key` and `dock_panel_key`. The user selects, closes and moves tabs with
  the mouse or the keyboard, and the application applies each `DockAction` or refuses it.
- Tabs and dialogs: `TabBar`, `Tab`, `Modal` and `Placement`, and `StatusBadge` with `Icon` for the state of a tab.
- Menus: `Element::menu` with `Menu`, `MenuItem` and `Anchor`, experimental. `Element::on_context_menu` gives the point
  where the user asks for a context menu, for example to copy from a rich text.
- `Checkbox` and `CheckState`: unchecked, checked or mixed.
- `Switch`, with `Element::switch`, experimental: a setting that is on or off and takes effect at once.
- `Slider`, with `Element::slider`, experimental: a number within a range, with an optional step. It sends each new value
  while the user drags.
- `RadioGroup`, with `Element::radio_group`, experimental: one choice out of a few. A single option cannot be disabled.
- `ProgressBar`, with `Element::progress_bar`, experimental: the part of a task that is done. It has no form for a task of
  unknown length.
- `Select`, experimental: one choice out of a list that opens from a button. `Select::button` goes into the form and
  `Select::menu` last into the root `stack`, while it is open. The options are `MenuItem`s.
- `Popup`, with `Element::popup`, experimental: any element next to an `Anchor`.
- Images: `Image`, `ImageSource`, `ImageFit`, `ImageSampling` and `PixelRegion`. The application owns the textures, with
  `UiCx::create_texture`, `update_texture` and `destroy_texture`. In `pavo::app`: `TextureHandle`, `TextureStatus`,
  `TextureFailure`, `DecodedImage`, `decode_png` and `DecodeLimits`. Only PNG files can be decoded.
- `Element::tooltip` shows a short text when the pointer rests on an element or Tab focuses it. Touch users do not see it.
- `Wrap`, `CursorIcon` and `KeyCapture` are arguments of builders.

### Text fields and the clipboard

- Copy, cut and paste, and undo and redo with Ctrl+Z, Ctrl+Y and Ctrl+Shift+Z. `TextInput::masked` draws dots for a
  password, without copy, cut and undo; the text is not wiped from memory.
- `UiCx::set_clipboard_text` and `UiCx::request_clipboard_text` for the application, with `ClipboardError`. The answer
  arrives as `PlatformEvent::ClipboardText`. A read is allowed only while a key or a mouse button is handled.
- Not tested with the clipboard of an operating system or a real input method.

### Themes

- `Theme::light()`, `Theme::dark()` and `ThemeMode`. `Color` and `hex(0x0B6E4F)` set a colour of your own, and
  `SurfaceRole`, `BorderRole` and `ColorRole` pick one by its role. The names are in `pavo::theme`.
- Fonts of your own, experimental: `UiCx::load_font` loads a font file, `UiCx::system_font` finds a font of the system, and
  `UiCx::set_generic` makes a font the one of a whole family. `FontFamily::Font` with the `FontId` goes into
  `theme.typography.family` or `mono`, and `FontWeight` into `title_weight` and its neighbours, `Element::font_weight` and
  `TextRun::weight`. A font cannot be unloaded, and the window still needs a font of the system to open.
- Raised elements, experimental: `Element::elevation` with `Elevation`. `theme.elevation` holds an `ElevationLevel` for each
  level, with a `BoxShadow` outside and inside, a background and a border. Nothing is raised unless the application asks.
- Rounded corners, experimental: `Element::clip_children(true)` cuts the children of a card at its corners, and
  `Element::radius` on an image cuts the picture. For the pointer the corners stay square. At most four rounded cuts work
  inside each other. `.radius(theme.radius.full)` makes a button a pill and a square a circle.

### Focus ring and menus

- **The focus ring appears only when the focus comes from the keyboard.** A click or a touch does not draw it. Tab, the
  arrow keys, Home, End, Page Up, Page Down, or a key that the widget acts on show it. A focus set by `UiCx::focus`, or by
  a dialog or a menu that opens or closes, follows the last input. One set before any input, at the start, shows it.
  Text fields always show it, unless the ring is turned off. `theme.controls.focus_ring_always = true` draws it for every focused
  widget; it does not change the menus below.
- `Element::focus_ring(false)`, experimental, turns the ring off for one element, which keeps the focus and its keys. The
  application must then show the focus itself, or a keyboard user cannot see where it is.
- `theme.controls.focus_ring_width = 0` draws no ring at all.
- The ring of a widget at the edge of a scroll area, a split pane or a dock panel is not cut off: the sides without
  room are drawn inside the edge, and the layout does not change. A side that is scrolled out of view stays open, and a
  widget at the edge of the window can still lose part of its ring.
- In a `Menu` or `Select`, moving the pointer onto an item makes it the active item, so Enter picks the
  highlighted one. In one opened with the mouse, the first ↓ goes to the first item. Until a key is pressed or the pointer
  moves, nothing shows that the first item is active, and Enter picks it.

### Drawing

- `Canvas`, `CanvasEvent` and `CanvasPaint`, with the names of `pavo::drawing`: `DisplayList`, `RectPrimitive`,
  `TextPrimitive`, `PathPrimitive`, `PathBuilder`, `StrokeStyle`, `FillRule`, `Point` and `Rect`. A path that cannot be
  built is an error where it is made. `CanvasPaint::text_size` measures a text.
- The edges of paths are jagged without `Application::msaa(Msaa::Auto)`, which costs GPU memory for the whole window while
  a path is drawn: 31.6 MiB at 1920 x 1080 with 4 bytes for each pixel.

### Tests of an application

- `pavo::testing`: `Harness` runs a `Ui` without a window, a GPU or fonts, and `dump_display_list` turns its picture into
  text. The options of `Application`, such as shortcuts, cannot be tested with it yet.

### Documentation

- [docs/GUIDE.md](docs/GUIDE.md) goes from `cargo new` to a list of tasks. The README lists the thirteen examples.
- The licence is `MIT OR Apache-2.0`.

### Good to know

- **After a lost GPU device, create your textures again** at `PlatformEvent::GpuRestored`. Every earlier `TextureHandle` is
  invalid. This was tested with a simulated loss only.
- The environment variable `WGPU_BACKEND` (`dx12`, `vulkan`, ...) selects the graphics backend, also when it was set for
  another program. A value that the machine cannot satisfy is an error.
- While the window is minimized or covered, it does not redraw. Use a timer or a wake-up for background work. The function
  given to `Application::title` runs after those too, so it is called more often than the view is built.
- Alt with a letter does not insert text, except on macOS. Ctrl+Alt and AltGr do.
- On Windows the first finger, or the tip of a pen, acts as the mouse. A swipe does not scroll.
- A `Canvas` that holds the pointer can get `CanvasEvent::CaptureLost` instead of the release.
- `Element::on_context_menu` on a `Canvas` with `on_event` takes the right click and the menu keys, and the event handler
  does not see them. Without it the handler gets them.
- A focused text field takes the keys of undo and redo, so they do not reach `Ui::on_platform_event`. `Ui::on_key` and the
  shortcuts come first.
- Rows, list items and `CanvasPaint` are not `UnwindSafe`, and `CanvasPaint` is not `Send` or `Sync`.

### Known limits

The main limits that come from pavo-engine and pavo-ui. The full lists are in the
[release notes of the engine](../engine/docs/RELEASE_NOTES.md), in Vietnamese, and in the
[README of pavo-ui](../ui/README.md#known-limits).

- **Screen readers cannot read an application** in 1.0.0. See 1.1.0 above for Windows.
- **AMD and Intel GPUs were not tried on Windows.** The engine was checked in real windows on one Windows 11 machine with an
  NVIDIA GPU. On Linux it never opened a window on a real display, and macOS was never run.
- **Memory grows by about 4 MiB an hour** when an application draws 60 frames a second without a pause, on Windows with
  Vulkan and NVIDIA. The driver is the likely cause. `WGPU_BACKEND=dx12` may avoid it.
- **An idle window holds much memory**: at 1080p on one machine with an RTX 5060, 216 MiB of graphics memory with Vulkan
  and 268 MiB with DirectX 12, and a working set of 134 MiB and 101 MiB. (Corrected in 1.1.1.)
- Losing the GPU can leak memory. After `PlatformEvent::GpuUnavailable` the user may have to start the application again. In
  rare cases the graphics library can still end the process.
- A window draws every frame in full, even when little changed.
- One window for each application. Files dropped on it arrive only as `PlatformEvent::FilesDropped`, without the place of
  the drop, and not on Wayland, the web or a phone. The engine tested this without a real drag.
- An application cannot ask for attention, for example with a flashing button in the task bar. `WindowCommand::Raise` opens
  a minimized window, but the system may refuse, and on Wayland it does nothing; then only the title can show a question
  that `Application::on_close` leads to, in the task bar.
- A path that is too complex is left out, for example a filled chart of 10,000 points.
- A picture shown at less than half its size looks rough.
- A font without a bold face draws bold text as regular. SVG emoji that use text, images, filters, masks, patterns, style
  sheets or dashes stay blank (in 1.0.0 all SVG emoji do), and so do SVG and COLR v1 emoji that are too complex or larger
  than 1024 pixels. Thai text does not break between words.
- Load fonts only from sources you trust. The known ways in which a damaged font makes drawing text very slow are blocked,
  and the glyphs concerned stay blank.

### Not in this version

- Names for the italic style of a font, for the alignment of a text in a canvas, and for the density of a theme
  (`Theme::with_density`). pavo-ui or the engine has them.
- `.width(320.0)`, `.height(48.0)`, `.padding(16.0)` and `.center()`; [docs/FLUENT-GAP.md](docs/FLUENT-GAP.md) says what to
  write today.
- A package on crates.io.
