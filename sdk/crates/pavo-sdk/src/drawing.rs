//! Drawing in a [`Canvas`](crate::widgets::Canvas): rectangles, lines, paths, text and 3D scenes. Experimental.
//!
//! A canvas has a painter, a function from [`CanvasPaint`](crate::widgets::CanvasPaint) to a [`DisplayList`]. What is
//! pushed last is on top, and what is outside the canvas is cut off.
//!
//! ```
//! use pavo::drawing::{DisplayList, Point, Rect, RectPrimitive, TextPrimitive};
//! use pavo::prelude::*;
//! use pavo::widgets::{Canvas, CanvasPaint};
//!
//! fn paint(percent: u8, canvas: &CanvasPaint<'_>) -> DisplayList {
//!     let Rect { origin, size } = canvas.rect;
//!     let colors = &canvas.theme.colors;
//!     let level = Size::new(size.width * f32::from(percent) / 100.0, size.height);
//!     let style = canvas.theme.typography.style_for(TextRole::Caption);
//!
//!     let mut list = DisplayList::new();
//!     list.push_rect(RectPrimitive::new(canvas.rect, colors.surface).bordered(1.0, colors.outline));
//!     list.push_rect(RectPrimitive::new(Rect::new(origin, level), colors.selection));
//!     let place = Point::new(origin.x + 8.0, origin.y + 4.0);
//!     list.push_text(TextPrimitive::new(place, format!("{percent} %"), colors.on_surface, style));
//!     list
//! }
//!
//! fn meter(percent: u8) -> Element<()> {
//!     let canvas = Canvas::new(move |canvas| paint(percent, canvas)).paint_key(u64::from(percent));
//!     Element::canvas(canvas).height(Length::Fixed(24.0))
//! }
//! ```
//!
//! - **Coordinates belong to the window, not to the canvas.** Start from `canvas.rect.origin`. Only the positions in a
//!   [`CanvasEvent`](crate::widgets::CanvasEvent) start at the corner of the canvas.
//! - **Set `paint_key` to a number that changes with everything the painter takes from the state.** The painter does not
//!   run for each frame. It runs again when the key, the place or size of the canvas, the scale or fonts of the window,
//!   the theme, the focus of the canvas or the window, or the hover or press changes. A new closure, `request_redraw`
//!   and the passing of time do not count: without a new key the old picture stays. For several values, hash them into
//!   one number.
//! - A horizontal or vertical line is a thin rectangle. A slanted line, a curve or an icon is a path, see below.
//! - The place of a text is its upper left corner. To centre a text or to align it to the right, ask for its size with
//!   [`CanvasPaint::text_size`](crate::widgets::CanvasPaint::text_size).
//! - Take the colours from `canvas.theme.colors`, and they fit the light and the dark theme.
//! - A screen reader does not find what a canvas draws, only the name that
//!   [`Element::accessible_name`](crate::prelude::Element::accessible_name) gives it. Say what matters in a label as well.
//!
//! # Paths
//!
//! [`PathBuilder`] collects lines and curves, and [`PathPrimitive`] draws the result: `stroke` along it with a
//! [`StrokeStyle`], or `fill` inside it with a [`FillRule`].
//!
//! ```
//! use pavo::app::EngineError;
//! use pavo::drawing::{DisplayList, FillRule, PathBuilder, PathPrimitive, Point, StrokeStyle};
//! use pavo::theme::Color;
//! use pavo::widgets::CanvasPaint;
//!
//! /// A line through all points.
//! fn line(points: &[Point], color: Color) -> Result<PathPrimitive, EngineError> {
//!     let mut path = PathBuilder::new();
//!     for (i, point) in points.iter().enumerate() {
//!         if i == 0 { path.move_to(*point) } else { path.line_to(*point) };
//!     }
//!     Ok(PathPrimitive::stroke(path.finish()?, StrokeStyle::new(2.0)?, color))
//! }
//!
//! /// An icon: a triangle that points down.
//! fn arrow(Point { x, y }: Point, color: Color) -> Result<PathPrimitive, EngineError> {
//!     let path = PathBuilder::new()
//!         .move_to(Point::new(x, y))
//!         .line_to(Point::new(x + 12.0, y))
//!         .line_to(Point::new(x + 6.0, y + 8.0))
//!         .close()
//!         .finish()?;
//!     Ok(PathPrimitive::fill(path, FillRule::NonZero, color))
//! }
//!
//! fn paint(points: &[Point], canvas: &CanvasPaint<'_>) -> DisplayList {
//!     let color = canvas.theme.colors.primary;
//!     let mut list = DisplayList::new();
//!     // What cannot be built is left out. The rest is drawn.
//!     if let Ok(line) = line(points, color) {
//!         list.push_path(line);
//!     }
//!     if let Ok(arrow) = arrow(canvas.rect.origin, color) {
//!         list.push_path(arrow);
//!     }
//!     list
//! }
//! ```
//!
//! - **Building a path can fail, so leave out the path, not the picture.** `PathBuilder::finish` returns an error for a
//!   place that is not a finite number or is more than a million away from zero, a line before the first `move_to`, more
//!   than 100 000 parts, and a path without a line or with all points at one place, such as a chart with one value.
//!   `StrokeStyle::new` returns one for a width that is not above zero or not finite. A painter cannot report an error,
//!   and a panic in it, for example from `unwrap`, ends the application. Where the user should know, check the values in
//!   `view` and say it in a label.
//! - **A path that was built can still be missing.** The renderer leaves out one that it cannot draw, for example when it
//!   is too large at the scale of the window or over the resource budget of the engine. The rest is drawn, and nothing is
//!   reported.
//! - The edges of a path are jagged, because a window takes one sample for each pixel.
//!   [`Application::msaa`](crate::app::Application::msaa) with [`Msaa::Auto`](crate::app::Msaa::Auto) makes them smooth
//!   and costs memory of the GPU for the whole window.
//! - The canvas cuts off what is outside, and half of a line is on each side of its points. Leave room at the edges.
//! - Corners of a line are pointed. [`StrokeStyle::with_join`] with [`LineJoin::Round`] makes them round.
//!
//! # Gradients
//!
//! [`RectPrimitive::with_paint`] and [`PathPrimitive::with_paint`] fill a shape with a [`LinearGradient`] or a
//! [`RadialGradient`] instead of one colour.
//!
//! ```
//! use pavo::app::EngineError;
//! use pavo::drawing::{DisplayList, GradientStop, LinearGradient, Point, RectPrimitive, Spread};
//! use pavo::widgets::CanvasPaint;
//!
//! /// From one colour of the theme at the left edge to another at the right edge.
//! fn fade(canvas: &CanvasPaint<'_>) -> Result<LinearGradient, EngineError> {
//!     let (colors, start) = (&canvas.theme.colors, canvas.rect.origin);
//!     let end = Point::new(start.x + canvas.rect.size.width, start.y);
//!     let stops = vec![
//!         GradientStop::new(0.0, colors.primary),
//!         GradientStop::new(1.0, colors.surface),
//!     ];
//!     LinearGradient::new(start, end, stops, Spread::Clamp)
//! }
//!
//! fn paint(canvas: &CanvasPaint<'_>) -> DisplayList {
//!     let plain = RectPrimitive::new(canvas.rect, canvas.theme.colors.primary);
//!     let mut list = DisplayList::new();
//!     // A canvas without a width has no line for the colours to follow: it keeps the plain colour.
//!     list.push_rect(match fade(canvas) {
//!         Ok(fade) => plain.with_paint(fade),
//!         Err(_) => plain,
//!     });
//!     list
//! }
//! ```
//!
//! - The points of a gradient are places in the window, like those of the rectangle. For a path they are places in the
//!   coordinates of the path.
//! - **Building one can fail**: it takes 2 to 32 stops with offsets from 0 to 1 that do not go down, and a line with two
//!   different ends or a radius above 0.
//!
//! # 3D scenes
//!
//! A scene is a camera, a light and objects in a rectangle of the canvas. The shape of an object is a mesh: the
//! application creates it once with [`UiCx::create_mesh`](crate::app::UiCx::create_mesh), keeps the [`MeshHandle`] in its
//! state, and destroys it with [`UiCx::destroy_mesh`](crate::app::UiCx::destroy_mesh).
//!
//! ```
//! use std::hash::{DefaultHasher, Hash, Hasher};
//!
//! use pavo::drawing::{Camera3d, DisplayList, Light3d, MeshHandle, Object3d, Scene3dPrimitive};
//! use pavo::prelude::*;
//! use pavo::theme::Color;
//! use pavo::widgets::Canvas;
//!
//! /// The model, seen from a camera that goes around it.
//! fn model(mesh: MeshHandle, angle: f32) -> Element<()> {
//!     let mut key = DefaultHasher::new();
//!     (mesh, angle.to_bits()).hash(&mut key);
//!     let canvas = Canvas::new(move |canvas| {
//!         let mut list = DisplayList::new();
//!         let eye = [4.0 * angle.sin(), 1.0, 4.0 * angle.cos()];
//!         if let Ok(camera) = Camera3d::new(eye, [0.0; 3], [0.0, 1.0, 0.0], 0.8, 0.1, 100.0) {
//!             let object = Object3d::new(mesh, Color::rgb(0.9, 0.5, 0.2));
//!             let light = Light3d::new(eye, 0.8, 0.2);
//!             list.push_scene3d(Scene3dPrimitive::new(canvas.rect, camera, light, [object]));
//!         }
//!         list
//!     });
//!     Element::canvas(canvas.paint_key(key.finish())).fill()
//! }
//! ```
//!
//! - **The handles and the camera belong into `paint_key`**, like everything else that the painter uses.
//! - **A window that lost its GPU device has lost every mesh.** Create them again at
//!   [`PlatformEvent::GpuRestored`](crate::app::PlatformEvent::GpuRestored), together with the textures, and keep the new
//!   handles. An object with an old handle is left out, and the rest is drawn.
//! - No event says whether the GPU took a mesh. Ask [`UiCx::mesh_status`](crate::app::UiCx::mesh_status).
//! - A picture on an object is a texture: [`MeshData::with_uvs`] and [`Object3d::with_texture`].
//! - The edges are smooth with [`Msaa::Auto`](crate::app::Msaa::Auto) only, as for paths.
//!
//! The example `meter` is a whole application with rectangles and text, `chart` is one with paths, and `model` one with a
//! 3D scene.

// What a painter returns.
#[doc(inline)]
pub use pavo_ui::engine::display_list::DisplayList;

// What `DisplayList::push_rect` and `DisplayList::push_text` take. The colours and the text style in them come from the
// theme; `pavo::theme` has their names.
#[doc(inline)]
pub use pavo_ui::engine::display_list::RectPrimitive;
#[doc(inline)]
pub use pavo_ui::engine::display_list::TextPrimitive;
/// **Experimental.** A part of a text with a size, a colour or a font of its own, by its byte range: what
/// [`TextPrimitive::with_spans`] takes. For text in a view, which the user can select, take
/// [`TextRun`](crate::widgets::TextRun).
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::Span;

/// **Experimental.** How much larger a text or a path is drawn: the argument of [`TextPrimitive::with_zoom`] and
/// [`PathPrimitive::with_zoom`], for a map or a diagram that the user zooms.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::geometry::Zoom;

// What `DisplayList::push_path` takes, and the arguments of its two constructors. `PathBuilder::finish` makes the first one.
// The error is `pavo::app::EngineError`.
#[doc(inline)]
pub use pavo_ui::engine::display_list::PathPrimitive;
/// **Experimental.** The dashes of a line: the argument of [`StrokeStyle::with_dash`].
#[doc(inline)]
pub use pavo_ui::engine::graphics::path::Dash;
#[doc(inline)]
pub use pavo_ui::engine::graphics::path::FillRule;
/// **Experimental.** How the ends of a line look: the argument of [`StrokeStyle::with_cap`].
#[doc(inline)]
pub use pavo_ui::engine::graphics::path::LineCap;
/// **Experimental.** How two parts of a line meet: the argument of [`StrokeStyle::with_join`].
#[doc(inline)]
pub use pavo_ui::engine::graphics::path::LineJoin;
/// **Experimental.** A finished path: what [`PathBuilder::finish`] returns, and [`PathPrimitive::stroke`] and
/// [`PathPrimitive::fill`] take. An application that draws the same path in many frames keeps it in its state; `clone` does
/// not copy the lines. Not to be confused with `std::path::Path`, the path of a file.
#[doc(inline)]
pub use pavo_ui::engine::graphics::path::Path;
#[doc(inline)]
pub use pavo_ui::engine::graphics::path::PathBuilder;
#[doc(inline)]
pub use pavo_ui::engine::graphics::path::StrokeStyle;

// What `RectPrimitive::with_paint` and `PathPrimitive::with_paint` take besides a colour, and the arguments of the two
// constructors.
/// **Experimental.** One colour of a gradient and its place, from 0 to 1.
#[doc(inline)]
pub use pavo_ui::engine::graphics::gradient::GradientStop;
/// **Experimental.** Colours along a line: an argument of [`RectPrimitive::with_paint`].
#[doc(inline)]
pub use pavo_ui::engine::graphics::gradient::LinearGradient;
/// **Experimental.** Colours around a point: an argument of [`RectPrimitive::with_paint`].
#[doc(inline)]
pub use pavo_ui::engine::graphics::gradient::RadialGradient;
/// **Experimental.** What a gradient does before its start and after its end.
#[doc(inline)]
pub use pavo_ui::engine::graphics::gradient::Spread;

// What `DisplayList::push_scene3d` takes: a scene with a camera, a light and objects.
#[doc(inline)]
pub use pavo_ui::engine::graphics::Camera3d;
#[doc(inline)]
pub use pavo_ui::engine::graphics::Light3d;
#[doc(inline)]
pub use pavo_ui::engine::graphics::Object3d;
#[doc(inline)]
pub use pavo_ui::engine::graphics::ObjectTexture;
#[doc(inline)]
pub use pavo_ui::engine::graphics::Scene3dPrimitive;
#[doc(inline)]
pub use pavo_ui::engine::graphics::TextureWrap;

// What `UiCx::create_mesh` takes and returns, and what `UiCx::mesh_status` answers.
#[doc(inline)]
pub use pavo_ui::engine::graphics::MeshData;
#[doc(inline)]
pub use pavo_ui::engine::graphics::MeshFailure;
#[doc(inline)]
pub use pavo_ui::engine::graphics::MeshHandle;
#[doc(inline)]
pub use pavo_ui::engine::graphics::MeshStatus;

// Where they are: `CanvasPaint::rect`, and the arguments of all the above. `Size` is in `pavo::layout`.
#[doc(inline)]
pub use pavo_ui::engine::geometry::Point;
#[doc(inline)]
pub use pavo_ui::engine::geometry::Rect;
