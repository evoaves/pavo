//! A button that opens a film, a song or a document in the application that the system uses for it.
//!
//! Run: `cargo run -p pavo-sdk --example open --features open-file -- film.mp4`. Opening a program would run it, and Pavo does not look
//! at the kind of a file. So the example has a list of the kinds that it opens, and refuses every other one.

use std::path::{Path, PathBuf};

use pavo::app::{EventFlow, OpenFileError, PlatformEvent, UiCx};
use pavo::prelude::*;

/// The kinds that are opened: media and documents, never programs, scripts or shortcuts.
const KINDS: [&str; 8] = ["flac", "jpg", "mkv", "mp3", "mp4", "pdf", "png", "wav"];

/// Whether the file is of a kind in the list. The name decides here. Windows does the same, but Linux can go by the content, so
/// this does not make a file from a stranger safe.
pub fn may_open(path: &Path) -> bool {
    let kind = path.extension().and_then(|kind| kind.to_str());
    kind.is_some_and(|kind| KINDS.contains(&kind.to_ascii_lowercase().as_str()))
}

/// Open the file.
#[derive(Debug, Clone)]
pub struct Open;

/// The state of the application.
pub struct Viewer {
    /// The file that the button opens.
    pub file: PathBuf,
    /// What the window says.
    pub status: String,
}

impl Ui for Viewer {
    type Msg = Open;

    fn update(&mut self, _: Open) {} // `on_message` needs the context

    fn on_message(&mut self, _: Open, cx: &mut UiCx<'_>) {
        self.status = if !may_open(&self.file) {
            "This kind of file is not opened.".to_owned()
        } else if let Err(error) = cx.open_with_default_app(&self.file) {
            format!("Cannot open it: {error}.")
        } else {
            "Opening...".to_owned()
        };
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        let PlatformEvent::FileOpened { result, .. } = event else {
            return EventFlow::Continue;
        };
        self.status = match result {
            Ok(()) => "Opened in another application.".to_owned(),
            Err(OpenFileError::NoApplication) => "Install an application for it first.".to_owned(),
            Err(error) => format!("Cannot open it: {error}."),
        };
        cx.request_redraw();
        EventFlow::Handled
    }

    fn view(&self) -> Element<Open> {
        column([
            label(self.file.display().to_string()),
            button("Open in the default application", Open).with_key("open"),
            label(self.status.clone()),
        ])
        .fill()
        .padding(Insets::all(16.0))
        .gap(8.0)
    }
}

fn main() -> Result<(), pavo::Error> {
    let file = std::env::args_os().nth(1).unwrap_or("film.mp4".into());
    let viewer = Viewer {
        file: file.into(),
        status: String::new(),
    };
    Application::new("Open a file", viewer)
        .size(480.0, 180.0)
        .run()
}
