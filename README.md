# Pavo

A native graphics and application stack in Rust: a GPU engine, a declarative UI framework and an SDK for building applications, in one repository. It is built on [wgpu](https://wgpu.rs) and [winit](https://github.com/rust-windowing/winit), and shapes text with [harfrust](https://github.com/harfbuzz/harfrust).

Version 1.17.0 is the latest release: the direction of a text can be set, and the caret, the selection and the mouse are right in Hebrew and Arabic text. Input methods and screen readers were only simulated or not tried with such text. Version 1.14 made the engine find fonts, lay out text and draw letters with its own code: ship `engine/THIRD_PARTY_NOTICES.md` with your application on every system. Version 1.7 added JPEG images, 3D models in a `Canvas` and opening a file in the default application, tried in part on one Windows 11 machine. Version 1.6 added notifications of the system behind a Cargo feature, a list of fonts for a font picker and faster large paths, tried in part on one Windows 11 machine. Version 1.5 added an icon in the system tray and one running copy to `pavo-ui` and the SDK, both behind Cargo features, and pasting images on Linux and macOS, tried in part on one Windows 11 machine. Version 1.4 added title bars that the application draws with less code, text shortened with "…", the size of a text and a choice of the keys that press a row. Parts of it were tried on Windows 11. Version 1.3 added rows and columns that act as one button, buttons with only an icon, and dragging an element. Their basic use with a mouse was tried on one Windows 11 machine. Version 1.2 added file dialogs, pasted files and images, and Mica and Acrylic to both. Version 1.1 added screen reader support on Windows and, in `pavo-engine`, file dialogs, pasting images, a tray icon and Mica/Acrylic. Read the [release notes and known limits](RELEASE_NOTES.md) before you build on it. Nothing is published to crates.io.

## Gallery

<table>
<tr>
<td width="50%" valign="top">
<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/gallery/workspace-dark.png">
<img src="docs/gallery/workspace-light.png" alt="A code editor with a file tree, docked tabs of code with line numbers, and a log">
</picture>
<p>A developer workspace: file tree, docked tabs, code and log.</p>
<code>cargo run -p pavo-sdk --example showcase_workspace</code>
</td>
<td width="50%" valign="top">
<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/gallery/dashboard-dark.png">
<img src="docs/gallery/dashboard-light.png" alt="A dashboard with four figures, a line chart, capacity bars and a table of services">
</picture>
<p>A dashboard: figures, a chart drawn on a canvas, progress bars and a table.</p>
<code>cargo run -p pavo-sdk --example showcase_dashboard</code>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/gallery/settings-dark.png">
<img src="docs/gallery/settings-light.png" alt="A settings screen with radio buttons, a select, sliders, switches and a preview">
</picture>
<p>Settings: sections, radio buttons, a select, sliders and switches.</p>
<code>cargo run -p pavo-sdk --example showcase_settings</code>
</td>
<td width="50%" valign="top">
<picture>
<source media="(prefers-color-scheme: dark)" srcset="docs/gallery/messages-dark.png">
<img src="docs/gallery/messages-light.png" alt="A messaging application with conversations, a thread and a field to write a message">
</picture>
<p>Messaging: conversations, a thread and a composer, with Vietnamese text.</p>
<code>cargo run -p pavo-sdk --example showcase_messages</code>
</td>
</tr>
</table>

Run the commands in `sdk/`. The pictures are drawn by Pavo from the code of these examples, offscreen and with bundled fonts, so a window on your machine, which uses the fonts of your system, looks a little different. The code is in [`sdk/crates/pavo-sdk/examples/`](sdk/crates/pavo-sdk/examples/). To draw the pictures again (Linux with lavapipe), in `sdk/`:

```sh
SHOWCASE_OUT=$PWD/../docs/gallery cargo test -p pavo-sdk --test showcase --locked -- --ignored
```

## Layout

| Directory | Crate | What it is |
|------|-------|------------|
| [`engine/`](engine/README.md) | `pavo-engine` | Window loop, headless driver with virtual time, GPU rendering, text, platform services. Knows nothing about widgets. |
| [`ui/`](ui/README.md) | `pavo-ui` | Elements, layout, themes, interaction and widgets. An application implements `Ui`: state, `update`, `view`. |
| [`sdk/`](sdk/README.md) | `pavo-sdk` (library `pavo`) | The entry point for application developers: a curated API on top of `pavo-ui`. |

The dependencies go one way: `pavo-sdk` -> `pavo-ui` -> `pavo-engine`. Applications should start with `pavo-sdk`.

Each directory is a Cargo workspace of its own, with its own `Cargo.lock`. There is no workspace at the root, so run Cargo inside one of the three.

## What is in it

**Engine**

- Rectangles with rounded corners and borders, box shadows, linear and radial gradients.
- Filled and stroked paths, optional 4x MSAA.
- Text with shaping, bidirectional layout and font fallback; images from application textures (PNG and, experimental, JPEG decoding).
- Zooming text and paths without laying out or tessellating again, experimental.
- Basic 3D, experimental: meshes, a camera and a light.
- Event-driven windows, offscreen rendering to images, headless runs for tests.
- Clipboard text and, on Windows, Linux and macOS, pasting images; file dialogs and opening a file in the default application or a link in the browser behind Cargo features; file drag and drop, window options.

**UI**

Widgets: `button`, `canvas`, `checkbox`, `dock`, `icon_button`, `image`, `label`, `list`, `markdown`, `menu`, `modal`, `panel`, `popup`, `progress`, `radio`, `rich_text`, `scroll`, `select`, `slider`, `split`, `switch`, `table`, `tabs`, `text_area`, `text_input`, `tooltip`, `virtual_list`, `window_buttons`, with light and dark themes.

**SDK**

A prelude, constructors and layout helpers, and an application facade: window, title, shortcuts, start and close, error reports, several screens, the system theme, copy and paste in text fields. Behind Cargo features and experimental: file dialogs, a tray icon, one running copy, notifications of the system, and opening a file in the default application or a link in the browser.

## Requirements

- Rust 1.101.0 or newer, edition 2024. `ui/` and `sdk/` pin 1.101.0 in `rust-toolchain.toml`; `engine/` uses the stable channel.
- A GPU with a Vulkan, DirectX 12 or Metal driver, or a software adapter (WARP on Windows, lavapipe on Linux), and system fonts.

## Build and run

From the root of the repository; each example opens a window:

```sh
(cd engine && cargo run -p pavo-engine --example runtime_window)
(cd ui && cargo run -p pavo-ui --example hello)
(cd sdk && cargo run -p pavo-sdk --example form)
```

The tests of one part, for example the SDK:

```sh
(cd sdk && cargo test --workspace --locked)
```

## Quick start

Create a project with `cargo new` and add the SDK to its `Cargo.toml`. It brings in the engine and the UI by itself; the library is called `pavo`. It needs Rust 1.101 or newer.

```toml
[dependencies]
pavo-sdk = { git = "https://github.com/evoaves/pavo", tag = "v1.17.0" }
```

```rust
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

[`sdk/docs/GUIDE.md`](sdk/docs/GUIDE.md) goes from `cargo new` to an application with tabs, a scrolling list, a dialog, a timer and a background thread.

## Platform status

| Platform | State |
|----------|-------|
| Windows 11 (NVIDIA, Vulkan; WARP) | Main target. What is new in 1.1 was checked on one machine, mostly by a script. Older features were checked by hand on development builds, only partly for some, and not repeated on 1.0.0 or 1.1.0. |
| Linux | Automated tests on a software GPU, one run of the engine tests on an AMD Radeon RX 580, and one short window run on a virtual display. No window on a physical display. |
| Web (`wasm32`) | Experimental, engine only. Earlier builds ran in Edge and once in Chrome, on one Windows machine. For `pavo-ui`, CI only checks that the library compiles. |
| Android | Experimental. An earlier build of the engine ran on one phone; CI only checks that it compiles. |
| iOS | Compile check only. Never run. |
| macOS | CI compiles the code and runs the tests that need no GPU and no window. No window has been opened on macOS. |

Intel and AMD GPUs have not been checked on Windows.

## Documents

- [`engine/docs/SDK.md`](engine/docs/SDK.md): how to use the engine (in Vietnamese).
- [`engine/docs/ARCHITECTURE.md`](engine/docs/ARCHITECTURE.md): the layers, the path of a frame, resource lifetimes (in Vietnamese).
- [`sdk/docs/GUIDE.md`](sdk/docs/GUIDE.md), [`sdk/docs/ARCHITECTURE.md`](sdk/docs/ARCHITECTURE.md) and [`sdk/API-POLICY.md`](sdk/API-POLICY.md): the SDK, and what a new version may change.
- [`engine/docs/adr/`](engine/docs/adr/README.md), `engine/docs/research/` and `ui/docs/research/`: design records and measurements, in Vietnamese.

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT), at your option. Fonts in the test and example directories have licences of their own, next to the files.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
