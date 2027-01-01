//! One running copy: a second start gives its files to the window that is open.
//!
//! Run it twice, from two terminals and with different names:
//! `cargo run -p pavo-sdk --features single-instance --example single -- notes.txt`

use std::path::PathBuf;

use pavo::app::{Launch, UiCx, WindowCommand};
use pavo::prelude::*;

/// The state of the application.
pub struct Viewer {
    /// The files of every start, the oldest first.
    pub files: Vec<PathBuf>,
}

/// What can happen.
#[derive(Clone)]
pub enum Msg {
    /// The user started the application while it runs.
    StartedAgain(Launch),
}

/// The files that the arguments of `launch` name. Another process has another directory, so a relative name needs it.
fn files(launch: &Launch) -> impl Iterator<Item = PathBuf> {
    let names = launch.arguments().iter();
    names.map(|name| launch.directory().join(name))
}

impl Ui for Viewer {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {} // handled in `on_message`, which can raise the window

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::StartedAgain(launch) => {
                self.files.extend(files(&launch));
                cx.window_command(WindowCommand::Raise);
            }
        }
    }

    fn view(&self) -> Element<Msg> {
        let names = self
            .files
            .iter()
            .map(|file| label(file.display().to_string()));
        column(
            [label("Start this example again with the name of a file")]
                .into_iter()
                .chain(names),
        )
        .fill()
        .padding(Insets::all(16.0))
        .gap(8.0)
    }
}

/// The application with everything around its state.
pub fn application(files: Vec<PathBuf>) -> Application<Viewer> {
    Application::new("Single", Viewer { files })
        .size(480.0, 320.0)
        .single_instance("pavo.example.single", Msg::StartedAgain)
}

fn main() -> Result<(), pavo::Error> {
    // A second copy ends in `run`, without a window.
    application(files(&Launch::of_this_process()).collect()).run()
}
