//! Camera nhìn nghiêng xuống mặt đất: dịch, phóng, xoay, và phép đổi giữa cửa sổ (dp) với mặt đất (mét).
//!
//! Góc nghiêng luôn đủ lớn để mọi điểm trong cửa sổ nằm trên mặt đất, không có đường chân trời: nhờ vậy điểm đang nắm lúc nào cũng xác
//! định được.

use glam::DVec3;
use pavo_engine::geometry::{Point, Size};

/// Góc mở dọc (radian).
pub const FOV_Y: f64 = 0.7;
/// Góc nhìn xuống (radian, 0 là ngang): nhỏ nhất, lớn nhất. Mức nhỏ nhất phải lớn hơn nửa [`FOV_Y`].
pub const PITCHES: (f64, f64) = (0.5, 1.5);
/// Góc lúc mở bản đồ.
const START: (f64, f64) = (0.4, 0.85);
/// Radian mỗi dp khi kéo xoay.
const TURN: f64 = 0.008;
/// Mắt cách mặt đất ở giữa cửa sổ xa nhất chừng này (mét).
const MAX_DISTANCE: f64 = 1.0e8;
/// Lề quanh khu đất khi đưa cả khu vào cửa sổ (dp).
const MARGIN: f64 = 24.0;

/// Tham số của `Camera3d::new`, trong toạ độ cảnh.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub eye: [f32; 3],
    pub target: [f32; 3],
    pub near: f32,
    pub far: f32,
}

/// Toạ độ giữ bằng `f64` và theo bản đồ; chỉ trừ gốc cảnh rồi đổi sang `f32` khi vẽ.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera {
    /// Điểm mặt đất ở giữa cửa sổ.
    pub target: (f64, f64),
    /// Từ mắt tới `target` (mét).
    pub distance: f64,
    pub yaw: f64,
    pub pitch: f64,
}

/// Ba trục của camera: sang phải, lên trên, và từ điểm nhìn về mắt.
struct Axes {
    right: DVec3,
    up: DVec3,
    back: DVec3,
}

impl Camera {
    fn axes(&self) -> Axes {
        let (sin_yaw, cos_yaw) = self.yaw.sin_cos();
        let (sin_pitch, cos_pitch) = self.pitch.sin_cos();
        let back = DVec3::new(cos_pitch * sin_yaw, sin_pitch, cos_pitch * cos_yaw);
        let right = DVec3::new(cos_yaw, 0.0, -sin_yaw);
        Axes {
            right,
            up: back.cross(right),
            back,
        }
    }

    fn target(&self) -> DVec3 {
        DVec3::new(self.target.0, 0.0, self.target.1)
    }

    /// Tia từ mắt qua điểm `at` của cửa sổ, trong toạ độ bản đồ: mắt, và hướng tiến 1 m theo hướng nhìn. `None` khi cửa sổ không có
    /// diện tích.
    pub fn ray(&self, at: Point, size: Size) -> Option<(DVec3, DVec3)> {
        let (width, height) = area(size)?;
        let Axes { right, up, back } = self.axes();
        let per_dp = 2.0 * (FOV_Y / 2.0).tan() / height;
        let x = (f64::from(at.x) - width / 2.0) * per_dp;
        let y = (height / 2.0 - f64::from(at.y)) * per_dp;
        Some((
            self.target() + back * self.distance,
            right * x + up * y - back,
        ))
    }

    /// Điểm mặt đất dưới `at`. Con trỏ bị kéo lên quá mép trên cửa sổ thì tính như ở mép đó: cao hơn nữa có thể là trời.
    pub fn ground(&self, at: Point, size: Size) -> Option<(f64, f64)> {
        let (eye, dir) = self.ray(Point::new(at.x, at.y.max(0.0)), size)?;
        let hit = eye + dir * (eye.y / -dir.y);
        hit.is_finite().then_some((hit.x, hit.z))
    }

    /// Chỗ của `point` (toạ độ bản đồ, `y` là độ cao) trong cửa sổ, và số dp của một mét ở đó. `None` khi nó ở sau hoặc sát mắt.
    pub fn project(&self, point: DVec3, size: Size) -> Option<((f64, f64), f64)> {
        let (width, height) = area(size)?;
        let Axes { right, up, back } = self.axes();
        let from_target = point - self.target();
        let depth = self.distance - from_target.dot(back);
        if depth <= self.near() {
            return None;
        }
        let scale = height / 2.0 / (FOV_Y / 2.0).tan() / depth;
        let x = width / 2.0 + from_target.dot(right) * scale;
        let y = height / 2.0 - from_target.dot(up) * scale;
        Some(((x, y), scale))
    }

    /// Dịch để điểm mặt đất `held` về dưới `at`.
    pub fn place(&mut self, held: (f64, f64), at: Point, size: Size) {
        if let Some(now) = self.ground(at, size) {
            self.target.0 += held.0 - now.0;
            self.target.1 += held.1 - now.1;
        }
    }

    /// Đặt khoảng cách, trong giới hạn. Không bao giờ gần hơn ba lần `tallest` (nóc cao nhất): mắt luôn ở trên mọi mái nhà.
    pub fn set_distance(&mut self, distance: f64, tallest: f64) {
        self.distance = distance.min(MAX_DISTANCE).max(nearest(tallest));
    }

    /// Xoay quanh giữa cửa sổ khi con trỏ đi `(dx, dy)` dp: cảnh quay theo tay, kéo xuống thì nhìn từ cao hơn.
    pub fn rotate(&mut self, dx: f64, dy: f64) {
        self.yaw = (self.yaw - dx * TURN).rem_euclid(std::f64::consts::TAU);
        self.pitch = (self.pitch + dy * TURN).clamp(PITCHES.0, PITCHES.1);
    }

    /// Góc mặc định, đủ xa để hộp từ `min` tới `max` nằm trọn trong cửa sổ. `None` khi cửa sổ không có diện tích.
    pub fn fit(min: DVec3, max: DVec3, size: Size) -> Option<Self> {
        let (width, height) = area(size)?;
        let center = (min + max) / 2.0;
        let mut camera = Self {
            target: (center.x, center.z),
            distance: 0.0,
            yaw: START.0,
            pitch: START.1,
        };
        let Axes { right, up, back } = camera.axes();
        // Tang của nửa góc nhìn, sau khi trừ lề.
        let room = |length: f64| (length - 2.0 * MARGIN).max(length / 2.0) / height;
        let (across, along) = (room(width), room(height));
        let tan = (FOV_Y / 2.0).tan();
        let mut distance = 0.0_f64;
        for corner in 0..8 {
            let pick = |bit: u32, a: f64, b: f64| if corner >> bit & 1 == 0 { a } else { b };
            let corner = DVec3::new(
                pick(0, min.x, max.x),
                pick(1, min.y, max.y),
                pick(2, min.z, max.z),
            ) - camera.target();
            let sideways = corner.dot(right).abs() / (tan * across);
            let vertical = corner.dot(up).abs() / (tan * along);
            distance = distance.max(sideways.max(vertical) + corner.dot(back));
        }
        camera.set_distance(distance, max.y);
        Some(camera)
    }

    fn near(&self) -> f64 {
        self.distance * 0.01
    }

    /// Tham số để vẽ; `origin` là điểm bản đồ nằm ở gốc của cảnh.
    pub fn view(&self, origin: (f64, f64)) -> View {
        let target = self.target() - DVec3::new(origin.0, 0.0, origin.1);
        let back = self.axes().back;
        // Độ sâu của mặt đất ở mép trên cửa sổ, chỗ xa nhất nhìn thấy.
        let (sin, cos) = self.pitch.sin_cos();
        let farthest = self.distance * sin / (sin - (FOV_Y / 2.0).tan() * cos);
        View {
            eye: (target + back * self.distance).as_vec3().to_array(),
            target: target.as_vec3().to_array(),
            near: self.near() as f32,
            far: (farthest * 1.1) as f32,
        }
    }
}

fn nearest(tallest: f64) -> f64 {
    (tallest * 3.0).max(1.0e-3)
}

fn area(size: Size) -> Option<(f64, f64)> {
    (size.width > 0.0 && size.height > 0.0).then(|| (f64::from(size.width), f64::from(size.height)))
}
