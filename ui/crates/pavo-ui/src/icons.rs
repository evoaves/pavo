//! A small icon set (experimental): each icon is a Unicode character, a few rectangles or a path, drawn into
//! `DisplayList`. An application that needs another one brings its own path: [`PathIcon`].
//!
//! How they are drawn:
//!
//! - **With text** (`Icon::glyph` is `Some`): a [`TextPrimitive`] centered in `rect` by **real text measurement**:
//!   the caller passes a [`TextMeasure`] (the same kind `Harness::with_measure` and layout use: `TextSystem`,
//!   `Context`, or [`crate::layouts::FixedAdvanceMeasure`] in tests) and the measured text box (width × height) is
//!   placed exactly in the middle of `rect`. Without a measurer a text icon cannot be drawn, so this parameter is
//!   required. If the measurement is not finite or negative, nothing is drawn. Glyph coverage depends on the machine's
//!   fonts (e.g. `⌕`, `⌘`, `◐` are not in every font): check with `TextSystem::validate` with the corresponding font
//!   configuration then read `GlyphReport::missing`.
//!   (The engine's `Diagnostics::glyphs_unsupported` counts color glyphs the rasterizer does not yet support, not
//!   missing glyphs.)
//! - **With a path** ([`Icon::Folder`], [`Icon::Reload`], [`Icon::Play`], [`Icon::Git`], [`Icon::ArrowUp`]): one path in
//!   one color, scaled to the largest square in the middle of `rect` and moved by a whole number of physical pixels.
//! - **With rectangles** ([`Icon::Plus`], [`Icon::Minus`], [`Icon::Menu`], [`Icon::More`], [`Icon::Split`]): every edge is on the physical pixel grid and inside
//!   `rect`, the stroke is `1.5 dp` thick rounded to a whole number of pixels (minimum 1), bars do not overlap; `Menu`
//!   keeps a minimum 1 pixel gap between bars. A `rect` containing less than one whole pixel in a direction draws
//!   nothing; `Plus` needs at least 3 pixels in each direction (the stroke shrinks so there are always four distinct
//!   arms, each at least 1 pixel long), `Menu` needs a height of at least 5 pixels (three 1 pixel bars and two gaps);
//!   `More` and `Split` need at least 5 pixels. Anything smaller draws nothing instead of a solid block that is no longer
//!   the sign. The characters `+` and `≡` are thin and uneven across fonts, so text is not used for them.
//!
//! An icon **must not be the only signal** of a state (WCAG 1.4.1): each icon has an [`Icon::label`] as a
//! readable name and state icons have different names. But `Icon::paint` / `Icon::paint_scaled` only emit
//! primitives for the icon shape and do NOT draw or read `label()` themselves: the caller is responsible for pairing
//! the icon with a text label (or an accessible name for screen readers) and with a non-color state signal, especially
//! when showing a state icon on its own.

use std::sync::LazyLock;

use crate::engine::display_list::{DisplayList, PathPrimitive, RectPrimitive, TextPrimitive};
use crate::engine::geometry::{Color, Point, Rect, Size, Zoom};
use crate::engine::graphics::path::{
    FillRule, LineJoin, Path, PathBuilder, PathStyle, StrokeStyle,
};
use crate::engine::text::TextStyle;
use crate::host::TextMeasure;
use crate::layout_types::MAX_DIMENSION;
use crate::themes::Theme;

/// Bề dày nét vẽ bằng hình chữ nhật (dp), trước khi làm tròn thành pixel vật lý.
const STROKE_DP: f32 = 1.5;

/// Tỉ lệ cỡ chữ của icon bằng chữ so với cạnh ngắn của `rect`: chừa chỗ cho khoảng trống trên/dưới của dòng.
const GLYPH_FONT_RATIO: f32 = 0.75;

/// Cạnh của dấu `+` và `≡` so với cạnh ngắn của `rect` (10 dp trong ô 16 dp).
const MARK_RATIO: f32 = 0.625;

/// Khoảng cách từ tâm tới thanh trên/dưới của `≡`, so với cạnh ngắn của `rect` (4 dp trong ô 16 dp).
const MENU_STEP_RATIO: f32 = 0.25;

/// Chiều cao tối thiểu (pixel) để vẽ `≡`: ba thanh 1 pixel và hai khe 1 pixel.
const MENU_MIN_PX: f32 = 5.0;

/// Cạnh tối thiểu (pixel) để vẽ `+`: nét 1 pixel và mỗi nhánh dài ít nhất 1 pixel mỗi phía.
const PLUS_MIN_PX: f32 = 3.0;

/// Cạnh một chấm và bước giữa hai chấm của `⋯`, so với cạnh ngắn của `rect` (2,5 dp và 5 dp trong ô 16 dp).
const DOT_RATIO: f32 = 0.156_25;
const DOT_STEP_RATIO: f32 = 0.312_5;

/// Cạnh khung của [`Icon::Split`], so với cạnh ngắn của `rect` (12 dp trong ô 16 dp).
const FRAME_RATIO: f32 = 0.75;

/// Bề rộng tối thiểu (pixel) để vẽ ba chấm (ba chấm 1 pixel, hai khe) và khung chia đôi (ba nét 1 pixel, hai khe).
const THREE_PARTS_MIN_PX: f32 = 5.0;

/// Cạnh ô của các icon dựng sẵn vẽ bằng path.
const SHAPE_SIDE: f32 = 16.0;

/// Experimental: An icon of the application: one path in a square box, drawn in one color.
///
/// The coordinates of the path go from (0, 0) to (`side`, `side`), with y pointing down. The icon is scaled from that box to
/// its place, stroke width included, and sharp at every scale of the window. The color comes from where it is used, such as
/// the text color of the theme for an [`IconButton`](crate::widgets::icon_button::IconButton). An icon with several parts is
/// one path with several `move_to`. What lies outside the box is drawn too, so leave room for half a stroke at the edges.
///
/// Build it once and keep a clone in the state of the application: the renderer keeps the shape of a path it has seen, and a
/// path that is built again for each `view` is a new one for it.
///
/// **Slanted and curved edges are jagged by default**, which shows most on thin lines at the size of an icon, because a
/// window takes one sample for each pixel. To make them smooth, open the window with
/// [`Msaa::Auto`](crate::engine::graphics::msaa::Msaa::Auto):
/// [`WindowConfig::with_msaa`](crate::engine::platform::WindowConfig::with_msaa), or `Application::msaa` in the SDK. It holds
/// for the whole window, costs memory of the GPU while a path is drawn, and a GPU that cannot take four samples is an error
/// when the window opens.
///
/// ```
/// use pavo_ui::engine::geometry::Point;
/// use pavo_ui::engine::graphics::path::{PathBuilder, StrokeStyle};
/// use pavo_ui::icons::PathIcon;
///
/// // A slash in a box of 24 x 24.
/// let path = PathBuilder::new()
///     .move_to(Point::new(7.0, 20.0))
///     .line_to(Point::new(17.0, 4.0))
///     .finish()?;
/// let slash = PathIcon::stroke(path, StrokeStyle::new(2.0)?, 24.0);
/// # Ok::<(), pavo_ui::engine::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
pub struct PathIcon {
    path: Path,
    style: PathStyle,
    side: f32,
}

impl PathIcon {
    /// Experimental: An icon that fills the inside of `path`, in a box of `side` x `side`. A `side` that is not finite or
    /// not above 0 draws nothing.
    #[must_use]
    pub fn fill(path: Path, rule: FillRule, side: f32) -> Self {
        Self {
            path,
            style: PathStyle::Fill(rule),
            side,
        }
    }

    /// Experimental: An icon that draws along `path`; `style.width` is in the units of the box. See [`PathIcon::fill`].
    #[must_use]
    pub fn stroke(path: Path, style: StrokeStyle, side: f32) -> Self {
        Self {
            path,
            style: PathStyle::Stroke(style),
            side,
        }
    }

    /// Icon trong hình vuông lớn nhất ở giữa `rect`, dời cho gốc ô nằm trên lưới pixel vật lý (cạnh thẳng ở toạ độ chẵn
    /// của ô không nhoè thêm). `None` khi ô, `rect` hay `scale` không dùng được.
    pub(crate) fn place(&self, rect: Rect, color: Color, scale: f32) -> Option<PathPrimitive> {
        let side = rect.size.width.min(rect.size.height);
        let factor = side / self.side;
        let usable = |v: f32| v.is_finite() && v > 0.0;
        if ![self.side, side, scale, factor].into_iter().all(usable) {
            return None;
        }
        let snap = |start: f32, room: f32| ((start + (room - side) / 2.0) * scale).round() / scale;
        let offset = Point::new(
            snap(rect.origin.x, rect.size.width),
            snap(rect.origin.y, rect.size.height),
        );
        if !(offset.x.is_finite() && offset.y.is_finite()) {
            return None;
        }
        let path = self.path.clone();
        let primitive = match self.style {
            PathStyle::Fill(rule) => PathPrimitive::fill(path, rule, color),
            PathStyle::Stroke(style) => PathPrimitive::stroke(path, style, color),
            // Kiểu mở của engine; hàm dựng chỉ tạo hai kiểu trên.
            _ => return None,
        };
        Some(primitive.with_zoom(Zoom::new(factor)).with_offset(offset))
    }
}

/// Hình của icon dựng sẵn, dựng **một lần** để engine giữ được lưới của nó. `None` không xảy ra (toạ độ là hằng số hợp lệ;
/// test vẽ mọi icon), nhưng thư viện không panic vì một icon.
pub(crate) type Shape = LazyLock<Option<PathIcon>>;

static FOLDER: Shape = LazyLock::new(|| {
    let mut path = PathBuilder::new();
    polygon(
        &mut path,
        &[
            (2.25, 3.75),
            (6.25, 3.75),
            (7.75, 5.5),
            (13.75, 5.5),
            (13.75, 12.75),
            (2.25, 12.75),
        ],
    );
    outline(&path)
});

static PLAY: Shape = LazyLock::new(|| {
    let mut path = PathBuilder::new();
    polygon(&mut path, &[(5.0, 3.25), (12.75, 8.0), (5.0, 12.75)]);
    solid(&path)
});

static ARROW_UP: Shape = LazyLock::new(|| {
    let mut path = PathBuilder::new();
    polygon(
        &mut path,
        &[
            (8.0, 2.5),
            (12.53, 7.03),
            (11.47, 8.09),
            (8.75, 5.37),
            (8.75, 13.0),
            (7.25, 13.0),
            (7.25, 5.37),
            (4.53, 8.09),
            (3.47, 7.03),
        ],
    );
    solid(&path)
});

/// Vành hở từ 20° quay theo chiều kim đồng hồ 290°, đầu mũi tên ở cuối; một đường viền duy nhất.
static RELOAD: Shape = LazyLock::new(|| {
    let center = Point::new(8.0, 8.0);
    let mut path = PathBuilder::new();
    path.move_to(on_circle(center, 5.75, 20.0));
    arc_to(&mut path, center, 5.75, 20.0, 290.0);
    path.line_to(Point::new(12.82, 2.25))
        .line_to(Point::new(13.97, 6.48))
        .line_to(Point::new(9.61, 6.08))
        .line_to(on_circle(center, 4.25, 310.0));
    arc_to(&mut path, center, 4.25, 310.0, -290.0);
    path.close();
    solid(&path)
});

/// Ba commit là ba vòng tròn. Các nét dừng ở mép vòng và mép thân, không chồng nhau: màu mờ vẫn đều.
static GIT: Shape = LazyLock::new(|| {
    let mut path = PathBuilder::new();
    for (x, y) in [(4.5, 3.75), (4.5, 12.25), (11.5, 3.75)] {
        let center = Point::new(x, y);
        path.move_to(on_circle(center, 1.75, 0.0));
        arc_to(&mut path, center, 1.75, 0.0, 360.0);
        path.close();
    }
    path.move_to(Point::new(4.5, 6.25))
        .line_to(Point::new(4.5, 9.75))
        .move_to(Point::new(11.5, 6.25))
        .cubic_to(
            Point::new(11.5, 8.0),
            Point::new(10.5, 8.5),
            Point::new(8.5, 8.5),
        )
        .line_to(Point::new(5.25, 8.5));
    outline(&path)
});

/// Hai tờ giấy: tờ trước, và phần của tờ sau không bị nó che. Của nút chép, không phải một [`Icon`].
pub(crate) static COPY: Shape = LazyLock::new(|| {
    let mut path = PathBuilder::new();
    polygon(
        &mut path,
        &[(5.75, 5.75), (13.25, 5.75), (13.25, 13.25), (5.75, 13.25)],
    );
    path.move_to(Point::new(4.0, 10.25))
        .line_to(Point::new(2.75, 10.25))
        .line_to(Point::new(2.75, 2.75))
        .line_to(Point::new(10.25, 2.75))
        .line_to(Point::new(10.25, 4.0));
    outline(&path)
});

/// Dấu tick của nút chép sau khi chép được, không phải một [`Icon`].
pub(crate) static CHECK: Shape = LazyLock::new(|| {
    let mut path = PathBuilder::new();
    path.move_to(Point::new(3.0, 8.5))
        .line_to(Point::new(6.25, 11.75))
        .line_to(Point::new(13.0, 4.5));
    outline(&path)
});

fn polygon(path: &mut PathBuilder, points: &[(f32, f32)]) {
    for (i, &(x, y)) in points.iter().enumerate() {
        let p = Point::new(x, y);
        if i == 0 {
            path.move_to(p);
        } else {
            path.line_to(p);
        }
    }
    path.close();
}

/// Điểm ở góc `degrees` (0 là bên phải, tăng theo chiều kim đồng hồ vì y hướng xuống).
fn on_circle(center: Point, radius: f32, degrees: f32) -> Point {
    let (sin, cos) = degrees.to_radians().sin_cos();
    Point::new(center.x + radius * cos, center.y + radius * sin)
}

/// Cung từ góc `from`, quét `sweep` độ, bằng các đoạn cubic không quá 90°. Điểm hiện tại phải là đầu cung.
fn arc_to(path: &mut PathBuilder, center: Point, radius: f32, from: f32, sweep: f32) {
    let parts = (sweep.abs() / 90.0).ceil().max(1.0);
    let step = sweep / parts;
    let pull = radius * 4.0 / 3.0 * (step.to_radians() / 4.0).tan();
    for part in 0..parts as u32 {
        let start = from + step * part as f32;
        let end = start + step;
        let (a, b) = (
            on_circle(center, radius, start),
            on_circle(center, radius, end),
        );
        let (sin_a, cos_a) = start.to_radians().sin_cos();
        let (sin_b, cos_b) = end.to_radians().sin_cos();
        path.cubic_to(
            Point::new(a.x - pull * sin_a, a.y + pull * cos_a),
            Point::new(b.x + pull * sin_b, b.y - pull * cos_b),
            b,
        );
    }
}

fn solid(path: &PathBuilder) -> Option<PathIcon> {
    Some(PathIcon::fill(
        path.finish().ok()?,
        FillRule::NonZero,
        SHAPE_SIDE,
    ))
}

/// Nét dày bằng nét của các icon chữ nhật.
fn outline(path: &PathBuilder) -> Option<PathIcon> {
    let style = StrokeStyle::new(STROKE_DP).ok()?.with_join(LineJoin::Round);
    Some(PathIcon::stroke(path.finish().ok()?, style, SHAPE_SIDE))
}

/// Đặt một đoạn dài `len` (pixel, số nguyên) ở giữa `[lo, hi]` (pixel nguyên, `lo < hi`, hữu hạn và trong
/// `[-MAX_DIMENSION, MAX_DIMENSION]`): làm tròn vào lưới, kẹp để nằm trọn trong khoảng. Làm tròn trong toạ độ CỤC
/// BỘ của khoảng (gốc ở `lo`) rồi cộng `lo` lại: `f32::round` làm tròn nửa ra xa số 0 nên làm tròn trong toạ độ
/// toàn cục sẽ cho kết quả khác nhau khi dịch khoảng qua mốc 0; ở đây hình học tương đối so với `lo` bất biến khi
/// dịch cả ô đi một số nguyên pixel. Dùng `min`/`max` (không dùng `f32::clamp`, vốn panic khi cận đảo) nên không
/// bao giờ panic. Trả `(đầu, cuối)`.
fn place(len: f32, lo: f32, hi: f32) -> (f32, f32) {
    let span = hi - lo;
    let len = len.max(1.0).min(span);
    let offset = ((span - len) / 2.0).round().max(0.0).min(span - len);
    (lo + offset, lo + offset + len)
}

/// Declares `Icon` and `Icon::all` from ONE SAME variant list: adding a variant and forgetting `all` is impossible.
/// (`glyph` and `label` are exhaustive `match`es with no `_` arm, so forgetting them does not compile.)
macro_rules! define_icons {
    ($($(#[$meta:meta])* $name:ident,)+) => {
        /// Experimental: The icon's name in the temporary set.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum Icon {
            $($(#[$meta])* $name,)+
        }

        impl Icon {
            /// Experimental: Every icon of the set, in declaration order (for iteration in tests and sample sheets).
            /// Generated from the same list as `enum Icon` so it is always complete.
            #[must_use]
            pub fn all() -> &'static [Icon] {
                &[$(Icon::$name),+]
            }
        }
    };
}

define_icons! {
    /// Close (tab, dialog): `×`.
    Close,
    /// Add new: a plus sign drawn with rectangles.
    Plus,
    /// Open menu: three horizontal bars drawn with rectangles.
    Menu,
    /// Right arrow (collapsed group): `▸`.
    ChevronRight,
    /// Down arrow (expanded group): `▾`.
    ChevronDown,
    /// Search: `⌕`.
    Search,
    /// Command palette: `⌘`.
    Command,
    /// Working status: `●`.
    StatusWorking,
    /// Waiting-for-user status: `◐`.
    StatusWaiting,
    /// Done status: `✓`.
    StatusDone,
    /// Error status: `✕`.
    StatusError,
    /// Idle status: `○`.
    StatusIdle,
    /// Down arrow (scroll to the end): `↓`.
    ArrowDown,
    /// Folder.
    Folder,
    /// Remove one, or make smaller: a minus sign that lines up with [`Icon::Plus`].
    Minus,
    /// More commands: three dots in a row.
    More,
    /// Load again: an arrow that goes round.
    Reload,
    /// Run: a triangle that points to the right.
    Play,
    /// Split a pane: a frame with a line in the middle.
    Split,
    /// Git: a branch that leaves a line of commits.
    Git,
    /// Up arrow.
    ArrowUp,
}

impl Icon {
    /// Experimental: The 13 icons of version 1.0. The length is part of the type, so icons that came later are not in it;
    /// [`Icon::all`] has every one.
    pub const ALL: [Icon; 13] = [
        Icon::Close,
        Icon::Plus,
        Icon::Menu,
        Icon::ChevronRight,
        Icon::ChevronDown,
        Icon::Search,
        Icon::Command,
        Icon::StatusWorking,
        Icon::StatusWaiting,
        Icon::StatusDone,
        Icon::StatusError,
        Icon::StatusIdle,
        Icon::ArrowDown,
    ];

    /// Experimental: The icon's Unicode character; `None` if the icon is drawn with shapes (rectangles or a path).
    pub fn glyph(self) -> Option<&'static str> {
        match self {
            Icon::Close => Some("\u{00D7}"),
            Icon::ChevronRight => Some("\u{25B8}"),
            Icon::ChevronDown => Some("\u{25BE}"),
            Icon::Search => Some("\u{2315}"),
            Icon::Command => Some("\u{2318}"),
            Icon::StatusWorking => Some("\u{25CF}"),
            Icon::StatusWaiting => Some("\u{25D0}"),
            Icon::StatusDone => Some("\u{2713}"),
            Icon::StatusError => Some("\u{2715}"),
            Icon::StatusIdle => Some("\u{25CB}"),
            Icon::ArrowDown => Some("\u{2193}"),
            Icon::Plus
            | Icon::Menu
            | Icon::Folder
            | Icon::Minus
            | Icon::More
            | Icon::Reload
            | Icon::Play
            | Icon::Split
            | Icon::Git
            | Icon::ArrowUp => None,
        }
    }

    /// Hình của icon vẽ bằng path.
    fn shape(self) -> Option<&'static PathIcon> {
        let shape = match self {
            Icon::Folder => &FOLDER,
            Icon::Reload => &RELOAD,
            Icon::Play => &PLAY,
            Icon::Git => &GIT,
            Icon::ArrowUp => &ARROW_UP,
            _ => return None,
        };
        shape.as_ref()
    }

    /// Experimental: The icon's readable name (for screen readers and tooltips). All names differ; state icons differ
    /// by name, not only by color.
    pub fn label(self) -> &'static str {
        match self {
            Icon::Close => "Đóng",
            Icon::Plus => "Thêm",
            Icon::Menu => "Menu",
            Icon::ChevronRight => "Mở rộng",
            Icon::ChevronDown => "Thu gọn",
            Icon::Search => "Tìm kiếm",
            Icon::Command => "Bảng lệnh",
            Icon::StatusWorking => "Đang chạy",
            Icon::StatusWaiting => "Đang chờ bạn",
            Icon::StatusDone => "Hoàn tất",
            Icon::StatusError => "Lỗi",
            Icon::StatusIdle => "Nhàn rỗi",
            Icon::ArrowDown => "Cuộn xuống",
            Icon::Folder => "Thư mục",
            Icon::Minus => "Bớt",
            Icon::More => "Lệnh khác",
            Icon::Reload => "Tải lại",
            Icon::Play => "Chạy",
            Icon::Split => "Chia khung",
            Icon::Git => "Git",
            Icon::ArrowUp => "Lên",
        }
    }

    /// Experimental: Draws the icon into `rect` with `color`, at scale factor 1 (see [`Icon::paint_scaled`]). `theme`
    /// gives the font family of text icons; `measure` measures text for centering (required, even though it is unused
    /// for rectangle icons). If `rect` is broken (not finite, or non-positive width/height) nothing is drawn.
    pub fn paint(
        self,
        rect: Rect,
        color: Color,
        theme: &Theme,
        measure: &mut dyn TextMeasure,
        out: &mut DisplayList,
    ) {
        self.paint_scaled(rect, color, theme, 1.0, measure, out);
    }

    /// Experimental: Like [`Icon::paint`] but places rectangle strokes on the physical pixel grid according to
    /// `scale_factor` (physical pixels per dp); an invalid value counts as 1. Rectangles lie entirely within
    /// `rect` (up to `f32` rounding error); text: the measured text box is centered in `rect`, the box origin is
    /// clamped to lie within `rect` if the measurement is larger than `rect`. If the computed coordinates are not
    /// finite (e.g. `x + width` overflows, or the raw text origin `center - half the text box` overflows although
    /// clamping into `rect` would bring it back to finite), or (rectangle icons) a pixel quantity exceeds
    /// `MAX_DIMENSION` in absolute value (edge, width, height; e.g. a huge `rect` times `scale_factor`, or edges in
    /// range but the width not), then nothing is drawn.
    pub fn paint_scaled(
        self,
        rect: Rect,
        color: Color,
        theme: &Theme,
        scale_factor: f32,
        measure: &mut dyn TextMeasure,
        out: &mut DisplayList,
    ) {
        let Rect {
            origin: Point { x, y },
            size: Size { width, height },
        } = rect;
        if !(x.is_finite() && y.is_finite() && width.is_finite() && height.is_finite())
            || width <= 0.0
            || height <= 0.0
        {
            return;
        }
        let (right, bottom) = (x + width, y + height);
        let (cx, cy) = (x + width / 2.0, y + height / 2.0);
        if !(right.is_finite() && bottom.is_finite() && cx.is_finite() && cy.is_finite()) {
            return;
        }
        let scale = if scale_factor.is_finite() && scale_factor > 0.0 {
            scale_factor
        } else {
            1.0
        };
        let side = width.min(height);

        if let Some(glyph) = self.glyph() {
            let size = side * GLYPH_FONT_RATIO;
            let style = TextStyle::new(size).with_family(theme.typography.family);
            let measured = measure.measure(glyph, &style);
            let (w, h) = (measured.width, measured.height);
            if !(w.is_finite() && h.is_finite() && w >= 0.0 && h >= 0.0) {
                return;
            }
            // Kiểm gốc THÔ trước khi kẹp: `-f32::MAX - w / 2.0` tràn thành `-inf` rồi `.max(x)` kéo về hữu hạn,
            // che mất tràn.
            let (raw_x, raw_y) = (cx - w / 2.0, cy - h / 2.0);
            if !(raw_x.is_finite() && raw_y.is_finite()) {
                return;
            }
            let origin = Point::new(raw_x.max(x).min(right), raw_y.max(y).min(bottom));
            out.push_text(TextPrimitive::new(origin, glyph, color, style));
            return;
        }

        // Vẽ bằng hình chữ nhật, tính trên lưới pixel vật lý (số nguyên) rồi đổi về dp. Phần của `rect` chứa
        // trọn các pixel nguyên là `[x0, x1] × [y0, y1]`.
        let (px_x0, px_x1) = ((x * scale).ceil(), (right * scale).floor());
        let (px_y0, px_y1) = ((y * scale).ceil(), (bottom * scale).floor());
        let (width_px, height_px) = (width * scale, height * scale);
        let side_px = width_px.min(height_px);
        // Mọi đại lượng theo pixel (mép, chiều rộng và cao của `rect`, độ dài nguyên sau làm tròn, cạnh ngắn)
        // phải hữu hạn và trong `±MAX_DIMENSION` TRƯỚC khi tính tiếp: `rect` hữu hạn nhân với `scale_factor` vẫn
        // có thể tràn thành vô cực (rồi `hi - lo` thành vô cực, các phép kẹp ra NaN). Mép hợp lệ chưa đủ: hai mép
        // `-M` và `M` cho chiều rộng `2M`. Trong `±MAX_DIMENSION` thì mọi số nguyên pixel còn biểu diễn đúng
        // trong `f32` và mọi hiệu đều hữu hạn.
        let in_range = |v: f32| v.abs() <= MAX_DIMENSION; // NaN và vô cực đều không qua.
        let (span_x, span_y) = (px_x1 - px_x0, px_y1 - px_y0);
        if !([
            px_x0, px_x1, px_y0, px_y1, width_px, height_px, side_px, span_x, span_y,
        ]
        .into_iter()
        .all(in_range)
            && span_x > 0.0
            && span_y > 0.0)
        {
            return;
        }
        if let Some(shape) = self.shape() {
            if let Some(path) = shape.place(rect, color, scale) {
                out.push_path(path);
            }
            return;
        }
        let stroke = (STROKE_DP * scale).round().clamp(1.0, MAX_DIMENSION);
        let cell = |left: f32, top: f32, rt: f32, bot: f32| {
            let r = Rect::new(
                Point::new(left / scale, top / scale),
                Size::new((rt - left) / scale, (bot - top) / scale),
            );
            // `scale` rất nhỏ làm phép chia tràn: không phát primitive không hữu hạn.
            let finite = [r.origin.x, r.origin.y, r.size.width, r.size.height]
                .iter()
                .all(|v| v.is_finite());
            (rt > left && bot > top && finite).then_some(r)
        };
        let mut fill = |left: f32, top: f32, rt: f32, bot: f32| {
            if let Some(r) = cell(left, top, rt, bot) {
                out.push_rect(RectPrimitive::new(r, color));
            }
        };
        match self {
            Icon::Plus | Icon::Minus => {
                // Dấu cao/rộng `mark` (ít nhất `PLUS_MIN_PX`, nhiều nhất bằng ô). Nét co lại để luôn chừa ít nhất 1
                // pixel mỗi phía: bốn nhánh luôn phân biệt, không thoái hóa thành một khối. Ô nhỏ hơn thì không vẽ.
                // Thanh ngang ở giữa; thanh dọc tách thành hai nửa (trên, dưới) để không chồng lên thanh ngang, nên
                // màu có alpha không bị đậm ở giữa.
                if span_x.min(span_y) < PLUS_MIN_PX {
                    return;
                }
                let mark = (side_px * MARK_RATIO)
                    .round()
                    .max(PLUS_MIN_PX)
                    .min(span_x.min(span_y));
                let stroke = stroke.min(mark - 2.0); // `mark >= 3` nên `stroke >= 1`.
                let (x0, x1) = place(mark, px_x0, px_x1);
                let (y0, y1) = place(mark, px_y0, px_y1);
                let (h0, _) = place(stroke, px_y0, px_y1);
                let (v0, _) = place(stroke, px_x0, px_x1);
                // Giữ cho mỗi nhánh dài ít nhất 1 pixel dù làm tròn lệch tâm.
                let h0 = h0.max(y0 + 1.0).min(y1 - 1.0 - stroke);
                let h1 = h0 + stroke;
                let v0 = v0.max(x0 + 1.0).min(x1 - 1.0 - stroke);
                let v1 = v0 + stroke;
                fill(x0, h0, x1, h1);
                if self == Icon::Plus {
                    fill(v0, y0, v1, h0);
                    fill(v0, h1, v1, y1);
                }
            }
            Icon::Menu => {
                if span_y < MENU_MIN_PX {
                    return;
                }
                let mark = (side_px * MARK_RATIO).round().max(1.0);
                let (x0, x1) = place(mark, px_x0, px_x1);
                // Nét co lại nếu ba thanh và hai khe 1 pixel không vừa; bước giữa hai thanh luôn lớn hơn nét
                // ít nhất 1 pixel (có khe) và ba thanh vừa khít trong `rect`.
                let bar = stroke.min(((span_y - 2.0) / 3.0).floor());
                let step = (side_px * MENU_STEP_RATIO)
                    .round()
                    .max(bar + 1.0)
                    .min(((span_y - bar) / 2.0).floor());
                let total = 2.0 * step + bar;
                let (top, _) = place(total, px_y0, px_y1);
                for i in 0..3 {
                    let t = top + step * i as f32;
                    fill(x0, t, x1, t + bar);
                }
            }
            Icon::More => {
                if span_x < THREE_PARTS_MIN_PX {
                    return;
                }
                // Cùng cách với `Menu`: chấm co lại để luôn còn khe 1 pixel.
                let dot = (side_px * DOT_RATIO)
                    .round()
                    .max(1.0)
                    .min(((span_x - 2.0) / 3.0).floor())
                    .min(span_y);
                let step = (side_px * DOT_STEP_RATIO)
                    .round()
                    .max(dot + 1.0)
                    .min(((span_x - dot) / 2.0).floor());
                let (left, _) = place(2.0 * step + dot, px_x0, px_x1);
                let (top, bottom) = place(dot, px_y0, px_y1);
                for i in 0..3 {
                    let l = left + step * i as f32;
                    if let Some(r) = cell(l, top, l + dot, bottom) {
                        out.push_rect(RectPrimitive::new(r, color).rounded(r.size.width / 2.0));
                    }
                }
            }
            Icon::Split => {
                let room = span_x.min(span_y);
                if room < THREE_PARTS_MIN_PX {
                    return;
                }
                let frame = (side_px * FRAME_RATIO)
                    .round()
                    .max(THREE_PARTS_MIN_PX)
                    .min(room);
                // Hai cạnh khung, vạch giữa và hai khe ít nhất 1 pixel.
                let line = stroke.min(((frame - 2.0) / 3.0).floor());
                let (x0, x1) = place(frame, px_x0, px_x1);
                let (y0, y1) = place(frame, px_y0, px_y1);
                if let Some(r) = cell(x0, y0, x1, y1) {
                    let clear = Color::new(0.0, 0.0, 0.0, 0.0);
                    out.push_rect(
                        RectPrimitive::new(r, clear)
                            .bordered(line / scale, color)
                            .rounded(r.size.width / 8.0),
                    );
                }
                // Vạch nằm trong viền, không chồng lên nó.
                let (l, _) = place(line, x0, x1);
                if let Some(r) = cell(l, y0 + line, l + line, y1 - line) {
                    out.push_rect(RectPrimitive::new(r, color));
                }
            }
            // Mọi icon còn lại có glyph hay path và đã trả về ở trên.
            _ => {}
        }
    }
}
