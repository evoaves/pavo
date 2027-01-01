//! A settings screen: sections in a column, radio buttons, a select, sliders and switches, and a preview. All data is
//! made up.
//!
//! Run: `cargo run -p pavo-sdk --example showcase_settings`.

#[path = "showcase/kit.rs"]
mod kit;

use kit::{Glyph, card, hline, muted, nav_item, note, spacer, strong, vline};
use pavo::prelude::*;
use pavo::theme::{ColorRole, SurfaceRole};
use pavo::widgets::{MenuItem, ProgressBar, RadioGroup, Select, Slider, Switch};

const SECTIONS: [(Glyph, &str); 6] = [
    (Glyph::Tiles, "General"),
    (Glyph::Diamond, "Appearance"),
    (Glyph::Lines, "Editor"),
    (Glyph::Bell, "Notifications"),
    (Glyph::Ring, "Privacy"),
    (Glyph::File, "About"),
];

const DENSITY: [&str; 3] = ["Comfortable", "Compact", "Dense"];

/// The switches: name, explanation.
const TOGGLES: [(&str, &str); 4] = [
    ("Show line numbers", "Number every line in the editor."),
    ("Smooth scrolling", "Glide instead of jumping by lines."),
    ("Restore open files", "Reopen the last files at start."),
    ("Check spelling", "Underline words that look wrong."),
];

/// What the widgets can tell the application.
#[derive(Clone)]
pub enum Msg {
    /// Choose a section.
    Section(&'static str),
    /// Choose light (0) or dark (1).
    Theme(usize),
    /// Open or close the list of densities.
    Open(bool),
    /// Choose a density.
    Density(usize),
    /// The size of the text, from 0 to 1.
    TextSize(f64),
    /// The width of the lines, from 0 to 1.
    Width(f64),
    /// Flip one switch.
    Toggle(usize),
    /// Back to the first values.
    Reset,
}

/// The state of the application.
pub struct Preferences {
    /// The chosen section.
    pub section: &'static str,
    /// The dark theme is on.
    pub dark: bool,
    /// The list of densities is open.
    pub open: bool,
    /// The chosen density.
    pub density: usize,
    /// The size of the text, from 0 to 1.
    pub text_size: f64,
    /// The width of the lines, from 0 to 1.
    pub width: f64,
    /// The switches.
    pub toggles: [bool; 4],
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            section: "Appearance",
            dark: false,
            open: false,
            density: 0,
            text_size: 0.4,
            width: 0.65,
            toggles: [true, true, false, true],
        }
    }
}

/// One setting: its name and what it does on the left, its control on the right.
fn setting(name: &str, about: &str, control: Element<Msg>) -> Element<Msg> {
    row([
        column([strong(name), note(about)])
            .width(Length::Fill(1.0))
            .gap(2.0),
        row([control])
            .width(Length::Fixed(240.0))
            .justify(Justify::End)
            .align(Align::Center),
    ])
    .fill_width()
    .gap(24.0)
    .align(Align::Center)
    .padding(Insets::symmetric(0.0, 6.0))
}

impl Preferences {
    fn points(&self) -> f64 {
        (11.0 + self.text_size * 9.0).round()
    }

    fn navigation(&self) -> Element<Msg> {
        let mut items = vec![
            label("Settings")
                .title()
                .padding(Insets::new(8.0, 12.0, 16.0, 12.0)),
        ];
        for (kind, text) in SECTIONS {
            items.push(nav_item(
                kind,
                text,
                self.section == text,
                Msg::Section(text),
            ));
        }
        items.push(column([]).fill_height());
        items.push(note("Version 2.3.1").padding_xy(12.0, 8.0));
        column(items)
            .width(Length::Fixed(224.0))
            .fill_height()
            .padding(Insets::all(12.0))
            .gap(4.0)
            .surface(SurfaceRole::Surface)
    }

    fn look(&self) -> Element<Msg> {
        let theme = RadioGroup::new(["Light", "Dark"], Some(usize::from(self.dark)), Msg::Theme);
        let mut density = Select::new("density", Msg::Open(true), Msg::Open(false));
        for (i, name) in DENSITY.iter().enumerate() {
            density = density
                .option(MenuItem::new(*name, *name, Msg::Density(i)).selected(i == self.density));
        }
        let mut select = vec![density.button().fill_width()];
        if self.open {
            select.push(density.menu());
        }
        let size = Element::slider(Slider::new(self.text_size, Msg::TextSize))
            .width(Length::Fixed(184.0))
            .accessible_name("Text size")
            .with_key("size");
        let width = Element::slider(Slider::new(self.width, Msg::Width))
            .width(Length::Fixed(184.0))
            .accessible_name("Line width")
            .with_key("width");
        let value = |text: String| {
            row([muted(text)])
                .width(Length::Fixed(48.0))
                .justify(Justify::End)
        };
        card([
            setting(
                "Theme",
                "Colours of the whole application.",
                Element::radio_group(theme).with_key("theme"),
            ),
            hline(),
            setting(
                "Density",
                "Space between rows in lists and menus.",
                column(select).width(Length::Fixed(240.0)),
            ),
            hline(),
            setting(
                "Text size",
                "Used in documents and in the editor.",
                row([size, value(format!("{} pt", self.points()))]).gap(8.0),
            ),
            hline(),
            setting(
                "Line width",
                "Where long lines wrap.",
                row([
                    width,
                    value(format!("{}", (60.0 + self.width * 60.0).round())),
                ])
                .gap(8.0),
            ),
        ])
        .fill_width()
        .gap(8.0)
    }

    fn behaviour(&self) -> Element<Msg> {
        let mut rows = Vec::new();
        for (i, (name, about)) in TOGGLES.iter().enumerate() {
            if i > 0 {
                rows.push(hline());
            }
            let on = self.toggles[i];
            let switch = Switch::new(if on { "On " } else { "Off" }, on, Msg::Toggle(i));
            rows.push(setting(
                name,
                about,
                Element::switch(switch)
                    .accessible_name(*name)
                    .with_key(*name),
            ));
        }
        card(rows).fill_width().gap(8.0)
    }

    fn preview(&self) -> Element<Msg> {
        let mut lines = vec![strong("Preview")];
        let code = [
            "fn greet(name: &str) {",
            "    let text = format!(",
            "        \"Hello, {name}\");",
            "    println!(\"{text}\");",
            "}",
        ];
        let rows = code.iter().enumerate().map(|(i, line)| {
            let mut children = Vec::new();
            if self.toggles[0] {
                children.push(note((i + 1).to_string()).mono());
            }
            children.push(label(*line).mono());
            row(children)
                .height(Length::Fixed(20.0))
                .gap(12.0)
                .align(Align::Center)
        });
        lines.push(
            column(rows)
                .fill_width()
                .padding(Insets::all(12.0))
                .radius(8.0)
                .surface(SurfaceRole::SurfaceVariant),
        );
        lines.push(muted("Changes are saved at once."));
        lines.push(row([label("Profile storage"), spacer(), note("3.2 of 5 GB")]).fill_width());
        lines.push(Element::progress_bar(ProgressBar::new(0.64)).fill_width());
        lines.push(
            button("Restore defaults", Msg::Reset)
                .secondary()
                .with_key("reset"),
        );
        card(lines).width(Length::Fixed(288.0)).align(Align::Start)
    }
}

impl Ui for Preferences {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Section(section) => self.section = section,
            Msg::Theme(choice) => self.dark = choice == 1,
            Msg::Open(open) => self.open = open,
            Msg::Density(density) => {
                self.density = density;
                self.open = false;
            }
            Msg::TextSize(value) => self.text_size = value,
            Msg::Width(value) => self.width = value,
            Msg::Toggle(i) => self.toggles[i] = !self.toggles[i],
            Msg::Reset => {
                *self = Self {
                    dark: self.dark,
                    ..Self::default()
                };
            }
        }
    }

    fn theme(&self) -> Theme {
        kit::theme(self.dark)
    }

    fn view(&self) -> Element<Msg> {
        let heading = column([
            label(self.section).headline(),
            muted("How the application looks and behaves on this computer."),
        ])
        .gap(4.0);
        let groups = column([
            strong("Look").color(ColorRole::Primary),
            self.look(),
            strong("Behaviour").color(ColorRole::Primary),
            self.behaviour(),
        ])
        .width(Length::Fill(1.0))
        .gap(12.0);
        let body = column([
            heading,
            row([groups, self.preview()])
                .fill_width()
                .gap(24.0)
                .align(Align::Start),
        ])
        .fill()
        .padding(Insets::all(32.0))
        .gap(20.0);
        row([self.navigation(), vline(), body]).fill()
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Settings", Preferences::default())
        .size(kit::WINDOW.0, kit::WINDOW.1)
        .run()
}
