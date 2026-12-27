//! Hình của một lô: sân, tường, cửa sổ, cửa, mái. Cùng một danh sách mặt dùng cho lưới gửi lên GPU và cho phép bấm trúng, nên chỗ bấm
//! được luôn là chỗ nhìn thấy.
//!
//! Toạ độ cảnh tính bằng mét: `x` như bản đồ, `y` là độ cao, `z` là `y` của bản đồ. Mọi mặt có đỉnh ngược chiều kim đồng hồ khi nhìn từ
//! ngoài.

use glam::DVec3;
use pavo_engine::Error;
use pavo_engine::graphics::MeshData;

use super::flat::Lot;

/// Bề rộng nhà so với cạnh ngắn của lô; phần còn lại là sân.
const WIDTH: f64 = 0.76;
/// Nhà dài nhất bằng chừng này lần bề rộng: lô ống dài thì có sân trước và sân sau.
const LONGEST: f64 = 2.0;
/// Các số dưới đây so với bề rộng nhà, nên lô cỡ nào nhà cũng cân đối.
const EAVES: f64 = 0.07;
const DOOR_WIDTH: f64 = 0.24;
const DOOR_DEPTH: f64 = 0.03;
const WINDOW_WIDTH: f64 = 0.22;
/// Cửa sổ nhô khỏi tường một ít, để hai mặt không tranh nhau độ sâu. Bóng cũng nằm trên mặt sân như vậy.
const LIFT: f64 = 0.01;
/// Các số này so với chiều cao một tầng: cửa, mép dưới và mép trên của cửa sổ.
const DOOR_HEIGHT: f64 = 0.7;
const WINDOW: (f64, f64) = (0.35, 0.78);
/// Diện tích lô (m²) từ đó nhà là nhà phố, và từ đó là biệt thự.
const TOWNHOUSE: f64 = 80.0;
const VILLA: f64 = 120.0;

/// Hướng tới đèn; bóng trên nền đổ về phía ngược lại.
pub const LIGHT: [f32; 3] = [-0.55, 1.0, 0.45];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Yard,
    Walls,
    Windows,
    Door,
    Roof,
}

impl Part {
    /// Mọi phần bấm được. Bóng không có ở đây: nó đổ sang cả lô khác.
    const ALL: [Self; 5] = [
        Self::Yard,
        Self::Walls,
        Self::Windows,
        Self::Door,
        Self::Roof,
    ];
}

/// Kiểu nhà, theo diện tích lô.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Một tầng, mái hai dốc.
    Cottage,
    /// Hai tầng, mái bằng.
    Townhouse,
    /// Hai tầng, mái bốn dốc.
    Villa,
}

impl Style {
    /// Số tầng, chiều cao tường và chiều cao mái, hai số sau so với bề rộng nhà.
    fn shape(self) -> (u32, f64, f64) {
        match self {
            Self::Cottage => (1, 1.0, 0.45),
            Self::Townhouse => (2, 1.2, 0.12),
            Self::Villa => (2, 0.8, 0.3),
        }
    }
}

/// Nhà của một lô. Cửa luôn ở mặt phía dưới của bản đồ (`y` lớn); nóc chạy theo cạnh dài.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct House {
    /// Hai góc của lô trên mặt đất.
    lot: (DVec3, DVec3),
    center: DVec3,
    /// Nửa cỡ nhà theo `x` và `z`.
    half: (f64, f64),
    /// Bề rộng: cạnh ngắn của nhà.
    width: f64,
    pub style: Style,
}

impl House {
    /// `origin`: điểm bản đồ nằm ở gốc của cảnh.
    pub fn new(lot: &Lot, origin: (f64, f64)) -> Self {
        let min = DVec3::new(lot.x - origin.0, 0.0, lot.y - origin.1);
        let max = min + DVec3::new(lot.w, 0.0, lot.h);
        let width = lot.w.min(lot.h) * WIDTH;
        let half = |side: f64| (side * WIDTH).min(width * LONGEST) / 2.0;
        Self {
            lot: (min, max),
            center: (min + max) / 2.0,
            half: (half(lot.w), half(lot.h)),
            width,
            style: match lot.w * lot.h {
                area if area >= VILLA => Style::Villa,
                area if area >= TOWNHOUSE => Style::Townhouse,
                _ => Style::Cottage,
            },
        }
    }

    /// Bóng của nhà trên nền: bao lồi của tường và mái chiếu theo tia đèn, ngay trên mặt sân. Engine không có bóng đổ, nên bóng chỉ nằm
    /// trên đất, không leo lên tường nhà bên. Rỗng khi lô nhỏ tới mức bóng không có diện tích.
    pub fn shadow(&self) -> Vec<DVec3> {
        let light = DVec3::from(LIGHT.map(f64::from));
        let mut points = Vec::new();
        for part in [Part::Walls, Part::Roof] {
            self.faces(part, |corners| {
                let cast = |c: &DVec3| (*c - light * (c.y / light.y)).with_y(self.width * LIFT);
                points.extend(corners.iter().map(cast));
            });
        }
        hull(points)
    }

    /// Chiều cao tường.
    fn wall(&self) -> f64 {
        self.width * self.style.shape().1
    }

    /// Hai góc đối nhau của khối tường.
    fn body(&self) -> (DVec3, DVec3) {
        let half = DVec3::new(self.half.0, 0.0, self.half.1);
        let top = DVec3::Y * self.wall();
        (self.center - half, self.center + half + top)
    }

    /// Chiều cao một tầng.
    fn floor(&self) -> f64 {
        self.wall() / f64::from(self.style.shape().0)
    }

    /// Độ cao của nóc.
    pub fn height(&self) -> f64 {
        self.wall() + self.width * self.style.shape().2
    }

    /// Điểm giữa nóc.
    pub fn top(&self) -> DVec3 {
        self.center + DVec3::Y * self.height()
    }

    /// Đưa từng mặt (đa giác lồi, phẳng) của `part` cho `face`.
    pub fn faces(&self, part: Part, mut face: impl FnMut(&[DVec3])) {
        let (half_x, half_z) = self.half;
        let wall = self.wall();
        match part {
            Part::Yard => {
                let (a, b) = self.lot;
                let at = |x, z| DVec3::new(x, 0.0, z);
                face(&[at(a.x, b.z), at(b.x, b.z), at(b.x, a.z), at(a.x, a.z)]);
            }
            Part::Walls => {
                let (a, b) = self.body();
                sides(a, b, face);
            }
            // Mỗi tầng, mỗi tường hai cửa sổ, tường dài gấp đôi thì bốn: luôn là số chẵn, nên giữa tường trống cho cửa.
            Part::Windows => {
                let floor = self.floor();
                let half = self.width * WINDOW_WIDTH / 2.0;
                let (a, b) = self.body();
                sides(a, b, |wall| {
                    let long = wall[1] - wall[0];
                    let along = long.normalize_or_zero();
                    let out = along.cross(DVec3::Y) * (self.width * LIFT);
                    let count = if long.length() > self.width * 1.9 {
                        4
                    } else {
                        2
                    };
                    for level in 0..self.style.shape().0 {
                        for i in 0..count {
                            let share = (f64::from(i) + 0.5) / f64::from(count);
                            let middle = wall[0] + long * share + out;
                            let at = |side: f64, up: f64| {
                                middle + along * side + DVec3::Y * ((f64::from(level) + up) * floor)
                            };
                            face(&[
                                at(-half, WINDOW.0),
                                at(half, WINDOW.0),
                                at(half, WINDOW.1),
                                at(-half, WINDOW.1),
                            ]);
                        }
                    }
                });
            }
            Part::Door => {
                let front = self.center + DVec3::Z * half_z;
                let half = DVec3::X * (self.width * DOOR_WIDTH / 2.0);
                let out = DVec3::new(0.0, self.floor() * DOOR_HEIGHT, self.width * DOOR_DEPTH);
                let (a, b) = (front - half, front + half + out);
                sides(a, b, &mut face);
                lid(a, b, face);
            }
            Part::Roof if self.style == Style::Townhouse => {
                let eaves = self.width * EAVES;
                let half = DVec3::new(half_x + eaves, 0.0, half_z + eaves);
                let a = self.center - half + DVec3::Y * wall;
                let b = self.center + half + DVec3::Y * self.height();
                sides(a, b, &mut face);
                lid(a, b, face);
            }
            Part::Roof => {
                // Dựng với nóc theo `z`; nhà nằm ngang thì quay 90° quanh trục đứng (quay không đổi chiều của mặt).
                let across = half_x > half_z;
                let (short, long) = if across {
                    (half_z, half_x)
                } else {
                    (half_x, half_z)
                };
                let eaves = self.width * EAVES;
                let (short, long) = (short + eaves, long + eaves);
                let at = |x: f64, y: f64, z: f64| {
                    self.center
                        + if across {
                            DVec3::new(z, y, -x)
                        } else {
                            DVec3::new(x, y, z)
                        }
                };
                let low = |x, z| at(x, wall, z);
                let ridge = |z| self.top() + (at(0.0, 0.0, z) - self.center);
                // Mái bốn dốc: nóc thụt vào hai đầu, nên hai đầu cũng dốc như hai bên.
                let end = match self.style {
                    Style::Villa => long - short,
                    _ => long,
                };
                face(&[
                    low(-short, -long),
                    low(-short, long),
                    ridge(end),
                    ridge(-end),
                ]);
                face(&[low(short, long), low(short, -long), ridge(-end), ridge(end)]);
                face(&[low(-short, long), low(short, long), ridge(end)]);
                face(&[low(short, -long), low(-short, -long), ridge(-end)]);
            }
        }
    }

    /// Khoảng cách (theo độ dài `dir`) từ `eye` tới chỗ đầu tiên của lô mà tia chạm, tính cả sân.
    pub fn hit(&self, eye: DVec3, dir: DVec3) -> Option<f64> {
        let mut nearest: Option<f64> = None;
        for part in Part::ALL {
            self.faces(part, |corners| {
                if let Some(t) = hit_face(corners, eye, dir)
                    && nearest.is_none_or(|best| t < best)
                {
                    nearest = Some(t);
                }
            });
        }
        nearest
    }
}

/// Bốn mặt đứng của khối chữ nhật.
fn sides(a: DVec3, b: DVec3, mut face: impl FnMut(&[DVec3])) {
    let corners = [(a.x, b.z), (b.x, b.z), (b.x, a.z), (a.x, a.z)];
    for (i, &(x, z)) in corners.iter().enumerate() {
        let (next_x, next_z) = corners[(i + 1) % 4];
        face(&[
            DVec3::new(x, a.y, z),
            DVec3::new(next_x, a.y, next_z),
            DVec3::new(next_x, b.y, next_z),
            DVec3::new(x, b.y, z),
        ]);
    }
}

/// Mặt trên của khối chữ nhật.
fn lid(a: DVec3, b: DVec3, mut face: impl FnMut(&[DVec3])) {
    let at = |x, z| DVec3::new(x, b.y, z);
    face(&[at(a.x, b.z), at(b.x, b.z), at(b.x, a.z), at(a.x, a.z)]);
}

/// Bao lồi của các điểm cùng độ cao, mặt ngửa lên. Rỗng khi các điểm thẳng hàng.
fn hull(mut points: Vec<DVec3>) -> Vec<DVec3> {
    points.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.z.total_cmp(&b.z)));
    points.dedup();
    let half = |points: &mut dyn Iterator<Item = DVec3>| {
        let mut chain: Vec<DVec3> = Vec::new();
        for point in points {
            while let [.., a, b] = chain[..]
                && (b - a).cross(point - b).y <= 0.0
            {
                chain.pop();
            }
            chain.push(point);
        }
        // Điểm cuối là điểm đầu của nửa kia.
        chain.pop();
        chain
    };
    let mut around = half(&mut points.iter().copied());
    around.extend(half(&mut points.iter().rev().copied()));
    if around.len() < 3 {
        around.clear();
    }
    around
}

/// Pháp tuyến (chưa chuẩn hoá) của một mặt.
fn normal(corners: &[DVec3]) -> DVec3 {
    (corners[1] - corners[0]).cross(corners[2] - corners[0])
}

fn hit_face(corners: &[DVec3], eye: DVec3, dir: DVec3) -> Option<f64> {
    let normal = normal(corners);
    let toward = normal.dot(dir);
    // Mặt quay lưng về mắt luôn nằm sau một mặt khác của nhà.
    if toward >= 0.0 {
        return None;
    }
    let t = normal.dot(corners[0] - eye) / toward;
    let at = eye + dir * t;
    let next = corners.iter().cycle().skip(1);
    let inside = corners
        .iter()
        .zip(next)
        .all(|(&a, &b)| (b - a).cross(at - a).dot(normal) >= 0.0);
    (t > 0.0 && inside).then_some(t)
}

/// Lưới đang dựng, gộp nhiều mặt cùng màu.
#[derive(Debug, Clone, Default)]
pub struct Shape {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}

impl Shape {
    pub fn face(&mut self, corners: &[DVec3]) {
        let first = self.positions.len() as u32;
        // Lô nhỏ tới mức các đỉnh trùng nhau thì không có pháp tuyến; mặt đó cũng không nhìn thấy.
        let normal = normal(corners).normalize_or(DVec3::Y).as_vec3().to_array();
        for corner in corners {
            self.positions.push(corner.as_vec3().to_array());
            self.normals.push(normal);
        }
        for i in 2..corners.len() as u32 {
            self.indices.extend([first, first + i - 1, first + i]);
        }
    }

    /// Lỗi khi quá trần của engine: 4.194.304 đỉnh hoặc tam giác mỗi lưới.
    pub fn data(self) -> Result<MeshData, Error> {
        MeshData::new(self.positions, self.normals, self.indices)
    }
}
