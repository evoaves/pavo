//! Phần không phụ thuộc trình duyệt và GPU của ví dụ `web_map_3d`: khu nhà đang hiện, phản ứng với chuột và chạm, bấm trúng, các lưới
//! cần tạo và nhãn. `tests/web_map_3d.rs` kiểm tệp này.
//!
//! Đọc JSON, tình trạng lô, cỡ chữ và hộp thư `Inbox` là của ví dụ `web_map`, dùng nguyên tệp `map.rs` ở đó.

#[path = "camera.rs"]
pub mod camera;
#[path = "house.rs"]
pub mod house;

// Bản đồ 2D trong tệp đó (`Map`, `View`) không dùng ở đây.
#[allow(dead_code)]
#[path = "../web_map/map.rs"]
pub mod flat;

use glam::DVec3;
use pavo_engine::display_list::{RectPrimitive, TextPrimitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::input::{ButtonState, PinchPhase, PointerButton, ScrollDelta};
use pavo_engine::platform::PlatformEvent;
use pavo_engine::text::TextStyle;

use camera::Camera;
use flat::{Data, Label, Lot, Outcome, State, label_size};
use house::{House, Part, Shape};

/// Con trỏ đi quá chừng này (dp) kể từ lúc nhấn thì là kéo, không phải bấm.
const DRAG_START: f32 = 4.0;
/// Một dòng cuộn tính bằng chừng này dp, và một dp cuộn đổi `ln(khoảng cách)` chừng này: như `web_map`.
const LINE: f64 = 40.0;
pub const ZOOM_PER_DP: f64 = 0.0015;

const ROAD: Color = Color::rgb(0.66, 0.66, 0.68);
pub const YARD: Color = Color::rgb(0.87, 0.85, 0.76);
const DOOR: Color = Color::rgb(0.36, 0.22, 0.13);
const WINDOW: Color = Color::rgb(0.17, 0.25, 0.34);
/// Bóng trên nền: mọi vật đều đục, nên một màu này dùng cho cả sân lẫn đường.
const SHADOW: Color = Color::rgb(0.47, 0.46, 0.43);
/// Màu của nhà đang chọn.
pub const SELECTED: Color = Color::rgb(1.0, 0.85, 0.05);
const LABEL_COLOR: Color = Color::rgb(0.02, 0.02, 0.05);
const LABEL_BACK: Color = Color::new(1.0, 1.0, 1.0, 0.82);
/// Phần đệm quanh chữ của nhãn (dp).
const LABEL_PAD: (f32, f32) = (7.0, 2.0);

/// Tường mang màu nhạt của tình trạng, mái mang màu đậm. Tường vẫn phải sẫm hơn sân, không thì nhà trông như chỉ có mái.
pub fn wall_color(state: State) -> Color {
    let pale = |c: f32| 0.45 + 0.45 * c;
    let color = state.color();
    Color::rgb(pale(color.r), pale(color.g), pale(color.b))
}

/// Nút đang giữ.
struct Press {
    button: PointerButton,
    start: Point,
    last: Point,
    dragging: bool,
    /// Điểm mặt đất đã nắm.
    held: (f64, f64),
}

/// Một nhãn đã đặt vào cửa sổ: nền mờ, rồi chữ.
pub struct PlacedLabel {
    pub back: RectPrimitive,
    pub text: TextPrimitive,
}

/// Khu nhà đang hiện.
pub struct Town {
    pub lots: Vec<Lot>,
    pub labels: Vec<Label>,
    /// Đã có font. Chưa có thì không vẽ nhãn: trên web không có font hệ thống nào thay.
    pub has_font: bool,
    /// Mã của lô đang chọn.
    pub selected: Option<String>,
    /// `None`: chưa có gì để đặt khung nhìn.
    pub camera: Option<Camera>,
    /// Phải tạo lại lưới của [`Town::parts`].
    pub parts_stale: bool,
    /// Phải tạo lại lưới của [`Town::highlight`].
    pub highlight_stale: bool,
    size: Size,
    /// Hộp chứa mọi nhà, theo toạ độ bản đồ; `None` khi không có lô.
    bounds: Option<(DVec3, DVec3)>,
    press: Option<Press>,
    /// Khoảng cách và điểm mặt đất giữa hai ngón lúc bắt đầu chụm.
    pinch: Option<(f64, (f64, f64))>,
}

impl Town {
    pub fn new(size: Size) -> Self {
        Self {
            lots: Vec::new(),
            labels: Vec::new(),
            has_font: false,
            selected: None,
            camera: None,
            parts_stale: false,
            highlight_stale: false,
            size,
            bounds: None,
            press: None,
            pinch: None,
        }
    }

    /// Thay toàn bộ dữ liệu. Khung nhìn giữ nguyên (chỉ gói đầu tiên có lô mới đặt nó; nhà mới cao hơn chỗ mắt đang đứng thì mắt lùi
    /// ra); lô đang chọn được giữ nếu mã còn.
    pub fn set_data(&mut self, data: Data) {
        self.lots = data.lots;
        self.labels = data.labels;
        let lots = &self.lots;
        self.selected
            .take_if(|id| !lots.iter().any(|lot| lot.id == *id));
        self.bounds = bounds(lots);
        self.stale();
        let tallest = self.tallest();
        if let Some(camera) = &mut self.camera {
            camera.set_distance(camera.distance, tallest);
        }
        self.fit_once();
    }

    /// Mọi lưới phải tạo lại: dữ liệu mới, hoặc GPU mới.
    pub fn stale(&mut self) {
        self.parts_stale = true;
        self.highlight_stale = true;
    }

    pub fn size(&self) -> Size {
        self.size
    }

    fn tallest(&self) -> f64 {
        self.bounds.map_or(0.0, |(_, max)| max.y)
    }

    fn fit_once(&mut self) {
        if let (None, Some((min, max))) = (self.camera, self.bounds) {
            self.camera = Camera::fit(min, max, self.size);
        }
    }

    /// Điểm bản đồ ở gốc của cảnh: giữa khu đất, để toạ độ `f32` của lưới còn chính xác dù khu đất ở xa gốc bản đồ.
    pub fn origin(&self) -> (f64, f64) {
        self.bounds.map_or((0.0, 0.0), |(min, max)| {
            ((min.x + max.x) / 2.0, (min.z + max.z) / 2.0)
        })
    }

    pub fn event(&mut self, event: &PlatformEvent) -> Outcome {
        match *event {
            // Góc mở dọc cố định, nên đổi cỡ thì giữa cửa sổ vẫn là giữa.
            PlatformEvent::Resized { size, .. } => {
                self.size = size;
                self.fit_once();
                Outcome::Redraw
            }
            PlatformEvent::PointerButton {
                button,
                state,
                position,
                ..
            } => match state {
                ButtonState::Pressed => {
                    self.press(button, position);
                    Outcome::Nothing
                }
                ButtonState::Released => self.release(button, position),
            },
            PlatformEvent::PointerMoved { position, .. } => self.drag(position),
            // Chạm bị huỷ, hoặc mất focus khi còn giữ nút: lần nhả sau đó (nếu có) không phải là bấm.
            PlatformEvent::PointerLeft | PlatformEvent::FocusChanged(false) => {
                self.press = None;
                Outcome::Nothing
            }
            PlatformEvent::Scroll {
                delta, position, ..
            } => self.wheel(delta, position),
            // Engine đã huỷ lần nhấn trước khi báo chụm, nên ở đây không đụng `press`.
            PlatformEvent::Pinch {
                phase,
                center,
                scale,
                ..
            } => self.pinch(phase, center, f64::from(scale)),
            _ => Outcome::Nothing,
        }
    }

    /// Nút trái dịch hoặc bấm, nút phải xoay. Đang giữ một nút thì nút kia không làm gì.
    fn press(&mut self, button: PointerButton, at: Point) {
        let known = matches!(button, PointerButton::Primary | PointerButton::Secondary);
        if !known || self.press.is_some() {
            return;
        }
        if let Some(held) = self.ground(at) {
            self.press = Some(Press {
                button,
                start: at,
                last: at,
                dragging: false,
                held,
            });
        }
    }

    fn ground(&self, at: Point) -> Option<(f64, f64)> {
        self.camera?.ground(at, self.size)
    }

    fn drag(&mut self, to: Point) -> Outcome {
        let (Some(press), Some(camera)) = (&mut self.press, &mut self.camera) else {
            return Outcome::Nothing;
        };
        press.dragging |= (to.x - press.start.x).hypot(to.y - press.start.y) > DRAG_START;
        if !press.dragging {
            return Outcome::Nothing;
        }
        if press.button == PointerButton::Primary {
            // Tính từ điểm đã nắm chứ không cộng từng bước, nên kéo lâu cũng không trôi.
            camera.place(press.held, to, self.size);
        } else {
            camera.rotate(
                f64::from(to.x - press.last.x),
                f64::from(to.y - press.last.y),
            );
        }
        press.last = to;
        Outcome::Redraw
    }

    fn release(&mut self, button: PointerButton, at: Point) -> Outcome {
        let Some(press) = self.press.take_if(|press| press.button == button) else {
            return Outcome::Nothing;
        };
        if press.dragging || button != PointerButton::Primary {
            return Outcome::Nothing;
        }
        let hit = self.hit(at).map(|lot| lot.id.clone());
        self.highlight_stale |= hit != self.selected;
        self.selected = hit;
        Outcome::Clicked(self.selected.clone())
    }

    /// Tính từ lúc bắt đầu chụm, nên chạm giới hạn phóng rồi kéo tiếp cũng không trôi.
    fn pinch(&mut self, phase: PinchPhase, center: Point, scale: f64) -> Outcome {
        let tallest = self.tallest();
        match (phase, &mut self.camera, self.pinch) {
            (PinchPhase::Started, Some(camera), _) => {
                let held = camera.ground(center, self.size);
                self.pinch = held.map(|held| (camera.distance, held));
                Outcome::Nothing
            }
            (PinchPhase::Moved, Some(camera), Some((start, held))) if scale > 0.0 => {
                camera.set_distance(start / scale, tallest);
                camera.place(held, center, self.size);
                Outcome::Redraw
            }
            _ => {
                self.pinch = None;
                Outcome::Nothing
            }
        }
    }

    /// Phóng quanh điểm mặt đất dưới con trỏ.
    fn wheel(&mut self, delta: ScrollDelta, at: Point) -> Outcome {
        let dp = match delta {
            ScrollDelta::Lines { y, .. } => f64::from(y) * LINE,
            ScrollDelta::Points { y, .. } => f64::from(y),
            _ => 0.0,
        };
        let (tallest, held) = (self.tallest(), self.ground(at));
        let (Some(camera), Some(held)) = (&mut self.camera, held) else {
            return Outcome::Nothing;
        };
        if dp == 0.0 {
            return Outcome::Nothing;
        }
        camera.set_distance(camera.distance * (-dp * ZOOM_PER_DP).exp(), tallest);
        camera.place(held, at, self.size);
        Outcome::Redraw
    }

    /// Lô có nhà hoặc sân gần mắt nhất dưới `at`.
    pub fn hit(&self, at: Point) -> Option<&Lot> {
        let (eye, dir) = self.camera?.ray(at, self.size)?;
        let mut best: Option<(f64, &Lot)> = None;
        for lot in &self.lots {
            if let Some(distance) = House::new(lot, (0.0, 0.0)).hit(eye, dir)
                && best.is_none_or(|(nearest, _)| distance < nearest)
            {
                best = Some((distance, lot));
            }
        }
        best.map(|(_, lot)| lot)
    }

    /// Các lưới của khu nhà và màu của chúng. Mỗi vật có một màu, và engine chỉ gộp các vật liền nhau chung lưới thành một lệnh
    /// vẽ. Nhà mỗi lô một hình nên không chung lưới được; vì vậy mọi mặt cùng màu nằm trong một lưới, và số lệnh vẽ không tăng
    /// theo số nhà.
    pub fn parts(&self) -> Vec<(Shape, Color)> {
        let Some((min, max)) = self.bounds else {
            return Vec::new();
        };
        let origin = self.origin();
        let gather = |part: Part, state: Option<State>| {
            let mut shape = Shape::default();
            for lot in &self.lots {
                if state.is_none_or(|state| state == lot.state) {
                    House::new(lot, origin).faces(part, |corners| shape.face(corners));
                }
            }
            shape
        };
        let mut parts = Vec::new();
        for state in [State::Free, State::Held, State::Sold] {
            parts.push((gather(Part::Walls, Some(state)), wall_color(state)));
            parts.push((gather(Part::Roof, Some(state)), state.color()));
        }
        parts.push((gather(Part::Windows, None), WINDOW));
        parts.push((gather(Part::Door, None), DOOR));
        let mut shadows = Shape::default();
        for lot in &self.lots {
            let shadow = House::new(lot, origin).shadow();
            if !shadow.is_empty() {
                shadows.face(&shadow);
            }
        }
        parts.push((shadows, SHADOW));
        parts.push((gather(Part::Yard, None), YARD));
        // Đường nằm dưới sân một ít và rộng hơn khu đất, để hai mặt không tranh nhau độ sâu.
        let offset = DVec3::new(origin.0, 0.0, origin.1);
        let (a, b) = (min - offset - max.y, max - offset + max.y);
        let at = |x, z| DVec3::new(x, -0.02 * max.y, z);
        let mut road = Shape::default();
        road.face(&[at(a.x, b.z), at(b.x, b.z), at(b.x, a.z), at(a.x, a.z)]);
        parts.push((road, ROAD));
        parts.retain(|(shape, _)| !shape.indices.is_empty());
        parts
    }

    /// Lưới của lô đang chọn: đúng các đỉnh đã có trong [`Town::parts`]. Vẽ nó trước, vì hai mặt trùng khít thì engine giữ vật đứng
    /// trước. Cửa, cửa sổ và bóng giữ màu cũ.
    pub fn highlight(&self) -> Option<Shape> {
        let id = self.selected.as_ref()?;
        let house = House::new(self.lots.iter().find(|lot| lot.id == *id)?, self.origin());
        let mut shape = Shape::default();
        for part in [Part::Yard, Part::Walls, Part::Roof] {
            house.faces(part, |corners| shape.face(corners));
        }
        Some(shape)
    }

    /// Nhãn nằm trong cửa sổ, vẽ đè lên ô 3D; `measure` đo chữ (`Context::measure_text`). Tâm nhãn ở đúng chỗ của nó trên mặt đất,
    /// cỡ chữ theo bậc.
    pub fn labels(&self, mut measure: impl FnMut(&str, &TextStyle) -> Size) -> Vec<PlacedLabel> {
        let Some(camera) = self.camera.filter(|_| self.has_font) else {
            return Vec::new();
        };
        let mut shown = Vec::new();
        for label in &self.labels {
            let place = DVec3::new(label.x, 0.0, label.y);
            let Some(((x, y), scale)) = camera.project(place, self.size) else {
                continue;
            };
            let style = TextStyle::new(label_size(label.size, scale));
            let text = measure(&label.text, &style);
            let (w, h) = (
                text.width + 2.0 * LABEL_PAD.0,
                text.height + 2.0 * LABEL_PAD.1,
            );
            let (left, top) = (x - f64::from(w) / 2.0, y - f64::from(h) / 2.0);
            let inside = left < f64::from(self.size.width) && top < f64::from(self.size.height);
            if !inside || left + f64::from(w) <= 0.0 || top + f64::from(h) <= 0.0 {
                continue;
            }
            let corner = Point::new(left as f32, top as f32);
            let origin = Point::new(corner.x + LABEL_PAD.0, corner.y + LABEL_PAD.1);
            shown.push(PlacedLabel {
                back: RectPrimitive::new(Rect::new(corner, Size::new(w, h)), LABEL_BACK)
                    .rounded(h / 2.0),
                text: TextPrimitive::new(origin, &label.text, LABEL_COLOR, style),
            });
        }
        shown
    }
}

fn bounds(lots: &[Lot]) -> Option<(DVec3, DVec3)> {
    lots.iter()
        .map(|lot| {
            let height = House::new(lot, (0.0, 0.0)).height();
            (
                DVec3::new(lot.x, 0.0, lot.y),
                DVec3::new(lot.x + lot.w, height, lot.y + lot.h),
            )
        })
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
}
