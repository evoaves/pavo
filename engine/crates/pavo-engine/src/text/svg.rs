//! Vẽ glyph SVG (bảng `SVG ` của OpenType) thành ảnh RGBA8 đã nhân alpha, trên CPU, bằng băng lệnh của `colr.rs` và mọi
//! trần của nó. Swash không đọc bảng này.
//!
//! Vẽ được: hình cơ bản, `path`, `g`, `use`, tô và nét đặc hay gradient thẳng, tròn, `opacity`, `clip-path` một hình, màu
//! của bảng CPAL, tài liệu nén gzip. Thứ khác có ảnh hưởng tới hình (chữ, ảnh, bộ lọc, mặt nạ, hoạ tiết, `<style>`, nét
//! đứt...) làm cả glyph bị từ chối: để trống và đếm, không vẽ thiếu.
//!
//! Toạ độ theo đặc tả OpenType: khung nhìn là ô 1 em có góc trên trái ở bút, trên đường cơ sở, y hướng xuống. Chỉ phần tử
//! `glyphN` được vẽ, với kiểu và biến đổi của các phần tử chứa nó.

use cosmic_text::skrifa::FontRef;
use cosmic_text::skrifa::color::{CompositeMode, Extend, Transform};
use lyon_tessellation::geom::{Box2D, CubicBezierSegment, Point, QuadraticBezierSegment, point};
use swash::zeno::{self, Cap, Command, Fill, Join, PathBuilder, Stroke, Vector};

use super::colr::{
    self, FOREGROUND_COLOR, Geometry, MAX_COMMANDS, PathPen, Placement, Rgba, Shader, Tape,
    premultiply,
};
use super::raster::GlyphBitmap;
use color::{color, share};
use xml::Document;

mod color;
mod inflate;
mod path;
mod xml;

/// Trần độ dài của tài liệu, sau khi giải nén (byte): tài liệu được đọc lại cho mỗi glyph.
const MAX_DOCUMENT: usize = 1 << 20;
/// Trần số byte được đọc khi vẽ một glyph. Phần tử được dẫn tới bao nhiêu lần (`use`, gradient, `clip-path`) thì tính bấy
/// nhiêu lần: trần số phần tử không chặn được một phần tử dài. Đọc cả tài liệu dài nhất một lần chỉ hết một phần tư.
const MAX_READ: usize = 4 * MAX_DOCUMENT;
/// Phần của một phần tử trong [`MAX_READ`] ngoài số byte của nó: mốc màu ngắn nhất dài 7 byte nhưng chiếm 20 byte.
const NODE_READ: usize = 16;
/// Trần số phần tử được đi qua khi vẽ một glyph: `use` lồng nhau lớn theo cấp số nhân.
const MAX_STEPS: u32 = 1 << 14;
/// Trần số lệnh được viền của một glyph: `zeno` nở mỗi lệnh thành tới 16 đoạn, mỗi đoạn đi hai phía và có chỗ nối, rồi
/// mới bỏ đoạn quá ngắn. Hình không suy biến chạm trần của băng lệnh trước trần này.
const MAX_STROKED: usize = 1 << 16;
/// Trần số tầng phần tử lồng nhau, tính cả qua `use`.
const MAX_DEPTH: usize = 64;
/// Trần số lần gradient dẫn tới gradient khác.
const MAX_LINKS: usize = 8;

/// Vẽ `glyph` theo tài liệu SVG `document` của nó. `None`: tài liệu hỏng, có thứ không vẽ được, hoặc vượt giới hạn. Ảnh
/// rỗng khi tài liệu hợp lệ nhưng không có mực.
pub(super) fn render(
    data: &[u8],
    index: u32,
    glyph: u16,
    document: &[u8],
    placement: &Placement,
) -> Option<GlyphBitmap> {
    let inflated;
    let document = if document.starts_with(&[0x1f, 0x8b]) {
        inflated = inflate::gunzip(document, MAX_DOCUMENT)?;
        &inflated
    } else {
        document
    };
    if document.len() > MAX_DOCUMENT {
        return None;
    }
    let document = Document::parse(std::str::from_utf8(document).ok()?)?;
    // Bảng kiểu có thể đổi mọi phần tử.
    if document.contains("style") {
        return None;
    }
    let target = document.by_id(&format!("glyph{glyph}"))?;
    let font = FontRef::from_index(data, index).ok()?;
    let em = colr::units_per_em(&font)?;
    let scale = placement.size / em;
    let to_pixels = Transform {
        xx: scale,
        yx: 0.0,
        xy: -placement.skew * scale,
        yy: scale,
        dx: placement.offset.0,
        dy: -placement.offset.1,
    };
    let mut painter = Painter {
        document: &document,
        palette: colr::palette(&font),
        viewport: (em, em),
        tape: Tape::new(),
        steps: 0,
        unread: MAX_READ,
        stroked: 0,
    };
    let path = document.path_to(target);
    painter.element(&path, &Style::default(), &to_pixels, 0)?;
    painter.tape.draw()
}

#[derive(Clone, Copy)]
enum Paint<'a> {
    None,
    Color(Rgba),
    /// `currentColor`: màu của phần tử được tô.
    Current,
    /// `id` của gradient.
    Gradient(&'a str),
}

/// Thuộc tính kiểu truyền xuống phần tử con.
#[derive(Clone)]
struct Style<'a> {
    color: Rgba,
    fill: Paint<'a>,
    fill_opacity: f32,
    fill_rule: Fill,
    clip_rule: Fill,
    stroke: Paint<'a>,
    stroke_opacity: f32,
    stroke_width: f32,
    cap: Cap,
    join: Join,
    miter_limit: f32,
    visible: bool,
}

impl Default for Style<'_> {
    fn default() -> Self {
        Self {
            color: FOREGROUND_COLOR,
            fill: Paint::Color([0.0, 0.0, 0.0, 1.0]),
            fill_opacity: 1.0,
            fill_rule: Fill::NonZero,
            clip_rule: Fill::NonZero,
            stroke: Paint::None,
            stroke_opacity: 1.0,
            stroke_width: 1.0,
            cap: Cap::Butt,
            join: Join::Miter,
            miter_limit: 4.0,
            visible: true,
        }
    }
}

/// Thuộc tính chỉ của riêng một phần tử.
struct Own<'a> {
    opacity: f32,
    clip: Option<&'a str>,
    displayed: bool,
    transform: Transform,
}

struct Painter<'a> {
    document: &'a Document<'a>,
    /// Bảng màu 0 của font, alpha thẳng.
    palette: Vec<Rgba>,
    /// Khung nhìn theo đơn vị của tài liệu, để tính phần trăm.
    viewport: (f32, f32),
    tape: Tape,
    steps: u32,
    /// Phần còn lại của [`MAX_READ`].
    unread: usize,
    /// Đã dùng bao nhiêu trong [`MAX_STROKED`].
    stroked: usize,
}

/// Nét viền đang được dựng. Quá [`MAX_COMMANDS`] thì thôi giữ: băng lệnh không nhận nét dài như vậy.
#[derive(Default)]
struct Outline {
    commands: Vec<Command>,
    full: bool,
}

impl Outline {
    fn add(&mut self, command: Command) -> &mut Self {
        if self.commands.len() < MAX_COMMANDS {
            self.commands.push(command);
        } else {
            self.full = true;
        }
        self
    }
}

impl PathBuilder for Outline {
    fn current_point(&self) -> Vector {
        self.commands.current_point()
    }

    fn move_to(&mut self, to: impl Into<Vector>) -> &mut Self {
        self.add(Command::MoveTo(to.into()))
    }

    fn line_to(&mut self, to: impl Into<Vector>) -> &mut Self {
        self.add(Command::LineTo(to.into()))
    }

    fn quad_to(&mut self, control: impl Into<Vector>, to: impl Into<Vector>) -> &mut Self {
        self.add(Command::QuadTo(control.into(), to.into()))
    }

    fn curve_to(
        &mut self,
        control1: impl Into<Vector>,
        control2: impl Into<Vector>,
        to: impl Into<Vector>,
    ) -> &mut Self {
        self.add(Command::CurveTo(
            control1.into(),
            control2.into(),
            to.into(),
        ))
    }

    fn close(&mut self) -> &mut Self {
        self.add(Command::Close)
    }
}

/// Cặp `thuộc tính: giá trị` của `style="..."`.
fn declarations(style: &str) -> impl Iterator<Item = Option<(&str, &str)>> {
    style
        .split(';')
        .filter(|declaration| !declaration.trim().is_empty())
        .map(|declaration| {
            let (key, value) = declaration.split_once(':')?;
            Some((key.trim(), value.trim()))
        })
}

/// `id` của `url(#id)`.
fn url(value: &str) -> Option<&str> {
    let inner = value.strip_prefix("url(")?.strip_suffix(')')?;
    inner
        .trim_matches(|c: char| c.is_ascii_whitespace() || matches!(c, '"' | '\''))
        .strip_prefix('#')
}

/// Độ dài theo đơn vị của tài liệu; phần trăm tính trên `whole`.
fn length(value: &str, whole: f32) -> Option<f32> {
    let value = value.trim();
    let (number, unit) = match value.strip_suffix('%') {
        Some(number) => (number, whole / 100.0),
        None => (value.strip_suffix("px").unwrap_or(value), 1.0),
    };
    let number: f32 = number.parse().ok()?;
    Some(number * unit).filter(|n| n.is_finite())
}

fn rule(value: &str) -> Option<Fill> {
    match value {
        "nonzero" => Some(Fill::NonZero),
        "evenodd" => Some(Fill::EvenOdd),
        _ => None,
    }
}

fn scale(x: f32, y: f32) -> Transform {
    Transform {
        xx: x,
        yy: y,
        ..Transform::default()
    }
}

fn translation(dx: f32, dy: f32) -> Transform {
    Transform {
        dx,
        dy,
        ..Transform::default()
    }
}

/// Hộp bao khít của nét (không tính độ dày); `None` khi không có điểm nào.
fn bounds(path: &[Command]) -> Option<Box2D<f32>> {
    let at = |p: Vector| point(p.x, p.y);
    let mut from = Point::zero();
    let mut total: Option<Box2D<f32>> = None;
    for command in path {
        let (part, to) = match *command {
            Command::MoveTo(p) => (Box2D::new(at(p), at(p)), at(p)),
            Command::LineTo(p) => (Box2D::from_points([from, at(p)]), at(p)),
            Command::QuadTo(c, p) => {
                let (ctrl, to) = (at(c), at(p));
                (QuadraticBezierSegment { from, ctrl, to }.bounding_box(), to)
            }
            Command::CurveTo(c0, c1, p) => {
                let (ctrl1, ctrl2, to) = (at(c0), at(c1), at(p));
                let curve = CubicBezierSegment {
                    from,
                    ctrl1,
                    ctrl2,
                    to,
                };
                (curve.bounding_box(), to)
            }
            // Sau khi đóng luôn có `MoveTo` (xem `path.rs`), nên không cần điểm hiện tại.
            Command::Close => continue,
        };
        from = to;
        // Không dùng `union`: nó bỏ qua hộp có diện tích 0, tức mọi đoạn thẳng ngang hay dọc.
        total = Some(total.map_or(part, |t| Box2D {
            min: t.min.min(part.min),
            max: t.max.max(part.max),
        }));
    }
    total
}

impl<'a> Painter<'a> {
    /// Trừ `bytes` vào phần được đọc; `None` khi hết.
    fn spend(&mut self, bytes: usize) -> Option<()> {
        self.unread = self.unread.checked_sub(bytes)?;
        Some(())
    }

    /// Trả công đọc `node` một lần. Phải gọi trước mỗi lần đọc thuộc tính của nó.
    fn visit(&mut self, node: usize) -> Option<()> {
        self.spend(NODE_READ + self.document.size(node))
    }

    /// Kiểu của `node`: `style` vào là của phần tử cha. `None` khi có thuộc tính không vẽ được.
    fn style(&self, node: usize, style: &mut Style<'a>) -> Option<Own<'a>> {
        let mut own = Own {
            opacity: 1.0,
            clip: None,
            displayed: true,
            transform: Transform::default(),
        };
        let attributes = self.document.attributes(node);
        for (key, value) in attributes {
            if *key == "transform" {
                own.transform = path::transform(value)?;
            } else if *key != "style" {
                self.property(key, value.trim(), style, &mut own)?;
            }
        }
        // `style="..."` thắng thuộc tính cùng tên.
        for declaration in self
            .document
            .attribute(node, "style")
            .into_iter()
            .flat_map(declarations)
        {
            let (key, value) = declaration?;
            if key == "transform" {
                return None;
            }
            self.property(key, value, style, &mut own)?;
        }
        Some(own)
    }

    fn property(
        &self,
        key: &str,
        value: &'a str,
        style: &mut Style<'a>,
        own: &mut Own<'a>,
    ) -> Option<()> {
        match (key, value) {
            ("opacity" | "display" | "clip-path", "inherit") => return None,
            // Đã mang giá trị của phần tử cha.
            (_, "inherit") => {}
            ("color", "currentColor") => {}
            ("color", _) => style.color = color(value, &self.palette)?,
            ("fill", _) => style.fill = self.paint(value)?,
            ("fill-opacity", _) => style.fill_opacity = share(value, 1.0)?,
            ("fill-rule", _) => style.fill_rule = rule(value)?,
            ("clip-rule", _) => style.clip_rule = rule(value)?,
            ("stroke", _) => style.stroke = self.paint(value)?,
            ("stroke-opacity", _) => style.stroke_opacity = share(value, 1.0)?,
            ("stroke-width", _) => style.stroke_width = length(value, self.diagonal())?,
            ("stroke-miterlimit", _) => style.miter_limit = length(value, 0.0)?,
            ("stroke-linecap", _) => {
                style.cap = match value {
                    "butt" => Cap::Butt,
                    "round" => Cap::Round,
                    "square" => Cap::Square,
                    _ => return None,
                }
            }
            ("stroke-linejoin", _) => {
                style.join = match value {
                    "miter" => Join::Miter,
                    "round" => Join::Round,
                    "bevel" => Join::Bevel,
                    _ => return None,
                }
            }
            ("visibility", _) => style.visible = value == "visible",
            ("display", _) => own.displayed = value != "none",
            ("opacity", _) => own.opacity = share(value, 1.0)?,
            ("clip-path", "none") => own.clip = None,
            ("clip-path", _) => own.clip = Some(url(value)?),
            (
                "filter" | "mask" | "marker" | "marker-start" | "marker-mid" | "marker-end"
                | "stroke-dasharray" | "mix-blend-mode" | "paint-order" | "vector-effect"
                | "transform-origin" | "transform-box",
                _,
            ) if !matches!(value, "none" | "normal") => return None,
            _ => {}
        }
        Some(())
    }

    fn paint(&self, value: &'a str) -> Option<Paint<'a>> {
        Some(match value {
            "none" => Paint::None,
            "currentColor" => Paint::Current,
            _ if value.starts_with("url(") => Paint::Gradient(url(value)?),
            _ => Paint::Color(color(value, &self.palette)?),
        })
    }

    /// Độ dài mà phần trăm của một số không thuộc trục nào tính theo.
    fn diagonal(&self) -> f32 {
        let (w, h) = self.viewport;
        ((w * w + h * h) / 2.0).sqrt()
    }

    /// Độ dài của thuộc tính `name`; 0 khi không có.
    fn number(&self, node: usize, name: &str, whole: f32) -> Option<f32> {
        self.document
            .attribute(node, name)
            .map_or(Some(0.0), |value| length(value, whole))
    }

    /// `id` mà phần tử dẫn tới: `None` khi không dẫn, `Some(None)` khi dẫn ra ngoài tài liệu hay tới `id` lạ.
    fn link(&self, node: usize) -> Option<Option<usize>> {
        let href = self.document.attribute(node, "href");
        let href = href.or_else(|| self.document.attribute(node, "xlink:href"))?;
        Some(
            href.trim()
                .strip_prefix('#')
                .and_then(|id| self.document.by_id(id)),
        )
    }

    /// Vẽ phần tử đầu của `path`. Còn phần tử sau nó thì chỉ đi tiếp theo `path`; hết thì vẽ mọi con. `depth` 0 là gốc.
    fn element(
        &mut self,
        path: &[usize],
        inherited: &Style<'a>,
        outer: &Transform,
        depth: usize,
    ) -> Option<()> {
        let (&node, inner) = path.split_first()?;
        self.steps += 1;
        if self.steps > MAX_STEPS || depth > MAX_DEPTH {
            return None;
        }
        self.visit(node)?;
        let name = self.document.name(node);
        match name {
            "title" | "desc" | "metadata" => return Some(()),
            // Chỉ vẽ khi được dẫn tới, hoặc khi glyph nằm trong đó.
            "defs" | "linearGradient" | "radialGradient" | "clipPath" | "symbol"
                if inner.is_empty() =>
            {
                return Some(());
            }
            // Dữ liệu của trình soạn thảo.
            _ if name.contains(':') => return Some(()),
            _ => {}
        }
        let mut style = inherited.clone();
        let own = self.style(node, &mut style)?;
        if !own.displayed {
            return Some(());
        }
        let mut transform = *outer * own.transform;
        if name == "svg" {
            if depth > 0 {
                return None;
            }
            transform *= self.view_box(node)?;
        }
        if let Some(clip) = own.clip {
            self.clip(clip, &transform)?;
        }
        // Độ đục áp cho cả phần tử một lần. Hình chỉ có một lần tô thì nhân thẳng vào màu, khỏi mở lớp.
        let painted_once = matches!(style.fill, Paint::None) || matches!(style.stroke, Paint::None);
        let container = matches!(name, "svg" | "g" | "defs" | "use");
        let layered = own.opacity < 1.0 && (container || !painted_once);
        if layered {
            self.tape.push_layer(CompositeMode::SrcOver, own.opacity);
        }
        match name {
            "svg" | "g" | "defs" if !inner.is_empty() => {
                self.element(inner, &style, &transform, depth + 1)?;
            }
            _ if !inner.is_empty() => return None,
            "svg" | "g" => {
                let document = self.document;
                for child in document.children(node) {
                    self.element(&[child], &style, &transform, depth + 1)?;
                }
            }
            "use" => {
                let target = self.link(node)??;
                // Hai loại này lập khung nhìn riêng.
                if matches!(self.document.name(target), "svg" | "symbol") {
                    return None;
                }
                let (w, h) = self.viewport;
                let moved = translation(self.number(node, "x", w)?, self.number(node, "y", h)?);
                self.element(&[target], &style, &(transform * moved), depth + 1)?;
            }
            _ => {
                let shape = self.shape(node)?;
                let opacity = if layered { 1.0 } else { own.opacity };
                if style.visible {
                    self.draw(&shape, &style, opacity, &transform)?;
                }
            }
        }
        if layered {
            self.tape.pop_layer();
        }
        if own.clip.is_some() {
            self.tape.unclip();
        }
        // Đã hỏng thì dừng sớm.
        (!self.tape.failed).then_some(())
    }

    /// Đưa `viewBox` của phần tử gốc vào khung nhìn, mặc định là ô 1 em.
    fn view_box(&mut self, node: usize) -> Option<Transform> {
        let em = self.viewport;
        let side = |name, whole| {
            let value = self.document.attribute(node, name);
            value.map_or(Some(whole), |value| length(value, whole))
        };
        let (width, height) = (side("width", em.0)?, side("height", em.1)?);
        self.viewport = (width, height);
        let Some(view_box) = self.document.attribute(node, "viewBox") else {
            return Some(Transform::default());
        };
        let [x, y, w, h] = path::numbers(view_box)?[..] else {
            return None;
        };
        if !(w > 0.0 && h > 0.0) {
            return None;
        }
        self.viewport = (w, h);
        let (sx, sy) = (width / w, height / h);
        let fit = self.document.attribute(node, "preserveAspectRatio");
        let (sx, sy) = match fit.map(str::trim) {
            Some("none") => (sx, sy),
            None | Some("xMidYMid" | "xMidYMid meet") => (sx.min(sy), sx.min(sy)),
            _ => return None,
        };
        // Phần thừa của khung nhìn chia đều hai bên.
        let middle = translation((width - w * sx) / 2.0, (height - h * sy) / 2.0);
        Some(middle * scale(sx, sy) * translation(-x, -y))
    }

    /// Nét của một hình, theo toạ độ của nó. `None` với phần tử lạ hay thuộc tính sai.
    fn shape(&self, node: usize) -> Option<Vec<Command>> {
        let (w, h) = self.viewport;
        let x = |name| self.number(node, name, w);
        let y = |name| self.number(node, name, h);
        let mut out: Vec<Command> = Vec::new();
        match self.document.name(node) {
            "path" => match self.document.attribute(node, "d").map(str::trim) {
                None | Some("none") => {}
                Some(data) => out = path::path(data)?,
            },
            "rect" => {
                let (left, top) = (x("x")?, y("y")?);
                let (width, height) = (x("width")?, y("height")?);
                // Thiếu một bán kính (hay `auto`) thì nó bằng bán kính kia.
                let radius = |name, whole| match self.document.attribute(node, name) {
                    None | Some("auto") => Some(None),
                    Some(value) => length(value, whole).map(Some),
                };
                let (rx, ry) = (radius("rx", w)?, radius("ry", h)?);
                let (rx, ry) = (rx.or(ry).unwrap_or(0.0), ry.or(rx).unwrap_or(0.0));
                if width > 0.0 && height > 0.0 {
                    if rx > 0.0 && ry > 0.0 {
                        out.add_round_rect((left, top), width, height, rx, ry);
                    } else {
                        out.add_rect((left, top), width, height);
                    }
                }
            }
            "circle" => {
                let (cx, cy) = (x("cx")?, y("cy")?);
                let r = self.number(node, "r", self.diagonal())?;
                if r > 0.0 {
                    out.add_circle((cx, cy), r);
                }
            }
            "ellipse" => {
                let (cx, cy, rx, ry) = (x("cx")?, y("cy")?, x("rx")?, y("ry")?);
                if rx > 0.0 && ry > 0.0 {
                    out.add_ellipse((cx, cy), rx, ry);
                }
            }
            "line" => {
                out.move_to((x("x1")?, y("y1")?));
                out.line_to((x("x2")?, y("y2")?));
            }
            name @ ("polyline" | "polygon") => {
                let points = path::numbers(self.document.attribute(node, "points").unwrap_or(""))?;
                let (pairs, []) = points.as_chunks::<2>() else {
                    return None;
                };
                for (i, &[x, y]) in pairs.iter().enumerate() {
                    if i == 0 {
                        out.move_to((x, y));
                    } else {
                        out.line_to((x, y));
                    }
                }
                if name == "polygon" && !out.is_empty() {
                    out.close();
                }
            }
            _ => return None,
        }
        Some(out)
    }

    /// Tô rồi viền một hình.
    fn draw(
        &mut self,
        shape: &[Command],
        style: &Style<'a>,
        opacity: f32,
        transform: &Transform,
    ) -> Option<()> {
        if shape.is_empty() {
            return Some(());
        }
        let alpha = opacity * style.fill_opacity;
        if let Some(shader) = self.shader(style.fill, alpha, style.color, shape, transform)? {
            let mut pen = PathPen::new(*transform);
            pen.extend(shape);
            self.tape.clip(pen, style.fill_rule);
            self.tape.fill(shader);
            self.tape.unclip();
        }
        let alpha = opacity * style.stroke_opacity;
        let Some(shader) = self.shader(style.stroke, alpha, style.color, shape, transform)? else {
            return Some(());
        };
        // `zeno` chia đoạn cong theo dung sai tuyệt đối, nên dựng nét ở cỡ pixel rồi mới áp phần biến đổi còn lại.
        let k = (transform.xx * transform.yy - transform.xy * transform.yx)
            .abs()
            .sqrt();
        let width = style.stroke_width * k;
        if !(width > 0.0 && width.is_finite()) {
            return Some(());
        }
        self.stroked += shape.len();
        if self.stroked > MAX_STROKED {
            return None;
        }
        let grow = zeno::Transform::scale(k, k);
        let grown: Vec<Command> = shape.iter().map(|c| c.transform(&grow)).collect();
        let mut stroke = Stroke::new(width);
        stroke
            .cap(style.cap)
            .join(style.join)
            .miter_limit(style.miter_limit);
        let mut outline = Outline::default();
        let rule = zeno::apply(&grown, stroke, None, &mut outline);
        if outline.full {
            return None;
        }
        let mut pen = PathPen::new(*transform * scale(k.recip(), k.recip()));
        pen.extend(&outline.commands);
        self.tape.clip(pen, rule);
        self.tape.fill(shader);
        self.tape.unclip();
        Some(())
    }

    /// Mở vùng cắt theo phần tử `clipPath` `id`, chỉ khi nó có đúng một hình: hợp của nhiều hình không diễn đạt được bằng
    /// một nét.
    fn clip(&mut self, id: &str, outer: &Transform) -> Option<()> {
        let node = self.document.by_id(id)?;
        self.visit(node)?;
        let units = self.document.attribute(node, "clipPathUnits");
        if self.document.name(node) != "clipPath" || !matches!(units, None | Some("userSpaceOnUse"))
        {
            return None;
        }
        let document = self.document;
        let mut shape = None;
        for child in document.children(node) {
            self.visit(child)?;
            if matches!(document.name(child), "title" | "desc") {
                continue;
            }
            if shape.replace(child).is_some() {
                return None;
            }
        }
        let child = shape?;
        let mut style = Style::default();
        let own = self.style(node, &mut style)?;
        let inner = self.style(child, &mut style)?;
        if own.clip.is_some() || inner.clip.is_some() || !inner.displayed || !style.visible {
            return None;
        }
        let mut pen = PathPen::new(*outer * own.transform * inner.transform);
        pen.extend(&self.shape(child)?);
        self.tape.clip(pen, style.clip_rule);
        Some(())
    }

    /// Màu tô, đã nhân `alpha`. `Some(None)`: không tô gì; `None`: không vẽ được.
    fn shader(
        &mut self,
        paint: Paint<'a>,
        alpha: f32,
        current: Rgba,
        shape: &[Command],
        transform: &Transform,
    ) -> Option<Option<Shader>> {
        let [r, g, b, a] = match paint {
            Paint::None => return Some(None),
            Paint::Gradient(id) => return self.gradient(id, alpha, shape, transform),
            Paint::Current => current,
            Paint::Color(color) => color,
        };
        Some(Some(Shader::Solid(premultiply([r, g, b, a * alpha]))))
    }

    fn gradient(
        &mut self,
        id: &str,
        alpha: f32,
        shape: &[Command],
        transform: &Transform,
    ) -> Option<Option<Shader>> {
        let document = self.document;
        // `id` được thừa kế nên không nằm trong phần đã trả của hình đang tô.
        self.spend(id.len())?;
        let first = document.by_id(id)?;
        self.visit(first)?;
        let radial = match document.name(first) {
            "linearGradient" => false,
            "radialGradient" => true,
            _ => return None,
        };
        // Thuộc tính và mốc màu không ghi ở gradient này thì lấy của gradient mà nó dẫn tới.
        let mut chain = vec![first];
        while let Some(next) = self.link(*chain.last()?) {
            let next = next?;
            let known = matches!(document.name(next), "linearGradient" | "radialGradient");
            if !known || chain.len() > MAX_LINKS {
                return None;
            }
            self.visit(next)?;
            chain.push(next);
        }
        let attribute = |name| chain.iter().find_map(|g| document.attribute(*g, name));

        let mut stops = Vec::new();
        for gradient in &chain {
            for child in document.children(*gradient) {
                self.visit(child)?;
                if document.name(child) == "stop" {
                    let (offset, [r, g, b, a]) = self.stop(child)?;
                    let after = stops
                        .last()
                        .map_or(0.0, |(offset, _): &(f32, Rgba)| *offset);
                    stops.push((offset.max(after), [r, g, b, a * alpha]));
                }
            }
            if !stops.is_empty() {
                break;
            }
        }
        let Some(&(_, last)) = stops.last() else {
            return Some(None);
        };
        let solid = Some(Some(Shader::Solid(premultiply(last))));

        let extend = match attribute("spreadMethod") {
            None | Some("pad") => Extend::Pad,
            Some("reflect") => Extend::Reflect,
            Some("repeat") => Extend::Repeat,
            Some(_) => return None,
        };
        let (space, (w, h), diagonal) = match attribute("gradientUnits") {
            None | Some("objectBoundingBox") => {
                let Some(bounds) = bounds(shape) else {
                    return Some(None);
                };
                let size = bounds.size();
                // Đặc tả: hộp bao bẹp thì không tô.
                if !(size.width > 0.0 && size.height > 0.0) {
                    return Some(None);
                }
                let fit = translation(bounds.min.x, bounds.min.y) * scale(size.width, size.height);
                (fit, (1.0, 1.0), 1.0)
            }
            Some("userSpaceOnUse") => (Transform::default(), self.viewport, self.diagonal()),
            Some(_) => return None,
        };
        let own =
            attribute("gradientTransform").map_or(Some(Transform::default()), path::transform)?;
        let number = |name, default: &str, whole| length(attribute(name).unwrap_or(default), whole);

        // `k` đưa gradient về cỡ khoảng nghìn đơn vị, cỡ mà `Geometry` được viết cho.
        let (geometry, k) = if radial {
            let (cx, cy) = (number("cx", "50%", w)?, number("cy", "50%", h)?);
            let (r, r0) = (number("r", "50%", diagonal)?, number("fr", "0%", diagonal)?);
            let focus = |name, whole, center| {
                attribute(name).map_or(Some(center), |value| length(value, whole))
            };
            let (fx, fy) = (focus("fx", w, cx)?, focus("fy", h, cy)?);
            if r < 0.0 || r0 < 0.0 {
                return None;
            }
            if r == 0.0 {
                return solid;
            }
            let k = 1000.0 / r;
            let geometry = Geometry::Radial {
                start: (fx * k, fy * k),
                toward: ((cx - fx) * k, (cy - fy) * k),
                r0: r0 * k,
                dr: (r - r0) * k,
            };
            (geometry, k)
        } else {
            let start = (number("x1", "0%", w)?, number("y1", "0%", h)?);
            let end = (number("x2", "100%", w)?, number("y2", "0%", h)?);
            let (dx, dy) = (end.0 - start.0, end.1 - start.1);
            let square = dx * dx + dy * dy;
            if square == 0.0 {
                return solid;
            }
            let axis = (dx / square, dy / square);
            (Geometry::Linear { start, axis }, 1.0)
        };
        if stops.len() == 1 {
            return solid;
        }
        // Biến đổi bẹp: hình không có diện tích.
        let Some(inverse) = colr::invert(&(*transform * space * own * scale(k.recip(), k.recip())))
        else {
            return Some(None);
        };
        Some(Some(Shader::Gradient {
            inverse,
            geometry,
            stops,
            extend,
        }))
    }

    /// Vị trí 0..=1 và màu (alpha thẳng) của một mốc.
    fn stop(&self, node: usize) -> Option<(f32, Rgba)> {
        let offset = share(self.document.attribute(node, "offset").unwrap_or("0"), 1.0)?;
        let mut own = [0.0, 0.0, 0.0, 1.0];
        let mut opacity = 1.0;
        let attributes = self.document.attributes(node).iter().map(|a| Some(*a));
        let style = self.document.attribute(node, "style").unwrap_or("");
        for declaration in attributes.chain(declarations(style)) {
            match declaration? {
                ("stop-color", value) => own = color(value, &self.palette)?,
                ("stop-opacity", value) => opacity = share(value, 1.0)?,
                _ => {}
            }
        }
        let [r, g, b, a] = own;
        Some((offset, [r, g, b, a * opacity]))
    }
}

#[cfg(test)]
mod gzip_samples;
#[cfg(test)]
mod tests;
