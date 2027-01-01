//! A messaging application: conversations, a thread with a field to write, and details of the group. People and
//! messages are made up; some are in Vietnamese.
//!
//! Run: `cargo run -p pavo-sdk --example showcase_messages`.

#[path = "showcase/kit.rs"]
mod kit;

use kit::{Glyph, avatar, chip, glyph, hline, note, spacer, strong, vline};
use pavo::prelude::*;
use pavo::theme::{ColorRole, SurfaceRole};
use pavo::widgets::{Switch, TextInput};

/// Initials, name, last message, time and unread count of each conversation.
const CONVERSATIONS: [(&str, &str, &str, &str, u8); 8] = [
    (
        "WH",
        "Weekend hike",
        "Mai: Nhớ mang áo mưa nhé!",
        "12:38",
        0,
    ),
    (
        "JO",
        "Jonas",
        "The draft is in the shared folder",
        "11:52",
        2,
    ),
    (
        "DT",
        "Design team",
        "Priya: New icons are ready",
        "10:07",
        5,
    ),
    ("LA", "Lan", "Cảm ơn bạn nhiều!", "09:41", 0),
    ("BC", "Book club", "Chapter six on Thursday?", "Tue", 0),
    ("TO", "Tomas", "Sounds good to me", "Tue", 0),
    ("FA", "Family", "Mum: Dinner at seven", "Mon", 0),
    ("RE", "Receipts", "Your scan was saved", "Sun", 0),
];

/// Initials and name of a person; `None` is the user.
type From = Option<(&'static str, &'static str)>;

/// Who wrote it, the time, and the text.
const THREAD: [(From, &str, &str); 9] = [
    (
        Some(("MA", "Mai")),
        "12:21",
        "Cuối tuần này trời đẹp, mọi người đi leo núi không?",
    ),
    (
        Some(("JO", "Jonas")),
        "12:24",
        "I'm in. The north trail is open again after the repairs.",
    ),
    (
        None,
        "12:27",
        "Count me in. I can drive and take three people.",
    ),
    (
        Some(("PR", "Priya")),
        "12:30",
        "Can we start early? It gets crowded at the top after ten.",
    ),
    (
        None,
        "12:33",
        "Vậy 6 giờ sáng mình đón ở cổng công viên nhé.",
    ),
    (
        Some(("MA", "Mai")),
        "12:36",
        "Được luôn. Chiều nay mình gửi bản đồ đường đi.",
    ),
    (Some(("MA", "Mai")), "12:38", "Nhớ mang áo mưa nhé!"),
    (None, "12:39", "I will bring water and a first aid kit."),
    (
        Some(("PR", "Priya")),
        "12:40",
        "Great. I will book the table at the hut for lunch.",
    ),
];

const MEMBERS: [(&str, &str, &str); 4] = [
    ("ME", "You", "Driver"),
    ("MA", "Mai", "Organiser"),
    ("JO", "Jonas", "Member"),
    ("PR", "Priya", "Member"),
];

const SHARED: [(&str, &str); 3] = [
    ("north-trail.gpx", "48 KB"),
    ("packing-list.txt", "2 KB"),
    ("summit-photo.png", "1.8 MB"),
];

/// What the widgets can tell the application.
#[derive(Clone)]
pub enum Msg {
    /// Choose a conversation.
    Open(usize),
    /// The text of the search field.
    Search(String),
    /// The text of the field to write in.
    Draft(String),
    /// Send the draft.
    Send,
    /// Mute the group, or not.
    Mute,
    /// Start a call, or end it.
    Call,
    /// Switch between the light and the dark theme.
    Dark,
}

/// The state of the application.
#[derive(Default)]
pub struct Messages {
    /// The chosen conversation.
    pub open: usize,
    /// The text of the search field.
    pub search: String,
    /// The text of the field to write in.
    pub draft: String,
    /// What the user sent since the start.
    pub sent: Vec<String>,
    /// The group is muted.
    pub muted: bool,
    /// A call is running.
    pub calling: bool,
    /// The dark theme is on.
    pub dark: bool,
}

/// A message: the user's on the right on a tint, the others' on the left with their picture.
fn bubble(from: From, time: &str, text: &str) -> Element<Msg> {
    let surface = match from {
        Some(_) => SurfaceRole::SurfaceVariant,
        None => SurfaceRole::Selection,
    };
    let body = column([label(text).wrap(true)])
        .padding(Insets::symmetric(14.0, 10.0))
        .radius(12.0)
        .surface(surface)
        .max_size(Size::new(440.0, 400.0));
    match from {
        Some((initials, name)) => row([
            avatar(initials, 32.0),
            column([note(format!("{name}, {time}")), body]).gap(4.0),
        ])
        .fill_width()
        .gap(12.0),
        None => column([note(time), body])
            .fill_width()
            .gap(4.0)
            .align(Align::End),
    }
}

impl Messages {
    fn conversations(&self) -> Element<Msg> {
        let search = TextInput::new(&self.search, Msg::Search).placeholder("Search");
        let mut rows = vec![
            row([
                label("Messages").title(),
                spacer(),
                Element::switch(Switch::new("Dark", self.dark, Msg::Dark)).with_key("dark"),
            ])
            .fill_width()
            .align(Align::Center),
            Element::text_input(search).fill_width().with_key("search"),
        ];
        let wanted = self.search.to_lowercase();
        let found = CONVERSATIONS
            .iter()
            .enumerate()
            .filter(|(_, c)| c.1.to_lowercase().contains(&wanted));
        for (i, (initials, name, last, time, unread)) in found {
            let mut second = vec![
                note(*last)
                    .width(Length::Fill(1.0))
                    .text_overflow(pavo::widgets::TextOverflow::Ellipsis),
            ];
            if *unread > 0 && i != self.open {
                second.push(chip(unread.to_string(), ColorRole::Primary));
            }
            let text = column([
                row([strong(*name), spacer(), note(*time)]).fill_width(),
                row(second).fill_width().gap(8.0).align(Align::Center),
            ])
            .width(Length::Fill(1.0))
            .gap(2.0);
            rows.push(
                row([avatar(initials, 36.0), text])
                    .with_key(*name)
                    .fill_width()
                    .height(Length::Fixed(60.0))
                    .padding_xy(8.0, 0.0)
                    .gap(12.0)
                    .align(Align::Center)
                    .radius(8.0)
                    .on_press(Msg::Open(i))
                    .selected(i == self.open),
            );
        }
        column(rows)
            .width(Length::Fixed(304.0))
            .fill_height()
            .padding(Insets::all(12.0))
            .gap(4.0)
            .surface(SurfaceRole::Surface)
    }

    fn thread(&self) -> Element<Msg> {
        let (initials, name, ..) = CONVERSATIONS[self.open];
        let header = row([
            avatar(initials, 36.0),
            column([strong(name), note("4 members, 2 online")]).gap(2.0),
            spacer(),
            button(if self.calling { "End call" } else { "Call" }, Msg::Call)
                .secondary()
                .with_key("call"),
        ])
        .fill_width()
        .height(Length::Fixed(64.0))
        .padding_xy(24.0, 0.0)
        .gap(12.0)
        .align(Align::Center)
        .surface(SurfaceRole::Surface);
        let mut messages = vec![row([note("Today")]).fill_width().justify(Justify::Center)];
        messages.extend(
            THREAD
                .iter()
                .map(|(from, time, text)| bubble(*from, time, text)),
        );
        messages.extend(self.sent.iter().map(|text| bubble(None, "Now", text)));
        let messages = Element::scroll_view(messages)
            .fill()
            .follow_end(true)
            .padding(Insets::symmetric(24.0, 16.0))
            .gap(12.0)
            .with_key("thread");
        let field = TextInput::new(&self.draft, Msg::Draft)
            .placeholder("Write a message")
            .on_submit(Msg::Send);
        let composer = row([
            Element::text_input(field)
                .width(Length::Fill(1.0))
                .with_key("draft"),
            button("Send", Msg::Send).primary().with_key("send"),
        ])
        .fill_width()
        .padding(Insets::symmetric(24.0, 16.0))
        .gap(12.0)
        .surface(SurfaceRole::Surface);
        column([header, hline(), messages, hline(), composer]).fill()
    }

    fn details(&self) -> Element<Msg> {
        let mut rows = vec![strong("Members")];
        for (initials, name, role) in MEMBERS {
            rows.push(
                row([avatar(initials, 28.0), label(name), spacer(), note(role)])
                    .fill_width()
                    .gap(12.0)
                    .align(Align::Center),
            );
        }
        rows.push(hline());
        rows.push(strong("Shared files"));
        for (file, size) in SHARED {
            rows.push(
                row([
                    glyph(Glyph::File, ColorRole::TextSecondary),
                    label(file),
                    spacer(),
                    note(size),
                ])
                .fill_width()
                .gap(8.0)
                .align(Align::Center),
            );
        }
        rows.push(hline());
        rows.push(
            Element::switch(Switch::new("Mute notifications", self.muted, Msg::Mute))
                .with_key("mute"),
        );
        rows.push(hline());
        rows.push(strong("Next hike"));
        rows.push(label("Saturday, 06:00"));
        rows.push(note("Park gate, north side"));
        column(rows)
            .width(Length::Fixed(264.0))
            .fill_height()
            .padding(Insets::all(20.0))
            .gap(12.0)
            .surface(SurfaceRole::Surface)
    }
}

impl Ui for Messages {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Open(i) => self.open = i,
            Msg::Search(text) => self.search = text,
            Msg::Draft(text) => self.draft = text,
            Msg::Send => {
                let text = self.draft.trim().to_owned();
                if !text.is_empty() {
                    self.sent.push(text);
                    self.draft.clear();
                }
            }
            Msg::Mute => self.muted = !self.muted,
            Msg::Call => self.calling = !self.calling,
            Msg::Dark => self.dark = !self.dark,
        }
    }

    fn theme(&self) -> Theme {
        kit::theme(self.dark)
    }

    fn view(&self) -> Element<Msg> {
        row([
            self.conversations(),
            vline(),
            self.thread(),
            vline(),
            self.details(),
        ])
        .fill()
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Messages", Messages::default())
        .size(kit::WINDOW.0, kit::WINDOW.1)
        .run()
}
