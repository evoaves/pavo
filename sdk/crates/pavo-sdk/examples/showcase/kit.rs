//! What the four `showcase_*` examples share: one theme with one accent colour, and a few small building blocks
//! (dividers, icons, avatars) made from the public API of the SDK.

// Every example includes this file and uses its own part of it.
#![allow(dead_code)]

use pavo::drawing::{
    DisplayList, PathBuilder, PathPrimitive, Point, Rect, RectPrimitive, StrokeStyle, TextPrimitive,
};
use pavo::prelude::*;
use pavo::theme::{Color, ColorRole, FontWeight, SurfaceRole, TextStyle, hex};
use pavo::widgets::{Canvas, CanvasPaint};

/// The size of the window of every showcase, in dp.
pub const WINDOW: (f32, f32) = (1280.0, 800.0);

/// The theme of the showcases: cool greys and one teal accent, in a light and a dark version.
pub fn theme(dark: bool) -> Theme {
    let mut theme = if dark { Theme::dark() } else { Theme::light() };
    let colors = &mut theme.colors;
    if dark {
        colors.background = hex(0x101315);
        colors.surface = hex(0x171B1E);
        colors.surface_variant = hex(0x1F2428);
        colors.on_background = hex(0xE6E9EC);
        colors.on_surface = hex(0xE6E9EC);
        colors.text_secondary = hex(0x9EA7B0);
        colors.primary = hex(0x5CCFC0);
        colors.on_primary = hex(0x06302B);
        colors.border = hex(0x2C3338);
        colors.outline = hex(0x6C757E);
        colors.focus_ring = hex(0x5CCFC0);
        colors.selection = hex(0x1C4A45);
        colors.success = hex(0x6FD18B);
        colors.warning = hex(0xE3B866);
        colors.error = hex(0xF29B93);
    } else {
        colors.background = hex(0xF5F6F8);
        colors.surface = hex(0xFFFFFF);
        colors.surface_variant = hex(0xECEFF2);
        colors.on_background = hex(0x161A1F);
        colors.on_surface = hex(0x161A1F);
        colors.text_secondary = hex(0x555E68);
        colors.primary = hex(0x0B6E66);
        colors.on_primary = hex(0xFFFFFF);
        colors.border = hex(0xDCE0E5);
        colors.outline = hex(0x767E87);
        colors.focus_ring = hex(0x0B6E66);
        colors.selection = hex(0xCDEAE6);
        colors.success = hex(0x247A3D);
        colors.warning = hex(0x8A5800);
        colors.error = hex(0xB3261E);
    }
    let type_ = &mut theme.typography;
    type_.title = 16.0;
    type_.headline = 24.0;
    type_.mono_size = 13.0;
    type_.title_weight = FontWeight::SEMIBOLD;
    type_.headline_weight = FontWeight::SEMIBOLD;
    theme
}

/// A label in the secondary text colour.
pub fn muted<Msg>(text: impl Into<String>) -> Element<Msg> {
    label(text).color(ColorRole::TextSecondary)
}

/// A caption in the secondary text colour.
pub fn note<Msg>(text: impl Into<String>) -> Element<Msg> {
    muted(text).caption()
}

/// A label in the semi-bold weight.
pub fn strong<Msg>(text: impl Into<String>) -> Element<Msg> {
    label(text).font_weight(FontWeight::SEMIBOLD)
}

/// An empty element that takes the room that is left in a row or a column.
pub fn spacer<Msg>() -> Element<Msg> {
    column([]).width(Length::Fill(1.0))
}

fn fill_of<Msg>(role: ColorRole) -> Element<Msg> {
    let canvas = Canvas::new(move |canvas: &CanvasPaint<'_>| {
        let mut list = DisplayList::new();
        // On whole pixels, or a line of one dp is blurred over two of them.
        let scale = canvas.scale_factor;
        let snap = |v: f32| (v * scale).round() / scale;
        let thin = |side: f32| {
            if side <= 2.0 {
                1.0_f32.max(scale.floor()) / scale
            } else {
                side
            }
        };
        let Rect { origin, size } = canvas.rect;
        let rect = Rect::new(
            Point::new(snap(origin.x), snap(origin.y)),
            Size::new(thin(size.width), thin(size.height)),
        );
        list.push_rect(RectPrimitive::new(rect, canvas.theme.colors.role(role)));
        list
    })
    .paint_key(role as u64);
    Element::canvas(canvas)
}

/// A horizontal line, one dp high, over the whole width.
pub fn hline<Msg>() -> Element<Msg> {
    fill_of(ColorRole::Border)
        .height(Length::Fixed(1.0))
        .fill_width()
}

/// A vertical line, one dp wide, over the whole height.
pub fn vline<Msg>() -> Element<Msg> {
    fill_of(ColorRole::Border)
        .width(Length::Fixed(1.0))
        .fill_height()
}

/// A panel with a thin border.
pub fn card<Msg>(children: impl IntoIterator<Item = Element<Msg>>) -> Element<Msg> {
    panel(children)
        .border(pavo::theme::BorderRole::Decorative)
        .padding(Insets::all(16.0))
        .gap(12.0)
}

/// The small drawings that the showcases use beside their texts.
#[derive(Debug, Clone, Copy)]
pub enum Glyph {
    /// An open folder in a tree.
    ChevronDown,
    /// A closed folder in a tree.
    ChevronRight,
    /// A file.
    File,
    /// Four tiles: an overview.
    Tiles,
    /// Stacked lines: a list.
    Lines,
    /// A circle.
    Ring,
    /// A bell.
    Bell,
    /// A diamond.
    Diamond,
}

/// A 16 dp drawing in the colour `role`.
pub fn glyph<Msg>(kind: Glyph, role: ColorRole) -> Element<Msg> {
    let canvas = Canvas::new(move |canvas: &CanvasPaint<'_>| {
        let color = canvas.theme.colors.role(role);
        let mut list = DisplayList::new();
        let origin = canvas.rect.origin;
        let strokes: &[&[(f32, f32)]] = match kind {
            Glyph::ChevronDown => &[&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]],
            Glyph::ChevronRight => &[&[(6.0, 4.0), (10.0, 8.0), (6.0, 12.0)]],
            Glyph::File => &[
                &[
                    (4.0, 2.0),
                    (9.5, 2.0),
                    (12.5, 5.0),
                    (12.5, 14.0),
                    (4.0, 14.0),
                    (4.0, 2.0),
                ],
                &[(9.5, 2.0), (9.5, 5.0), (12.5, 5.0)],
            ],
            Glyph::Tiles => &[
                &[(2.5, 2.5), (6.5, 2.5), (6.5, 6.5), (2.5, 6.5), (2.5, 2.5)],
                &[(9.5, 2.5), (13.5, 2.5), (13.5, 6.5), (9.5, 6.5), (9.5, 2.5)],
                &[(2.5, 9.5), (6.5, 9.5), (6.5, 13.5), (2.5, 13.5), (2.5, 9.5)],
                &[
                    (9.5, 9.5),
                    (13.5, 9.5),
                    (13.5, 13.5),
                    (9.5, 13.5),
                    (9.5, 9.5),
                ],
            ],
            Glyph::Lines => &[
                &[(2.5, 4.0), (13.5, 4.0)],
                &[(2.5, 8.0), (13.5, 8.0)],
                &[(2.5, 12.0), (10.0, 12.0)],
            ],
            Glyph::Ring => &[],
            Glyph::Bell => &[
                &[
                    (3.0, 12.0),
                    (4.5, 10.0),
                    (4.5, 6.5),
                    (6.0, 3.5),
                    (10.0, 3.5),
                    (11.5, 6.5),
                    (11.5, 10.0),
                    (13.0, 12.0),
                    (3.0, 12.0),
                ],
                &[(6.5, 14.0), (9.5, 14.0)],
            ],
            Glyph::Diamond => &[&[(8.0, 2.0), (14.0, 8.0), (8.0, 14.0), (2.0, 8.0), (8.0, 2.0)]],
        };
        if matches!(kind, Glyph::Ring) {
            let circle = Rect::new(
                Point::new(origin.x + 3.0, origin.y + 3.0),
                Size::new(10.0, 10.0),
            );
            list.push_rect(
                RectPrimitive::new(circle, Color::new(0.0, 0.0, 0.0, 0.0))
                    .rounded(5.0)
                    .bordered(1.5, color),
            );
        }
        for points in strokes {
            let points = points
                .iter()
                .map(|(x, y)| Point::new(origin.x + x, origin.y + y));
            if let Some(path) = line(points, 1.5, color) {
                list.push_path(path);
            }
        }
        list
    })
    .paint_key((kind as u64) << 8 | role as u64);
    Element::canvas(canvas).size(16.0, 16.0)
}

/// A line through all points.
pub fn line(
    points: impl IntoIterator<Item = Point>,
    width: f32,
    color: Color,
) -> Option<PathPrimitive> {
    let mut path = PathBuilder::new();
    for (i, point) in points.into_iter().enumerate() {
        if i == 0 {
            path.move_to(point)
        } else {
            path.line_to(point)
        };
    }
    Some(PathPrimitive::stroke(
        path.finish().ok()?,
        StrokeStyle::new(width).ok()?,
        color,
    ))
}

/// A text in a canvas, with its middle at `center`.
pub fn centered(
    canvas: &CanvasPaint<'_>,
    list: &mut DisplayList,
    text: &str,
    center: Point,
    style: TextStyle,
    color: Color,
) {
    let size = canvas.text_size(text, &style);
    let origin = Point::new(center.x - size.width / 2.0, center.y - size.height / 2.0);
    list.push_text(TextPrimitive::new(origin, text, color, style));
}

/// A round picture of a person: their initials on a tint.
pub fn avatar<Msg>(initials: &'static str, side: f32) -> Element<Msg> {
    let canvas = Canvas::new(move |canvas: &CanvasPaint<'_>| {
        let colors = &canvas.theme.colors;
        let mut list = DisplayList::new();
        list.push_rect(
            RectPrimitive::new(canvas.rect, colors.surface_variant)
                .rounded(side / 2.0)
                .bordered(1.0, colors.border),
        );
        let style = canvas
            .theme
            .typography
            .style_for(TextRole::Caption)
            .with_weight(FontWeight::SEMIBOLD);
        let Rect { origin, size } = canvas.rect;
        let center = Point::new(origin.x + size.width / 2.0, origin.y + size.height / 2.0);
        centered(
            canvas,
            &mut list,
            initials,
            center,
            style,
            colors.on_surface,
        );
        list
    })
    .paint_key(
        initials
            .bytes()
            .fold(side as u64, |hash, b| hash * 31 + u64::from(b)),
    );
    Element::canvas(canvas).size(side, side)
}

/// One entry of a navigation column: a drawing and a name, the whole row pressable.
pub fn nav_item<Msg: Clone>(
    kind: Glyph,
    text: &'static str,
    chosen: bool,
    on_press: Msg,
) -> Element<Msg> {
    let role = if chosen {
        ColorRole::Primary
    } else {
        ColorRole::TextSecondary
    };
    let name = if chosen { strong(text) } else { label(text) };
    row([glyph(kind, role), name])
        .with_key(text)
        .fill_width()
        .height(Length::Fixed(32.0))
        .padding_xy(12.0, 0.0)
        .gap(12.0)
        .align(Align::Center)
        .on_press(on_press)
        .selected(chosen)
}

/// A small filled mark with a text, for a count or a state.
pub fn chip<Msg>(text: impl Into<String>, color: ColorRole) -> Element<Msg> {
    column([label(text).caption().color(color)])
        .surface(SurfaceRole::SurfaceVariant)
        .radius(8.0)
        .padding_xy(8.0, 2.0)
}
