//! Display list: plain data that describes what to draw, in logical units (dp).
//!
//! It does not depend on `wgpu`/`winit`. The renderer converts to physical pixels when it draws.
//!
//! # Supported primitives and limits
//! [`Primitive::Rect`] (rounded corners, border), [`Primitive::Text`], [`Primitive::Viewport`],
//! [`Primitive::Clip`] (a clip group, rectangular or rounded rectangular, can be nested), [`Primitive::Segment`] (a group
//! of commands with a key, reusable between frames; it draws exactly like its content placed there),
//! [`Primitive::Path`] (a filled or stroked path, solid colour or gradient; see [`PathPrimitive`]) and
//! [`Primitive::Image`] (a texture of the application; see [`ImagePrimitive`]). Two more are experimental:
//! [`Primitive::Quads`] (a retained group of quads) and [`Primitive::Scene3d`] (a 3D scene). Colour bitmap glyphs
//! (CBDT and sbix emoji), COLR (v0, v1) and SVG are drawn with an RGBA atlas. An SVG glyph that has something the engine
//! cannot draw (text, image, filter...) is left empty and counted in `Diagnostics::glyphs_unsupported`. A rectangle can be
//! filled with a linear/radial gradient ([`RectPrimitive::with_paint`]) and can carry one analytic outer shadow and one
//! analytic inner shadow ([`RectPrimitive::with_shadow`], [`RectPrimitive::with_inner_shadow`]). NOT yet supported:
//! gradients for text or borders, shadows for text or paths, clipping by a path, blur, opacity for a whole group, raw
//! wgpu drawing. A viewport nested in a viewport is skipped (only one level) and is counted
//! in `Diagnostics::viewports_skipped`. The drawing order is the order in which you add to the list. The nesting depth
//! (segments, clip groups and viewports together) is clamped at build time to [`MAX_SEGMENT_DEPTH`].
//!
//! # Where skipped things go
//! No primitive is skipped silently: glyphs/viewports/shapes that are skipped because of a limit are counted in
//! [`crate::Diagnostics`] (read it through `ResourceStats::diagnostics`, from `OffscreenRenderer::resource_stats` or
//! `Context::resource_stats`), and the offscreen renderer returns [`crate::Error`] when the budget is exceeded or glyphs
//! are lost. The window and headless paths have no error channel per frame, so they only count: the application reads the
//! counters through `Context::resource_stats` (a snapshot taken at the start of the event).

use std::sync::Arc;

use crate::error::Error;
use crate::geometry::{Color, Point, Rect, Zoom};
use crate::graphics::effect::BoxShadow;
use crate::graphics::gradient::Paint;
use crate::graphics::path::{FillRule, Path, PathStyle, StrokeStyle};
use crate::graphics::quads::QuadGroupPrimitive;
use crate::graphics::texture::{PixelRegion, TextureHandle};
use crate::text::{Span, TextLayoutError, TextStyle};

pub(crate) mod layer;
#[cfg(test)]
mod layer_tests;

use layer::LayerPrimitive;

/// The maximum nesting depth of [`ClipGroup`] (an initial proposal, not measured). A deeper group is rejected when it is
/// built.
pub const MAX_CLIP_DEPTH: usize = 16;

/// The maximum number of nested rounded clip groups ([`ClipShape::RoundedRect`]). [`ClipGroup::new`] rejects a deeper
/// group.
///
/// The count goes through [`SegmentPrimitive`] and rectangular clip groups, and starts again from zero in the content of
/// each viewport. A group with radius 0 also counts. This group still counts toward [`MAX_CLIP_DEPTH`]. The limit may GO
/// UP in a later release, so do not write code that relies on being rejected. When you get [`Error::InvalidClip`] because
/// of this limit, fall back to [`ClipShape::Rect`].
pub const MAX_ROUNDED_CLIP_DEPTH: usize = 4;

/// The maximum nesting depth of EVERY [`DisplayList`]. A "nested command" is a command whose content is another list:
/// [`SegmentPrimitive`], [`ClipGroup`] and [`ViewportPrimitive`]. The three kinds SHARE one depth count. A nested command
/// placed directly in the list has depth 1. A nested command in the content of a nested command of depth `d` has depth
/// `d + 1` (viewport content does NOT start again from 0). The depth of a list is the largest depth of the nested commands
/// in it ([`DisplayList::depth`]; 0 if there is no nested command).
///
/// # Build-time invariant
/// No list is deeper than the limit: [`DisplayList::push`] (every `push_*` goes through it; it is the ONLY way to add a
/// command to a list) CLAMPS the command that was just added. If that command makes the list deeper than the limit, every
/// nested command in it that lies deeper than the limit (counted from the list being built) is removed with its content.
/// There is no panic and no error. Each removed command (the outermost command over the limit, not the levels inside it)
/// is recorded in the list that directly contains it, and each time the renderer draws, it adds this number for the part
/// that is drawn to `Diagnostics::nested_too_deep`. A list is built from the bottom up, and a command that is deeper than
/// the limit counted from a child list is also deeper than the limit counted from every list that contains it, so the
/// result is exactly "remove every nested command that is deeper than the limit counted from the list being drawn". A
/// segment whose content is clamped gets a new content `Arc` when the old `Arc` is shared (other users of the same `Arc`
/// are not changed), so that branch loses its damage reuse. This happens only in a list that hits the limit.
///
/// Because of this invariant, every recursive walk over a list (`Clone`, `Debug`, the renderer, damage) has a recursion
/// depth of at most the limit plus one. Drop and comparison (`==`) are still not recursive.
///
/// Why 64: the renderer walks nested commands by recursion (one `add_list` frame per level, plus one damage comparison
/// frame when a branch changes), so the stack needed grows linearly with depth: about 2.8 KiB per level was measured in a
/// debug build and 0.7 KiB in a release build (Linux x86-64). Drawing without a limit overflows a 1 MiB stack (the size of
/// the Windows main thread) from about 357 levels in debug and 1,365 levels in release. 64 levels use about 180 KiB in
/// debug. A real widget tree is rarely deeper than a few tens of levels.
///
/// ```
/// use pavo_engine::display_list::{DisplayList, MAX_SEGMENT_DEPTH, SegmentKey, SegmentPrimitive};
///
/// let mut list = DisplayList::new();
/// for key in 0..1_000 {
///     let mut outer = DisplayList::new();
///     outer.push_segment(SegmentPrimitive::new(SegmentKey(key), list));
///     list = outer;
/// }
/// assert_eq!(list.depth(), MAX_SEGMENT_DEPTH);
/// ```
pub const MAX_SEGMENT_DEPTH: usize = 64;

/// The border of a rectangle. It lies inside the edge of `rect`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Border {
    /// Thickness (dp).
    pub width: f32,
    /// Border colour.
    pub color: Color,
}

/// A rectangle filled with a colour or a gradient, with optional rounded corners and border.
///
/// This struct (and `Border`, `TextPrimitive`, `ViewportPrimitive`) is `#[non_exhaustive]`: outside the crate you cannot
/// build it with the literal syntax `RectPrimitive { .. }`. Use the constructors (`new`, `rounded`, `bordered`,
/// `with_paint`), so that a new field does not break the drawing code of users.
///
/// # No longer `Copy`
/// Since the field `paint` exists, `RectPrimitive` is only `Clone` (not `Copy`): a place that copied implicitly (`*r` from
/// `&RectPrimitive`, using a variable again after passing it by value) must call `.clone()`. `clone` does not allocate:
/// the paint is behind an `Arc`, so copying the shape only increments a reference count.
///
/// # Gradient
/// The GPU renderer computes the gradient colour at each pixel (the centre of the physical pixel) with the same algorithm
/// as [`LinearGradient::sample`](crate::graphics::gradient::LinearGradient::sample) and
/// [`RadialGradient::sample`](crate::graphics::gradient::RadialGradient::sample): interpolation in premultiplied Linear
/// RGB, but with `f32`. The checked error is at most 3/255 per channel (composited over the background like the CPU
/// golden) at scale 1, 1.25, 1.5 and 2, with pixels in `[0, 4096)²` physical px of the target, `|t| <= 9` at that pixel,
/// and two different neighbouring offsets at least 0.05 apart (equal offsets are fine), in three groups of geometry. Let
/// `O` be the start point (linear) or the centre (radial), and `L` be `|end − start|` or the radius, all in dp:
/// - `O` in `[900, 1100]²`, `L` from 10 to 100 (linear, pixels up to 900 from `O` along the axis and 200 across the axis)
///   or from 5 to 300 (radial, pixels up to 800 from `O`) (CPU model of the shader, 2,000 random cases);
/// - `|O|` from 1e3 to 1e20 (linear up to 1e19, because `|end − start|²` must be finite in `f32`), any direction,
///   `|O| / L` from 0.2 to 9 (CPU model, 2,000 random cases), and fixed cases where the centre and radius are both as
///   large as `1e20` / `1e19` (CPU model, and on the GPU in a 160 × 48 dp region);
/// - 8 golden cells and more cases (32 stops, hard transitions, a gradient `1e-3` dp long…) on the GPU.
///
/// Exclusion: a pixel whose `t` (computed in `f64`) is within `1e-4 · (1 + |t|)` of a discontinuity (a hard transition,
/// the seam of `Repeat`) may take the colour of either side, and is not compared. Outside the groups above the error was
/// not checked: the error of `t` grows with `(|p| + |O|) / L` (a short gradient far from the coordinate origin) and the
/// colour error grows as stops get closer. With any finite coordinates the colour is always finite, not NaN: `Clamp` gives
/// the exact end colour at pixels where `t` is outside `[0, 1]` by more than that error (also for extremely large or small
/// geometry, except pixels closer than `2^−64` px to the `t = 0` line/point), and `Repeat`/`Reflect` give some colour of
/// the gradient (the correct phase is not promised when `|t|` is very large).
///
/// With a border, the transition band between border and fill (anti-aliasing) is mixed in **premultiplied** colour (the
/// border colour is multiplied by alpha, and mixed with the gradient colour by the coverage of the fill). A solid shape
/// mixes this band in straight alpha and multiplies afterwards, so the two give different results **only** in the
/// border/fill band and only when the alpha of the border and of the fill differ. Inside the fill, on the border and at
/// the outer edge, the formula is the same as for a solid shape.
///
/// ```compile_fail,E0639
/// use pavo_engine::display_list::RectPrimitive;
/// use pavo_engine::geometry::{Color, Point, Rect, Size};
///
/// let rect = Rect::new(Point::new(0.0, 0.0), Size::new(1.0, 1.0));
///
/// let _ = RectPrimitive { corner_radius: 4.0, ..RectPrimitive::new(rect, Color::BLACK) };
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct RectPrimitive {
    /// The area to draw (dp).
    pub rect: Rect,
    /// The fill colour when `paint` is `None`. With `paint`, this is the **fallback colour**: the renderer fills with `fill`
    /// (same shape, same border) if it cannot draw the gradient (the stop limit of the frame, the budget, a device that does
    /// not support it), and counts this in `Diagnostics::effects_skipped`. Set it to a colour that represents the gradient
    /// (for example the colour of the first stop).
    pub fill: Color,
    /// Corner radius (dp).
    pub corner_radius: f32,
    /// The border, if any.
    pub border: Option<Border>,
    /// The gradient that fills the shape (replaces `fill`), set with [`RectPrimitive::with_paint`]. `Arc`: `clone` of the
    /// shape does not allocate. The gradient coordinates (`start`/`end`, `center`/`radius`) are in the same coordinate system
    /// as `rect` (dp, absolute), not relative to the corner of the shape. `Some(Paint::Solid(c))` assigned directly to the
    /// field is drawn like `fill = c` (no error, not counted).
    pub paint: Option<Arc<Paint>>,
    /// The outer shadow (the semantics of CSS `box-shadow`), set with [`RectPrimitive::with_shadow`]. It is drawn right before
    /// the shape and is cut inside the area of the shape itself. `Arc`: `clone` of the shape does not allocate; comparison
    /// (`==`, damage) is by the **value** of the shadow. Parameters that were assigned directly are clamped again at draw time
    /// as in [`BoxShadow`].
    pub shadow: Option<Arc<BoxShadow>>,
    /// The inner shadow (the semantics of CSS `inset`), set with [`RectPrimitive::with_inner_shadow`]. It is drawn right after
    /// the shape, in the area inside the border (without a border: the whole shape). Like `shadow` for `Arc`, comparison and
    /// clamping.
    pub inner_shadow: Option<Arc<BoxShadow>>,
}

impl RectPrimitive {
    /// A solid rectangle, no rounded corners, no border.
    pub const fn new(rect: Rect, fill: Color) -> Self {
        Self {
            rect,
            fill,
            corner_radius: 0.0,
            border: None,
            paint: None,
            shadow: None,
            inner_shadow: None,
        }
    }

    /// Sets how the background is filled. `Paint::Solid(c)` is normalised to `fill = c`, `paint = None`; a gradient sets
    /// `paint` and keeps `fill` as the fallback colour.
    ///
    /// ```
    /// use pavo_engine::display_list::RectPrimitive;
    /// use pavo_engine::geometry::{Color, Point, Rect, Size};
    /// use pavo_engine::graphics::gradient::{GradientStop, LinearGradient, Spread};
    ///
    /// let rect = Rect::new(Point::new(10.0, 10.0), Size::new(100.0, 40.0));
    /// let red = Color::rgb(1.0, 0.0, 0.0);
    /// let blue = Color::rgb(0.0, 0.0, 1.0);
    /// // The gradient coordinates use the system of `rect`: from the left edge to the right edge of the shape.
    /// let gradient = LinearGradient::new(
    ///     Point::new(10.0, 0.0),
    ///     Point::new(110.0, 0.0),
    ///     vec![GradientStop::new(0.0, red), GradientStop::new(1.0, blue)],
    ///     Spread::Clamp,
    /// )
    /// .expect("gradient hợp lệ");
    /// let shape = RectPrimitive::new(rect, red).rounded(8.0).with_paint(gradient);
    /// assert!(shape.paint.is_some());
    /// assert_eq!(shape.fill, red); // fallback colour
    /// let solid = RectPrimitive::new(rect, red).with_paint(blue);
    /// assert_eq!((solid.fill, solid.paint), (blue, None));
    /// ```
    #[must_use]
    pub fn with_paint(mut self, paint: impl Into<Paint>) -> Self {
        match paint.into() {
            Paint::Solid(color) => {
                self.fill = color;
                self.paint = None;
            }
            gradient => self.paint = Some(gradient.into()),
        }
        self
    }

    /// Sets the outer shadow (the semantics of CSS `box-shadow`, see [`BoxShadow`]). Calling it again replaces the earlier
    /// shadow (one outer shadow per shape). For several shadows, add transparent shapes that carry only a shadow. Not `const`
    /// (the shadow is behind an `Arc`, allocated once here; `clone` of the shape afterwards does not allocate).
    ///
    /// ```
    /// use pavo_engine::display_list::RectPrimitive;
    /// use pavo_engine::geometry::{Color, Point, Rect, Size};
    /// use pavo_engine::graphics::effect::BoxShadow;
    ///
    /// let card = Rect::new(Point::new(24.0, 24.0), Size::new(300.0, 200.0));
    /// let shape = RectPrimitive::new(card, Color::WHITE)
    ///     .rounded(12.0)
    ///     .with_shadow(BoxShadow::css(0.0, 8.0, 24.0, 0.0, Color::new(0.0, 0.0, 0.0, 0.3)))
    ///     .with_inner_shadow(BoxShadow::new(Point::new(0.0, 1.0), 0.5, Color::new(1.0, 1.0, 1.0, 0.25)));
    /// assert_eq!(shape.shadow.as_deref().map(|s| s.sigma), Some(12.0));
    /// assert!(shape.inner_shadow.is_some());
    /// ```
    #[must_use]
    pub fn with_shadow(mut self, shadow: BoxShadow) -> Self {
        self.shadow = Some(Arc::new(shadow.effective()));
        self
    }

    /// Sets the inner shadow (the semantics of CSS `inset`, see [`BoxShadow`]). Calling it again replaces the earlier shadow
    /// (one inner shadow per shape). Not `const`, like [`RectPrimitive::with_shadow`].
    #[must_use]
    pub fn with_inner_shadow(mut self, shadow: BoxShadow) -> Self {
        self.inner_shadow = Some(Arc::new(shadow.effective()));
        self
    }

    /// Sets the corner radius (dp).
    #[must_use]
    pub const fn rounded(mut self, corner_radius: f32) -> Self {
        self.corner_radius = corner_radius;
        self
    }

    /// Sets the border.
    #[must_use]
    pub const fn bordered(mut self, width: f32, color: Color) -> Self {
        self.border = Some(Border { width, color });
        self
    }

    /// Nửa cạnh ngắn của hình; giới hạn trên cho bán kính và độ dày viền.
    fn half_short_side(&self) -> f32 {
        (self.rect.size.width.min(self.rect.size.height) / 2.0).max(0.0)
    }

    /// The corner radius after it is limited to `[0, min(w, h) / 2]` (NaN becomes 0).
    pub fn effective_corner_radius(&self) -> f32 {
        self.corner_radius.max(0.0).min(self.half_short_side())
    }

    /// The border thickness after it is limited to `[0, min(w, h) / 2]`; 0 if there is no border.
    pub fn effective_border_width(&self) -> f32 {
        self.border
            .map_or(0.0, |b| b.width.max(0.0).min(self.half_short_side()))
    }
}

/// A 2D path (dp), filled or stroked, with a colour and an optional offset.
///
/// The renderer tessellates the path in physical pixels and keeps the mesh in a cache by key ([`Path`], style, scale), so
/// drawing the same `Path` again (same `Arc`, also a `clone`) in a later frame does not rebuild the mesh. `offset` moves
/// the mesh after tessellation: scrolling a shape only changes `offset` and does not rebuild the `Path`. With `Msaa::Off`
/// path edges are jagged (1 sample per pixel). With `Msaa::X4` paths are drawn with 4 samples like every shape; with
/// `Msaa::Auto` only a pass (the main layer or a viewport) that has paths uses 4 samples, every other pass uses 1 sample.
/// With 4 samples, the adapter decides where the four samples are in the pixel (the engine does not set or check this at
/// run time).
///
/// # Gradient
/// `paint` (set with [`PathPrimitive::with_paint`]) fills both fills and strokes. The gradient coordinates use the system
/// of `path` (before `offset`) and move with `offset`, so scrolling with `offset` does not make the gradient drift. The
/// colour is computed once per pixel at the pixel centre for each triangle of the mesh. A gradient with alpha on a stroke
/// that crosses itself, or at a join, is blended twice where it overlaps (darker), like a solid colour with alpha. When
/// the gradient cannot be drawn but the path can, the path is filled with `color` (the fallback colour) and
/// `Diagnostics::effects_skipped` goes up by one: the device has storage buffers but its binding limit is smaller than the
/// largest gradient, the total stops of the frame exceed the limit, the paint buffer of the layer has room for the 32 B
/// colour record of the path but not for the whole gradient, or the budget is enough only for the mesh and the record.
/// The last three cases (stop limit, room in the paint buffer, budget) make the frame count as having a skipped primitive
/// (the next frame redraws everything); falling back because of the device does not. A device without storage buffers in
/// the fragment shader, or a layer paint buffer without 32 B left for the record, has no fallback colour: the path is
/// dropped and counted in `Diagnostics::paths_dropped`. The accuracy domain is like that of gradients of
/// [`RectPrimitive`].
///
/// A path that cannot be drawn is not dropped silently: coordinate overflow after scaling, an invalid [`StrokeStyle`]
/// field that was assigned directly (for example NaN) or not enough room are all counted in `Diagnostics::paths_dropped`.
/// When the tessellation work of the frame runs out (window and headless only), the path is deferred, counted in
/// `Diagnostics::paths_deferred`, and the renderer asks for the next frame by itself. The number of consecutive frames it
/// asks for is always bounded (no endless loop): each chain of self-requests asks for at most the number of paths deferred
/// in the first frame of the chain. A list that changes in a self-requested frame (same scale, same target size) starts a
/// new chain, at most 4 times in a row. Exception: from the 5th change in the same run of self-requests, a new list does
/// not start a chain, so the renderer may stop asking already in its first frame even though paths are still deferred; the
/// remaining deferred paths wait for a frame that the application asks for (that frame starts self-requesting again). A
/// path is sure to have a result after at most `N` frames (`N` = the number of paths without a mesh in the cache in the
/// first frame) only when the list, scale and target size do not change, the window is not hidden and no path lacks budget.
/// Outside these conditions the renderer may stop asking while paths are still deferred, and those paths wait for a frame
/// that the application or an event asks for.
///
/// The mesh cache has an internal limit of 8 MiB (CPU) for the unpinned part; the set of meshes of the frame being drawn
/// may exceed the limit.
///
/// The struct is `#[non_exhaustive]`: outside the crate, build it with [`PathPrimitive::fill`]/[`PathPrimitive::stroke`].
///
/// ```
/// use pavo_engine::display_list::{DisplayList, PathPrimitive};
/// use pavo_engine::geometry::{Color, Point};
/// use pavo_engine::graphics::path::{FillRule, PathBuilder, StrokeStyle};
///
/// let mut builder = PathBuilder::new();
/// builder
///     .move_to(Point::new(0.0, 0.0))
///     .line_to(Point::new(40.0, 0.0))
///     .line_to(Point::new(20.0, 30.0))
///     .close();
/// let triangle = builder.finish().expect("path hợp lệ");
/// let red = Color::rgb(1.0, 0.0, 0.0);
///
/// let mut list = DisplayList::new();
/// // Fill, moved to (10, 10): the mesh in the cache is still the mesh at the origin.
/// list.push_path(
///     PathPrimitive::fill(triangle.clone(), FillRule::NonZero, red)
///         .with_offset(Point::new(10.0, 10.0)),
/// );
/// // A 2 dp stroke of the same path.
/// let stroke = StrokeStyle::new(2.0).expect("độ rộng hợp lệ");
/// list.push_path(PathPrimitive::stroke(triangle.clone(), stroke, Color::BLACK));
/// assert_eq!(list.len(), 2);
///
/// // `Paint::Solid` becomes a colour, not a paint.
/// let blue = Color::rgb(0.0, 0.0, 1.0);
/// let solid = PathPrimitive::fill(triangle, FillRule::EvenOdd, red).with_paint(blue);
/// assert_eq!((solid.color, solid.paint), (blue, None));
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct PathPrimitive {
    /// The shape (dp). It holds an `Arc`: `clone` does not allocate and keeps the identity (the cache key).
    pub path: Path,
    /// Fill by a rule, or stroke with a style.
    pub style: PathStyle,
    /// The fill or stroke colour. With `paint`, this is the **fallback colour**, like `RectPrimitive::fill`.
    pub color: Color,
    /// The gradient (replaces `color`), set with [`PathPrimitive::with_paint`]; its coordinates use the system of `path`
    /// (before `offset`) and move with `offset`. If it cannot be drawn, the renderer fills with `color` and counts this in
    /// `Diagnostics::effects_skipped` (section "Gradient" above).
    pub paint: Option<Arc<Paint>>,
    /// Offset (dp), applied after tessellation.
    pub offset: Point,
    /// Zoom around the origin of the path, applied after tessellation; see [`PathPrimitive::with_zoom`].
    pub zoom: Zoom,
}

impl PathPrimitive {
    /// Fills `path` by the rule `rule` with the colour `color`, without offset.
    pub fn fill(path: Path, rule: FillRule, color: Color) -> Self {
        Self::new(path, PathStyle::Fill(rule), color)
    }

    /// Strokes `path` with the style `style` and the colour `color`, without offset.
    pub fn stroke(path: Path, style: StrokeStyle, color: Color) -> Self {
        Self::new(path, PathStyle::Stroke(style), color)
    }

    fn new(path: Path, style: PathStyle, color: Color) -> Self {
        Self {
            path,
            style,
            color,
            paint: None,
            offset: Point::new(0.0, 0.0),
            zoom: Zoom::ONE,
        }
    }

    /// Sets how to fill. `Paint::Solid(c)` is normalised to `color = c`, `paint = None`; a gradient sets `paint` and keeps
    /// `color` as the fallback colour (section "Gradient" of [`PathPrimitive`]).
    #[must_use]
    pub fn with_paint(mut self, paint: impl Into<Paint>) -> Self {
        match paint.into() {
            Paint::Solid(color) => {
                self.color = color;
                self.paint = None;
            }
            gradient => self.paint = Some(gradient.into()),
        }
        self
    }

    /// Sets the offset (dp), applied after tessellation; changing it does not rebuild the mesh.
    #[must_use]
    pub const fn with_offset(mut self, offset: Point) -> Self {
        self.offset = offset;
        self
    }

    /// Zooms the path around its origin (0, 0): shape, stroke width, dashes and gradient. `offset` is not
    /// zoomed, so a point `p` is drawn at `p × factor + offset`.
    ///
    /// Changing only [`Zoom::factor`] keeps the triangles. A new [`Zoom::detail`] needs new ones; while they
    /// wait for the work limit of the frame ([`Diagnostics::paths_deferred`](crate::Diagnostics::paths_deferred)),
    /// the most recent triangles of the same path and style are drawn stretched, so the path stays visible.
    ///
    /// A zoom that is not usable, or that moves the path out of the coordinate range, drops the path and is
    /// counted in [`Diagnostics::paths_dropped`](crate::Diagnostics::paths_dropped).
    #[must_use]
    pub const fn with_zoom(mut self, zoom: Zoom) -> Self {
        self.zoom = zoom;
        self
    }
}

/// A piece of text.
///
/// # Glyph limits (read carefully if you draw a lot of different text)
/// The renderer keeps a glyph cache of at most **4096 entries** (key = glyph x font size x subpixel position) and a
/// 2048x2048 atlas. When the cache or the atlas is full in the MIDDLE of a frame, the remaining glyphs/text pieces of that
/// frame are NOT drawn (a text piece after the cache is full is skipped as a whole); the next frame clears the cache and
/// draws again. Only text with a zoom level ([`TextPrimitive::with_zoom`]) is not skipped as a whole: a glyph without a
/// sharp image is drawn with an image of another size, stretched, if there is one. Skipping does not panic. It is counted
/// in [`crate::Diagnostics`] (`glyphs_dropped`, `texts_skipped`, `glyphs_unsupported` for glyphs that cannot be drawn,
/// for example SVG with filters or larger than the atlas): the application MUST read it itself through
/// `ResourceStats::diagnostics`, from `OffscreenRenderer::resource_stats` (offscreen also returns `Error`) or
/// `Context::resource_stats` (window and headless, a snapshot taken at the start of the event). An invalid font size (NaN,
/// infinity, <= 0) draws nothing; a size larger than [`crate::text::MAX_FONT_DP`] is clamped.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct TextPrimitive {
    /// The upper left corner of the text box (dp).
    pub origin: Point,
    /// The content (Unicode; NFC or NFD both work).
    pub text: String,
    /// Text colour.
    pub color: Color,
    /// Text style.
    pub style: TextStyle,
    /// Size, colour, weight, italic style and font family per range (see [`Span`]); empty means one style for the whole piece.
    /// Set it with [`TextPrimitive::with_spans`] so that wrong data is rejected at once; a wrong span that was assigned
    /// directly is skipped when drawing.
    pub spans: Vec<Span>,
    /// Zoom around `origin`, applied after layout; see [`TextPrimitive::with_zoom`].
    pub zoom: Zoom,
}

impl TextPrimitive {
    /// A piece of text at `origin`.
    pub fn new(origin: Point, text: impl Into<String>, color: Color, style: TextStyle) -> Self {
        Self {
            origin,
            text: text.into(),
            color,
            style,
            spans: Vec::new(),
            zoom: Zoom::ONE,
        }
    }

    /// Zooms the text around `origin`. The text is laid out at its own size, so line breaks stay the same,
    /// every distance is exactly [`Zoom::factor`] times larger, and [`crate::text::MAX_FONT_DP`] does not limit
    /// the zoomed size. Sizes and caret positions from [`crate::text::TextSystem`] are those without zoom.
    ///
    /// Changing only the factor makes no new glyph images. Images are made up to 512 physical pixels per em, or
    /// the size without zoom if that is larger; beyond that they are stretched. Glyphs that do not fit in the
    /// glyph atlas together get smaller images, stretched, so they look softer. A zoom that is not usable draws
    /// nothing.
    #[must_use]
    pub const fn with_zoom(mut self, zoom: Zoom) -> Self {
        self.zoom = zoom;
        self
    }

    /// Sets the spans (properties per byte range). It returns an error if a span goes past the string, is not on a character
    /// boundary, is empty, overlaps another or has an invalid size.
    pub fn with_spans(mut self, spans: Vec<Span>) -> Result<Self, TextLayoutError> {
        crate::text::validate_spans(&self.text, &spans)?;
        self.spans = spans;
        Ok(self)
    }
}

/// An embedded viewport: a display list that is drawn into its own texture and then composited into the UI at `rect`.
///
/// Limits: a viewport nested in a viewport is skipped (each skip adds one to `Diagnostics::viewports_skipped`); it is cut
/// only by `rect` (no rounded corners); the content is redrawn every frame; the UI layer forwards mouse/keyboard events to
/// the content. A viewport is one nesting level: the depth in its content adds to the depth outside (see
/// [`MAX_SEGMENT_DEPTH`]); `content` can be edited directly before it is added to a list, and the part that is deeper than
/// the limit is clamped by [`DisplayList::push`].
///
/// An empty viewport (not finite, size 0) or one with a physical side larger than the texture limit of the GPU is SKIPPED
/// on purpose, and the rest of the frame is drawn as usual. Reason: the window path has no channel that returns an error
/// per frame, and one broken viewport should not lose the whole UI. To catch this error, check the size on the caller
/// side.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ViewportPrimitive {
    /// The area in the UI (dp).
    pub rect: Rect,
    /// The background colour of the viewport (cleared before the content is drawn).
    pub background: Color,
    /// The content, in local dp coordinates: the origin is the upper left corner of the viewport, the size is `rect.size`.
    pub content: Box<DisplayList>,
}

impl ViewportPrimitive {
    /// A viewport at `rect` with the content `content`.
    pub fn new(rect: Rect, background: Color, content: DisplayList) -> Self {
        Self {
            rect,
            background,
            content: Box::new(content),
        }
    }
}

/// The shape of a clip area. `#[non_exhaustive]`: a path shape will be added.
///
/// Not `Copy`, only `Clone`: a path shape will hold shared data (`Arc`). To keep using it, `clone` it before you move it:
///
/// ```
/// use pavo_engine::display_list::ClipShape;
/// use pavo_engine::geometry::{Point, Rect, Size};
///
/// let shape = ClipShape::Rect(Rect::new(Point::new(0.0, 0.0), Size::new(8.0, 8.0)));
/// let moved = shape.clone();
/// assert_eq!(shape, moved);
/// ```
///
/// Using it after it was moved is a compile error:
///
/// ```compile_fail,E0382
/// use pavo_engine::display_list::ClipShape;
/// use pavo_engine::geometry::{Point, Rect, Size};
///
/// let shape = ClipShape::Rect(Rect::new(Point::new(0.0, 0.0), Size::new(8.0, 8.0)));
/// let moved = shape;
/// assert_eq!(shape, moved);
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ClipShape {
    /// A rectangle (dp). The edge is hard, on physical pixels (scissor), without anti-aliasing.
    Rect(Rect),
    /// A rounded rectangle (dp), with anti-aliased edges and corners. Build it with [`ClipShape::rounded_rect`];
    /// `#[non_exhaustive]`: a radius per corner may be added, so a pattern must have `..`.
    #[non_exhaustive]
    RoundedRect {
        /// The rectangle.
        rect: Rect,
        /// The radius of all four corners, already clamped to `[0, min(width, height) / 2]`.
        radius: f32,
    },
}

impl ClipShape {
    /// The rectangle `rect` with all four corners rounded to radius `radius` (dp), with anti-aliased edges and corners.
    ///
    /// A negative or `NaN` radius becomes 0, and a radius larger than half of the short side becomes half of the short side.
    /// The function returns no error and does not panic for any input: a `rect` that is not finite, or has width or height
    /// `<= 0`, is kept as it is and is rejected by [`ClipGroup::new`] (an area that shrinks to 0 drops the whole group).
    ///
    /// # Difference from [`ClipShape::Rect`]
    /// The edge is NOT rounded to the pixel grid: the coverage of each pixel at the edge is computed like the edge of
    /// [`RectPrimitive::rounded`], so a card and a clip with the same `rect` and the same radius have the same edge. Radius 0
    /// with a whole-number origin and size in physical pixels gives exactly the image of `ClipShape::Rect`; off the grid, the
    /// edge is smooth.
    ///
    /// # About one pixel of colour showing at the edge
    /// The coverage is multiplied into EACH draw command. At an edge pixel that is only partly covered, two opaque shapes on
    /// top of each other in the same group let part of the colour of the lower shape show. This is easy to see when the two
    /// colours contrast strongly (a white row on a red card has a one pixel wide pale pink border at the corner). Inside and
    /// outside the edge everything is correct. To reduce it: put the sides on the physical pixel grid (it then remains only at
    /// the corners), and use [`ClipShape::Rect`] when you do not need rounded corners.
    ///
    /// # Limits
    /// At most [`MAX_ROUNDED_CLIP_DEPTH`] groups can be nested. A shape whose coordinates, size or right/bottom side exceed
    /// 32768 physical pixels is cut only by its bounding box, with square corners.
    ///
    /// ```
    /// use pavo_engine::display_list::{ClipGroup, ClipShape, DisplayList};
    /// use pavo_engine::geometry::{Point, Rect, Size};
    ///
    /// # fn main() -> Result<(), pavo_engine::Error> {
    /// let card = Rect::new(Point::new(8.0, 8.0), Size::new(120.0, 80.0));
    /// let mut list = DisplayList::new();
    /// list.push_clip(ClipGroup::new(ClipShape::rounded_rect(card, 12.0), DisplayList::new())?);
    ///
    /// // A radius that is too large becomes half of the short side.
    /// match ClipShape::rounded_rect(card, 1_000.0) {
    ///     ClipShape::RoundedRect { radius, .. } => assert_eq!(radius, 40.0),
    ///     _ => unreachable!(),
    /// }
    /// # Ok(())
    /// # }
    /// ```
    pub fn rounded_rect(rect: Rect, radius: f32) -> Self {
        let half = rect.size.width.min(rect.size.height) / 2.0;
        // Không dùng `clamp`: nó panic khi cận trên âm hoặc NaN. `max` và `min` bỏ qua NaN.
        let radius = radius.max(0.0).min(half.max(0.0));
        Self::RoundedRect { rect, radius }
    }
}

/// Độ sâu lồng clip lớn nhất của một list: mọi nhóm, và riêng nhóm bo góc.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ClipDepths {
    all: usize,
    rounded: usize,
}

/// A clip group: every command in `content` shows only inside `shape`; commands outside the group are not affected.
///
/// Nested clips **intersect** with the parent clip. It applies to shapes, shadows, text, paths, images and viewports (it
/// cuts the composited part). The `content` of a viewport has its own coordinates: an outer clip cuts the composited
/// image, an inner clip has an effect only inside that viewport (the depth is counted separately for each viewport).
///
/// # Edges
/// [`ClipShape::Rect`]: the rectangle is converted to physical pixels by the same rule as for a viewport (round the
/// origin, `ceil` the size) and then drawn with a scissor, so the clip edge always matches pixels and is not smooth.
/// [`ClipShape::RoundedRect`]: the edges and corners are anti-aliased, without rounding; at the edge, about one pixel of
/// the colour of a covered shape can show (see [`ClipShape::rounded_rect`]). Nested rounded clips take the SMALLEST
/// coverage, so two clips that share a side do not make the edge thinner.
///
/// Build it with [`ClipGroup::new`]: wrong data is rejected at once, so a `DisplayList` does not contain a wrong group.
#[derive(Debug, Clone, PartialEq)]
pub struct ClipGroup {
    shape: ClipShape,
    content: Box<DisplayList>,
    /// Độ sâu lồng của chính nhóm này (nhóm không lồng = 1), đã kiểm `<= MAX_CLIP_DEPTH`.
    depth: usize,
    /// Số nhóm bo góc lồng nhau, tính cả nhóm này nếu nó bo góc; đã kiểm `<= MAX_ROUNDED_CLIP_DEPTH`.
    rounded_depth: usize,
}

impl ClipGroup {
    /// A clip group `shape` around `content`.
    ///
    /// Error ([`Error::InvalidClip`]): the shape is not finite, the width or height is `<= 0`, the nesting depth exceeds
    /// [`MAX_CLIP_DEPTH`], or the number of nested rounded groups exceeds [`MAX_ROUNDED_CLIP_DEPTH`].
    pub fn new(shape: ClipShape, content: DisplayList) -> Result<Self, Error> {
        let (ClipShape::Rect(rect) | ClipShape::RoundedRect { rect, .. }) = shape;
        let finite = [
            rect.origin.x,
            rect.origin.y,
            rect.size.width,
            rect.size.height,
        ]
        .iter()
        .all(|v| v.is_finite());
        if !finite || rect.size.width <= 0.0 || rect.size.height <= 0.0 {
            return Err(Error::InvalidClip(format!(
                "clip rect {rect:?} must be finite with positive width and height"
            )));
        }
        let group = Self::with_depths(shape, content);
        let (depth, rounded_depth) = (group.depth, group.rounded_depth);
        if depth > MAX_CLIP_DEPTH {
            return Err(Error::InvalidClip(format!(
                "clip depth {depth} exceeds the limit of {MAX_CLIP_DEPTH}"
            )));
        }
        if rounded_depth > MAX_ROUNDED_CLIP_DEPTH {
            return Err(Error::InvalidClip(format!(
                "rounded clip depth {rounded_depth} exceeds the limit of {MAX_ROUNDED_CLIP_DEPTH}"
            )));
        }
        Ok(group)
    }

    /// Nhóm chưa kiểm gì, hai độ sâu tính từ `content`.
    fn with_depths(shape: ClipShape, content: DisplayList) -> Self {
        let mut group = Self {
            shape,
            content: Box::new(content),
            depth: 0,
            rounded_depth: 0,
        };
        group.count_depths();
        group
    }

    /// Tính lại hai độ sâu lưu sẵn từ nội dung.
    fn count_depths(&mut self) {
        let inner = self.content.clip_depths();
        self.depth = 1 + inner.all;
        self.rounded_depth =
            inner.rounded + usize::from(matches!(self.shape, ClipShape::RoundedRect { .. }));
    }

    /// The clip shape.
    pub fn shape(&self) -> &ClipShape {
        &self.shape
    }

    /// The clipped content.
    pub fn content(&self) -> &DisplayList {
        &self.content
    }
}

/// The key of a [`SegmentPrimitive`]: an identifier given by the UI layer, stable between frames (ADR 0017, decision 4: a
/// 64-bit hash of the `WidgetId` plus the role). The engine only compares it for equality, to match a segment of this
/// frame with the segment of the same key in the previous frame before it computes damage.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SegmentKey(pub u64);

/// A segment: a group of commands with a key, whose content is behind an `Arc` so that it can be reused as it is between
/// frames without copying (ADR 0017, decision 7).
///
/// # Drawing semantics
/// A segment draws EXACTLY like the commands of `content` placed there: same coordinates, same order, under the clip of
/// the clip groups around it. A segment does not create a clip, does not create a layer and does not change coordinates. A
/// segment can be nested in a segment, can be in a [`ClipGroup`] and in viewport content, and can contain a `ClipGroup`.
/// To walk a list as if there were no segments: [`DisplayList::iter_flat`].
///
/// # Damage (ADR 0017, decision 8)
/// The engine compares a segment with the segment of the same key in the previous frame: with the same `Arc` pointer (or
/// equal content), the same clip area, the same position relative to the commands of the level that are not in a segment,
/// and no change of order relative to the sibling segments, the whole branch has no damage. A key only needs to be unique
/// within one level: the child segments of the same segment (or of the list root), including segments that are inside a
/// clip group of that level. But if a key is duplicated within a level, EVERY frame that draws that list is a full frame,
/// even when the sequence of keys does not change from the previous frame and even when the duplicate key is in an
/// unchanged branch (the number of duplicate keys is in `FrameStats::duplicate_segment_keys`). The engine reports damage
/// through `FrameStats` (`full_redraw`, `damage_rects` after region merging, `damage_px`, `damage_px_merged`). Every frame
/// is still drawn completely, except by an `OffscreenRenderer` with `OffscreenConfig::with_retained_target` on: it may
/// redraw only the damaged area.
///
/// # Comparison
/// Two segments are equal when they have the same key and the same `Arc` pointer or equal content (`==`). With the same
/// pointer they are equal without comparing content, also when the content has `NaN` (unlike a content comparison).
///
/// # Nesting depth
/// A segment is one nesting level (counted together with clip groups and viewports). A list is never deeper than
/// [`MAX_SEGMENT_DEPTH`]: the deeper part is clamped when it is added to the list ([`DisplayList::push`]) and is counted
/// in `Diagnostics::nested_too_deep` at each draw. Copying a segment copies only the `Arc`, not the content.
///
/// ```
/// use std::sync::Arc;
///
/// use pavo_engine::display_list::{DisplayList, RectPrimitive, SegmentKey, SegmentPrimitive};
/// use pavo_engine::geometry::{Color, Point, Rect, Size};
///
/// let mut row = DisplayList::new();
/// row.push_rect(RectPrimitive::new(
///     Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 16.0)),
///     Color::rgb(0.2, 0.5, 0.9),
/// ));
/// let row = Arc::new(row);
/// let mut list = DisplayList::new();
/// list.push_segment(SegmentPrimitive::new(SegmentKey(7), Arc::clone(&row)));
/// assert_eq!(list.iter_flat().count(), 1);
/// assert!(Arc::ptr_eq(
///     match list.iter().next() {
///         Some(pavo_engine::display_list::Primitive::Segment(s)) => s.content(),
///         _ => unreachable!(),
///     },
///     &row
/// ));
/// ```
#[derive(Debug, Clone)]
pub struct SegmentPrimitive {
    key: SegmentKey,
    content: Arc<DisplayList>,
    /// Độ sâu lồng clip lớn nhất của `content` (đi xuyên segment lồng), tính một lần lúc dựng; `content`
    /// không đổi được sau đó (chỉ lộ qua `&Arc`).
    clip_depths: ClipDepths,
}

impl SegmentPrimitive {
    /// A segment with key `key` and content `content` (a `DisplayList`, or an `Arc<DisplayList>` that is reused from the
    /// previous frame).
    pub fn new(key: SegmentKey, content: impl Into<Arc<DisplayList>>) -> Self {
        let content = content.into();
        let clip_depths = content.clip_depths();
        Self {
            key,
            content,
            clip_depths,
        }
    }

    /// The key.
    pub fn key(&self) -> SegmentKey {
        self.key
    }

    /// The content.
    pub fn content(&self) -> &Arc<DisplayList> {
        &self.content
    }
}

impl PartialEq for SegmentPrimitive {
    fn eq(&self, other: &Self) -> bool {
        self.key == other.key
            && (Arc::ptr_eq(&self.content, &other.content) || self.content == other.content)
    }
}

/// How a texture is sampled when an image is drawn ([`ImagePrimitive::with_sampling`]).
///
/// ```
/// use pavo_engine::display_list::ImageSampling;
///
/// assert_eq!(ImageSampling::default(), ImageSampling::Linear);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum ImageSampling {
    /// Bilinear interpolation between the four nearest texels.
    #[default]
    Linear,
    /// Takes exactly one texel, without interpolation. A pixel centre that falls exactly on the border of two texels takes the
    /// texel to the right, below.
    Nearest,
}

/// An image: draws a texture of the application (or a region of it) into `rect` (dp), scaled to fit.
///
/// The target follows the pixel grid like [`ViewportPrimitive`]: the origin is rounded, the size is rounded up; image
/// edges are not anti-aliased. The texture must have been created by the renderer that draws it. `Linear` sampling does
/// not take colour from outside the source region, so sprites that are next to each other in an atlas do not bleed into
/// each other.
///
/// A visible image that cannot be drawn is skipped, does not break the frame, and is counted in
/// `Diagnostics::images_skipped`: the texture was destroyed, belongs to another renderer or is in the `Failed` state; the
/// source region has no texel left after it is clamped to the texture; or `ResourceBudget` is not enough (this also counts
/// `over_budget`, and the offscreen renderer returns an error). An image that is not visible (an empty target or
/// coordinates that are not finite, opacity 0, outside the clip or outside the target) is not drawn and not counted.
///
/// The struct is `#[non_exhaustive]`: outside the crate, build it with [`ImagePrimitive::new`] and the `with_*` functions.
///
/// ```no_run
/// use pavo_engine::display_list::{ImagePrimitive, ImageSampling};
/// use pavo_engine::geometry::{Point, Rect, Size};
/// use pavo_engine::graphics::texture::{PixelRegion, TextureHandle};
///
/// fn sprite(atlas: TextureHandle) -> ImagePrimitive {
///     ImagePrimitive::new(atlas, Rect::new(Point::new(10.0, 10.0), Size::new(32.0, 32.0)))
///         .with_source(PixelRegion { x: 16, y: 0, width: 16, height: 16 })
///         .with_sampling(ImageSampling::Nearest)
///         .with_opacity(0.5)
/// }
/// # let _ = sprite;
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ImagePrimitive {
    /// The texture to draw.
    pub texture: TextureHandle,
    /// The target (dp).
    pub rect: Rect,
    /// The source region, clamped to the texture when drawing; `None`: the whole texture.
    pub source: Option<PixelRegion>,
    /// How to sample.
    pub sampling: ImageSampling,
    /// Opacity, multiplied into the colour and alpha of the image. A value outside `[0, 1]` that was assigned directly is
    /// clamped by the renderer; NaN becomes 0.
    pub opacity: f32,
}

impl ImagePrimitive {
    /// The whole `texture` drawn into `rect` (dp), `Linear` sampling, opacity 1.
    pub const fn new(texture: TextureHandle, rect: Rect) -> Self {
        Self {
            texture,
            rect,
            source: None,
            sampling: ImageSampling::Linear,
            opacity: 1.0,
        }
    }

    /// Draws only the region `source` of the texture.
    pub const fn with_source(mut self, source: PixelRegion) -> Self {
        self.source = Some(source);
        self
    }

    /// Sets how to sample.
    pub const fn with_sampling(mut self, sampling: ImageSampling) -> Self {
        self.sampling = sampling;
        self
    }

    /// Sets the opacity, clamped to `[0, 1]`; NaN becomes 0.
    pub fn with_opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self.opacity = self.effective_opacity();
        self
    }

    /// Opacity thật khi vẽ: `opacity` kẹp vào `[0, 1]`, NaN thành 0.
    pub(crate) fn effective_opacity(&self) -> f32 {
        if self.opacity.is_nan() {
            0.0
        } else {
            self.opacity.clamp(0.0, 1.0)
        }
    }
}

/// One draw command.
///
/// `#[non_exhaustive]`: more variants may be added, so outside the crate a `match` must have a `_` arm.
///
/// ```compile_fail,E0004
/// // Lists EVERY variant that exists now without a `_` arm: this does not compile.
/// use pavo_engine::display_list::Primitive;
///
/// fn kind(p: &Primitive) -> &'static str {
///     match p {
///         Primitive::Rect(_) => "rect",
///         Primitive::Text(_) => "text",
///         Primitive::Viewport(_) => "viewport",
///         Primitive::Clip(_) => "clip",
///         Primitive::Segment(_) => "segment",
///         Primitive::Path(_) => "path",
///         Primitive::Image(_) => "image",
///         Primitive::Quads(_) => "quads",
/// #       Primitive::Layer(_) => "layer",
///         Primitive::Scene3d(_) => "3D scene",
///     }
/// }
/// ```
///
/// ```
/// use pavo_engine::display_list::Primitive;
///
/// fn kind(p: &Primitive) -> &'static str {
///     match p {
///         Primitive::Rect(_) => "rect",
///         Primitive::Text(_) => "text",
///         Primitive::Viewport(_) => "viewport",
///         _ => "other",
///     }
/// }
/// # let _ = kind;
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Primitive {
    /// A rectangle.
    Rect(RectPrimitive),
    /// A piece of text.
    Text(TextPrimitive),
    /// An embedded viewport.
    Viewport(ViewportPrimitive),
    /// A clip group that contains other commands.
    Clip(ClipGroup),
    /// A group of commands with a key (see [`SegmentPrimitive`]). Code that walks a list and wants to see every command as
    /// before segments existed uses [`DisplayList::iter_flat`].
    Segment(SegmentPrimitive),
    /// A filled or stroked 2D path.
    Path(PathPrimitive),
    /// An image: a texture of the application.
    Image(ImagePrimitive),
    /// A retained group of quads seen through a 2D camera (**Experimental**).
    Quads(QuadGroupPrimitive),
    /// A layer (not public yet: it cannot be built outside the crate; see `display_list/layer.rs`).
    #[doc(hidden)]
    Layer(LayerPrimitive),
    /// **Experimental.** A 3D scene in one cell of the frame.
    Scene3d(crate::graphics::Scene3dPrimitive),
}

impl Primitive {
    /// Nội dung lồng (segment, nhóm clip, viewport, lớp); `None` cho lệnh lá.
    fn nested(&self) -> Option<&DisplayList> {
        match self {
            Primitive::Segment(segment) => Some(&segment.content),
            Primitive::Clip(group) => Some(&group.content),
            Primitive::Viewport(viewport) => Some(&viewport.content),
            Primitive::Layer(layer) => Some(&layer.content),
            Primitive::Rect(_)
            | Primitive::Text(_)
            | Primitive::Path(_)
            | Primitive::Image(_)
            | Primitive::Quads(_) => None,
            Primitive::Scene3d(_) => None,
        }
    }

    /// ĐIỂM DUY NHẤT của quy tắc đếm độ sâu ([`MAX_SEGMENT_DEPTH`]): độ sâu mà lệnh này chiếm khi nằm
    /// thẳng trong một list. Lệnh lá: 0; lệnh lồng (mọi loại, kể cả lớp): 1 cộng độ sâu nội dung.
    fn nesting(&self) -> usize {
        #[cfg(test)]
        match self {
            Primitive::Viewport(_) if depth_mutated(DepthMutation::ViewportCountedApart) => {
                return 1;
            }
            Primitive::Clip(group) if depth_mutated(DepthMutation::ClipNotCounted) => {
                return group.content.depth;
            }
            Primitive::Layer(layer) if depth_mutated(DepthMutation::LayerNotCounted) => {
                return layer.content.depth;
            }
            _ => {}
        }
        self.nested().map_or(0, |content| 1 + content.depth)
    }

    /// ĐIỂM DUY NHẤT của quy tắc đếm độ sâu lớp (`layer::MAX_LAYER_DEPTH`): số lớp lồng lớn nhất trên một đường đi từ
    /// lệnh này. Lớp: độ sâu lưu sẵn của nó (1 cộng độ sâu lớp của nội dung); lệnh lồng khác: độ sâu lớp của nội dung
    /// (xuyên `Clip`, `Segment` và `Viewport`: viewport không đặt lại, Q24); lệnh lá: 0.
    fn layer_depth(&self) -> usize {
        #[cfg(test)]
        match self {
            Primitive::Segment(_) if depth_mutated(DepthMutation::LayerDepthSkipsSegment) => {
                return 0;
            }
            Primitive::Viewport(_) if depth_mutated(DepthMutation::LayerDepthResetsAtViewport) => {
                return 0;
            }
            _ => {}
        }
        match self {
            Primitive::Layer(layer) => layer.depth,
            _ => self.nested().map_or(0, |content| content.layer_depth),
        }
    }

    /// Số lớp trong lệnh này, kể cả chính nó, đệ quy qua mọi lệnh lồng; bão hoà ở `u32::MAX` (`saturating_add`:
    /// đúng hoặc bão hoà).
    fn layer_count(&self) -> u32 {
        match self {
            Primitive::Layer(layer) => 1_u32.saturating_add(layer.content.layer_count),
            _ => self.nested().map_or(0, |content| content.layer_count),
        }
    }

    /// Số lớp có `Backdrop` trong lệnh này, kể cả chính nó; đệ quy và bão hoà như `layer_count`.
    fn backdrop_count(&self) -> u32 {
        let own = matches!(self, Primitive::Layer(layer) if layer.backdrop().is_some());
        self.nested()
            .map_or(0, |content| content.backdrop_count)
            .saturating_add(u32::from(own))
    }

    /// Kẹp nội dung của lệnh lồng này về độ sâu `budget` ([`DisplayList::limit_depth`]); lệnh lá: không
    /// làm gì. Độ sâu clip lưu sẵn (segment, nhóm clip, lớp) và độ sâu lớp lưu sẵn (lớp) được tính lại vì nội dung
    /// có thể mất nhóm clip hay lớp.
    fn limit_content(&mut self, budget: usize) {
        match self {
            Primitive::Segment(segment) => {
                if segment.content.depth > budget {
                    // Nội dung đang được chia sẻ thì chép (một tầng; nội dung lồng của nó có độ sâu bị
                    // chặn) rồi kẹp bản chép: chỗ khác dùng cùng `Arc` không bị đổi.
                    Arc::make_mut(&mut segment.content).limit_depth(budget);
                    segment.clip_depths = segment.content.clip_depths();
                }
            }
            Primitive::Clip(group) => {
                group.content.limit_depth(budget);
                group.count_depths();
            }
            Primitive::Viewport(viewport) => viewport.content.limit_depth(budget),
            Primitive::Layer(layer) => {
                #[cfg(test)]
                if depth_mutated(DepthMutation::LayerContentNotLimited) {
                    return;
                }
                // Như segment: nội dung chia sẻ thì kẹp bản chép.
                if layer.content.depth > budget {
                    Arc::make_mut(&mut layer.content).limit_depth(budget);
                    layer.clip_depths = layer.content.clip_depths();
                    layer.depth = 1 + layer.content.layer_depth;
                }
            }
            Primitive::Rect(_)
            | Primitive::Text(_)
            | Primitive::Path(_)
            | Primitive::Image(_)
            | Primitive::Quads(_) => {}
            Primitive::Scene3d(_) => {}
        }
    }
}

/// A list of draw commands, ordered from bottom to top.
///
/// When a limit is exceeded (the resource budget, the glyph cache of 4096 entries, the atlas), the excess is skipped and
/// counted in [`crate::Diagnostics`], not silently; see [`TextPrimitive`] and [`crate::ResourceBudget`]. The application
/// must read Diagnostics itself to know whether the scene was cut.
///
/// The nesting depth (segments, clip groups and viewports together) never exceeds [`MAX_SEGMENT_DEPTH`]: the deeper part
/// is clamped when it is added to the list ([`DisplayList::push`]). So copying (`Clone`), printing (`Debug`), drawing and
/// computing damage recurse no deeper than that limit; drop and comparison (`==`) are not recursive.
#[derive(Debug, Clone, Default)]
pub struct DisplayList {
    primitives: Vec<Primitive>,
    /// Độ sâu lồng lớn nhất của các lệnh trong list ([`Primitive::nesting`]), luôn `<= MAX_SEGMENT_DEPTH`.
    depth: usize,
    /// Số lệnh lồng bị bỏ khỏi CHÍNH list này (không gồm list con) vì sâu hơn trần ([`Self::limit_depth`]).
    /// Không tham gia `==` (không đổi ảnh vẽ); bộ vẽ cộng vào `Diagnostics::nested_too_deep`.
    too_deep: usize,
    /// Độ sâu lớp lớn nhất của các lệnh trong list (`Primitive::layer_depth`), luôn `<= layer::MAX_LAYER_DEPTH`.
    /// Cập nhật trong `push` cùng chỗ với `depth`, tính lại khi kẹp. Không tham gia `==` (suy ra từ nội dung).
    layer_depth: usize,
    /// Số lớp trong list, đệ quy qua mọi lệnh lồng (`Primitive::layer_count`), bão hoà ở `u32::MAX`. Cập nhật cùng
    /// chỗ với `layer_depth`. Dùng cho danh tính lớp của lịch thử lại. Không tham gia `==`.
    layer_count: u32,
    /// Số lớp có `Backdrop` trong list (`Primitive::backdrop_count`), cập nhật cùng chỗ với `layer_count`. Không tham
    /// gia `==`.
    backdrop_count: u32,
}

impl Drop for DisplayList {
    /// Drops with its own stack instead of recursion: nested content that this list holds the last reference to (a segment or
    /// layer whose `Arc` nobody else holds, a clip group, a viewport) is moved onto a stack and then dropped one command at a
    /// time, so dropping a list nested to any depth does not overflow the stack. A list without nested content (the common
    /// case) is dropped like a normal `Vec`.
    fn drop(&mut self) {
        if self.primitives.iter().all(|p| p.nested().is_none()) {
            return;
        }
        let mut pending = std::mem::take(&mut self.primitives);
        while let Some(primitive) = pending.pop() {
            let inner = match primitive {
                Primitive::Segment(SegmentPrimitive { content, .. }) => Arc::into_inner(content),
                Primitive::Layer(LayerPrimitive { content, .. }) => Arc::into_inner(content),
                Primitive::Clip(ClipGroup { content, .. }) => Some(*content),
                Primitive::Viewport(ViewportPrimitive { content, .. }) => Some(*content),
                Primitive::Rect(_)
                | Primitive::Text(_)
                | Primitive::Path(_)
                | Primitive::Image(_)
                | Primitive::Quads(_) => None,
                Primitive::Scene3d(_) => None,
            };
            // `inner` rỗng sau khi dời: huỷ nó không đi vào nhánh này nữa.
            if let Some(mut inner) = inner {
                pending.append(&mut inner.primitives);
            }
        }
    }
}

impl PartialEq for DisplayList {
    /// Compares command by command in order, like `derive(PartialEq)` (segment: same key and same `Arc` pointer or equal
    /// content; layer: same parameters and same `Arc` pointer or equal content; clip group, viewport: the content is compared
    /// too), but goes into nested content with its own stack instead of recursion, so comparing lists nested to any depth does
    /// not overflow the stack.
    fn eq(&self, other: &Self) -> bool {
        let mut pending: Vec<(&[Primitive], &[Primitive])> =
            vec![(&self.primitives, &other.primitives)];
        while let Some((left, right)) = pending.pop() {
            if left.len() != right.len() {
                return false;
            }
            for (a, b) in left.iter().zip(right) {
                let same = match a {
                    Primitive::Rect(a) => matches!(b, Primitive::Rect(b) if a == b),
                    Primitive::Text(a) => matches!(b, Primitive::Text(b) if a == b),
                    Primitive::Path(a) => matches!(b, Primitive::Path(b) if a == b),
                    Primitive::Image(a) => matches!(b, Primitive::Image(b) if a == b),
                    Primitive::Quads(a) => matches!(b, Primitive::Quads(b) if a == b),
                    Primitive::Scene3d(a) => matches!(b, Primitive::Scene3d(b) if a == b),
                    Primitive::Viewport(a) => match b {
                        Primitive::Viewport(b)
                            if a.rect == b.rect && a.background == b.background =>
                        {
                            pending.push((&a.content.primitives, &b.content.primitives));
                            true
                        }
                        _ => false,
                    },
                    Primitive::Clip(a) => match b {
                        Primitive::Clip(b) if a.shape == b.shape && a.depth == b.depth => {
                            pending.push((&a.content.primitives, &b.content.primitives));
                            true
                        }
                        _ => false,
                    },
                    Primitive::Segment(a) => match b {
                        Primitive::Segment(b) if a.key == b.key => {
                            if !Arc::ptr_eq(&a.content, &b.content) {
                                pending.push((&a.content.primitives, &b.content.primitives));
                            }
                            true
                        }
                        _ => false,
                    },
                    Primitive::Layer(a) => match b {
                        Primitive::Layer(b) if a.same_parameters(b) => {
                            if !Arc::ptr_eq(&a.content, &b.content) {
                                pending.push((&a.content.primitives, &b.content.primitives));
                            }
                            true
                        }
                        _ => false,
                    },
                };
                if !same {
                    return false;
                }
            }
        }
        true
    }
}

impl DisplayList {
    /// An empty list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a draw command on top.
    ///
    /// The ONLY way to add a command to a list (every `push_*` calls it). If the command is a nested command that makes the
    /// list deeper than [`MAX_SEGMENT_DEPTH`], the nested commands inside it that are deeper than the limit are removed
    /// (clamped, see that constant); the rest is added as usual.
    pub fn push(&mut self, mut primitive: Primitive) {
        let clamp = primitive.nesting() > MAX_SEGMENT_DEPTH;
        #[cfg(test)]
        let clamp = clamp
            && !(matches!(primitive, Primitive::Viewport(_))
                && depth_mutated(DepthMutation::ViewportNotClamped));
        if clamp {
            #[cfg(test)]
            if depth_mutated(DepthMutation::PushDropsItself) {
                self.too_deep = self.too_deep.saturating_add(1);
                return;
            }
            primitive.limit_content(MAX_SEGMENT_DEPTH - 1);
        }
        self.add_counted(primitive);
    }

    /// Thêm `primitive` (đã kẹp) và cập nhật độ sâu, độ sâu lớp, số lớp lưu sẵn.
    fn add_counted(&mut self, primitive: Primitive) {
        self.depth = self.depth.max(primitive.nesting());
        self.layer_depth = self.layer_depth.max(primitive.layer_depth());
        self.layer_count = self.layer_count.saturating_add(primitive.layer_count());
        self.backdrop_count = self
            .backdrop_count
            .saturating_add(primitive.backdrop_count());
        self.primitives.push(primitive);
    }

    /// Adds a rectangle on top.
    pub fn push_rect(&mut self, rect: RectPrimitive) {
        self.push(Primitive::Rect(rect));
    }

    /// Adds a piece of text on top.
    pub fn push_text(&mut self, text: TextPrimitive) {
        self.push(Primitive::Text(text));
    }

    /// Adds a path on top.
    pub fn push_path(&mut self, path: PathPrimitive) {
        self.push(Primitive::Path(path));
    }

    /// Adds an image on top.
    ///
    /// ```no_run
    /// use pavo_engine::display_list::{DisplayList, ImagePrimitive};
    /// use pavo_engine::geometry::{Color, Point, Rect, Size};
    /// use pavo_engine::graphics::image::DecodedImage;
    /// use pavo_engine::offscreen::{OffscreenConfig, OffscreenRenderer};
    ///
    /// let mut renderer = OffscreenRenderer::new(OffscreenConfig::new())?;
    /// let pixels = DecodedImage::from_rgba8(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 128])?;
    /// let texture = renderer.create_texture(&pixels)?;
    ///
    /// let mut list = DisplayList::new();
    /// list.push_image(ImagePrimitive::new(
    ///     texture,
    ///     Rect::new(Point::new(8.0, 8.0), Size::new(64.0, 32.0)),
    /// ));
    /// renderer.render(&list, Size::new(80.0, 48.0), 1.0, Color::WHITE, None)?;
    /// assert_eq!(renderer.resource_stats().diagnostics.images_skipped, 0);
    /// # Ok::<(), pavo_engine::Error>(())
    /// ```
    pub fn push_image(&mut self, image: ImagePrimitive) {
        self.push(Primitive::Image(image));
    }

    /// Adds a retained group of quads on top (**Experimental**, see [`QuadGroupPrimitive`]).
    pub fn push_quads(&mut self, quads: QuadGroupPrimitive) {
        self.push(Primitive::Quads(quads));
    }

    /// Adds a viewport on top.
    pub fn push_viewport(&mut self, viewport: ViewportPrimitive) {
        self.push(Primitive::Viewport(viewport));
    }

    /// Adds a clip group on top.
    pub fn push_clip(&mut self, clip: ClipGroup) {
        self.push(Primitive::Clip(clip));
    }

    /// Adds a segment on top.
    pub fn push_segment(&mut self, segment: SegmentPrimitive) {
        #[cfg(test)]
        if depth_mutated(DepthMutation::SegmentBypassesPush) {
            self.add_counted(Primitive::Segment(segment));
            return;
        }
        self.push(Primitive::Segment(segment));
    }

    /// The nesting depth of the list: the largest depth of the nested commands (segments, clip groups and viewports together)
    /// in it, 0 if there is none. Always `<= MAX_SEGMENT_DEPTH` (see [`MAX_SEGMENT_DEPTH`]).
    pub fn depth(&self) -> usize {
        self.depth
    }

    /// Số lệnh lồng bị kẹp khỏi chính list này (không gồm list con).
    pub(crate) fn too_deep(&self) -> usize {
        self.too_deep
    }

    /// Số lớp lồng lớn nhất trên một đường trong list, xuyên `Clip`, `Segment`, `Viewport` (0 nếu không có lớp);
    /// luôn `<= layer::MAX_LAYER_DEPTH`. `pub(crate)` theo Q-L4.
    pub(crate) fn layer_depth(&self) -> usize {
        self.layer_depth
    }

    /// Số lớp trong list, đệ quy qua mọi lệnh lồng; bão hoà ở `u32::MAX`.
    // Người nhận: danh tính lớp của lịch thử lại; hôm nay chỉ test đọc.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn layer_count(&self) -> u32 {
        self.layer_count
    }

    /// Số lớp có `Backdrop` trong list, đệ quy qua mọi lệnh lồng; bão hoà ở `u32::MAX`. Khác 0: khung có thể có tấm
    /// đọc cảnh, `gpu::scene_reads` đếm chính xác.
    pub(crate) fn backdrop_count(&self) -> u32 {
        self.backdrop_count
    }

    /// Kẹp: bỏ mọi lệnh lồng nằm ở độ sâu lớn hơn `budget` tính từ list này (lệnh lồng nằm thẳng trong
    /// list có độ sâu 1), cùng nội dung của chúng; mỗi lệnh bị bỏ cộng một vào `too_deep` của list trực
    /// tiếp chứa nó. Chỉ đi vào nhánh có `depth` lưu sẵn lớn hơn phần còn lại của `budget`; đệ quy tối
    /// đa `budget + 1` tầng (`budget < MAX_SEGMENT_DEPTH`). Độ sâu lớp và số lớp lưu sẵn tính lại theo phần còn lại.
    fn limit_depth(&mut self, budget: usize) {
        if self.depth <= budget {
            return;
        }
        if budget == 0 {
            let before = self.primitives.len();
            // Lệnh bị bỏ huỷ ngay tại đây; `Drop` của nội dung của nó không đệ quy.
            self.primitives.retain(|p| p.nested().is_none());
            self.too_deep = self.too_deep.saturating_add(before - self.primitives.len());
        } else {
            for primitive in &mut self.primitives {
                primitive.limit_content(budget - 1);
            }
        }
        let kept = &self.primitives;
        self.depth = kept.iter().map(Primitive::nesting).max().unwrap_or(0);
        self.layer_depth = kept.iter().map(Primitive::layer_depth).max().unwrap_or(0);
        self.layer_count = kept
            .iter()
            .fold(0_u32, |sum, p| sum.saturating_add(p.layer_count()));
        self.backdrop_count = kept
            .iter()
            .fold(0_u32, |sum, p| sum.saturating_add(p.backdrop_count()));
    }

    /// Độ sâu lồng clip lớn nhất của danh sách này, tính mọi nhóm và tính riêng nhóm bo góc (0 nếu không có clip), đi xuyên segment và lớp (không
    /// tạo clip stack mới nên clip bên trong tính như clip đặt tại chỗ). Không đi vào viewport: nội
    /// dung viewport có clip stack riêng.
    fn clip_depths(&self) -> ClipDepths {
        let mut deepest = ClipDepths::default();
        for primitive in &self.primitives {
            let inner = match primitive {
                Primitive::Clip(group) => ClipDepths {
                    all: group.depth,
                    rounded: group.rounded_depth,
                },
                Primitive::Segment(segment) => segment.clip_depths,
                #[cfg(test)]
                Primitive::Layer(_) if depth_mutated(DepthMutation::ClipDepthSkipsLayer) => {
                    continue;
                }
                Primitive::Layer(layer) => layer.clip_depths,
                _ => continue,
            };
            deepest.all = deepest.all.max(inner.all);
            deepest.rounded = deepest.rounded.max(inner.rounded);
        }
        deepest
    }

    /// Độ sâu lồng clip lớn nhất, cả hai loại hình.
    #[cfg(test)]
    fn max_clip_depth(&self) -> usize {
        self.clip_depths().all
    }

    /// Có chữ ở bất kỳ tầng nào, kể cả trong viewport (cả viewport lồng viewport, bộ vẽ không vẽ nhưng vẫn
    /// đòi `TextSystem`: hợp đồng của `tests/viewport_text.rs`), nhóm clip, segment và lớp. Phần sâu hơn
    /// [`MAX_SEGMENT_DEPTH`] đã bị kẹp lúc dựng nên không còn trong list: chữ chỉ nằm ở đó không được tính.
    /// Không đệ quy.
    pub(crate) fn has_text(&self) -> bool {
        let mut pending: Vec<&DisplayList> = vec![self];
        while let Some(list) = pending.pop() {
            for primitive in &list.primitives {
                match primitive {
                    Primitive::Text(_) => return true,
                    _ => pending.extend(primitive.nested()),
                }
            }
        }
        false
    }

    /// Walks the commands in drawing order, exactly as they were added (a segment is returned as a whole, not entered).
    pub fn iter(&self) -> impl Iterator<Item = &Primitive> {
        self.primitives.iter()
    }

    /// Walks the commands in drawing order, going THROUGH every [`Primitive::Segment`] (also nested ones) as if the segment
    /// content were placed there: it never returns a `Segment`.
    ///
    /// It keeps the clip semantics: [`Primitive::Clip`] and [`Primitive::Viewport`] are returned as a WHOLE, their content is
    /// not entered, so a command inside a clip group is still visible only through that group. Code that walks deeper (for
    /// example the golden dumper) calls `iter_flat` on the `content()` of a clip group/viewport. Their content can contain
    /// segments.
    ///
    /// ```
    /// use pavo_engine::display_list::{
    ///     ClipGroup, ClipShape, DisplayList, Primitive, RectPrimitive, SegmentKey, SegmentPrimitive,
    /// };
    /// use pavo_engine::geometry::{Color, Point, Rect, Size};
    ///
    /// let rect = |x: f32| {
    ///     RectPrimitive::new(Rect::new(Point::new(x, 0.0), Size::new(4.0, 4.0)), Color::BLACK)
    /// };
    /// let mut inner = DisplayList::new();
    /// inner.push_rect(rect(1.0));
    /// let mut outer = DisplayList::new();
    /// outer.push_segment(SegmentPrimitive::new(SegmentKey(2), inner));
    /// outer.push_rect(rect(2.0));
    /// let mut list = DisplayList::new();
    /// list.push_rect(rect(0.0));
    /// list.push_segment(SegmentPrimitive::new(SegmentKey(1), outer));
    /// let clip = ClipGroup::new(
    ///     ClipShape::Rect(Rect::new(Point::new(0.0, 0.0), Size::new(8.0, 8.0))),
    ///     DisplayList::new(),
    /// )
    /// .unwrap();
    /// list.push_clip(clip);
    ///
    /// let xs: Vec<String> = list
    ///     .iter_flat()
    ///     .map(|p| match p {
    ///         Primitive::Rect(r) => r.rect.origin.x.to_string(),
    ///         Primitive::Clip(_) => "clip".to_string(),
    ///         _ => "other".to_string(),
    ///     })
    ///     .collect();
    /// assert_eq!(xs, ["0", "1", "2", "clip"]);
    /// ```
    pub fn iter_flat(&self) -> impl Iterator<Item = &Primitive> {
        FlatIter {
            stack: vec![self.primitives.iter()],
        }
    }

    /// Bản sao chỉ gồm phần KHÔNG thuộc segment nào: bỏ mọi `Segment` (cả trong nhóm clip), giữ nguyên
    /// thứ tự và cấu trúc clip; viewport (và lớp) giữ nguyên khối. Damage dùng để so phần lệnh rời của gốc list
    /// giữa hai khung mà không giữ bản sao các segment. Đệ quy qua nhóm clip, chép viewport bằng `Clone`:
    /// cả hai bị chặn bởi độ sâu của list (`<= MAX_SEGMENT_DEPTH`); bản sao không sâu hơn list gốc nên
    /// `push` không kẹp gì.
    pub(crate) fn loose_skeleton(&self) -> DisplayList {
        let mut skeleton = DisplayList::new();
        for primitive in &self.primitives {
            match primitive {
                Primitive::Segment(_) => {}
                Primitive::Clip(group) => {
                    let content = group.content.loose_skeleton();
                    let group = ClipGroup::with_depths(group.shape.clone(), content);
                    skeleton.push(Primitive::Clip(group));
                }
                other => skeleton.push(other.clone()),
            }
        }
        skeleton
    }

    /// The number of commands.
    pub fn len(&self) -> usize {
        self.primitives.len()
    }

    /// Whether there is no command.
    pub fn is_empty(&self) -> bool {
        self.primitives.is_empty()
    }

    /// Removes all commands.
    pub fn clear(&mut self) {
        self.primitives.clear();
        self.depth = 0;
        self.too_deep = 0;
        self.layer_depth = 0;
        self.layer_count = 0;
        self.backdrop_count = 0;
    }
}

/// Chỉ test: đột biến có chủ đích của quy tắc độ sâu (theo luồng), để chứng minh test thuộc tính đỏ khi
/// bất biến bị phá (cùng cách với `damage::Mutation`).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DepthMutation {
    None,
    /// `push` không kẹp viewport.
    ViewportNotClamped,
    /// Viewport đếm riêng: nội dung viewport tính lại từ 0.
    ViewportCountedApart,
    /// `push_segment` thêm thẳng vào list, bỏ qua `push` (một đường xây không qua kẹp).
    SegmentBypassesPush,
    /// Nhóm clip không tăng độ sâu (một tầng lồng đệ quy mà không được đếm).
    ClipNotCounted,
    /// `Primitive::nesting` không đếm lớp.
    LayerNotCounted,
    /// `limit_content` không kẹp nội dung lớp.
    LayerContentNotLimited,
    /// Độ sâu lớp bỏ qua segment (lớp trong segment không được đếm).
    LayerDepthSkipsSegment,
    /// Độ sâu lớp đặt lại ở viewport.
    LayerDepthResetsAtViewport,
    /// `max_clip_depth` bỏ qua lớp (clip trong lớp không được đếm).
    ClipDepthSkipsLayer,
    /// `push` bỏ chính lệnh vừa thêm thay vì kẹp nội dung của nó.
    PushDropsItself,
}

#[cfg(test)]
thread_local! {
    pub(crate) static DEPTH_MUTATION: std::cell::Cell<DepthMutation> =
        const { std::cell::Cell::new(DepthMutation::None) };
}

#[cfg(test)]
fn depth_mutated(m: DepthMutation) -> bool {
    DEPTH_MUTATION.with(std::cell::Cell::get) == m
}

/// Bộ duyệt của [`DisplayList::iter_flat`]: stack các bộ duyệt con (một tầng mỗi segment đang mở), nên
/// bản thân việc duyệt không đệ quy.
struct FlatIter<'a> {
    stack: Vec<std::slice::Iter<'a, Primitive>>,
}

impl<'a> Iterator for FlatIter<'a> {
    type Item = &'a Primitive;

    fn next(&mut self) -> Option<&'a Primitive> {
        loop {
            let top = self.stack.last_mut()?;
            match top.next() {
                None => {
                    self.stack.pop();
                }
                Some(Primitive::Segment(segment)) => {
                    self.stack.push(segment.content.primitives.iter())
                }
                // Clip, viewport và lớp (`Primitive::Layer`: nút đục, ADR 0019 mục 7 (1), M-10) trả nguyên khối.
                Some(other) => return Some(other),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::deep::too_deep_total;
    use super::*;
    use crate::geometry::{Point, Size};

    fn rect(w: f32, h: f32) -> Rect {
        Rect::new(Point::new(0.0, 0.0), Size::new(w, h))
    }

    #[test]
    fn keeps_draw_order() {
        let mut list = DisplayList::new();
        assert!(list.is_empty());
        list.push_rect(RectPrimitive::new(rect(10.0, 10.0), Color::BLACK));
        list.push_rect(RectPrimitive::new(rect(20.0, 20.0), Color::WHITE));
        let fills: Vec<Color> = list
            .iter()
            .map(|p| match p {
                Primitive::Rect(r) => r.fill,
                Primitive::Text(t) => t.color,
                Primitive::Viewport(v) => v.background,
                _ => unreachable!("test list has only rects"),
            })
            .collect();
        assert_eq!(fills, [Color::BLACK, Color::WHITE]);
        assert_eq!(list.len(), 2);
        list.clear();
        assert!(list.is_empty());
    }

    #[test]
    fn corner_radius_is_clamped_to_half_short_side() {
        let r = RectPrimitive::new(rect(100.0, 20.0), Color::BLACK).rounded(50.0);
        assert_eq!(r.effective_corner_radius(), 10.0);
        let r = RectPrimitive::new(rect(100.0, 20.0), Color::BLACK).rounded(4.0);
        assert_eq!(r.effective_corner_radius(), 4.0);
    }

    #[test]
    fn negative_or_nan_values_become_zero() {
        let r = RectPrimitive::new(rect(100.0, 20.0), Color::BLACK)
            .rounded(-3.0)
            .bordered(f32::NAN, Color::WHITE);
        assert_eq!(r.effective_corner_radius(), 0.0);
        assert_eq!(r.effective_border_width(), 0.0);
    }

    #[test]
    fn border_width_is_clamped_and_absent_is_zero() {
        let plain = RectPrimitive::new(rect(40.0, 40.0), Color::BLACK);
        assert_eq!(plain.effective_border_width(), 0.0);
        let thick = plain.bordered(99.0, Color::WHITE);
        assert_eq!(thick.effective_border_width(), 20.0);
    }

    #[test]
    fn empty_rect_has_zero_limits() {
        let r = RectPrimitive::new(rect(0.0, 30.0), Color::BLACK)
            .rounded(5.0)
            .bordered(2.0, Color::WHITE);
        assert_eq!(r.effective_corner_radius(), 0.0);
        assert_eq!(r.effective_border_width(), 0.0);
    }

    // ------------------------------------------------------------ bóng (X1 phần bóng)

    fn shadow(dx: f32) -> crate::graphics::effect::BoxShadow {
        crate::graphics::effect::BoxShadow::new(Point::new(dx, 2.0), 3.0, Color::BLACK)
    }

    /// `new`/`rounded`/`bordered` vẫn `const` khi có hai trường bóng `Arc` (không bị huỷ trong hàm).
    #[test]
    fn const_builders_still_compile_with_shadow_fields() {
        const SHAPE: RectPrimitive = RectPrimitive::new(
            Rect::new(Point::new(0.0, 0.0), crate::geometry::Size::new(4.0, 4.0)),
            Color::BLACK,
        )
        .rounded(1.0)
        .bordered(1.0, Color::WHITE);
        assert_eq!(
            (SHAPE.shadow.clone(), SHAPE.inner_shadow.clone()),
            (None, None)
        );
    }

    #[test]
    fn with_shadow_replaces_and_keeps_the_other_kind() {
        let base = RectPrimitive::new(rect(10.0, 10.0), Color::WHITE);
        let s = base
            .clone()
            .with_shadow(shadow(1.0))
            .with_shadow(shadow(5.0))
            .with_inner_shadow(shadow(7.0));
        assert_eq!(s.shadow.as_deref(), Some(&shadow(5.0)));
        assert_eq!(s.inner_shadow.as_deref(), Some(&shadow(7.0)));
        let s = s.with_inner_shadow(shadow(9.0));
        assert_eq!(s.shadow.as_deref(), Some(&shadow(5.0)));
        assert_eq!(s.inner_shadow.as_deref(), Some(&shadow(9.0)));
        assert_eq!((base.shadow, base.inner_shadow), (None, None));
    }

    /// `clone` không cấp phát bóng (cùng `Arc`); `==` so giá trị: đổi một tham số là khác, cùng giá trị ở
    /// `Arc` khác vẫn bằng.
    #[test]
    fn shadow_clone_shares_the_arc_and_equality_is_by_value() {
        let s = RectPrimitive::new(rect(10.0, 10.0), Color::WHITE)
            .with_shadow(shadow(1.0))
            .with_inner_shadow(shadow(2.0));
        let c = s.clone();
        assert!(Arc::ptr_eq(
            s.shadow.as_ref().expect("bóng"),
            c.shadow.as_ref().expect("bóng")
        ));
        assert!(Arc::ptr_eq(
            s.inner_shadow.as_ref().expect("bóng"),
            c.inner_shadow.as_ref().expect("bóng")
        ));
        let rebuilt = RectPrimitive::new(rect(10.0, 10.0), Color::WHITE)
            .with_shadow(shadow(1.0))
            .with_inner_shadow(shadow(2.0));
        assert_eq!(s, rebuilt);
        let base = shadow(1.0);
        let mut changes = Vec::new();
        let mut v = base;
        v.offset.x += 0.5;
        changes.push(v);
        let mut v = base;
        v.offset.y -= 0.5;
        changes.push(v);
        let mut v = base;
        v.sigma = 3.5;
        changes.push(v);
        changes.push(base.with_spread(1.0));
        let mut v = base;
        v.color.a = 0.5;
        changes.push(v);
        for changed in changes {
            let outer = RectPrimitive::new(rect(10.0, 10.0), Color::WHITE)
                .with_shadow(changed)
                .with_inner_shadow(shadow(2.0));
            assert_ne!(s, outer, "{changed:?}");
            let inner = RectPrimitive::new(rect(10.0, 10.0), Color::WHITE)
                .with_shadow(shadow(1.0))
                .with_inner_shadow(changed);
            assert_ne!(s, inner, "{changed:?}");
        }
    }

    #[test]
    fn with_shadow_clamps_like_box_shadow() {
        let mut raw = shadow(1.0);
        raw.sigma = f32::NAN;
        raw.spread = f32::INFINITY;
        let s = RectPrimitive::new(rect(10.0, 10.0), Color::WHITE).with_shadow(raw);
        let stored = s.shadow.as_deref().expect("bóng");
        assert_eq!((stored.sigma, stored.spread), (0.0, 0.0));
    }

    fn gradient(end: Color) -> crate::graphics::gradient::LinearGradient {
        use crate::graphics::gradient::{GradientStop, LinearGradient, Spread};
        LinearGradient::new(
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            vec![
                GradientStop::new(0.0, Color::BLACK),
                GradientStop::new(1.0, end),
            ],
            Spread::Clamp,
        )
        .expect("gradient")
    }

    #[test]
    fn solid_paint_normalizes_to_fill() {
        let red = Color::rgb(1.0, 0.0, 0.0);
        let shape = RectPrimitive::new(rect(10.0, 10.0), Color::BLACK)
            .with_paint(gradient(Color::WHITE))
            .with_paint(Paint::Solid(red));
        assert_eq!(shape.fill, red);
        assert_eq!(shape.paint, None, "Solid phải xoá gradient cũ");
        assert_eq!(
            shape,
            RectPrimitive::new(rect(10.0, 10.0), red),
            "Solid(c) bằng đúng hình tô đặc c"
        );
    }

    #[test]
    fn gradient_paint_keeps_fill_as_fallback_and_clone_shares_the_arc() {
        let shape = RectPrimitive::new(rect(10.0, 10.0), Color::WHITE)
            .rounded(2.0)
            .with_paint(gradient(Color::WHITE));
        assert_eq!(shape.fill, Color::WHITE);
        assert_eq!(shape.corner_radius, 2.0);
        let copy = shape.clone();
        let (Some(a), Some(b)) = (&shape.paint, &copy.paint) else {
            panic!("thiếu paint");
        };
        assert!(Arc::ptr_eq(a, b), "clone không được cấp phát paint mới");
        assert_eq!(shape, copy);
        // Chỉ đổi stop: hình khác nhau (damage so nội dung thấy được).
        let other = RectPrimitive::new(rect(10.0, 10.0), Color::WHITE)
            .rounded(2.0)
            .with_paint(gradient(Color::BLACK));
        assert_ne!(shape, other);
    }

    fn clip_of(content: DisplayList) -> Result<ClipGroup, Error> {
        ClipGroup::new(ClipShape::Rect(rect(10.0, 10.0)), content)
    }

    #[test]
    fn clip_rejects_empty_negative_and_non_finite_rects() {
        let bad = [
            (0.0, 10.0),
            (10.0, 0.0),
            (-5.0, 10.0),
            (10.0, -5.0),
            (f32::NAN, 10.0),
            (10.0, f32::INFINITY),
        ];
        for (w, h) in bad {
            let group = ClipGroup::new(ClipShape::Rect(rect(w, h)), DisplayList::new());
            assert!(matches!(group, Err(Error::InvalidClip(_))), "{w}x{h}");
        }
        let origin = Rect::new(
            Point::new(f32::NAN, 0.0),
            crate::geometry::Size::new(5.0, 5.0),
        );
        assert!(ClipGroup::new(ClipShape::Rect(origin), DisplayList::new()).is_err());
    }

    #[test]
    fn clip_depth_limit_is_exact() {
        let mut group = clip_of(DisplayList::new()).expect("depth 1");
        for depth in 2..=MAX_CLIP_DEPTH {
            let mut list = DisplayList::new();
            list.push_clip(group);
            group = clip_of(list).unwrap_or_else(|e| panic!("depth {depth}: {e}"));
        }
        assert_eq!(group.depth, MAX_CLIP_DEPTH);
        let mut list = DisplayList::new();
        list.push_clip(group);
        assert!(matches!(clip_of(list), Err(Error::InvalidClip(_))));
    }

    #[test]
    fn clip_depth_counts_the_deepest_sibling_only() {
        let mut list = DisplayList::new();
        for _ in 0..40 {
            list.push_clip(clip_of(DisplayList::new()).expect("clip"));
        }
        assert_eq!(clip_of(list).expect("flat siblings").depth, 2);
    }

    #[test]
    fn viewport_content_has_its_own_clip_depth() {
        let mut inner = DisplayList::new();
        let mut group = clip_of(DisplayList::new()).expect("clip");
        for _ in 1..MAX_CLIP_DEPTH {
            let mut list = DisplayList::new();
            list.push_clip(group);
            group = clip_of(list).expect("clip");
        }
        inner.push_clip(group);
        let mut outer = DisplayList::new();
        outer.push_viewport(ViewportPrimitive::new(
            rect(10.0, 10.0),
            Color::BLACK,
            inner,
        ));
        assert!(clip_of(outer).is_ok());
    }

    fn rounded_of(content: DisplayList) -> Result<ClipGroup, Error> {
        ClipGroup::new(ClipShape::rounded_rect(rect(10.0, 10.0), 2.0), content)
    }

    /// T07: `rounded_rect` không panic với mọi tổ hợp; `ClipGroup::new` nhận và từ chối đúng các hình mà `Rect` nhận và từ
    /// chối; bán kính của hình hợp lệ kẹp vào `[0, nửa cạnh ngắn]`.
    #[test]
    fn rounded_clip_rejects_bad_shapes() {
        let odd = [
            -2.0,
            -0.0,
            0.0,
            1.0,
            10.0,
            f32::MAX,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        let mut accepted = 0;
        for x in [3.0, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for (w, h) in odd.iter().flat_map(|&w| odd.map(|h| (w, h))) {
                for radius in odd {
                    let case = format!("x {x}, {w} x {h}, bán kính {radius}");
                    for origin in [Point::new(x, 0.0), Point::new(0.0, x)] {
                        let area = Rect::new(origin, Size::new(w, h));
                        let shape = ClipShape::rounded_rect(area, radius);
                        let plain = ClipGroup::new(ClipShape::Rect(area), DisplayList::new());
                        let group = ClipGroup::new(shape.clone(), DisplayList::new());
                        assert_eq!(group.is_ok(), plain.is_ok(), "{case}");
                        let ClipShape::RoundedRect { rect, radius: got } = shape else {
                            panic!("{case}: sai biến thể");
                        };
                        if group.is_err() {
                            continue;
                        }
                        assert_eq!(rect, area, "{case}");
                        let half = w.min(h) / 2.0;
                        let want = if radius > 0.0 { radius.min(half) } else { 0.0 };
                        assert_eq!(got, want, "{case}");
                        accepted += 1;
                    }
                }
            }
        }
        // Gốc hữu hạn, mỗi cạnh một trong ba giá trị dương hữu hạn, chín bán kính, hai trục.
        assert_eq!(accepted, 3 * 3 * 9 * 2);
    }

    /// T07: tầng bo góc thứ `MAX_ROUNDED_CLIP_DEPTH` được nhận, tầng kế bị từ chối, xuyên segment, nhóm chữ nhật và lớp;
    /// anh em không cộng dồn; viewport đếm lại; nội dung bị kẹp độ sâu thì đếm lại theo phần còn.
    #[test]
    fn rounded_clip_depth_limit_is_exact() {
        type Wrap = fn(ClipGroup) -> DisplayList;
        let direct: Wrap = |group| {
            let mut list = DisplayList::new();
            list.push_clip(group);
            list
        };
        let segment: Wrap = |group| {
            let mut content = DisplayList::new();
            content.push_clip(group);
            let mut list = DisplayList::new();
            list.push_segment(SegmentPrimitive::new(SegmentKey(1), content));
            list
        };
        let square: Wrap = |group| {
            let mut content = DisplayList::new();
            content.push_clip(group);
            let mut list = DisplayList::new();
            list.push_clip(clip_of(content).expect("nhóm chữ nhật"));
            list
        };
        let layer: Wrap = |group| {
            let mut content = DisplayList::new();
            content.push_clip(group);
            let mut list = DisplayList::new();
            list.push(Primitive::Layer(LayerPrimitive::new(content).expect("lớp")));
            list
        };
        for (name, wrap) in [
            ("thẳng", direct),
            ("segment", segment),
            ("chữ nhật", square),
        ] {
            let mut group = rounded_of(DisplayList::new()).expect("tầng 1");
            for depth in 2..=MAX_ROUNDED_CLIP_DEPTH {
                group = rounded_of(wrap(group)).unwrap_or_else(|e| panic!("{name} {depth}: {e}"));
            }
            let deepest = wrap(group);
            assert!(
                clip_of(deepest.clone()).is_ok(),
                "{name}: nhóm chữ nhật vẫn được"
            );
            let over = rounded_of(deepest.clone());
            assert!(matches!(over, Err(Error::InvalidClip(_))), "{name}");
            assert!(rounded_of(layer(clip_of(deepest.clone()).expect("clip"))).is_err());
            let mut outer = DisplayList::new();
            outer.push_viewport(ViewportPrimitive::new(
                rect(10.0, 10.0),
                Color::BLACK,
                deepest,
            ));
            assert!(rounded_of(outer).is_ok(), "{name}: viewport đếm lại");
        }
        let mut siblings = DisplayList::new();
        for _ in 0..20 {
            siblings.push_clip(rounded_of(DisplayList::new()).expect("anh em"));
        }
        assert!(rounded_of(siblings).is_ok());

        // Bốn tầng bo góc ở đáy, rồi segment tới khi đáy bị kẹp mất: các nhóm mới lại được nhận.
        let mut list = DisplayList::new();
        for _ in 0..MAX_ROUNDED_CLIP_DEPTH {
            list = direct(rounded_of(list).expect("đáy"));
        }
        for key in 0..MAX_SEGMENT_DEPTH as u64 {
            let mut outer = DisplayList::new();
            outer.push_segment(SegmentPrimitive::new(SegmentKey(key), list));
            list = outer;
        }
        assert!(rounded_of(list).is_ok(), "nhóm đã bị kẹp không còn tính");
    }

    /// P6: clip bo góc không làm `Primitive` lớn thêm (`RectPrimitive` vẫn lớn hơn `ClipGroup`).
    #[test]
    fn rounded_clip_does_not_grow_the_primitive() {
        assert!(size_of::<ClipGroup>() < size_of::<RectPrimitive>());
    }

    fn seg(key: u64, content: DisplayList) -> SegmentPrimitive {
        SegmentPrimitive::new(SegmentKey(key), content)
    }

    fn rect_at(x: f32) -> RectPrimitive {
        RectPrimitive::new(
            Rect::new(Point::new(x, 0.0), Size::new(4.0, 4.0)),
            Color::BLACK,
        )
    }

    /// `iter_flat` không bao giờ trả `Segment`, giữ thứ tự vẽ qua segment lồng, và trả clip/viewport nguyên
    /// khối (không đi vào nội dung của chúng, kể cả khi nội dung có segment).
    #[test]
    fn iter_flat_walks_through_nested_segments_but_not_into_clips() {
        let mut deep = DisplayList::new();
        deep.push_rect(rect_at(2.0));
        let mut mid = DisplayList::new();
        mid.push_rect(rect_at(1.0));
        mid.push_segment(seg(2, deep));
        mid.push_segment(seg(3, DisplayList::new()));
        mid.push_rect(rect_at(3.0));
        let mut in_clip = DisplayList::new();
        in_clip.push_segment(seg(9, {
            let mut l = DisplayList::new();
            l.push_rect(rect_at(99.0));
            l
        }));
        let mut list = DisplayList::new();
        list.push_rect(rect_at(0.0));
        list.push_segment(seg(1, mid));
        list.push_clip(clip_of(in_clip).expect("clip"));
        list.push_rect(rect_at(4.0));
        let got: Vec<String> = list
            .iter_flat()
            .map(|p| match p {
                Primitive::Rect(r) => format!("{}", r.rect.origin.x),
                Primitive::Clip(_) => "clip".into(),
                Primitive::Segment(_) => "segment".into(),
                _ => "other".into(),
            })
            .collect();
        assert_eq!(got, ["0", "1", "2", "3", "clip", "4"]);
        let Some(Primitive::Clip(group)) = list.iter_flat().nth(4) else {
            panic!("clip giữ nguyên khối");
        };
        let inner: Vec<_> = group.content().iter_flat().collect();
        assert_eq!(
            inner.len(),
            1,
            "nội dung clip duyệt bằng iter_flat của chính nó"
        );
        // Lồng sâu: mỗi tầng một hình và segment chứa tầng trong; kẹp ở trần nên còn hình của gốc và của
        // nội dung MAX_SEGMENT_DEPTH segment.
        let mut chain = DisplayList::new();
        chain.push_rect(rect_at(7.0));
        for key in 0..2_000 {
            let mut next = DisplayList::new();
            next.push_rect(rect_at(7.0));
            next.push_segment(seg(key, chain));
            chain = next;
        }
        assert_eq!(chain.depth(), MAX_SEGMENT_DEPTH);
        assert_eq!(chain.iter_flat().count(), MAX_SEGMENT_DEPTH + 1);
        drop(chain);
    }

    /// Chuỗi `depth` segment lồng nhau dựng qua `push_segment`, segment trong cùng chứa `leaf`.
    fn segment_chain(depth: usize, leaf: DisplayList) -> DisplayList {
        let mut chain = leaf;
        for key in 0..depth {
            let mut next = DisplayList::new();
            next.push_segment(seg(key as u64, chain));
            chain = next;
        }
        chain
    }

    fn text_leaf() -> DisplayList {
        let mut leaf = DisplayList::new();
        leaf.push_text(TextPrimitive::new(
            Point::new(0.0, 0.0),
            "a",
            Color::BLACK,
            TextStyle::new(12.0),
        ));
        leaf
    }

    /// Độ sâu bị kẹp LÚC DỰNG, segment, nhóm clip và viewport tính chung. Chuỗi đúng trần
    /// giữ nguyên; trần + 1 và 10 000 tầng còn đúng trần, chữ ở lá bị bỏ cùng tầng vượt trần, và list chứa
    /// tầng bị bỏ ghi đúng một (lệnh ngoài cùng vượt trần). Mọi thao tác chạy trên luồng test (stack mặc
    /// định). Trước khi sửa, `loose_skeleton` (và `clone`) chuỗi viewport 200 000 tầng tràn stack 2 MiB.
    #[test]
    fn nesting_depth_is_clamped_when_the_list_is_built() {
        for (depth, kept) in [
            (MAX_SEGMENT_DEPTH - 1, true),
            (MAX_SEGMENT_DEPTH, true),
            (MAX_SEGMENT_DEPTH + 1, false),
            (10_000, false),
        ] {
            let a = segment_chain(depth, text_leaf());
            assert_eq!(a.depth(), depth.min(MAX_SEGMENT_DEPTH), "độ sâu {depth}");
            assert_eq!(a.has_text(), kept, "độ sâu {depth}: chữ ở lá");
            assert_eq!(too_deep_total(&a), usize::from(!kept), "độ sâu {depth}");
            let b = a.clone();
            assert!(a == b);
            assert_eq!(a.loose_skeleton().depth(), 0);
            assert!(!format!("{a:?}").is_empty());
        }
        // Viewport và nhóm clip là tầng lồng như segment: chuỗi trộn ba loại cũng dừng ở trần, kể cả
        // chuỗi viewport thuần (bộ vẽ chỉ vẽ một tầng viewport, nhưng list vẫn dựng được).
        let viewports = |n: usize| {
            let mut list = text_leaf();
            for _ in 0..n {
                let mut next = DisplayList::new();
                next.push_viewport(ViewportPrimitive::new(rect(10.0, 10.0), Color::BLACK, list));
                list = next;
            }
            list
        };
        for n in [MAX_SEGMENT_DEPTH, MAX_SEGMENT_DEPTH + 1, 200_000] {
            let list = viewports(n);
            assert_eq!(list.depth(), MAX_SEGMENT_DEPTH);
            assert_eq!(too_deep_total(&list), usize::from(n > MAX_SEGMENT_DEPTH));
            let skeleton = list.loose_skeleton();
            assert!(skeleton == list && skeleton.clone() == list);
        }
        let mut mixed = text_leaf();
        for level in 0..3 * MAX_SEGMENT_DEPTH {
            let mut next = DisplayList::new();
            match level % 3 {
                0 => next.push_viewport(ViewportPrimitive::new(
                    rect(10.0, 10.0),
                    Color::BLACK,
                    mixed,
                )),
                1 => next.push_clip(clip_of(mixed).expect("độ sâu clip 1 trong mỗi viewport")),
                _ => next.push_segment(seg(level as u64, mixed)),
            }
            mixed = next;
        }
        assert_eq!(mixed.depth(), MAX_SEGMENT_DEPTH);
        assert!(!mixed.has_text());
        // Segment 32 tầng chứa viewport chứa chuỗi segment: tính chung, viewport không tính lại từ 0.
        let mut outer = DisplayList::new();
        outer.push_viewport(ViewportPrimitive::new(
            rect(10.0, 10.0),
            Color::BLACK,
            segment_chain(MAX_SEGMENT_DEPTH, text_leaf()),
        ));
        let outer = segment_chain(MAX_SEGMENT_DEPTH / 2, outer);
        assert_eq!(outer.depth(), MAX_SEGMENT_DEPTH);
        assert!(!outer.has_text());
        assert_eq!(too_deep_total(&outer), 1);
    }

    /// Kẹp một `Arc` dùng chung không đổi chỗ khác dùng cùng `Arc`: chỗ nông giữ nguyên nội dung, chỗ sâu
    /// nhận bản chép đã kẹp.
    #[test]
    fn clamping_a_shared_segment_leaves_other_uses_intact() {
        let shared = Arc::new(segment_chain(MAX_SEGMENT_DEPTH - 1, text_leaf()));
        let mut shallow = DisplayList::new();
        shallow.push_segment(SegmentPrimitive::new(SegmentKey(1), Arc::clone(&shared)));
        let deep = segment_chain(5, shallow.clone());
        assert!(shallow.has_text() && !deep.has_text());
        assert_eq!(
            (shallow.depth(), deep.depth()),
            (MAX_SEGMENT_DEPTH, MAX_SEGMENT_DEPTH)
        );
        assert!(shared.has_text());
        let Some(Primitive::Segment(s)) = shallow.iter().next() else {
            panic!("segment");
        };
        assert!(
            Arc::ptr_eq(s.content(), &shared),
            "chỗ nông vẫn dùng đúng `Arc` cũ"
        );
    }

    /// Đặt một đột biến độ sâu cho luồng này; khi bị huỷ (kể cả khi test panic) đặt lại `None`.
    struct MutationGuard;

    impl MutationGuard {
        fn set(m: DepthMutation) -> Self {
            DEPTH_MUTATION.with(|c| c.set(m));
            Self
        }
    }

    impl Drop for MutationGuard {
        fn drop(&mut self) {
            DEPTH_MUTATION.with(|c| c.set(DepthMutation::None));
        }
    }

    /// Số độ sâu tầng bọc của các list ngẫu nhiên: quanh trần và rất sâu.
    const LEVELS: [usize; 8] = [0, 1, 7, 63, 64, 65, 300, 3_000];

    /// Test thuộc tính: list ngẫu nhiên lồng sâu bất kỳ, dựng qua mọi đường công khai
    /// (`push`, mọi `push_*`, `Primitive` dựng sẵn, `ViewportPrimitive::content` sửa sau `new`, `Arc` nội
    /// dung dùng chung ghép vào nhiều chỗ, bản chép của list con) luôn có độ sâu thật (đo lại không đệ
    /// quy) `<= MAX_SEGMENT_DEPTH` và khớp `depth` lưu sẵn ở mọi list con; nội dung giữ lại và số lệnh bị bỏ
    /// đúng như mô hình tham chiếu không kẹp; và chép, so, in, huỷ, `has_text`, `loose_skeleton`,
    /// `iter_flat`, ghi và so damage (bộ vẽ CPU tham chiếu) đều chạy trên luồng test, stack mặc định.
    #[test]
    fn random_lists_of_any_depth_keep_the_depth_invariant() {
        use crate::damage::FrameEvents;
        use crate::gpu::damage_tests::{Model, Target, fresh_arcs};
        let target = Target {
            physical: (64, 48),
            scale: 1.0,
            clear: Color::BLACK,
        };
        for seed in 0..48_u64 {
            let levels = LEVELS[seed as usize % LEVELS.len()];
            let built = deep::random(9_400 + seed, levels);
            if let Err(e) = built.check() {
                panic!("hạt {seed}, {levels} tầng: {e}");
            }
            let list = &built.list;
            let copy = list.clone();
            assert!(copy == *list, "hạt {seed}");
            drop(copy);
            assert!(!format!("{list:?}").is_empty());
            let skeleton = list.loose_skeleton();
            deep::measured_depth(&skeleton).expect("bộ khung giữ bất biến");
            assert!(skeleton.iter().all(|p| !matches!(p, Primitive::Segment(_))));
            assert!(list.iter_flat().count() >= skeleton.iter_flat().count());
            let mut model = Model::default();
            let none = FrameEvents::default();
            model.frame(list, None, target, none);
            model.frame(&fresh_arcs(list), None, target, none);
            model.frame(list, None, target, none);
        }
    }

    /// Mỗi đột biến của quy tắc độ sâu (bỏ kẹp ở viewport, đếm viewport riêng, một
    /// đường xây không qua kẹp, một tầng lồng không được đếm) làm phép kiểm của test thuộc tính đỏ ở ít
    /// nhất một hạt, trong khi mọi hạt đó qua khi không đột biến. Chỉ dựng và đo (không đệ quy), số tầng
    /// vừa phải để list đột biến vẫn huỷ an toàn.
    #[test]
    fn depth_mutations_are_caught_by_the_property_check() {
        for seed in 0..64_u64 {
            if let Err(e) = deep::random(7_100 + seed, 150).check() {
                panic!("hạt {seed} đỏ cả khi không đột biến: {e}");
            }
        }
        for mutation in [
            DepthMutation::ViewportNotClamped,
            DepthMutation::ViewportCountedApart,
            DepthMutation::SegmentBypassesPush,
            DepthMutation::ClipNotCounted,
        ] {
            let _mutation = MutationGuard::set(mutation);
            let caught = (0..64_u64).find_map(|seed| {
                deep::random(7_100 + seed, 150)
                    .check()
                    .err()
                    .map(|e| (seed, e))
            });
            let Some((seed, error)) = caught else {
                panic!("{mutation:?}: không hạt nào bắt được");
            };
            eprintln!("MUTATION {mutation:?}: hạt {seed}: {error}");
        }
    }

    /// Segment không tạo clip: clip bên trong segment tính độ sâu như clip đặt tại chỗ, nên giới hạn
    /// `MAX_CLIP_DEPTH` vẫn giữ khi segment nằm giữa các nhóm clip.
    #[test]
    fn clip_depth_counts_through_segments() {
        let mut group = clip_of(DisplayList::new()).expect("depth 1");
        for _ in 2..MAX_CLIP_DEPTH {
            let mut list = DisplayList::new();
            list.push_clip(group);
            group = clip_of(list).expect("clip");
        }
        // Độ sâu MAX - 1 bọc trong hai tầng segment.
        let mut inner = DisplayList::new();
        inner.push_clip(group);
        let mut outer = DisplayList::new();
        outer.push_segment(seg(1, inner));
        let mut list = DisplayList::new();
        list.push_segment(seg(2, outer));
        let at_limit = clip_of(list).expect("đúng MAX_CLIP_DEPTH");
        assert_eq!(at_limit.depth, MAX_CLIP_DEPTH);
        let mut list = DisplayList::new();
        list.push_segment(seg(3, {
            let mut l = DisplayList::new();
            l.push_clip(at_limit);
            l
        }));
        assert!(matches!(clip_of(list), Err(Error::InvalidClip(_))));
    }

    #[test]
    fn segment_equality_is_key_and_pointer_or_content() {
        let mut nan = DisplayList::new();
        nan.push_rect(RectPrimitive::new(
            Rect::new(Point::new(f32::NAN, 0.0), Size::new(1.0, 1.0)),
            Color::BLACK,
        ));
        let shared = Arc::new(nan.clone());
        let a = SegmentPrimitive::new(SegmentKey(1), Arc::clone(&shared));
        let b = SegmentPrimitive::new(SegmentKey(1), Arc::clone(&shared));
        assert_eq!(a, b, "cùng con trỏ thì bằng, kể cả nội dung có NaN");
        assert_ne!(
            a,
            SegmentPrimitive::new(SegmentKey(1), nan),
            "NaN khác con trỏ thì khác"
        );
        assert_ne!(a, SegmentPrimitive::new(SegmentKey(2), Arc::clone(&shared)));
        let mut one = DisplayList::new();
        one.push_rect(rect_at(1.0));
        assert_eq!(
            seg(5, one.clone()),
            seg(5, one),
            "khác con trỏ, nội dung bằng nhau"
        );
    }

    #[test]
    fn has_text_sees_through_segments() {
        let mut content = DisplayList::new();
        content.push_text(TextPrimitive::new(
            Point::new(0.0, 0.0),
            "a",
            Color::BLACK,
            TextStyle::new(12.0),
        ));
        let mut list = DisplayList::new();
        list.push_segment(seg(1, content));
        assert!(list.has_text());
    }

    /// Phần rời của gốc: bỏ segment ở mọi tầng clip, giữ cấu trúc clip và thứ tự.
    #[test]
    fn loose_skeleton_drops_segments_and_keeps_clips() {
        let mut in_clip = DisplayList::new();
        in_clip.push_segment(seg(1, DisplayList::new()));
        in_clip.push_rect(rect_at(1.0));
        let mut list = DisplayList::new();
        list.push_segment(seg(2, DisplayList::new()));
        list.push_rect(rect_at(0.0));
        list.push_clip(clip_of(in_clip).expect("clip"));
        let skeleton = list.loose_skeleton();
        let mut want_clip = DisplayList::new();
        want_clip.push_rect(rect_at(1.0));
        let mut want = DisplayList::new();
        want.push_rect(rect_at(0.0));
        want.push_clip(clip_of(want_clip).expect("clip"));
        assert_eq!(skeleton, want);
    }

    #[test]
    fn has_text_sees_through_clip_groups() {
        let mut content = DisplayList::new();
        content.push_text(TextPrimitive::new(
            Point::new(0.0, 0.0),
            "a",
            Color::BLACK,
            TextStyle::new(12.0),
        ));
        let mut list = DisplayList::new();
        list.push_clip(clip_of(content).expect("clip"));
        assert!(list.has_text());
    }
}

/// Chỉ test: sinh list ngẫu nhiên lồng sâu tuỳ ý qua mọi đường dựng công khai, kèm mô hình tham chiếu
/// KHÔNG kẹp, để kiểm bất biến độ sâu (test thuộc tính). Mọi phép duyệt ở đây không đệ quy.
#[cfg(test)]
pub(crate) mod deep {
    use std::sync::Arc;

    use super::*;
    use crate::geometry::{Point, Size};
    use crate::text::TextStyle;

    /// splitmix64 (như `damage::model::Rng`, chép lại để `display_list` không phụ thuộc `damage`).
    struct Rng(u64);

    impl Rng {
        fn next_u64(&mut self) -> u64 {
            self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = self.0;
            z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^ (z >> 31)
        }

        /// Số nguyên trong `[0, n)`; `n = 0` cho 0.
        fn below(&mut self, n: usize) -> usize {
            if n == 0 {
                0
            } else {
                (self.next_u64() % n as u64) as usize
            }
        }

        /// `true` với xác suất `num / den`.
        fn chance(&mut self, num: u64, den: u64) -> bool {
            self.next_u64() % den < num
        }
    }

    /// Loại một nút của mô hình tham chiếu; lá mang mã riêng (ghi trong toạ độ hình hoặc nội dung chữ).
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Kind {
        Rect(u32),
        Text(u32),
        Segment,
        Clip,
        Viewport,
        /// Lớp (mô hình mở rộng thêm nút lớp).
        Layer,
    }

    /// Một mục của chữ ký duyệt theo thứ tự vẽ: lá, mở lệnh lồng, đóng lệnh lồng.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Token {
        Leaf(Kind),
        Open(Kind),
        Close,
    }

    /// Mô hình tham chiếu dạng kho (huỷ không đệ quy): `lists[i]` là các nút của list `i` theo thứ tự vẽ;
    /// nút là `(loại, list nội dung)` (`usize::MAX` cho lá). List con ghép vào nhiều chỗ là cùng chỉ số.
    #[derive(Default)]
    struct Reference {
        nodes: Vec<(Kind, usize)>,
        lists: Vec<Vec<usize>>,
    }

    /// List đã dựng, cùng mô hình tham chiếu và chỉ số list gốc trong mô hình.
    pub(crate) struct Built {
        pub(crate) list: DisplayList,
        reference: Reference,
        root: usize,
    }

    /// Kết quả mong đợi của mô hình (bỏ mọi nút sâu hơn trần tính từ gốc).
    pub(crate) struct Expected {
        tokens: Vec<Token>,
        /// Số nút lồng ở đúng độ sâu trần + 1 (lệnh ngoài cùng vượt trần) trong cả cây.
        pub(crate) too_deep: usize,
        /// Như trên nhưng chỉ phần bộ vẽ duyệt (list có không quá một viewport tổ tiên, và không nằm trong lớp:
        /// bộ vẽ lớp đếm riêng).
        pub(crate) drawn_too_deep: usize,
        /// Có chữ trong phần giữ lại (kể cả viewport lồng viewport, như `DisplayList::has_text`).
        pub(crate) has_text: bool,
    }

    impl Built {
        /// Kết quả mong đợi theo mô hình tham chiếu.
        pub(crate) fn expected(&self) -> Expected {
            let r = &self.reference;
            let mut out = Expected {
                tokens: Vec::new(),
                too_deep: 0,
                drawn_too_deep: 0,
                has_text: false,
            };
            // (list, vị trí kế tiếp, độ sâu của list, số viewport tổ tiên, có lớp tổ tiên)
            let mut stack = vec![(self.root, 0_usize, 0_usize, 0_usize, false)];
            while let Some(top) = stack.last_mut() {
                let (list, at, depth, viewports, in_layer) = *top;
                let Some(&node) = r.lists[list].get(at) else {
                    stack.pop();
                    out.tokens.push(Token::Close);
                    continue;
                };
                top.1 += 1;
                let (kind, content) = r.nodes[node];
                let drawn = viewports <= 1 && !in_layer;
                match kind {
                    Kind::Rect(_) | Kind::Text(_) => {
                        out.tokens.push(Token::Leaf(kind));
                        out.has_text |= matches!(kind, Kind::Text(_));
                    }
                    _ if depth + 1 > MAX_SEGMENT_DEPTH => {
                        out.too_deep += 1;
                        out.drawn_too_deep += usize::from(drawn);
                    }
                    _ => {
                        out.tokens.push(Token::Open(kind));
                        let inside = viewports + usize::from(kind == Kind::Viewport);
                        let layered = in_layer || kind == Kind::Layer;
                        stack.push((content, 0, depth + 1, inside, layered));
                    }
                }
            }
            out
        }

        /// Kiểm list theo bất biến và theo mô hình: độ sâu thật (đo lại) `<= MAX_SEGMENT_DEPTH` và khớp
        /// `depth` lưu sẵn ở mọi list con; nội dung giữ lại, tổng số lệnh bị kẹp và `has_text` khớp mô hình.
        pub(crate) fn check(&self) -> Result<(), String> {
            measured_depth(&self.list)?;
            let expected = self.expected();
            if tokens(&self.list) != expected.tokens {
                return Err("nội dung giữ lại khác mô hình (bỏ nút sâu hơn trần từ gốc)".into());
            }
            let too_deep = too_deep_total(&self.list);
            if too_deep != expected.too_deep {
                return Err(format!(
                    "số lệnh bị kẹp {too_deep}, mô hình {}",
                    expected.too_deep
                ));
            }
            if self.list.has_text() != expected.has_text {
                return Err(format!("has_text khác mô hình ({})", expected.has_text));
            }
            Ok(())
        }
    }

    /// Nội dung lồng của một lệnh, đọc thẳng trường (không qua `Primitive::nested`).
    fn content_of(primitive: &Primitive) -> Option<(Kind, &DisplayList)> {
        match primitive {
            Primitive::Segment(s) => Some((Kind::Segment, &*s.content)),
            Primitive::Clip(g) => Some((Kind::Clip, &*g.content)),
            Primitive::Viewport(v) => Some((Kind::Viewport, &*v.content)),
            Primitive::Layer(l) => Some((Kind::Layer, &*l.content)),
            Primitive::Rect(_)
            | Primitive::Text(_)
            | Primitive::Path(_)
            | Primitive::Image(_)
            | Primitive::Quads(_) => None,
            Primitive::Scene3d(_) => None,
        }
    }

    /// Độ sâu clip của một list theo giá trị lưu sẵn của các lệnh con (đọc thẳng trường, không qua
    /// `DisplayList::max_clip_depth`): nhóm clip, segment và lớp; viewport có clip stack riêng.
    fn stored_clip_depth(list: &DisplayList) -> ClipDepths {
        let stored = |p: &Primitive| match p {
            Primitive::Clip(g) => (g.depth, g.rounded_depth),
            Primitive::Segment(s) => (s.clip_depths.all, s.clip_depths.rounded),
            Primitive::Layer(l) => (l.clip_depths.all, l.clip_depths.rounded),
            _ => (0, 0),
        };
        let stored: Vec<_> = list.primitives.iter().map(stored).collect();
        ClipDepths {
            all: stored.iter().map(|d| d.0).max().unwrap_or(0),
            rounded: stored.iter().map(|d| d.1).max().unwrap_or(0),
        }
    }

    /// Độ sâu lồng thật của `list` (mọi lệnh lồng tính một tầng), đo bằng duyệt không đệ quy và không
    /// đọc `depth` lưu sẵn; lỗi nếu vượt trần hoặc `depth` lưu sẵn của một list con khác quy tắc đếm.
    /// Cùng lượt kiểm theo quy nạp (mỗi list so với giá trị lưu sẵn của list con, đọc thẳng
    /// trường) độ sâu lớp (lớp cộng một; xuyên clip, segment, viewport), số lớp (bão hoà), độ sâu lớp
    /// `<= MAX_LAYER_DEPTH`, và độ sâu clip lưu sẵn của nhóm clip, segment, lớp (xuyên segment và lớp).
    pub(crate) fn measured_depth(list: &DisplayList) -> Result<usize, String> {
        let mut deepest = 0;
        let mut pending = vec![(list, 0_usize)];
        while let Some((list, depth)) = pending.pop() {
            let (mut local, mut layers) = (0, 0);
            let (mut count, mut backdrops) = (0_u32, 0_u32);
            for primitive in &list.primitives {
                let Some((kind, content)) = content_of(primitive) else {
                    continue;
                };
                deepest = deepest.max(depth + 1);
                local = local.max(1 + content.depth);
                let is_layer = usize::from(kind == Kind::Layer);
                layers = layers.max(is_layer + content.layer_depth);
                count = count
                    .saturating_add(is_layer as u32)
                    .saturating_add(content.layer_count);
                let own = matches!(primitive, Primitive::Layer(l) if l.backdrop().is_some());
                backdrops = backdrops
                    .saturating_add(u32::from(own))
                    .saturating_add(content.backdrop_count);
                let clip = stored_clip_depth(content);
                let stored = match primitive {
                    Primitive::Clip(g) => {
                        let rounded = matches!(g.shape, ClipShape::RoundedRect { .. });
                        let stored = ClipDepths {
                            all: g.depth,
                            rounded: g.rounded_depth,
                        };
                        let want = ClipDepths {
                            all: 1 + clip.all,
                            rounded: usize::from(rounded) + clip.rounded,
                        };
                        Some((stored, want))
                    }
                    Primitive::Segment(s) => Some((s.clip_depths, clip)),
                    Primitive::Layer(l) => {
                        if l.depth != 1 + content.layer_depth {
                            return Err(format!(
                                "độ sâu lớp lưu sẵn của lớp {} khác 1 + {} ở độ sâu {depth}",
                                l.depth, content.layer_depth
                            ));
                        }
                        Some((l.clip_depths, clip))
                    }
                    _ => None,
                };
                if let Some((stored, want)) = stored
                    && stored != want
                {
                    return Err(format!(
                        "độ sâu clip lưu sẵn {stored:?} khác quy tắc đếm {want:?} ({kind:?}, độ sâu {depth})"
                    ));
                }
                pending.push((content, depth + 1));
            }
            if local != list.depth {
                return Err(format!(
                    "depth lưu sẵn {} khác quy tắc đếm {local} ở độ sâu {depth}",
                    list.depth
                ));
            }
            if layers != list.layer_depth || layers > layer::MAX_LAYER_DEPTH {
                return Err(format!(
                    "layer_depth lưu sẵn {} khác quy tắc đếm {layers} (trần {}) ở độ sâu {depth}",
                    list.layer_depth,
                    layer::MAX_LAYER_DEPTH
                ));
            }
            if count != list.layer_count {
                return Err(format!(
                    "layer_count lưu sẵn {} khác quy tắc đếm {count} ở độ sâu {depth}",
                    list.layer_count
                ));
            }
            if backdrops != list.backdrop_count {
                return Err(format!(
                    "backdrop_count lưu sẵn {} khác quy tắc đếm {backdrops} ở độ sâu {depth}",
                    list.backdrop_count
                ));
            }
        }
        if deepest > MAX_SEGMENT_DEPTH {
            return Err(format!(
                "độ sâu thật {deepest} vượt trần {MAX_SEGMENT_DEPTH}"
            ));
        }
        Ok(deepest)
    }

    /// Tổng `too_deep` của list và mọi list con (kể cả nội dung viewport lồng).
    pub(crate) fn too_deep_total(list: &DisplayList) -> usize {
        let mut total = 0;
        let mut pending = vec![list];
        while let Some(list) = pending.pop() {
            total += list.too_deep;
            pending.extend(
                list.primitives
                    .iter()
                    .filter_map(|p| content_of(p).map(|c| c.1)),
            );
        }
        total
    }

    /// Chữ ký của list theo thứ tự vẽ (như `Built::expected`).
    fn tokens(list: &DisplayList) -> Vec<Token> {
        let mut out = Vec::new();
        let mut stack = vec![list.primitives.iter()];
        while let Some(top) = stack.last_mut() {
            let Some(primitive) = top.next() else {
                stack.pop();
                out.push(Token::Close);
                continue;
            };
            match (primitive, content_of(primitive)) {
                (_, Some((kind, content))) => {
                    out.push(Token::Open(kind));
                    stack.push(content.primitives.iter());
                }
                (Primitive::Rect(r), None) => {
                    out.push(Token::Leaf(Kind::Rect(r.rect.origin.x as u32)))
                }
                (Primitive::Text(t), None) => {
                    let id = t.text.trim_start_matches('t').parse().unwrap_or(u32::MAX);
                    out.push(Token::Leaf(Kind::Text(id)));
                }
                _ => unreachable!("lệnh lá chỉ có hình và chữ"),
            }
        }
        out
    }

    /// Một list đang dựng và chỉ số list tương ứng trong mô hình.
    type Pair = (DisplayList, usize);

    struct Gen {
        rng: Rng,
        reference: Reference,
        next_id: u32,
        /// Bọc bằng lớp được không. `false`: không rút thêm số ngẫu nhiên nào, nên luồng số và list
        /// của `random` giữ nguyên như trước khi có lớp.
        layers: bool,
    }

    impl Gen {
        fn list(&mut self) -> Pair {
            self.reference.lists.push(Vec::new());
            (DisplayList::new(), self.reference.lists.len() - 1)
        }

        fn record(&mut self, outer: &Pair, kind: Kind, content: usize) {
            self.reference.nodes.push((kind, content));
            let node = self.reference.nodes.len() - 1;
            self.reference.lists[outer.1].push(node);
        }

        /// Không, một hoặc hai lá (hình, hoặc chữ với xác suất 1/4).
        fn leaves(&mut self, outer: &mut Pair) {
            for _ in 0..self.rng.below(3) {
                self.next_id += 1;
                let id = self.next_id;
                let kind = if self.rng.chance(1, 4) {
                    outer.0.push_text(TextPrimitive::new(
                        Point::new(1.0, 1.0),
                        format!("t{id}"),
                        Color::WHITE,
                        TextStyle::new(10.0),
                    ));
                    Kind::Text(id)
                } else {
                    outer.0.push_rect(RectPrimitive::new(
                        Rect::new(Point::new(id as f32, 1.0), Size::new(1.0, 1.0)),
                        Color::WHITE,
                    ));
                    Kind::Rect(id)
                };
                self.record(outer, kind, usize::MAX);
            }
        }

        /// Bọc `inner` vào `outer` bằng một lệnh lồng, qua một đường dựng chọn ngẫu nhiên.
        fn wrap(&mut self, outer: &mut Pair, inner: Pair) {
            let (list, at) = inner;
            // Lớp (chỉ khi bật), trong trần lớp để `LayerPrimitive::new` luôn `Ok`: qua `Arc` mới hoặc list.
            if self.layers && self.rng.chance(1, 4) && list.layer_depth() < layer::MAX_LAYER_DEPTH {
                let layer = if self.rng.chance(1, 2) {
                    layer::LayerPrimitive::new(list)
                } else {
                    layer::LayerPrimitive::new(Arc::new(list))
                };
                let layer = layer
                    .expect("độ sâu lớp trong giới hạn")
                    .with_opacity(0.5)
                    .with_cache_hint(layer::CacheHint::Retain(SegmentKey(self.rng.next_u64())));
                outer.0.push(Primitive::Layer(layer));
                self.record(outer, Kind::Layer, at);
                return;
            }
            let key = SegmentKey(self.rng.next_u64());
            let area = Rect::new(Point::new(0.0, 0.0), Size::new(16.0, 16.0));
            // Clip phủ cả đích: bộ vẽ luôn đi vào nội dung nhóm.
            let clip =
                ClipShape::Rect(Rect::new(Point::new(0.0, 0.0), Size::new(4_096.0, 4_096.0)));
            let kind = match self.rng.below(7) {
                0 => {
                    outer.0.push_segment(SegmentPrimitive::new(key, list));
                    Kind::Segment
                }
                1 => {
                    let segment = SegmentPrimitive::new(key, Arc::new(list));
                    outer.0.push(Primitive::Segment(segment));
                    Kind::Segment
                }
                2 => {
                    outer
                        .0
                        .push_viewport(ViewportPrimitive::new(area, Color::BLACK, list));
                    Kind::Viewport
                }
                3 => {
                    // Trường công khai `content` sửa sau `new`, rồi thêm qua `push`.
                    let mut viewport =
                        ViewportPrimitive::new(area, Color::BLACK, DisplayList::new());
                    viewport.content = Box::new(list);
                    outer.0.push(Primitive::Viewport(viewport));
                    Kind::Viewport
                }
                _ if list.max_clip_depth() < MAX_CLIP_DEPTH => {
                    let group = ClipGroup::new(clip, list).expect("độ sâu clip trong giới hạn");
                    if self.rng.chance(1, 2) {
                        outer.0.push_clip(group);
                    } else {
                        outer.0.push(Primitive::Clip(group));
                    }
                    Kind::Clip
                }
                _ => {
                    outer.0.push_segment(SegmentPrimitive::new(key, list));
                    Kind::Segment
                }
            };
            self.record(outer, kind, at);
        }

        /// Chuỗi `levels` tầng bọc quanh lá ngẫu nhiên; mỗi tầng có thể thêm lá, ghép một list con dùng
        /// chung (`Arc` chung trong segment, hoặc bản chép trong viewport) từ `shared`.
        fn chain(&mut self, levels: usize, shared: &[(Arc<DisplayList>, usize)]) -> Pair {
            let mut inner = self.list();
            self.leaves(&mut inner);
            for _ in 0..levels {
                let mut outer = self.list();
                self.leaves(&mut outer);
                if !shared.is_empty() && self.rng.chance(1, 5) {
                    let (content, at) = &shared[self.rng.below(shared.len())];
                    let key = SegmentKey(self.rng.next_u64());
                    if self.rng.chance(1, 3) {
                        let area = Rect::new(Point::new(0.0, 0.0), Size::new(8.0, 8.0));
                        let copy = DisplayList::clone(content);
                        outer
                            .0
                            .push_viewport(ViewportPrimitive::new(area, Color::BLACK, copy));
                        self.record(&outer, Kind::Viewport, *at);
                    } else {
                        outer
                            .0
                            .push_segment(SegmentPrimitive::new(key, Arc::clone(content)));
                        self.record(&outer, Kind::Segment, *at);
                    }
                }
                self.wrap(&mut outer, inner);
                self.leaves(&mut outer);
                inner = outer;
            }
            inner
        }
    }

    /// List ngẫu nhiên (hạt `seed`): chuỗi `levels` tầng bọc (segment, nhóm clip, viewport trộn ngẫu
    /// nhiên), ghép thêm tối đa ba list con dùng chung (mỗi list tới 90 tầng, tự nó cũng có thể chạm trần).
    pub(crate) fn random(seed: u64, levels: usize) -> Built {
        generate(seed, levels, false)
    }

    /// Như [`random`], cộng lớp: mỗi tầng bọc là lớp với xác suất 1/4 khi còn trong
    /// `MAX_LAYER_DEPTH`. Luồng số khác `random` (cùng hạt cho list khác).
    pub(crate) fn random_with_layers(seed: u64, levels: usize) -> Built {
        generate(seed, levels, true)
    }

    fn generate(seed: u64, levels: usize, layers: bool) -> Built {
        let mut generator = Gen {
            rng: Rng(seed),
            reference: Reference::default(),
            next_id: 0,
            layers,
        };
        let mut shared = Vec::new();
        for _ in 0..generator.rng.below(4) {
            let depth = generator.rng.below(91);
            let (list, at) = generator.chain(depth, &[]);
            shared.push((Arc::new(list), at));
        }
        let (list, root) = generator.chain(levels, &shared);
        Built {
            list,
            reference: generator.reference,
            root,
        }
    }
}
