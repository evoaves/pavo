//! The runner behind `Application`, driven with a window that records what happens to it. CPU only: no window, no
//! GPU and no fonts, except in the tests that say so.

mod clipboard;
mod contract;
mod engine;
mod examples;
mod failures;
mod process;
mod shortcuts;
mod support;
mod title;
mod window;

// Tests cannot open the window that `main` opens, so `main` is unused here.
#[allow(dead_code)]
#[path = "../../examples/form.rs"]
mod form_example;
#[allow(dead_code)]
#[path = "../../examples/header.rs"]
mod header_example;
#[allow(dead_code)]
#[path = "../../examples/screens.rs"]
mod screens_example;
#[allow(dead_code)]
#[path = "../../examples/settings.rs"]
mod settings_example;
#[allow(dead_code)]
#[path = "../../examples/todo.rs"]
mod todo_example;
#[allow(dead_code)]
#[path = "../../examples/window.rs"]
mod window_example;
#[allow(dead_code)]
#[path = "../../examples/workspace.rs"]
mod workspace_example;
