//! A window with a title bar that the application draws: drag it to move the window, double-click it to maximize, and
//! right-click it for the menu of the system.
//!
//! Run: `cargo run -p pavo-sdk --example header`.

use pavo::app::{UiCx, WindowCommand, WindowFrame};
use pavo::prelude::*;
use pavo::widgets::{Modal, WindowButtons};

/// The height of the title bar.
const BAR: f32 = 44.0;
/// The space before the title. macOS keeps its own three buttons there, over the view.
const BEFORE_TITLE: f32 = if cfg!(target_os = "macos") {
    80.0
} else {
    12.0
};

/// What the widgets can tell the application.
#[derive(Clone)]
pub enum Msg {
    /// The user wants to close the window, with the button in the title bar or in a way of the system, such as Alt+F4.
    Close,
    /// Change the document.
    Edit,
    /// Do not close the window.
    Keep,
    /// Close the window and lose the changes.
    Discard,
}

/// The state of the application.
#[derive(Default)]
pub struct Header {
    /// The document has changes that are not saved.
    pub unsaved: bool,
    /// The question about the changes is shown.
    pub asking: bool,
}

impl Ui for Header {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Edit => self.unsaved = true,
            Msg::Keep => self.asking = false,
            // These need the window, see `on_message`.
            Msg::Close | Msg::Discard => {}
        }
    }

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            // `on_close` sends this for every request to close the window, also for the button in the title bar.
            Msg::Close if self.unsaved => {
                self.asking = true;
                // A minimized window draws no question, so open it.
                cx.window_command(WindowCommand::Raise);
            }
            Msg::Close | Msg::Discard => cx.exit(),
            msg => self.update(msg),
        }
    }

    fn view(&self) -> Element<Msg> {
        let status = if self.unsaved {
            "Unsaved changes"
        } else {
            "No unsaved changes"
        };
        let content = column([label(status), button("Edit", Msg::Edit).with_key("edit")])
            .fill()
            .padding(Insets::all(16.0))
            .gap(8.0);
        let window = column([
            title_bar().with_key("title-bar"),
            content.with_key("content"),
        ])
        .fill();
        let mut layers = vec![window.with_key("window")];
        // The title bar still moves and minimizes the window while the question is shown.
        if self.asking {
            layers.push(question().with_key("question"));
        }
        stack(layers).fill()
    }
}

/// The buttons need no message: they know what to do with the window, and the close button asks like the system does.
fn title_bar() -> Element<Msg> {
    // A label does not cut its own text, a `ScrollView` cuts its content: in a narrow window the title ends where the
    // buttons begin. The content is as high as the bar, so there is nothing to scroll. Without the focus it leaves the
    // press to the bar.
    let title = Element::scroll_view(vec![
        row([label("Header")])
            .fill_width()
            .height(Length::Fixed(BAR))
            .padding(Insets::new(0.0, 0.0, 0.0, BEFORE_TITLE))
            .align_center(),
    ])
    .fill()
    .focusable(false);
    row([
        title,
        Element::window_buttons(WindowButtons::new()).with_key("buttons"),
    ])
    .fill_width()
    .height(Length::Fixed(BAR))
    .align(Align::Stretch)
    .window_drag(true)
}

/// The question about unsaved changes. Escape answers it like its first button, which gets the focus.
fn question() -> Element<Msg> {
    let content = column([
        label("Discard the changes?").title(),
        row([
            button("Keep editing", Msg::Keep).primary().with_key("keep"),
            button("Discard", Msg::Discard).danger().with_key("discard"),
        ])
        .gap(8.0)
        .with_key("answers"),
    ])
    .padding(Insets::all(16.0))
    .gap(16.0)
    .with_key("body");
    Element::modal(Modal::new(content).on_dismiss(Msg::Keep))
}

impl Header {
    /// The text for the task bar. It asks too, because not every system lets the application open a minimized window.
    fn window_title(&self) -> String {
        if self.asking {
            "Discard the changes? - Header".to_owned()
        } else {
            "Header".to_owned()
        }
    }
}

/// The application in a window without the title bar of the system.
pub fn application() -> Application<Header> {
    Application::new("Header", Header::default())
        .size(640.0, 400.0)
        .frame(WindowFrame::Custom)
        .title(Header::window_title)
        .on_close(Msg::Close)
}

fn main() -> Result<(), pavo::Error> {
    application().run()
}
