# Release notes

## 1.1.1 (2026-12-29)

Bug fixes, documentation and tests only. No new names and no changed behaviour of the API: an application that compiles with 1.1.0 compiles with this version.

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.1.1" }
```

### Fixed

- **Tray icon on Windows** (`pavo-engine`, feature `tray`): when Explorer was busy at the moment the application set the icon, the icon could stay away for good. The engine now tries again after 1, 2, 4... seconds, at most 30 seconds apart, until Explorer takes it. A changed tooltip or picture that Explorer did not take could remove an icon that was showing; now the icon stays and the change is sent again. Tested with a simulated Explorer; the fault itself was not reproduced with the real one.

### Documentation

- The public API documentation of all three crates is now in English. A few strings inside code examples are still Vietnamese.
- Sentences that did not match the code were corrected. The main ones: `TextSystem::load_font` can return `Error::Budget`; measuring text with an invalid font size gives 0, also for empty text; a window size that is negative or not finite is an error of `Application::run`; and with a high contrast theme on Windows the system mode is reported as light.
- The messages of the test harness of `pavo-ui` and the SDK are in English too.
- **The idle memory figures published with 1.0.0 and 1.1.0 were wrong**: they were measured without a window. With a real window at 1080p on an RTX 5060, an idle application holds 216 MiB of graphics memory with Vulkan and 268 MiB with DirectX 12, and its working set is 134 MiB and 101 MiB. The code did not change.

### Known limits

- **Pasting a very large image on Windows raises the memory for a moment**, even when the image is above the limit and is refused: Windows copies the picture into the process before the engine knows its size. In one test with a refused image, the memory of the program went from 263 MB to 629 MB and back. The limits of 1.1.0 below still apply.

## 1.1.0 (2026-12-29)

An application that compiles with 1.0.0 compiles with this version. Every new name below is experimental. The names belong to `pavo-engine`, except `UiFrameStats::nodes_laid_out` of `pavo-ui` and those of the screen reader support, which `pavo-ui` and the SDK have too. **File dialogs, pasting images, the tray icon, Mica and Acrylic are only in `pavo-engine`:** an application built with the SDK or `pavo-ui` alone cannot use them yet.

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.1.0" }
```

### New

- **Screen readers on Windows**: `pavo-ui` and the SDK describe their controls to UI Automation with names, states, texts and the focus, and a screen reader can press, set and select them. `accessible_name` and `accessible_description` give words to an element that shows none. An application that uses only the engine builds its own tree with `Context::set_accessibility_tree`. **Nobody has listened to this version with Narrator or NVDA yet**, so do not count on it. Other systems have nothing yet. A program for Windows now contains AccessKit, which has parts from Chromium: ship [`THIRD_PARTY_NOTICES.md`](engine/THIRD_PARTY_NOTICES.md) with it.
- **File dialogs**, behind the feature `file-dialog`, which is off by default: `Context::open_file_dialog` opens the dialog of the system for files, a folder or saving, and the answer arrives as `PlatformEvent::FileDialogClosed`. It holds the paths, `FileDialogError::Cancelled`, or `FileDialogError::Failed` if the dialog could not be opened.
- **Pasting images on Windows**: `Context::request_clipboard_image` reads the picture on the clipboard and decodes it on another thread; it arrives as `PlatformEvent::ClipboardImage`. Other systems return `ClipboardError::Unavailable`. Images cannot be copied to the clipboard yet.
- **Tray icon** (Windows and Linux), behind the feature `tray`, which is off by default: `platform::tray` shows an icon with a tooltip and a small menu, also in a process without a window. Other systems return `TrayError::Unsupported`. A window cannot be hidden to the tray yet. How to use it: [engine guide](engine/docs/SDK.md), "Icon khay".
- **Mica and Acrylic** on Windows 11 22H2 and newer: `WindowConfig::with_material(WindowMaterial::Mica)` lets the material show where a frame is transparent. `Context::window_material()` says whether it can show. Elsewhere it is not an error: the window has a solid background.
- **SVG emoji**: a glyph that a font has only as SVG is drawn in colour. One that uses text, images, filters, masks, patterns, style sheets or dashes stays blank and is counted in `Diagnostics::glyphs_unsupported`.
- **Which quad group failed, on the web**: `quad_group_status(group)` returns `Pending`, `Ready` or `Failed`. On the desktop nothing changes: a GPU error is still the error of the call.

### Changed

- **Scrolling lays out only what moved.** When a `VirtualList`, a `Table` or a scroll area scrolls, the positions outside it are kept. The more there is around the list, the more this saves. The whole window is still laid out when a popup is open, when a list measures the height of its rows, in a second pass of the same frame, or when anything else changes. `UiFrameStats::nodes_laid_out` counts the elements.
- **Dark text on a light background is heavier and clearer.** On Windows, small black text was visibly lighter than DirectWrite greyscale text and is now close to it. Screenshots with dark text therefore differ from 1.0.0. Light text, layout and text measurements did not change. Dark text on a dark background gets heavier too, because the engine does not know the background. `FontConfig::with_contrast(TextContrast::Linear)` brings back the old drawing.
- **Text outside the view costs less.** Text that is certain to be far from the view is not laid out, and hidden glyphs take no space in the glyph atlas. In a test scene of 10,000 lines, one frame lays out fewer than 300 texts instead of 10,000. The picture is the same. `TextStats::shapes` can be lower than before.
- **Opening a window needs less stack**: it now fits in 1 MiB in a debug build too, and a test checks this.
- **`OffscreenRenderer` on several threads takes turns.** Renderers share one lock, and opening a window needs it too. It now goes to the thread that has waited longest. Before, a thread that rendered without a pause could keep the others waiting for a long time.
- A frame that the engine redraws only in part now tells the window system which regions changed, and `DirectReason` has the new value `UnusedTarget`. Drawing a whole window in part is still off, so the limit below stands.

### Known limits

- **A screen reader sees a `Canvas` as an image**, also when it has an accessible name, and cannot focus or press it. In the example with its own title bar these are the three window buttons; the buttons of the system are still listed.
- **The table commands of Narrator do not work** on a `Table` (Ctrl+Alt+arrow answers "Not on table"). Its rows are read one at a time, with their cells.
- **Another program can end the application through UI Automation.** While a screen reader or a similar program is on, a program in the same login session that sets the value of a field to broken UTF-16 (half of a surrogate pair) makes AccessKit panic, and the process ends. This was found by reading the code of AccessKit and was not tried; it has to be fixed there.
- **A file dialog that fails slowly looks cancelled.** The library behind the dialogs does not report errors, so `Failed` means that the answer came within a tenth of a second, too fast for a user. A system that needs longer to refuse gives `Cancelled`.
- **A choice without a file path looks cancelled.** A photo on a phone connected by USB (Windows) or a URI from the portal that is not `file://` (Linux) gives `Cancelled`. Of several chosen files, one such item gives `Cancelled` on Windows; on Linux it is left out of the paths.

### Not checked

- **Screen readers**: automated tests, UI Automation in a real window, and most of the [steps](engine/docs/CHECK-ACCESSIBILITY.md) with Narrator driven by a script that read back what Narrator said, on one Windows machine. No person has listened, the steps at 150 % display scale were not done, and NVDA was not tried.
- **File dialogs and pasting images**: on Windows the dialogs and pasted pictures were driven by a script on one machine and looked at in screenshots; not every step was done by hand. A screenshot pasted from Paint and the dialogs on Linux and macOS were not tried. [Steps](engine/docs/CHECK-DESKTOP.md).
- **Tray**: on Windows the icon, the menu, Quit and a restart of Explorer were driven by a script on one machine. **That a click on the icon brings the window to the front was not confirmed.** A process with administrator rights and the display scales of 150 % and 200 % were not tried; on Linux only a simulated desktop was used. [What is left](engine/docs/CHECK-TRAY.md).
- **Mica and Acrylic**: checked by a script with screenshots, on one machine with an NVIDIA GPU, in light mode at 100 % scale. **Dark mode, transparency effects turned off, contrast themes and dropping files on such a window were not checked**, nor was Windows 10 or 11 21H2. [Steps](engine/docs/CHECK-MATERIAL.md).
- **SVG emoji** were not tried with a real SVG emoji font, and the quad group status not in a real browser.
- The frame time was not measured on a real GPU for any of these changes.

## 1.0.0

The first release of Pavo: `pavo-engine`, `pavo-ui` and `pavo-sdk`, all at version 1.0.0. Source only; nothing is published to crates.io.

**The API is stable from here on.** All three follow Semantic Versioning: an application that compiles with 1.0.0 compiles with every later 1.x, and an incompatible change waits for 2.0.0. That includes the items documented as experimental, a word that says how much they were tried. [`sdk/API-POLICY.md`](sdk/API-POLICY.md#versioning) has the rules, and what is not API.

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.0.0" }
```

An application needs only the SDK, unless it uses what only `pavo-engine` has; the library of the SDK is called `pavo`. Rust 1.101 or newer. What the SDK offers is in its [changelog](sdk/CHANGELOG.md).

### Highlights

The [README](README.md#what-is-in-it) lists what the three parts offer. A few things that are easy to miss:

- **Zoom without a rebuild** (experimental): `geometry::Zoom`, `TextPrimitive::with_zoom` and `PathPrimitive::with_zoom` scale text and paths after layout and tessellation. While the zoom changes, the engine stretches the glyph images and meshes it already has; when it stops, it builds sharp ones. Zoomed text is not limited by `MAX_FONT_DP`.
- **Baselines**: `TextLayout::line_baselines()` returns the baseline of every displayed line, in dp from the top of the text box, also for empty lines.
- **PNG in memory**: `Image::encode_png()` returns the bytes that `write_png` writes. For an image that you built with sides that do not match its bytes, `write_png` returns an error and writes no file, and `encode_png` panics.
- **Room for additions**: the variants of `PlatformEvent` that have fields, `ScrollDelta`, `Modifiers`, `FontFamily` and `RedrawMode` are `#[non_exhaustive]`. Outside the engine, patterns need `..` or a `_` arm, and values come from functions such as `PlatformEvent::pointer_moved(position)`, `ScrollDelta::lines(x, y)` and `Modifiers::new().with_ctrl(true)`.
- **Engine items by name**: `pavo_ui::engine` holds the engine items that an application needs, not the whole engine. Quads, 3D scenes and profiling need `pavo-engine` as a dependency of its own, from the same version.
- **Fewer draw calls**: neighbouring 3D objects that share a mesh are drawn with one call. Glyphs far outside the clip are neither rasterized nor cached, and plain text stays cached when only the colour emoji overflow their atlas.
- **Counters of what was not drawn** (experimental): `UiCx::diagnostics()` in `pavo-ui` returns the engine's whole `Diagnostics`, so an application can tell the user that text or shapes are missing. The counters only add up: compare two readings. A `UiHost` that wraps another one must forward `UiHost::diagnostics()`, whose default is all zeros.
- **Scrolling long lists**: a frame that only scrolls a `VirtualList` or `Table` builds the new rows and gives ids to them alone; the rest of the element tree is kept. In 1.0.0 the frame still lays out the whole window; 1.1 lays out only what moved.

### Known limits

**Not checked on this version**

- The checks by hand in real windows, and the 8-hour run with a real window, were done on earlier development builds and not repeated on 1.0.0. The automated tests open no window.
- Windows was checked on one Windows 11 machine with an NVIDIA GPU. Intel and AMD GPUs were not checked on Windows. On Linux no window was opened on a physical display. macOS and iOS were never run; CI only checks that the code compiles for them.
- `WindowCommand::Raise`, which opens a minimized window, was checked by hand only in part: with the SDK example `form` on one Windows 11 machine, on an earlier development build, closing from the preview in the task bar. The other [steps](sdk/docs/CHECK-RAISE.md), such as a covered or a maximized window, were not checked by hand; the automated tests use simulated windows.
- Web and Android are experimental.
- Performance budgets were mostly measured on a software GPU, not systematically on real ones, and not on integrated GPUs. The gain of the zoom, of the shared 3D draw calls and of the scrolling above was not measured on a real GPU.

**Engine and windows**

- No accessibility tree in 1.0.0: screen readers cannot use applications. See 1.1 above for Windows.
- A window or a headless run creates a lost GPU device again and sends `GpuRestored`; the application must then create its textures, quad groups and meshes again. When that fails it gets `GpuUnavailable` and has to be restarted. An `OffscreenRenderer` does not recover. This was tested with simulated losses only, and losing the GPU can leak memory.
- Memory grew by about 4 MiB an hour when drawing 60 frames a second without a pause, on Windows with Vulkan and NVIDIA. The driver is the likely cause.
- A window draws every frame in full, even when little changed. A very large path can take more than 100 ms in each frame.
- One window per application. On a touch screen only the first finger acts, as the mouse, unless pinch is turned on; a swipe does not scroll.
- No blur or layer effects, no mipmaps: a picture shown at less than half its size looks rough. Only PNG is decoded.
- Zoomed glyphs are drawn from images of at most 512 pixels per em, so they are slightly blurred above that size. When many very large glyphs do not fit in the atlas together, some use smaller images.
- No synthetic bold, no line breaks between Thai words, no vertical text.

**UI and SDK**

- Most widgets were tested with simulated events only. Real input methods and the clipboard of an operating system were not tried with `pavo-ui`.
- `ListView` is not virtualised; use `VirtualList` for long lists. `Table` does not sort its rows itself.
- The icon set is temporary and depends on the fonts of the machine.
- `.width(320.0)`, `.height(48.0)`, `.padding(16.0)` and `.center()` are not in the fluent API yet.

The full lists: [engine](engine/docs/RELEASE_NOTES.md) (in Vietnamese), [`pavo-ui`](ui/README.md#known-limits), [SDK](sdk/CHANGELOG.md#known-limits).

**Dependencies**

- `cargo deny` ignores one advisory, RUSTSEC-2026-0192: `ttf-parser` is unmaintained. It is no known vulnerability, and it comes in through `cosmic-text`.
