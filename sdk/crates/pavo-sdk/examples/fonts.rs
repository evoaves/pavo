//! A box to pick the font of an editor or a terminal, and a preview of it.
//!
//! Run: `cargo run -p pavo-sdk --example fonts`.
//!
//! The box lists the fonts of the system that say they are monospaced; a checkbox shows all of them. A real application
//! saves the name of the font, not its `FontId`, and gives it to `UiCx::find_font` at the next start.

use pavo::app::UiCx;
use pavo::prelude::*;
use pavo::theme::{FontFamily, FontFamilyInfo, FontId, FontStyle};
use pavo::widgets::{Checkbox, MenuItem, Select};

/// Letters with two marks, and characters that are easy to confuse in code.
const PREVIEW: [&str; 3] = [
    "Tiếng Việt: Ặ ẵ ệ ỗ ữ ợ Đ đ",
    "Người lập trình đọc mã rất kỹ",
    "fn main() { 0O 1lI |!i {}[]() }",
];

/// What the widgets and the start can tell the application.
#[derive(Clone)]
pub enum Msg {
    /// Ask for the fonts. Sent once, at the start.
    Load,
    /// Open the list of fonts.
    Open,
    /// Close it without a choice.
    Dismiss,
    /// Use the family with this name.
    Choose(String),
    /// Show all fonts, or only the monospaced ones.
    ToggleAll,
}

/// The state of the application.
#[derive(Default)]
pub struct Fonts {
    /// The fonts of the system, sorted by name.
    pub families: Vec<FontFamilyInfo>,
    /// The name and the font of the preview. `None` is the monospaced font of the theme.
    pub chosen: Option<(String, FontId)>,
    /// Whether the list also has fonts that are not monospaced.
    pub all: bool,
    /// Whether the list is open.
    pub open: bool,
}

impl Ui for Fonts {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Open => self.open = true,
            Msg::Dismiss => self.open = false,
            Msg::ToggleAll => self.all = !self.all,
            Msg::Load | Msg::Choose(_) => {} // handled in `on_message`
        }
    }

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Load => self.families = cx.font_families(),
            Msg::Choose(name) => {
                self.open = false;
                if let Some(font) = cx.find_font(&name) {
                    self.chosen = Some((name, font));
                }
            }
            msg => self.update(msg),
        }
    }

    fn view(&self) -> Element<Msg> {
        let select = self.select();
        let all = Checkbox::new("Show all fonts", self.all, Msg::ToggleAll);
        let preview = PREVIEW.map(|line| label(line).mono());
        let form = column([
            select.button().width(Length::Fixed(280.0)),
            Element::checkbox(all).with_key("all"),
            panel(preview)
                .align(Align::Start)
                .padding(Insets::all(12.0))
                .gap(8.0)
                .fill_width(),
            label(self.faces()).caption(),
        ])
        .fill()
        .align(Align::Start)
        .padding(Insets::all(16.0))
        .gap(12.0);
        let mut layers = vec![form];
        if self.open {
            layers.push(select.menu());
        }
        stack(layers)
    }

    fn theme(&self) -> Theme {
        let mut theme = Theme::light();
        if let Some((_, font)) = self.chosen {
            theme.typography.mono = FontFamily::Font(font);
        }
        theme
    }
}

impl Fonts {
    fn select(&self) -> Select<Msg> {
        let chosen = self.chosen.as_ref().map(|(name, _)| name.as_str());
        let shown = self.families.iter().filter(|family| {
            // The chosen font stays in the list, so the button always shows its name.
            self.all || family.monospace || chosen == Some(family.name.as_str())
        });
        let select =
            Select::new("font", Msg::Open, Msg::Dismiss).placeholder("The font of the theme");
        shown.fold(select, |select, family| {
            let name = family.name.as_str();
            let option = MenuItem::new(name, name, Msg::Choose(name.to_owned()));
            select.option(option.selected(chosen == Some(name)))
        })
    }

    /// The weights of the chosen family, for example "400, 700, 400 italic".
    fn faces(&self) -> String {
        let Some((name, _)) = &self.chosen else {
            return format!("{} fonts found", self.families.len());
        };
        let family = self.families.iter().find(|family| family.name == *name);
        let faces = family.map_or(&[][..], |family| family.faces.as_slice());
        let faces = faces.iter().map(|face| match face.style {
            FontStyle::Normal => face.weight.value().to_string(),
            _ => format!("{} italic", face.weight.value()),
        });
        format!("Weights: {}", faces.collect::<Vec<_>>().join(", "))
    }
}

/// The application with everything around its state.
pub fn application() -> Application<Fonts> {
    Application::new("Fonts", Fonts::default())
        .size(420.0, 320.0)
        .on_start(Msg::Load)
}

fn main() -> Result<(), pavo::Error> {
    application().run()
}
