# Architecture

## Layers

```text
Applications
        |
        v
pavo-sdk     prelude, fluent API, application API
        |
        v
pavo-ui      widgets, layout, themes, state, interaction
        |
        v
pavo-engine  GPU, rendering, runtime, platform, resources
```

Dependencies point down only. pavo-ui does not know the SDK, and pavo-engine does not know pavo-ui. The SDK
depends on pavo-ui alone and reaches the engine through `pavo_ui::engine`.

## What belongs where

| Layer | Owns | Example |
|---|---|---|
| pavo-sdk | Constructors, named re-exports, extension traits that only call public pavo-ui API, the application facade | `.title()` as a call of `Element::text_role` |
| pavo-ui | Anything that needs a field of `Element` or an impl on a pavo-ui type; layout, painting, input | `From<f32>` for `Length` and `Insets` |
| pavo-engine | GPU, text shaping, windows, operating system events | The options a window is created with |

Two rules follow:

- **No logic is copied down or up.** When the SDK would have to repeat a rule of pavo-ui to work, the change
  belongs in pavo-ui.
- **There is no intermediate tree.** `Ui::view` returns the `Element` of pavo-ui. The SDK adds ways to write that
  value, never a second representation of it.

`Element` is defined in pavo-ui, so Rust does not allow inherent methods on it here. The fluent API is therefore an
extension trait. [FLUENT-GAP.md](FLUENT-GAP.md) shows how far that reaches.

## The application facade

`Application` wraps the state of an application twice, once for each neighbour:

```text
pavo-engine    events, Context
     |
Runner          an `App` of the engine: sets the title, reports failures
     |
UiApp           pavo-ui: view, layout, painting, input
     |
Shell           a `Ui` that forwards every method: adds shortcuts, start and close
     |
state           the `Ui` of the application
```

- The runner is the only part that sees the `Context` of the engine. After each event it compares what `UiApp` shows
  with what it saw before: `last_error` and `settle_error` for the reports, and for the title the number of built views
  and the shell's count of events that are no input. The second number is there because a window that is minimized or
  covered builds no view.
- The shell calls the method of the application first, always. Then it adds the messages of the facade: a shortcut in
  `on_key`, the start message at the first `Resized`, the close message when the application left `CloseRequested` to the
  platform. It sends them to `Ui::on_message` itself, with the `UiCx` that it got, so they need no way of their own into
  pavo-ui.
- Because `on_key` runs before pavo-ui looks for the widget with the focus, a shortcut works in a text field and over a
  modal. pavo-ui drops the text, the repeats and the release of a key that `on_key` handled.
- Both are private. The tests drive the runner with a window of their own, because nobody outside the engine can build
  a `Context`.

`run(WindowConfig, app)` does not use the facade. It calls `run` of pavo-ui and converts the error.

## Screens

pavo-ui keeps the state of a widget (focus, caret, scroll position) under the path to it, made of keys and positions.
The root has the empty path, and its key is ignored. So two roots of one shape are the same widgets to pavo-ui, also
when their keys differ.

`screen(key, content)` is an unkeyed stack with the keyed content in it. The key is then always below the root, and
pavo-ui itself drops the state of the old screen. The SDK keeps no list of screens and remembers nothing about them.

## Names

The package is `pavo-sdk`. The library target is named `pavo`, because that is what application code reads:
`use pavo::prelude::*;`. Nothing is published, and the names were not checked on crates.io.

## Crate layout

| Path | Content |
|---|---|
| `crates/pavo-sdk/src/app.rs` | The `Ui` contract, its context, `run`, window configuration |
| `crates/pavo-sdk/src/app/application.rs` | `Application`, with the shell and the runner behind it |
| `crates/pavo-sdk/src/app/error.rs` | `Error` |
| `crates/pavo-sdk/src/app/tests/` | Unit tests of the facade, whose parts are private |
| `crates/pavo-sdk/src/constructors.rs` | `column`, `row`, `label` and the other free constructors, and `screen` |
| `crates/pavo-sdk/src/drawing.rs` | What the painter of a `Canvas` draws with |
| `crates/pavo-sdk/src/fluent.rs` | `ElementExt`, the fluent methods of `Element` |
| `crates/pavo-sdk/src/layout.rs` | Value types of the layout builders |
| `crates/pavo-sdk/src/testing.rs` | `Harness`, which runs an application in a test |
| `crates/pavo-sdk/src/theme.rs` | `Theme`, its colours, fonts and elevation, text roles, button tones |
| `crates/pavo-sdk/src/widgets.rs` | `Element` and widget descriptions |
| `crates/pavo-sdk/src/prelude.rs` | The subset almost every application needs |
| `crates/pavo-sdk/examples/` | Applications that use only `pavo` |
| `crates/pavo-sdk/tests/` | Type identity, the `Ui` contract, the equivalence of the fluent API with pavo-ui, the identity of screens, the examples, and the policy rules the compiler cannot check |
| `tools/mutations/` | Deliberate mistakes that the tests have to catch ([MUTATIONS.md](MUTATIONS.md)) |
| `tools/allocations/` | Counts the heap allocations of the facade and of `screen`. Outside the workspace, so that the counting allocator (`stats_alloc`) is not a dependency of the SDK ([results](P2-DESIGN.md#budget)) |

## Engine types in the public API

The SDK exposes these engine types. The list is kept short and explicit.

| Engine type | Exposed as | Why |
|---|---|---|
| `platform::WindowConfig` | `pavo::app::WindowConfig` | Argument of `run`. `Application` takes a title, a size, a smallest size, a frame, a material, an icon, a sample count and whether the size can change instead |
| `geometry::Size` | `pavo::layout::Size` | Window size, `min_size` and `max_size` of an element |
| `input::Key`, `input::NamedKey`, `input::Modifiers` | `pavo::app`, same names | What `KeyPress` holds, the argument of `Ui::on_key` |
| `platform::PlatformEvent` | `pavo::app::PlatformEvent` | Argument of `Ui::on_platform_event` |
| `scheduler::TimerId` | `pavo::app::TimerId` | What `UiCx::set_timer_after` returns and `PlatformEvent::Timer` holds |
| `scheduler::Proxy` | `pavo::app::Proxy` | What `UiCx::proxy` returns and a background thread wakes the application with; the application keeps it in its state |
| `clipboard::ClipboardError` | `pavo::app::ClipboardError` | What `UiCx::set_clipboard_text` returns and `PlatformEvent::ClipboardText`, `ClipboardFiles` and `ClipboardImage` hold; the application matches on it |
| `file_dialog::FileDialog` | `pavo::app::FileDialog`, experimental, feature `file-dialog` | Argument of `UiCx::open_file_dialog` |
| `file_dialog::FileDialogError` | `pavo::app::FileDialogError`, experimental, feature `file-dialog` | What `PlatformEvent::FileDialogClosed` holds; the application tells a cancelled dialog from one that did not open |
| `open_file::OpenFileError` | `pavo::app::OpenFileError`, experimental, feature `open-file` | What `UiCx::open_with_default_app` returns and `PlatformEvent::FileOpened` holds; the application tells a missing application from a missing file |
| `open_file::OpenLinkError` | `pavo::app::OpenLinkError`, experimental, feature `open-file` | What `UiCx::open_in_browser` returns and `PlatformEvent::LinkOpened` holds; the application tells a target that is no web address from a system without a browser |
| `platform::instance::Launch` | `pavo::app::Launch`, experimental, feature `single-instance` | Argument of the closure of `Application::single_instance`; the message of the application holds it |
| `platform::instance::InstanceError` | `pavo::app::InstanceError`, experimental, feature `single-instance` | What `Error::SingleInstance` holds; the application tells a copy that hangs from a mistake in the id |
| `platform::tray::TrayError` | `pavo::tray::TrayError`, experimental, feature `tray` | What `TrayStatus::Failed` and `Error::Tray` hold. The icon, its menu and its status are types of pavo-ui |
| `platform::notification::Notification` | `pavo::notifications::Notification`, experimental, feature `notifications` | Argument of `UiCx::notify` |
| `platform::notification::NotificationEvent`, `NotificationError` | `pavo::notifications`, same names, experimental, feature `notifications` | Argument of `Ui::on_notification`, and what its `Failed` holds |
| `input::CursorIcon` | `pavo::widgets::CursorIcon` | Argument of `Element::cursor_icon` and `Canvas::cursor` |
| `platform::WindowFrame` | `pavo::app::WindowFrame` | Argument of `Application::frame` and `WindowConfig::with_frame`, for a title bar that the application draws |
| `platform::WindowCommand` | `pavo::app::WindowCommand` | Argument of `UiCx::window_command`, for the same title bar, to open a minimized window that asks something, and to ask for attention in the task bar |
| `graphics::msaa::Msaa` | `pavo::app::Msaa`, experimental | Argument of `Application::msaa` and `WindowConfig::with_msaa`. Without it the edges of paths in a `Canvas` are jagged |
| `platform::WindowMaterial` | `pavo::app::WindowMaterial`, experimental | Argument of `Application::material` and `WindowConfig::with_material`, and what `UiCx::window_material` returns: Mica or Acrylic behind the view |
| `platform::SystemTheme` | `pavo::app::SystemTheme`, experimental | What `UiCx::system_theme` returns and `PlatformEvent::SystemThemeChanged` holds; the application compares it and keeps it in its state |
| `input::PointerButton`, `input::ButtonState` | `pavo::app`, same names | What `CanvasEvent::PointerButton` holds; a canvas tells a click from a right click by them |
| `input::ScrollDelta` | `pavo::app::ScrollDelta`, experimental | What `CanvasEvent::Scroll` and `PlatformEvent::Scroll` hold; the application matches on it for the distance and the direction, to zoom or move a picture |
| `input::PhysicalKey` | `pavo::app::PhysicalKey`, experimental | What `PlatformEvent::Key` holds: the place of a key, whatever the layout. Its limit is below |
| `memory::MemoryPressure` | `pavo::app::MemoryPressure`, experimental | What `PlatformEvent::MemoryPressure` holds; an application with a large cache of its own compares it |
| `graphics::image::DecodedImage` | `pavo::app::DecodedImage` | Argument of `UiCx::create_texture` and `UiCx::update_texture`, and of `Application::icon` |
| `graphics::image::decode_png`, `graphics::image::decode_jpeg`, `graphics::image::decode_jpeg_upright`, `graphics::image::DecodeLimits` | `pavo::app`, same names (the JPEG ones experimental) | Make a `DecodedImage` from a PNG or JPEG file; an application would need a decoder of its own without them. `DecodeLimits` is also the argument of `UiCx::request_clipboard_image` |
| `graphics::texture::TextureHandle` | `pavo::app::TextureHandle` | What `UiCx::create_texture` returns, the application keeps and `ImageSource::new` takes |
| `graphics::texture::TextureStatus`, `graphics::texture::TextureFailure` | `pavo::app`, same names | What `PlatformEvent::TextureStatus` holds: the answer of the GPU, and why it failed |
| `display_list::DisplayList` | `pavo::drawing::DisplayList`, experimental | What the painter of a `Canvas` returns |
| `display_list::RectPrimitive`, `display_list::TextPrimitive` | `pavo::drawing`, same names, experimental | Arguments of `DisplayList::push_rect` and `DisplayList::push_text`: rectangles, horizontal and vertical lines, and text |
| `display_list::PathPrimitive` | `pavo::drawing::PathPrimitive`, experimental | Argument of `DisplayList::push_path`: slanted lines, curves and icons |
| `graphics::path::PathBuilder`, `graphics::path::StrokeStyle`, `graphics::path::FillRule` | `pavo::drawing`, same names, experimental | Make the arguments of `PathPrimitive::stroke` and `PathPrimitive::fill` |
| `graphics::path::LineCap` | `pavo::drawing::LineCap`, experimental | Argument of `StrokeStyle::with_cap`: an icon drawn with lines needs round ends |
| `graphics::path::LineJoin` | `pavo::drawing::LineJoin`, experimental | Argument of `StrokeStyle::with_join`: an icon drawn with lines often has round corners |
| `graphics::path::Dash` | `pavo::drawing::Dash`, experimental | Argument of `StrokeStyle::with_dash`. `dump_display_list` does not print the dashes |
| `graphics::path::Path` | `pavo::drawing::Path`, experimental | What `PathBuilder::finish` returns; an application that draws the same path in many frames keeps it in its state |
| `text::Span` | `pavo::drawing::Span`, experimental | Argument of `TextPrimitive::with_spans`: several sizes, colours and fonts in one text |
| `geometry::Zoom` | `pavo::drawing::Zoom`, experimental | Argument of `TextPrimitive::with_zoom` and `PathPrimitive::with_zoom`, for a map or a diagram |
| `graphics::gradient::LinearGradient`, `graphics::gradient::RadialGradient`, `graphics::gradient::GradientStop`, `graphics::gradient::Spread` | `pavo::drawing`, same names, experimental | Arguments of `RectPrimitive::with_paint` and `PathPrimitive::with_paint`, and what they are made of |
| `graphics::MeshData`, `graphics::MeshHandle` | `pavo::drawing`, same names, experimental | Argument of `UiCx::create_mesh`, and what it returns; the application keeps the handle |
| `graphics::MeshStatus`, `graphics::MeshFailure` | `pavo::drawing`, same names, experimental | What `UiCx::mesh_status` returns: no event tells it |
| `graphics::Scene3dPrimitive`, `graphics::Camera3d`, `graphics::Light3d`, `graphics::Object3d` | `pavo::drawing`, same names, experimental | Argument of `DisplayList::push_scene3d`, and what it is made of |
| `graphics::ObjectTexture`, `graphics::TextureWrap` | `pavo::drawing`, same names, experimental | Argument of `Object3d::with_texture`: a picture on a model, and what is outside of it |
| `geometry::Point`, `geometry::Rect` | `pavo::drawing`, same names, experimental | Arguments of the drawing types above, and `CanvasPaint::rect`, where the canvas is in the window. Also the place of a system menu, that of the window of an input method, and the argument of the closure of `on_context_menu`, which `Anchor::Point` takes, and what `DragEvent` and `DropTarget` hold |
| `graphics::texture::PixelRegion` | `pavo::widgets::PixelRegion` | Argument of `ImageSource::region` |
| `display_list::ImageSampling` | `pavo::widgets::ImageSampling` | Argument of `Image::sampling` |
| `geometry::Color` | `pavo::theme::Color`, experimental | The fields of `Theme::colors`, which an application sets for a colour of its own |
| `text::FontId` | `pavo::theme::FontId`, experimental | What `UiCx::load_font`, `UiCx::system_font` and `UiCx::find_font` return; the application keeps it in its state |
| `text::FontFamilyInfo`, `text::FontFace` | `pavo::theme`, same names, experimental | What `UiCx::font_families` returns: the list of a font picker, which the application keeps in its state and filters, and the weights and slants of each family |
| `text::FontFamily` | `pavo::theme::FontFamily`, experimental | The fields `family` and `mono` of `Theme::typography`, and the argument of `UiCx::set_generic` |
| `text::FontWeight` | `pavo::theme::FontWeight`, experimental | The weights in `Theme::typography`, which choose the bold file of a loaded family; also the argument of `Element::font_weight` and `TextRun::weight` |
| `text::FontStyle` | `pavo::theme::FontStyle`, experimental | Argument of `Element::font_style` and `TextStyle::with_style` |
| `text::TextStyle` | `pavo::theme::TextStyle`, experimental | What `Typography::style_for` returns, and the argument of `UiCx::measure_text`, `UiCx::cell_size`, `CanvasPaint::text_size` and `TextPrimitive::new`; a function of the application that takes a style has to name it |
| `text::TextAlign` | `pavo::theme::TextAlign`, experimental | Argument of `TextStyle::with_align`, for a text with a width in a canvas |
| `text::TextDirection` | `pavo::theme::TextDirection`, experimental | Argument of `Element::text_direction` and `TextStyle::with_direction` |
| `graphics::effect::BoxShadow` | `pavo::theme::BoxShadow`, experimental | The two shadows of an `ElevationLevel`, which an application sets in `Theme::elevation` for a look of its own |
| `Error` | `pavo::app::EngineError`, experimental. Also the content of `pavo::Error::Platform` | What the texture and font calls of `UiCx` and `decode_png` return, so an application can tell their failures apart; and the cause when an application cannot start, or the GPU fails |

More engine types are reachable through signatures without being re-exported: what the other variants of `PlatformEvent`
hold (the outcome of a frame, the safe area of a phone as `geometry::EdgeInsets`), and the error of `TextPrimitive::with_spans`.

`input::PhysicalKey` alone does not give a game in a canvas its WASD keys. `Ui::on_key` and `CanvasEvent::Key` do not say
the place of a key. Only `PlatformEvent::Key` does. It arrives while an element that only has `focusable(true)` has the focus,
and not for a key that goes to a canvas. pavo-ui has to pass the place on first.

The names of `pavo::testing` belong to pavo-ui. `Harness::render` returns a `display_list::DisplayList`, which
`dump_display_list` reads, and `Harness::set_clipboard_write` takes a `FakeClipboardWrite`, for a system that drops or changes
what is written to the clipboard. The rest of `pavo_ui::testing` is not exported: golden files, audits of sizes and contrast,
and the fake host, which `Harness` reaches with methods of its own. Two methods cannot be called with names
of the SDK: `measure` and `caret_metrics` of `Harness::builder` take a type that
implements `TextMeasure` or `CaretMetrics`, two traits without a name here. So a test always has the widths that pavo-ui
makes up, not those of a font.

### What a canvas can draw

`pavo::drawing` has the names for rectangles, thin rectangles as lines, paths, gradients, 3D scenes, and text, in the colours and text
styles of the theme, and `CanvasPaint::text_size` gives the width and height of a text, to centre it or align it to the right. That is
enough for a meter, a bar chart, a line chart or an icon. The rest of the display list has no name in the SDK,
on purpose:

| Left out | Why |
|---|---|
| `Paint`, `Interpolation` | `with_paint` takes a `LinearGradient`, a `RadialGradient` or a `Color` as it is. There is one way to mix colours, so nothing takes an `Interpolation` |
| Shadows | `pavo::theme::BoxShadow` has a name for the levels of a theme, and `RectPrimitive::with_shadow` takes it. A card is better raised with `Element::elevation`, because the canvas cuts off what is outside |
| `ClipGroup` | pavo-ui already cuts a canvas off at its edge. A second area inside needs `ClipShape` and an error to handle as well |
| `ImagePrimitive` | `Element::image` draws pictures, and a `stack` puts a canvas over one |
| `ViewportPrimitive`, `SegmentPrimitive` | A display list inside another, with coordinates or a key of its own. pavo-ui already keeps the picture of a canvas until something changes |
| `Border` | No name is needed: `RectPrimitive::bordered` makes it |
| `QuadGroupPrimitive` | Groups of quads need calls on the `Context` of the engine that `UiCx` does not offer |

**A path that cannot be built is left out, and the rest of the picture is drawn.** `PathBuilder::finish` and
`StrokeStyle::new` return `pavo::app::EngineError`, and the painter pushes only what is `Ok`. This is what the
documentation of `pavo::drawing` and the example `chart` do, and `tests/paths.rs` checks it. Nothing in the SDK enforces
it: a painter that calls `unwrap` still panics. The other ways were:

| Not chosen | Why |
|---|---|
| A painter that returns a `Result` | It is the closure of pavo-ui, and one bad value would cost the whole picture |
| A helper of the SDK that takes points and draws nothing on an error | A second way to draw beside the display list, which hides the error from an application that wants it. The policy is to re-export the item itself |
| A report to `Application::on_error` | A painter has no context to report with, and a chart without values is not a failure. The application knows its values in `view` and can say it in a label |

A path that was built can still be missing: the renderer leaves out one that it cannot draw, for example when it is too
large at the scale of the window, and counts it in the engine's `Diagnostics`, which the SDK does not show.

**Smooth edges are an option of the window**, `Application::msaa`, because the engine sets the samples when it creates the
window. It is off by default: it costs `width x height x 4 samples x bytes of a pixel` of GPU memory, in physical pixels
(31.6 MiB at 1920 x 1080 and 56.3 MiB at 2560 x 1440 with 4 bytes, twice that with 8). `Msaa::Auto` pays only in passes that
draw a path. pavo-ui draws a canvas in the pass of the window, so one path anywhere costs the size of the window.
The numbers are from the documentation of the engine and were not measured here.
