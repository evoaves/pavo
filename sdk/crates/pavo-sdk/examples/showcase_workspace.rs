//! A developer's workspace: a file tree, code with line numbers in docked tabs, and a log. All data is made up.
//!
//! Run: `cargo run -p pavo-sdk --example showcase_workspace`.

#[path = "showcase/kit.rs"]
mod kit;

use kit::{Glyph, chip, glyph, hline, muted, note, spacer, strong, vline};
use pavo::prelude::*;
use pavo::theme::{ColorRole, SurfaceRole};
use pavo::widgets::{
    Dock, DockAction, DockError, DockSpec, DockTab, DockTree, RichText, SplitAxis, Switch, TextRun,
    WidgetKey,
};

/// The files of the made-up project: depth, name, and whether it is a folder.
const FILES: [(u8, &str, bool); 17] = [
    (0, "shop-api", true),
    (1, "src", true),
    (2, "routes", true),
    (3, "health.rs", false),
    (3, "orders.rs", false),
    (2, "config.rs", false),
    (2, "main.rs", false),
    (2, "router.rs", false),
    (2, "store.rs", false),
    (1, "tests", true),
    (2, "orders_api.rs", false),
    (2, "routing.rs", false),
    (1, "migrations", true),
    (1, "Cargo.toml", false),
    (1, "Cargo.lock", false),
    (1, "README.md", false),
    (1, "shop.toml", false),
];

const ROUTER: &str = r#"use crate::routes::{health, orders};
use crate::store::Store;

/// Every request goes through this table.
pub struct Router {
    store: Store,
    limit: usize,
}

impl Router {
    pub fn new(store: Store) -> Self {
        Self { store, limit: 512 }
    }

    pub fn handle(&self, req: Request) -> Response {
        match (req.method(), req.path()) {
            (Method::Get, "/health") => health::check(),
            (Method::Get, "/orders") => orders::list(&self.store),
            (Method::Post, "/orders") => self.create(req),
            _ => Response::not_found("no such route"),
        }
    }
}"#;

const CONFIG: &str = r#"pub struct Config {
    pub address: String,
    pub workers: usize,
}

impl Default for Config {
    fn default() -> Self {
        Self { address: "127.0.0.1:8080".into(), workers: 4 }
    }
}"#;

const README: &str = "# shop-api\n\nA small order service.\n\n    cargo run";

/// Time, level and message of each line of the log.
const LOG: [(&str, &str, &str); 7] = [
    (
        "12:40:02",
        "INFO",
        "shop-api 0.4.0 listening on 127.0.0.1:8080",
    ),
    ("12:40:02", "INFO", "store opened, 1 284 orders"),
    ("12:40:09", "INFO", "GET /health 200 in 0.3 ms"),
    ("12:40:11", "INFO", "GET /orders 200 in 4.8 ms"),
    (
        "12:40:17",
        "WARN",
        "POST /orders took 212 ms, limit is 200 ms",
    ),
    ("12:40:21", "INFO", "POST /orders 201 in 18.2 ms"),
    ("12:40:30", "INFO", "checkpoint written"),
];

/// What the widgets can tell the application.
#[derive(Clone)]
pub enum Msg {
    /// The user changed the layout of the dock.
    Dock(DockAction),
    /// Choose a file in the tree.
    Open(&'static str),
    /// Switch between the light and the dark theme.
    Dark,
    /// The Run button.
    Run,
}

/// The state of the application.
pub struct Workspace {
    /// The dock.
    pub tree: DockTree,
    /// The chosen file.
    pub file: &'static str,
    /// The dark theme is on.
    pub dark: bool,
    /// How often Run was pressed.
    pub runs: u32,
}

fn layout() -> Result<DockTree, DockError> {
    let keys = |names: &[&str]| names.iter().map(|n| WidgetKey::new(*n)).collect();
    DockTree::from_spec(DockSpec::Split {
        axis: SplitAxis::Column,
        ratio: 0.72,
        first: Box::new(DockSpec::Tabs {
            panels: keys(&["router.rs", "config.rs", "README.md"]),
            active: 0,
        }),
        second: Box::new(DockSpec::Tabs {
            panels: keys(&["Log", "Problems"]),
            active: 0,
        }),
    })
}

impl Workspace {
    /// The application at its start.
    pub fn new() -> Result<Self, DockError> {
        Ok(Self {
            tree: layout()?,
            file: "router.rs",
            dark: false,
            runs: 0,
        })
    }

    fn top(&self) -> Element<Msg> {
        row([
            glyph(Glyph::Diamond, ColorRole::Primary),
            strong("shop-api").title(),
            chip("main", ColorRole::TextSecondary),
            chip("2 files changed", ColorRole::Warning),
            spacer(),
            Element::switch(Switch::new("Dark", self.dark, Msg::Dark)).with_key("dark"),
            button("Run", Msg::Run).primary().with_key("run"),
        ])
        .fill_width()
        .height(Length::Fixed(48.0))
        .padding_xy(16.0, 0.0)
        .gap(12.0)
        .align(Align::Center)
        .surface(SurfaceRole::Surface)
    }

    fn files(&self) -> Element<Msg> {
        let mut rows = vec![note("Files").padding(Insets::new(4.0, 8.0, 8.0, 8.0))];
        for (depth, name, folder) in FILES {
            let chosen = name == self.file;
            let mark = if folder {
                // One folder is closed, to show both states.
                let open = name != "migrations";
                let kind = if open {
                    Glyph::ChevronDown
                } else {
                    Glyph::ChevronRight
                };
                glyph(kind, ColorRole::TextSecondary)
            } else {
                glyph(Glyph::File, ColorRole::TextSecondary)
            };
            let indent = 8.0 + f32::from(depth) * 14.0;
            rows.push(
                row([mark, label(name)])
                    .with_key(format!("{depth}-{name}"))
                    .fill_width()
                    .height(Length::Fixed(28.0))
                    .padding(Insets::new(0.0, 8.0, 0.0, indent))
                    .gap(8.0)
                    .align(Align::Center)
                    .on_press(Msg::Open(name))
                    .selected(chosen),
            );
        }
        column(rows)
            .width(Length::Fixed(232.0))
            .fill_height()
            .padding(Insets::all(8.0))
            .surface(SurfaceRole::Surface)
    }

    fn panel(&self, panel: &WidgetKey) -> Element<Msg> {
        match panel.as_str() {
            "router.rs" => code(ROUTER, 16),
            "config.rs" => code(CONFIG, 0),
            "README.md" => code(README, 0),
            "Log" => log(),
            _ => column([muted("No problems found.")]).padding(Insets::all(12.0)),
        }
    }

    fn status(&self) -> Element<Msg> {
        let runs = match self.runs {
            0 => "Build finished in 3.2 s".to_owned(),
            n => format!("Run {n} started"),
        };
        row([
            note(runs),
            spacer(),
            note("Line 16, column 9"),
            note("Spaces: 4"),
            note("UTF-8"),
            note("Rust"),
        ])
        .fill_width()
        .height(Length::Fixed(28.0))
        .padding_xy(16.0, 0.0)
        .gap(24.0)
        .align(Align::Center)
        .surface(SurfaceRole::Surface)
    }
}

/// Colours the words of one line of Rust. Enough for the showcase, not a parser.
fn highlight(line: &str) -> Vec<TextRun> {
    const KEYWORDS: [&str; 12] = [
        "use", "pub", "struct", "impl", "fn", "match", "self", "Self", "for", "let", "crate", "mut",
    ];
    let plain = |text: &str| TextRun::new(text);
    let paint = |text: &str, color| TextRun::new(text).color(color);
    if line.trim_start().starts_with("//") {
        return vec![paint(line, ColorRole::TextSecondary)];
    }
    let mut runs = Vec::new();
    let mut rest = line;
    while let Some(first) = rest.chars().next() {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let end = if first == '"' {
            rest[1..].find('"').map_or(rest.len(), |i| i + 2)
        } else if word(first) {
            rest.find(|c| !word(c)).unwrap_or(rest.len())
        } else {
            rest.find(|c| word(c) || c == '"').unwrap_or(rest.len())
        };
        let (token, tail) = rest.split_at(end);
        runs.push(if first == '"' {
            paint(token, ColorRole::Success)
        } else if KEYWORDS.contains(&token) {
            paint(token, ColorRole::Primary)
        } else if first.is_ascii_digit() || first.is_uppercase() {
            paint(token, ColorRole::Warning)
        } else {
            plain(token)
        });
        rest = tail;
    }
    runs
}

/// A file with line numbers. The line `current` (from 1) is marked; 0 marks none.
fn code(source: &str, current: usize) -> Element<Msg> {
    let lines = source.lines().enumerate().map(|(i, text)| {
        let number = row([note((i + 1).to_string()).mono()])
            .width(Length::Fixed(40.0))
            .justify(Justify::End);
        let text = if text.is_empty() { " " } else { text };
        let line = row([
            number,
            Element::rich_text(RichText::new(highlight(text))).mono(),
        ])
        .fill_width()
        .height(Length::Fixed(20.0))
        .gap(20.0)
        .align(Align::Center);
        if i + 1 == current {
            line.surface(SurfaceRole::SurfaceVariant)
        } else {
            line
        }
    });
    Element::scroll_view(lines.collect())
        .fill()
        .padding(Insets::symmetric(0.0, 8.0))
        .surface(SurfaceRole::Surface)
}

fn log() -> Element<Msg> {
    let lines = LOG.iter().map(|(time, level, message)| {
        let color = if *level == "WARN" {
            ColorRole::Warning
        } else {
            ColorRole::Success
        };
        row([
            note(*time).mono().width(Length::Fixed(72.0)),
            label(*level).mono().color(color).width(Length::Fixed(40.0)),
            label(*message).mono(),
        ])
        .height(Length::Fixed(20.0))
        .gap(16.0)
        .align(Align::Center)
    });
    Element::scroll_view(lines.collect())
        .fill()
        .padding(Insets::symmetric(16.0, 8.0))
        .surface(SurfaceRole::Surface)
}

impl Ui for Workspace {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            // A layout that cannot be built leaves the old one.
            Msg::Dock(action) => {
                let _ = self.tree.apply(action);
            }
            Msg::Open(name) => self.file = name,
            Msg::Dark => self.dark = !self.dark,
            Msg::Run => self.runs += 1,
        }
    }

    fn theme(&self) -> Theme {
        kit::theme(self.dark)
    }

    fn view(&self) -> Element<Msg> {
        let dock = Dock::new(
            &self.tree,
            |panel| DockTab::new(panel.as_str()).closable(true),
            |panel| self.panel(panel),
            Msg::Dock,
        );
        column([
            self.top(),
            hline(),
            row([
                self.files(),
                vline(),
                Element::dock(dock).with_key("dock").fill(),
            ])
            .fill(),
            hline(),
            self.status(),
        ])
        .fill()
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    Application::new("shop-api", Workspace::new()?)
        .size(kit::WINDOW.0, kit::WINDOW.1)
        .run()?;
    Ok(())
}
