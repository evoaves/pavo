//! The runner behind `Application`, driven with a window that records what happens to it. CPU only: no window, no
//! GPU and no fonts, except in the tests that say so.

mod clipboard;
mod contract;
mod engine;
mod examples;
mod failures;
#[cfg(all(feature = "tray", feature = "single-instance"))]
mod hidden;
#[cfg(feature = "notifications")]
mod notifications;
mod process;
mod shortcuts;
#[cfg(feature = "single-instance")]
mod single;
mod support;
mod title;
#[cfg(feature = "tray")]
mod tray;
mod window;

// Tests cannot open the window that `main` opens, so `main` is unused here.
#[allow(dead_code)]
#[path = "../../examples/form.rs"]
mod form_example;
#[allow(dead_code)]
#[path = "../../examples/header.rs"]
mod header_example;
#[cfg(feature = "notifications")]
#[allow(dead_code)]
#[path = "../../examples/notify.rs"]
mod notify_example;
#[allow(dead_code)]
#[path = "../../examples/screens.rs"]
mod screens_example;
#[allow(dead_code)]
#[path = "../../examples/settings.rs"]
mod settings_example;
#[cfg(feature = "single-instance")]
#[allow(dead_code)]
#[path = "../../examples/single.rs"]
mod single_example;
#[allow(dead_code)]
#[path = "../../examples/todo.rs"]
mod todo_example;
#[cfg(feature = "tray")]
#[allow(dead_code)]
#[path = "../../examples/tray.rs"]
mod tray_example;
#[allow(dead_code)]
#[path = "../../examples/window.rs"]
mod window_example;
#[allow(dead_code)]
#[path = "../../examples/workspace.rs"]
mod workspace_example;
