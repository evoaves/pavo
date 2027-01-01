# Roadmap

What the SDK had in 1.0.0 and what is still open; what 1.1.0 adds is in the [changelog](CHANGELOG.md). No dates are promised. 1.0.0 is the first release of the SDK, pavo-ui and
pavo-engine together, and from it on the API follows Semantic Versioning: [API-POLICY.md](API-POLICY.md#versioning).

## In 1.0.0

- [x] Rust workspace, the SDK crate (package `pavo-sdk`, library `pavo`), public exports, prelude, API policy, and CI on
  Windows and Linux.
- [x] Constructors, text roles, button tones and layout helpers that only call public pavo-ui API. The tests compare each
  with the pavo-ui form ([state of each method](docs/FLUENT-GAP.md)).
- [x] The application facade: `Application`, window options, start and close messages, shortcuts, error reports, several
  screens with `screen`, the theme of the system, and the clipboard in text fields and for application code
  ([design](docs/P2-DESIGN.md)).
- [x] A title bar that the application draws, tables, split panes, checkboxes, images, docks, status badges, switches,
  sliders, radio groups, progress bars, select boxes and popups.
- [x] `pavo::testing`: an application runs in a test without a window. Experimental.
- [x] Custom themes: colours, fonts and elevation.
- [x] Drawing in a `Canvas`: rectangles, lines, paths and text, and the size of a text.
- [x] The examples.

The examples `window` and `workspace` were checked by hand in a real window on Windows 11, on an earlier development
build, and so was the question of `form` in a minimized window ([steps 1 to 3](docs/CHECK-RAISE.md)). The clipboard
was tested without a window only, not with the clipboard of an operating system or a real input method, except that a
screenshot was pasted on one Windows 11 machine. There, choosing in the file dialogs, pressing rows, columns and icon buttons,
and dragging a file onto a folder were tried with a mouse too. Switches, sliders,
radio groups, progress bars, select boxes, popups, the fonts and elevation of a theme, and `Application::msaa` were not
checked in a real window. What was tried of 1.4.0 is in the
[release notes](../RELEASE_NOTES.md); what 1.6.0 and 1.7.0 add was tried only in part, as its release notes say.

## Open

- `.width(320.0)`, `.height(48.0)` and `.padding(16.0)`: they need a change in pavo-ui
  ([why](docs/FLUENT-GAP.md#why-the-sdk-cannot-do-width3200-and-padding160)).
- `.center()`: its meaning is not decided ([Q2](docs/FLUENT-GAP.md#q2-what-does-center-centre)).
- Tests of the options of `Application`, such as shortcuts, with `pavo::testing`, which runs a `Ui`.
- Margin, form validation and design tokens. Some of it needs work in pavo-ui or pavo-engine.
- More of the display list in a `Canvas`, which is
  [left out for now](docs/ARCHITECTURE.md#what-a-canvas-can-draw).
- A native gallery on the SDK, documentation in English and Vietnamese, and website snippets that come from tested code.
- A check of the examples in a real window on 1.0.0.
- A package on crates.io, and release automation.

Not started, on purpose: a command-line tool and a WebAssembly playground.

## License

`MIT OR Apache-2.0` (files `LICENSE-MIT`, `LICENSE-APACHE`). `publish = false` stays.
