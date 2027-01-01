//! A dashboard: figures, a chart drawn on a canvas, capacity bars and a table of services. All data is made up.
//!
//! Run: `cargo run -p pavo-sdk --example showcase_dashboard`.

#[path = "showcase/kit.rs"]
mod kit;

use std::sync::Arc;

use kit::{Glyph, card, glyph, muted, nav_item, note, spacer, strong, vline};
use pavo::drawing::{
    DisplayList, FillRule, PathBuilder, PathPrimitive, Point, Rect, RectPrimitive,
};
use pavo::prelude::*;
use pavo::theme::{Color, ColorRole, SurfaceRole};
use pavo::widgets::{
    Canvas, CanvasPaint, ProgressBar, RowHeight, Switch, Table, TableColumn, TableRow, VirtualList,
    VirtualRow,
};

/// Requests per minute, in thousands, one value for each hour of a day.
const REQUESTS: [f32; 25] = [
    3.1, 2.7, 2.4, 2.2, 2.3, 2.9, 4.0, 5.6, 7.1, 8.2, 8.6, 8.4, 7.9, 8.8, 9.4, 9.1, 8.7, 8.9, 9.8,
    10.6, 9.7, 8.1, 6.4, 5.0, 4.2,
];

/// Title, value, change, whether the change is good, and the last values for the small line.
const FIGURES: [(&str, &str, &str, bool, [f32; 9]); 4] = [
    (
        "Requests",
        "9.4 M",
        "Up 12% on yesterday",
        true,
        [3.0, 4.0, 3.5, 5.0, 6.0, 5.5, 7.0, 8.0, 9.0],
    ),
    (
        "Latency (p95)",
        "182 ms",
        "Down 9 ms on yesterday",
        true,
        [9.0, 8.5, 8.8, 7.0, 7.4, 6.0, 6.2, 5.4, 5.0],
    ),
    (
        "Error rate",
        "0.42%",
        "Up 0.11 points",
        false,
        [2.0, 2.2, 2.1, 2.0, 2.6, 3.1, 4.4, 5.6, 5.2],
    ),
    (
        "Open alerts",
        "3",
        "1 opened in the last hour",
        false,
        [1.0, 1.0, 2.0, 2.0, 1.0, 1.0, 2.0, 2.0, 3.0],
    ),
];

/// Used part of each resource.
const CAPACITY: [(&str, f32, &str); 4] = [
    ("CPU", 0.62, "62% of 96 cores"),
    ("Memory", 0.74, "284 of 384 GB"),
    ("Storage", 0.41, "4.1 of 10 TB"),
    ("Queue", 0.18, "1 800 of 10 000 jobs"),
];

/// Name, region, p95 latency, error rate, requests and state of each service.
const SERVICES: [[&str; 6]; 8] = [
    [
        "checkout-api",
        "Europe",
        "214 ms",
        "0.91%",
        "1.2 M",
        "Degraded",
    ],
    [
        "catalog-search",
        "Europe",
        "96 ms",
        "0.08%",
        "3.8 M",
        "Healthy",
    ],
    [
        "image-resizer",
        "Asia",
        "341 ms",
        "0.22%",
        "640 k",
        "Healthy",
    ],
    [
        "session-store",
        "Americas",
        "12 ms",
        "0.01%",
        "2.9 M",
        "Healthy",
    ],
    [
        "mail-worker",
        "Americas",
        "508 ms",
        "1.70%",
        "88 k",
        "Failing",
    ],
    [
        "report-builder",
        "Asia",
        "1.4 s",
        "0.05%",
        "12 k",
        "Healthy",
    ],
    [
        "login-gateway",
        "Europe",
        "64 ms",
        "0.03%",
        "910 k",
        "Healthy",
    ],
    ["price-feed", "Asia", "41 ms", "0.12%", "2.2 M", "Healthy"],
];

const RANGES: [&str; 3] = ["24 hours", "7 days", "30 days"];

/// What the widgets can tell the application.
#[derive(Clone)]
pub enum Msg {
    /// Choose a page in the navigation.
    Page(&'static str),
    /// Choose the time range.
    Range(usize),
    /// Choose a service in the table.
    Select(usize),
    /// The user changed the widths of the columns.
    Columns(Vec<f32>),
    /// Switch between the light and the dark theme.
    Dark,
}

/// The state of the application.
pub struct Dashboard {
    /// The chosen page.
    pub page: &'static str,
    /// The chosen time range.
    pub range: usize,
    /// The chosen service.
    pub selected: usize,
    /// The widths of the columns after the user resized them.
    pub widths: Option<Vec<f32>>,
    /// The dark theme is on.
    pub dark: bool,
}

impl Default for Dashboard {
    fn default() -> Self {
        Self {
            page: "Overview",
            range: 0,
            selected: 0,
            widths: None,
            dark: false,
        }
    }
}

/// The corners of a line through `values`, from the left edge of `area` to its right edge.
fn points(values: &[f32], area: Rect, max: f32) -> Vec<Point> {
    let step = area.size.width / (values.len() - 1) as f32;
    values
        .iter()
        .enumerate()
        .map(|(i, v)| {
            Point::new(
                area.origin.x + step * i as f32,
                area.origin.y + area.size.height * (1.0 - v / max),
            )
        })
        .collect()
}

fn sparkline(values: [f32; 9], role: ColorRole, key: u64) -> Element<Msg> {
    let canvas = Canvas::new(move |canvas: &CanvasPaint<'_>| {
        let mut list = DisplayList::new();
        let mut area = canvas.rect;
        area.origin.y += 2.0;
        area.size.height -= 4.0;
        // The line uses the whole height, from the smallest value to the largest.
        let low = values.iter().copied().fold(f32::MAX, f32::min);
        let high = values.iter().copied().fold(f32::MIN, f32::max);
        let shown = values.map(|v| v - low);
        if let Some(path) = kit::line(
            points(&shown, area, (high - low).max(1.0)),
            1.5,
            canvas.theme.colors.role(role),
        ) {
            list.push_path(path);
        }
        list
    })
    .paint_key(key);
    Element::canvas(canvas)
        .height(Length::Fixed(28.0))
        .fill_width()
}

fn chart(canvas: &CanvasPaint<'_>) -> DisplayList {
    let colors = &canvas.theme.colors;
    let style = canvas.theme.typography.style_for(TextRole::Caption);
    let mut list = DisplayList::new();
    let Rect { origin, size } = canvas.rect;
    let area = Rect::new(
        Point::new(origin.x + 36.0, origin.y + 8.0),
        Size::new(size.width - 48.0, size.height - 32.0),
    );
    for i in 0..=4 {
        let y = area.origin.y + area.size.height * i as f32 / 4.0;
        let rule = Rect::new(
            Point::new(area.origin.x, y),
            Size::new(area.size.width, 1.0),
        );
        list.push_rect(RectPrimitive::new(rule, colors.border));
        let value = format!("{}k", 12 - i * 3);
        let place = Point::new(origin.x + 14.0, y);
        kit::centered(
            canvas,
            &mut list,
            &value,
            place,
            style,
            colors.text_secondary,
        );
    }
    for (i, hour) in ["00:00", "06:00", "12:00", "18:00", "24:00"]
        .iter()
        .enumerate()
    {
        let x = area.origin.x + area.size.width * i as f32 / 4.0;
        let x = x.min(area.origin.x + area.size.width - 10.0);
        let place = Point::new(x, area.origin.y + area.size.height + 16.0);
        kit::centered(canvas, &mut list, hour, place, style, colors.text_secondary);
    }
    let line = points(&REQUESTS, area, 12.0);
    let bottom = area.origin.y + area.size.height;
    let mut under = PathBuilder::new();
    under.move_to(Point::new(area.origin.x, bottom));
    for point in &line {
        under.line_to(*point);
    }
    under.line_to(Point::new(area.origin.x + area.size.width, bottom));
    under.close();
    if let Ok(path) = under.finish() {
        let tint = Color {
            a: 0.12,
            ..colors.primary
        };
        list.push_path(PathPrimitive::fill(path, FillRule::NonZero, tint));
    }
    if let Some(path) = kit::line(line, 2.0, colors.primary) {
        list.push_path(path);
    }
    list
}

fn status_role(state: &str) -> ColorRole {
    match state {
        "Healthy" => ColorRole::Success,
        "Degraded" => ColorRole::Warning,
        _ => ColorRole::Error,
    }
}

impl Dashboard {
    fn navigation(&self) -> Element<Msg> {
        let mut items = vec![
            row([
                glyph(Glyph::Diamond, ColorRole::Primary),
                strong("Operations").title(),
            ])
            .gap(12.0)
            .padding(Insets::new(8.0, 12.0, 16.0, 12.0))
            .align(Align::Center),
        ];
        for (kind, text) in [
            (Glyph::Tiles, "Overview"),
            (Glyph::Lines, "Services"),
            (Glyph::Diamond, "Deployments"),
            (Glyph::Bell, "Alerts"),
            (Glyph::Ring, "Settings"),
        ] {
            items.push(nav_item(kind, text, self.page == text, Msg::Page(text)));
        }
        items.push(column([]).fill_height());
        items.push(
            Element::switch(Switch::new("Dark theme", self.dark, Msg::Dark)).with_key("dark"),
        );
        column(items)
            .width(Length::Fixed(208.0))
            .fill_height()
            .padding(Insets::all(12.0))
            .gap(4.0)
            .surface(SurfaceRole::Surface)
    }

    fn header(&self) -> Element<Msg> {
        let mut children = vec![
            column([
                label(self.page).headline(),
                note("Production, updated at 12:40"),
            ])
            .gap(2.0),
            spacer(),
        ];
        for (i, range) in RANGES.iter().enumerate() {
            let choose = button(*range, Msg::Range(i)).with_key(*range);
            children.push(if self.range == i {
                choose.primary()
            } else {
                choose.secondary()
            });
        }
        row(children).fill_width().gap(8.0).align(Align::Center)
    }

    fn figures(&self) -> Element<Msg> {
        let cards = FIGURES
            .iter()
            .enumerate()
            .map(|(i, (title, value, change, good, values))| {
                let role = if *good {
                    ColorRole::Success
                } else {
                    ColorRole::Warning
                };
                card([
                    muted(*title),
                    label(*value).headline(),
                    sparkline(*values, role, i as u64),
                    label(*change).caption().color(role),
                ])
                .width(Length::Fill(1.0))
                .gap(6.0)
            });
        row(cards).fill_width().gap(16.0)
    }

    fn middle(&self) -> Element<Msg> {
        let plot = Element::canvas(Canvas::new(chart))
            .height(Length::Fixed(200.0))
            .fill_width()
            .accessible_name("Requests per minute over the last day, highest at 19:00");
        let traffic = card([
            row([
                strong("Requests per minute"),
                spacer(),
                note("Peak 10.6k at 19:00"),
            ])
            .fill_width()
            .align(Align::Center),
            plot,
        ])
        .width(Length::Fill(2.2))
        .height(Length::Fixed(256.0));
        let mut bars = vec![strong("Capacity")];
        for (name, used, detail) in CAPACITY {
            bars.push(
                column([
                    row([label(name), spacer(), note(detail)]).fill_width(),
                    Element::progress_bar(ProgressBar::new(used)).fill_width(),
                ])
                .fill_width()
                .gap(6.0),
            );
        }
        let capacity = card(bars)
            .width(Length::Fill(1.0))
            .height(Length::Fixed(256.0))
            .gap(14.0);
        row([traffic, capacity]).fill_width().gap(16.0)
    }

    fn services(&self) -> Element<Msg> {
        let columns = [
            ("Service", 2.0, false),
            ("Region", 1.2, false),
            ("Latency (p95)", 1.0, true),
            ("Error rate", 1.0, true),
            ("Requests", 1.0, true),
            ("State", 1.0, false),
        ];
        let columns = columns
            .iter()
            .enumerate()
            .map(|(i, (title, weight, end))| {
                let column = match &self.widths {
                    Some(widths) => TableColumn::fixed(*title, widths[i]),
                    None => TableColumn::fill(*title, *weight),
                };
                if *end { column.align_end() } else { column }
            })
            .collect();
        let selected = self.selected;
        let services = Arc::new(SERVICES);
        let rows = VirtualList::new(
            services.len(),
            RowHeight::Fixed(28.0),
            |i| SERVICES[i][0].into(),
            move |i| {
                let [name, region, latency, errors, requests, state] = services[i];
                let mark = label(state).color(status_role(state));
                VirtualRow::Cells(
                    TableRow::new(
                        name,
                        [name, region, latency, errors, requests, ""],
                        Msg::Select(i),
                    )
                    .selected(i == selected)
                    .widget(5, mark),
                )
            },
        )
        .first_selected(Some(selected));
        let table = Table::new(columns, rows, Msg::Columns);
        panel([Element::table(table).with_key("services")])
            .border(pavo::theme::BorderRole::Decorative)
            .padding(Insets::all(1.0))
            .fill()
    }
}

impl Ui for Dashboard {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Page(page) => self.page = page,
            Msg::Range(range) => self.range = range,
            Msg::Select(service) => self.selected = service,
            Msg::Columns(widths) => self.widths = Some(widths),
            Msg::Dark => self.dark = !self.dark,
        }
    }

    fn theme(&self) -> Theme {
        kit::theme(self.dark)
    }

    fn view(&self) -> Element<Msg> {
        let main = column([
            self.header(),
            self.figures(),
            self.middle(),
            self.services(),
        ])
        .fill()
        .padding(Insets::all(24.0))
        .gap(16.0);
        row([self.navigation(), vline(), main]).fill()
    }
}

fn main() -> Result<(), pavo::Error> {
    Application::new("Operations", Dashboard::default())
        .size(kit::WINDOW.0, kit::WINDOW.1)
        .run()
}
