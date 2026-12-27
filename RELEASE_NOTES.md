# Release notes

## 1.0.0

The first release of Pavo: `pavo-engine`, `pavo-ui` and `pavo-sdk`, all at version 1.0.0. Source only; nothing is published to crates.io.

**The API is stable from here on.** All three follow Semantic Versioning: an application that compiles with 1.0.0 compiles with every later 1.x, and an incompatible change waits for 2.0.0. That includes the items documented as experimental, a word that says how much they were tried. [`sdk/API-POLICY.md`](sdk/API-POLICY.md#versioning) has the rules, and what is not API.

### Use it

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.0.0" }
```

An application needs only the SDK; its library is called `pavo`. Rust 1.101 or newer. What the SDK offers is in its [changelog](sdk/CHANGELOG.md).

### Highlights

The [README](README.md#what-is-in-it) lists what the three parts offer. A few things that are easy to miss:

- **Zoom without a rebuild** (experimental): `geometry::Zoom`, `TextPrimitive::with_zoom` and `PathPrimitive::with_zoom` scale text and paths after layout and tessellation. While the zoom changes, the engine stretches the glyph images and meshes it already has; when it stops, it builds sharp ones. Zoomed text is not limited by `MAX_FONT_DP`.
- **Baselines**: `TextLayout::line_baselines()` returns the baseline of every displayed line, in dp from the top of the text box, also for empty lines.
- **PNG in memory**: `Image::encode_png()` returns the bytes that `write_png` writes. For an image that you built with sides that do not match its bytes, `write_png` returns an error and writes no file, and `encode_png` panics.
- **Room for additions**: the variants of `PlatformEvent` that have fields, `ScrollDelta`, `Modifiers`, `FontFamily` and `RedrawMode` are `#[non_exhaustive]`. Outside the engine, patterns need `..` or a `_` arm, and values come from functions such as `PlatformEvent::pointer_moved(position)`, `ScrollDelta::lines(x, y)` and `Modifiers::new().with_ctrl(true)`.
- **Engine items by name**: `pavo_ui::engine` holds the engine items that an application needs, not the whole engine. Quads, 3D scenes and profiling need `pavo-engine` as a dependency of its own, from the same version.
- **Fewer draw calls**: neighbouring 3D objects that share a mesh are drawn with one call. Glyphs far outside the clip are neither rasterized nor cached, and plain text stays cached when only the colour emoji overflow their atlas.
- **Counters of what was not drawn** (experimental): `UiCx::diagnostics()` in `pavo-ui` returns the engine's whole `Diagnostics`, so an application can tell the user that text or shapes are missing. The counters only add up: compare two readings. A `UiHost` that wraps another one must forward `UiHost::diagnostics()`, whose default is all zeros.
- **Scrolling long lists**: a frame that only scrolls a `VirtualList` or `Table` builds the new rows and gives ids to them alone; the rest of the element tree is kept. The frame still lays out the whole window.

### Known limits

**Not checked on this version**

- The checks by hand in real windows, and the 8-hour run with a real window, were done on earlier development builds and not repeated on 1.0.0. The automated tests open no window.
- Windows was checked on one Windows 11 machine with an NVIDIA GPU. Intel and AMD GPUs were not checked on Windows. On Linux no window was opened on a physical display. macOS and iOS were never run; CI only checks that the code compiles for them.
- `WindowCommand::Raise`, which opens a minimized window, was checked by hand only in part: with the SDK example `form` on one Windows 11 machine, on an earlier development build, closing from the preview in the task bar. The other [steps](sdk/docs/CHECK-RAISE.md), such as a covered or a maximized window, were not checked by hand; the automated tests use simulated windows.
- Web and Android are experimental.
- Performance budgets were mostly measured on a software GPU, not systematically on real ones, and not on integrated GPUs. The gain of the zoom, of the shared 3D draw calls and of the scrolling above was not measured on a real GPU.

**Engine and windows**

- No accessibility tree: screen readers cannot use applications.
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
