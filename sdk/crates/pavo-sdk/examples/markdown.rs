//! A conversation in Markdown whose newest answer arrives in small parts.
//!
//! Links, code blocks with a button that copies them, a button that copies a whole answer, and a table that scrolls sideways when
//! the window is narrow. Nothing is sent: a timer plays the other side. The target of a pressed link shows below the messages, and
//! with the feature `open-file` a web address opens in the browser.
//!
//! Run: `cargo run -p pavo-sdk --features open-file --example markdown`.

use std::sync::Arc;
use std::time::Duration;

use pavo::app::{EventFlow, PlatformEvent, TimerId, UiCx, WidgetId};
use pavo::prelude::*;
use pavo::theme::SurfaceRole;
use pavo::widgets::{IconButton, Markdown, RowHeight, TextInput, VirtualList, VirtualRow};

/// What the other side answers.
pub const ANSWER: &str = r#"## Trying the project

There are **three steps**, about *five minutes*. See [the guide](docs/GUIDE.md#before-you-start) or <https://example.com/setup>.

1. Install the tools
2. Run `cargo test`
   - slow the first time
   - faster after that
3. Open the example `chat`

```rust
fn main() -> Result<(), pavo::Error> {
    // A long line scrolls sideways, inside the block.
    Application::new("Hello", Hello::default()).size(480.0, 320.0).run()
}
```

| System | Result | Time |
|---|:-:|--:|
| Linux | **passed** | 41 s |
| Windows | passed | 65 s |
| macOS | *not tried* | |

> Another machine can give other numbers.

---

Ask if something is missing.
"#;

/// How long the next part takes.
pub const PAUSE: Duration = Duration::from_millis(30);

/// What the widgets can tell the application.
#[derive(Clone)]
pub enum Msg {
    /// The text of the field changed.
    Draft(String),
    /// Send the text of the field.
    Send,
    /// A link was pressed. It carries its target, as written in the text.
    Link(String),
}

/// One message.
#[derive(Clone)]
pub struct Message {
    /// The user wrote it.
    pub mine: bool,
    /// What it says. Read once; cloning it copies a pointer.
    pub text: Markdown,
}

/// The state of the application.
pub struct Conversation {
    /// The messages, the oldest first. Messages are only added at the end, so their position is the key of their row.
    pub messages: Arc<Vec<Message>>,
    /// The text of the field.
    pub draft: String,
    /// The target of the last link that was pressed.
    pub link: Option<String>,
    /// What became of that link.
    pub note: String,
    /// What has not arrived yet of the answer.
    rest: &'static str,
    timer: Option<TimerId>,
}

impl Conversation {
    /// A question and a complete answer.
    pub fn new() -> Self {
        let mut all = Self {
            messages: Arc::default(),
            draft: String::new(),
            link: None,
            note: String::new(),
            rest: "",
            timer: None,
        };
        all.add(true, "How do I try this project?");
        all.add(false, ANSWER);
        all
    }

    fn add(&mut self, mine: bool, text: &str) {
        let text = Markdown::new(text);
        // Copies a list of pointers, and only while the rows of the last view still share it.
        Arc::make_mut(&mut self.messages).push(Message { mine, text });
    }

    /// The next part of the answer: a few characters, wherever that cuts the Markdown.
    fn receive(&mut self, cx: &mut UiCx<'_>) {
        let end = self.rest.char_indices().nth(6);
        let (part, rest) = self
            .rest
            .split_at(end.map_or(self.rest.len(), |(at, _)| at));
        self.rest = rest;
        if let Some(message) = Arc::make_mut(&mut self.messages).last_mut() {
            message.text.push_str(part);
            if rest.is_empty() {
                // Nothing more comes: marks that were never closed show as they are written.
                message.text.finish();
            }
        }
        self.timer = None;
        if !rest.is_empty() {
            self.timer = cx.set_timer_after(PAUSE).ok();
        }
    }

    fn list(&self) -> Element<Msg> {
        let rows = Arc::clone(&self.messages);
        let list = VirtualList::new(
            rows.len(),
            RowHeight::Estimated(200.0),
            |i| i.to_string().into(),
            move |i| VirtualRow::content(i.to_string(), bubble(&rows[i])),
        );
        Element::scroll_view(vec![Element::virtual_list(list).with_key("messages")])
            .fill()
            .follow_end(true)
    }
}

impl Default for Conversation {
    fn default() -> Self {
        Self::new()
    }
}

fn bubble(message: &Message) -> Element<Msg> {
    let (name, surface) = if message.mine {
        ("You", SurfaceRole::SurfaceVariant)
    } else {
        ("Ada", SurfaceRole::Surface)
    };
    // Copies the Markdown as it was written. The button does it by itself, without a message.
    let copy = IconButton::copying(message.text.text(), "Copy the message");
    column([
        row([
            label(name).caption().fill_width(),
            Element::icon_button(copy)
                .tooltip("Copy the message")
                .with_key("copy"),
        ])
        .fill_width(),
        Element::markdown(&message.text, Msg::Link).with_key("text"),
    ])
    .surface(surface)
    .gap(8.0)
    .padding(Insets::all(12.0))
}

/// Opens a pressed link in the browser. The text comes from the other side, so the target can be anything: only web addresses are
/// opened, and the reason for a refusal shows. An application that also knows other targets, such as the files of a project, looks
/// at those first.
#[cfg(feature = "open-file")]
fn open(target: &str, cx: &mut UiCx<'_>) -> String {
    match cx.open_in_browser(target) {
        Ok(()) => "opened in the browser".to_owned(),
        Err(error) => error.to_string(),
    }
}

#[cfg(not(feature = "open-file"))]
fn open(_: &str, _: &mut UiCx<'_>) -> String {
    "not opened, because the feature `open-file` is off".to_owned()
}

impl Ui for Conversation {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {} // handled in `on_message`

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Draft(text) => self.draft = text,
            Msg::Send => {
                // One answer at a time.
                if self.draft.trim().is_empty() || self.timer.is_some() {
                    return;
                }
                let text = std::mem::take(&mut self.draft);
                self.add(true, &text);
                self.add(false, "");
                self.rest = ANSWER;
                self.timer = cx.set_timer_after(PAUSE).ok();
                cx.scroll_to_end(&WidgetId::from_keys(["chat"]));
            }
            Msg::Link(target) => {
                self.note = open(&target, cx);
                self.link = Some(target);
            }
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        match event {
            PlatformEvent::Timer(id) if Some(*id) == self.timer => {
                self.receive(cx);
                cx.request_redraw();
                EventFlow::Handled
            }
            // The system took the link, or says why not.
            #[cfg(feature = "open-file")]
            PlatformEvent::LinkOpened { result, .. } => {
                if let Err(error) = result {
                    self.note = error.to_string();
                    cx.request_redraw();
                }
                EventFlow::Handled
            }
            _ => EventFlow::Continue,
        }
    }

    fn view(&self) -> Element<Msg> {
        let field = TextInput::new(&self.draft, Msg::Draft)
            .placeholder("Write a message")
            .on_submit(Msg::Send);
        let mut page = vec![self.list().with_key("chat")];
        if let Some(target) = &self.link {
            let text = format!("{target}: {}", self.note);
            page.push(label(text).caption().wrap(true));
        }
        page.push(
            row([
                Element::text_input(field).fill_width().with_key("draft"),
                button("Send", Msg::Send).primary().with_key("send"),
            ])
            .fill_width()
            .gap(8.0)
            .with_key("actions"),
        );
        column(page).fill().padding(Insets::all(16.0)).gap(8.0)
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Markdown", Conversation::new())
        .size(560.0, 720.0)
        .run()
}
