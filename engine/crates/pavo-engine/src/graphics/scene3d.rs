//! Dữ liệu 3D ở CPU (ADR 0020): các kiểu công khai của ô 3D, lưới có kiểm hợp lệ, camera, đèn, vật. **Experimental**.
//!
//! Chỉ có dữ liệu và toán: pass GPU ở `gpu/scene3d.rs`, bộ vẽ chuẩn ở CPU và phép chọn vật để đối chiếu chỉ có trong test
//! (`scene3d_ref`, [`tests`]). Phép tính ở `math3d.rs`; `glam` chỉ có trong test.
//!
//! Quy ước (ADR 0020 QĐ-2): hệ toạ độ thuận tay phải, Y hướng lên, camera nhìn theo −Z của nó. Mặt trước của tam giác
//! có thứ tự đỉnh ngược chiều kim đồng hồ. Depth **đảo**: mặt gần cho 1, mặt xa cho 0, lớn hơn là gần hơn. Pixel tính
//! từ góc trên-trái, y hướng xuống.

use std::fmt;
use std::sync::Arc;

use crate::error::Error;
use crate::geometry::{Color, Rect};
use crate::graphics::math3d::{DMat4, DVec3};
use crate::graphics::texture::{ImageSampling, TextureHandle};
use crate::resource::table::RawHandle;

#[cfg(test)]
pub(crate) mod tests;

/// Số đỉnh nhiều nhất của một lưới (đề xuất, chưa đo).
pub(crate) const MAX_MESH_VERTICES: usize = 1 << 22;
/// Số tam giác nhiều nhất của một lưới (đề xuất, chưa đo).
pub(crate) const MAX_MESH_TRIANGLES: usize = 1 << 22;
/// Trị tuyệt đối lớn nhất của một toạ độ (đỉnh, vị trí camera). Bình phương của nó còn xa trần `f32`.
pub(crate) const MAX_COORD: f32 = 1.0e9;
/// Byte GPU của một đỉnh: vị trí và pháp tuyến, mỗi thứ ba `f32`.
pub(crate) const VERTEX_BYTES: u64 = 24;
/// Byte GPU của một chỉ số `u32`.
pub(crate) const INDEX_BYTES: u64 = 4;
/// Byte GPU của toạ độ ảnh của một đỉnh, ở buffer riêng (ADR 0020 QĐ-11).
pub(crate) const UV_BYTES: u64 = 8;

/// Lý do một lưới bị từ chối. Bản công khai là chuỗi trong [`Error::InvalidScene`] (ADR 0020 QĐ-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MeshError {
    /// Không có đỉnh hoặc không có tam giác nào.
    Empty,
    /// Số pháp tuyến khác số đỉnh.
    NormalCount { positions: usize, normals: usize },
    /// Số chỉ số không chia hết cho 3.
    PartialTriangle { indices: usize },
    /// Quá [`MAX_MESH_VERTICES`] đỉnh.
    TooManyVertices(usize),
    /// Quá [`MAX_MESH_TRIANGLES`] tam giác.
    TooManyTriangles(usize),
    /// Vị trí của đỉnh có số không hữu hạn hoặc vượt [`MAX_COORD`].
    BadPosition { vertex: usize },
    /// Pháp tuyến của đỉnh có số không hữu hạn hoặc dài bằng 0.
    BadNormal { vertex: usize },
    /// Chỉ số thứ `at` trỏ ra ngoài mảng đỉnh.
    IndexOutOfRange { at: usize, index: u32 },
    /// Số toạ độ ảnh khác số đỉnh.
    UvCount { positions: usize, uvs: usize },
    /// Toạ độ ảnh của đỉnh có số không hữu hạn hoặc vượt [`MAX_COORD`].
    BadUv { vertex: usize },
}

impl From<MeshError> for Error {
    fn from(error: MeshError) -> Self {
        Self::InvalidScene(error.to_string())
    }
}

impl fmt::Display for MeshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match *self {
            Self::Empty => write!(f, "mesh has no vertices or no triangles"),
            Self::NormalCount { positions, normals } => {
                write!(f, "mesh has {positions} positions but {normals} normals")
            }
            Self::PartialTriangle { indices } => {
                write!(f, "mesh index count {indices} is not a multiple of 3")
            }
            Self::TooManyVertices(n) => {
                write!(f, "mesh has {n} vertices, limit is {MAX_MESH_VERTICES}")
            }
            Self::TooManyTriangles(n) => {
                write!(f, "mesh has {n} triangles, limit is {MAX_MESH_TRIANGLES}")
            }
            Self::BadPosition { vertex } => {
                write!(
                    f,
                    "mesh position {vertex} is not finite or exceeds {MAX_COORD:e}"
                )
            }
            Self::BadNormal { vertex } => {
                write!(f, "mesh normal {vertex} is not finite or has zero length")
            }
            Self::IndexOutOfRange { at, index } => {
                write!(f, "mesh index {index} at {at} is out of range")
            }
            Self::UvCount { positions, uvs } => {
                write!(f, "mesh has {positions} positions but {uvs} uvs")
            }
            Self::BadUv { vertex } => {
                write!(f, "mesh uv {vertex} is not finite or exceeds {MAX_COORD:e}")
            }
        }
    }
}

/// Hộp bao theo trục.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Aabb {
    pub(crate) min: glam::Vec3,
    pub(crate) max: glam::Vec3,
}

/// **Experimental.** A checked triangle mesh, ready to be given to `create_mesh`.
///
/// Cloning is cheap: the data is shared and cannot change after construction. The mesh lives in main memory only; the
/// copy on the GPU is made by `create_mesh` and owned by the renderer, so this value can be kept to create the mesh again
/// after [`PlatformEvent::GpuRestored`](crate::platform::PlatformEvent::GpuRestored), or dropped.
///
/// ```
/// use pavo_engine::graphics::MeshData;
///
/// // One triangle, facing +Z: its corners go counter-clockwise when seen from the front.
/// let mesh = MeshData::new(
///     vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
///     vec![[0.0, 0.0, 1.0]; 3],
///     vec![0, 1, 2],
/// )?;
/// # let _ = mesh;
///
/// // An index that points past the last vertex is refused.
/// assert!(MeshData::new(vec![[0.0; 3]], vec![[0.0, 0.0, 1.0]], vec![0, 0, 7]).is_err());
/// # Ok::<(), pavo_engine::Error>(())
/// ```
// `PartialEq` chỉ có trong test: chữ ký đã duyệt không hứa phép so.
#[derive(Debug, Clone)]
#[cfg_attr(test, derive(PartialEq))]
pub struct MeshData {
    inner: Arc<MeshInner>,
    /// Toạ độ ảnh theo đỉnh. Đứng riêng để thêm vào mà không phải chép phần đã kiểm.
    uvs: Option<Arc<Vec<[f32; 2]>>>,
}

#[derive(Debug)]
#[cfg_attr(test, derive(PartialEq))]
struct MeshInner {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    indices: Vec<u32>,
}

impl MeshData {
    /// Checks the arrays and takes them: one position and one normal per vertex, three indices per triangle.
    ///
    /// The front of a triangle is the side from which its corners go counter-clockwise. Both sides are drawn: there is no
    /// back-face culling. Normals are normalized here, so they may have any non-zero length.
    ///
    /// # Errors
    /// [`Error::InvalidScene`] when there is no vertex or no triangle, the two arrays have different lengths, the index
    /// count is not a multiple of 3, an index points past the last vertex, a position is not finite or is larger than 1e9
    /// in absolute value, a normal is not finite or has zero length, or the mesh has more than 4 194 304 vertices or
    /// triangles.
    pub fn new(
        positions: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        indices: Vec<u32>,
    ) -> Result<Self, Error> {
        Ok(Self::checked(positions, normals, indices)?)
    }

    /// Như [`Self::new`], với lý do từ chối còn ở dạng kiểu.
    pub(crate) fn checked(
        positions: Vec<[f32; 3]>,
        normals: Vec<[f32; 3]>,
        indices: Vec<u32>,
    ) -> Result<Self, MeshError> {
        check_counts(positions.len(), normals.len(), indices.len())?;
        for (vertex, p) in positions.iter().enumerate() {
            if !in_range(p) {
                return Err(MeshError::BadPosition { vertex });
            }
        }
        let mut normals = normals;
        for (vertex, n) in normals.iter_mut().enumerate() {
            // `f64`: bình phương của mọi `f32` khác 0 vẫn khác 0 và hữu hạn.
            let unit = DVec3::from_f32(*n).try_normalize();
            *n = unit.ok_or(MeshError::BadNormal { vertex })?.to_f32();
        }
        let count = positions.len();
        if let Some(at) = indices.iter().position(|&i| i as usize >= count) {
            return Err(MeshError::IndexOutOfRange {
                at,
                index: indices[at],
            });
        }
        let inner = Arc::new(MeshInner {
            positions,
            normals,
            indices,
        });
        Ok(Self { inner, uvs: None })
    }

    /// Adds texture coordinates, one pair per vertex, replacing any set before. Only an object with a texture
    /// ([`Object3d::with_texture`]) uses them, and it needs them.
    ///
    /// (0, 0) is the **top left** corner of the image and (1, 1) the bottom right one, as in glTF. Values outside that range
    /// are allowed: [`TextureWrap`] says what they show. Keep them near 0, because an `f32` has few digits left for the
    /// position inside the image when the value is large. They add 8 bytes per vertex on the GPU.
    ///
    /// ```
    /// use pavo_engine::graphics::MeshData;
    ///
    /// let corners = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    /// let mesh = MeshData::new(corners, vec![[0.0, 0.0, 1.0]; 3], vec![0, 1, 2])?;
    /// assert!(mesh.clone().with_uvs(vec![[0.0, 1.0], [1.0, 1.0], [0.0, 0.0]]).is_ok());
    /// // One pair per vertex: two pairs do not fit three vertices.
    /// assert!(mesh.with_uvs(vec![[0.0, 1.0], [1.0, 1.0]]).is_err());
    /// # Ok::<(), pavo_engine::Error>(())
    /// ```
    ///
    /// # Errors
    /// [`Error::InvalidScene`] when there are more or fewer pairs than vertices, or a value is not finite or is larger than
    /// 1e9 in absolute value.
    pub fn with_uvs(self, uvs: Vec<[f32; 2]>) -> Result<Self, Error> {
        Ok(self.checked_uvs(uvs)?)
    }

    /// Như [`Self::with_uvs`], với lý do từ chối còn ở dạng kiểu.
    pub(crate) fn checked_uvs(self, uvs: Vec<[f32; 2]>) -> Result<Self, MeshError> {
        let positions = self.positions().len();
        if uvs.len() != positions {
            return Err(MeshError::UvCount {
                positions,
                uvs: uvs.len(),
            });
        }
        // NaN không qua được phép so.
        let usable = |uv: &[f32; 2]| uv.iter().all(|c| c.abs() <= MAX_COORD);
        if let Some(vertex) = uvs.iter().position(|uv| !usable(uv)) {
            return Err(MeshError::BadUv { vertex });
        }
        Ok(Self {
            uvs: Some(Arc::new(uvs)),
            ..self
        })
    }

    /// Vị trí các đỉnh.
    pub(crate) fn positions(&self) -> &[[f32; 3]] {
        &self.inner.positions
    }

    /// Pháp tuyến đơn vị của các đỉnh.
    pub(crate) fn normals(&self) -> &[[f32; 3]] {
        &self.inner.normals
    }

    /// Các tam giác, theo chỉ số đỉnh.
    pub(crate) fn triangles(&self) -> &[[u32; 3]] {
        self.inner.indices.as_chunks::<3>().0
    }

    /// Toạ độ ảnh của các đỉnh, nếu có.
    pub(crate) fn uvs(&self) -> Option<&[[f32; 2]]> {
        self.uvs.as_ref().map(|uvs| uvs.as_slice())
    }

    /// Hộp bao của mọi đỉnh, kể cả đỉnh không tam giác nào dùng.
    #[cfg(test)]
    pub(crate) fn bounds(&self) -> Aabb {
        let start = Aabb {
            min: glam::Vec3::INFINITY,
            max: glam::Vec3::NEG_INFINITY,
        };
        let points = self.positions().iter().map(|&p| glam::Vec3::from(p));
        points.fold(start, |b, p| Aabb {
            min: b.min.min(p),
            max: b.max.max(p),
        })
    }

    /// Byte GPU của mọi buffer: đỉnh, chỉ số, và toạ độ ảnh nếu có.
    pub(crate) fn gpu_bytes(&self) -> u64 {
        self.positions().len() as u64 * VERTEX_BYTES
            + self.inner.indices.len() as u64 * INDEX_BYTES
            + self.uvs().map_or(0, |uvs| uvs.len() as u64 * UV_BYTES)
    }
}

/// Kiểm số lượng, trước khi đọc nội dung.
fn check_counts(positions: usize, normals: usize, indices: usize) -> Result<(), MeshError> {
    if positions == 0 || indices == 0 {
        return Err(MeshError::Empty);
    }
    if positions != normals {
        return Err(MeshError::NormalCount { positions, normals });
    }
    if !indices.is_multiple_of(3) {
        return Err(MeshError::PartialTriangle { indices });
    }
    if positions > MAX_MESH_VERTICES {
        return Err(MeshError::TooManyVertices(positions));
    }
    if indices / 3 > MAX_MESH_TRIANGLES {
        return Err(MeshError::TooManyTriangles(indices / 3));
    }
    Ok(())
}

/// Mọi toạ độ hữu hạn và không quá [`MAX_COORD`] (NaN cho `false`).
fn in_range(p: &[f32; 3]) -> bool {
    p.iter().all(|c| c.abs() <= MAX_COORD)
}

/// **Experimental.** Handle of a mesh owned by the renderer that created it.
///
/// The handle holds no data and dropping it destroys nothing: call `destroy_mesh`. A handle that was destroyed, that
/// belongs to another renderer, or that was created before the GPU was lost gives
/// [`Error::InvalidHandle`]; an object that uses such a handle is skipped and counted in
/// [`Diagnostics::mesh_draws_skipped`](crate::Diagnostics::mesh_draws_skipped).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct MeshHandle(RawHandle);

impl MeshHandle {
    /// Bọc tay cầm của bảng tài nguyên.
    pub(crate) const fn from_raw(raw: RawHandle) -> Self {
        Self(raw)
    }

    /// Tay cầm của bảng tài nguyên.
    pub(crate) const fn raw(self) -> RawHandle {
        self.0
    }
}

/// **Experimental.** What the GPU said about a mesh that has not been destroyed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MeshStatus {
    /// The mesh was accepted and the answer of the GPU is not known. It **can already be drawn**: draws wait for it in the
    /// GPU queue. Native builds know the answer inside `create_mesh` and never return this value.
    ///
    /// On the web a new mesh has this value until the browser answers, after the event that created it has returned. No event
    /// reports the change. A frame that draws the mesh before a refusal is known can fail too.
    Pending,
    /// The GPU accepted the mesh.
    Ready,
    /// The GPU refused the mesh: objects that use it are skipped. Its bytes still count until it is destroyed.
    Failed(MeshFailure),
}

/// **Experimental.** Why the GPU refused a mesh. A lost GPU is not listed here: `mesh_status` then returns
/// [`Error::DeviceLost`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MeshFailure {
    /// The GPU ran out of memory.
    OutOfMemory,
    /// The graphics layer rejected the call. This is a bug in the engine.
    Validation,
}

/// Một đèn hướng và ánh sáng nền.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Light {
    /// Hướng từ vật tới đèn, không cần dài 1.
    pub(crate) to_light: [f32; 3],
    pub(crate) diffuse: f64,
    pub(crate) ambient: f64,
}

/// Ma trận đặt vật dùng được: hữu hạn, hàng cuối (0, 0, 0, 1) (ADR 0020 QĐ-7). Vật có ma trận khác thì bị bỏ.
pub(crate) fn usable_model(model: &[[f32; 4]; 4]) -> bool {
    all_finite(model) && model.map(|column| column[3]) == [0.0, 0.0, 0.0, 1.0]
}

/// Mọi phần tử hữu hạn. Không dừng sớm: gần như ma trận nào cũng hữu hạn, và không rẽ nhánh thì nhanh hơn.
#[inline]
pub(crate) fn all_finite(m: &[[f32; 4]; 4]) -> bool {
    m.as_flattened()
        .iter()
        .fold(true, |ok, v| ok & v.is_finite())
}

/// Góc mở dọc nhỏ nhất và lớn nhất (radian).
const FOV_RANGE: (f32, f32) = (0.01, 3.13);

/// Lý do một camera bị từ chối. Bản công khai là chuỗi trong [`Error::InvalidScene`] (ADR 0020 QĐ-7).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CameraError {
    /// `eye` hoặc `target` có số không hữu hạn hoặc vượt [`MAX_COORD`].
    BadPosition,
    /// `eye` trùng `target`.
    NoDirection,
    /// `up` có số không hữu hạn, dài bằng 0, hoặc song song hướng nhìn.
    BadUp,
    /// Góc mở ngoài [`FOV_RANGE`].
    BadFov,
    /// Không có `0 < near < far` hữu hạn.
    BadDepthRange,
}

impl From<CameraError> for Error {
    fn from(error: CameraError) -> Self {
        Self::InvalidScene(error.to_string())
    }
}

impl fmt::Display for CameraError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadPosition => write!(
                f,
                "camera eye or target is not finite or exceeds {MAX_COORD:e}"
            ),
            Self::NoDirection => write!(f, "camera eye and target are the same point"),
            Self::BadUp => write!(
                f,
                "camera up is not finite, has zero length or is parallel to the view direction"
            ),
            Self::BadFov => write!(
                f,
                "camera fov_y is outside {}..={} radians",
                FOV_RANGE.0, FOV_RANGE.1
            ),
            Self::BadDepthRange => {
                write!(
                    f,
                    "camera near and far do not satisfy 0 < near < far < infinity"
                )
            }
        }
    }
}

/// Camera phối cảnh đã kiểm. Giữ đúng tham số `f32` của người gọi, không giữ hệ trục: camera nằm trong `Primitive`, nên cỡ của
/// nó là cỡ của MỌI lệnh vẽ 2D.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera {
    eye: [f32; 3],
    target: [f32; 3],
    up: [f32; 3],
    fov_y: f32,
    near: f32,
    far: f32,
}

/// Hệ trục trực chuẩn của camera.
struct Axes {
    right: DVec3,
    up: DVec3,
    forward: DVec3,
}

/// Tia trong không gian cảnh. `dir` dài 1; chỉ xét khoảng cách trong `[t_min, t_max]`.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Ray {
    pub(crate) origin: glam::DVec3,
    pub(crate) dir: glam::DVec3,
    pub(crate) t_min: f64,
    pub(crate) t_max: f64,
}

impl Camera {
    /// Camera ở `eye` nhìn tới `target`. `fov_y` là góc mở dọc (radian). Lỗi khi tham số không cho một phép
    /// chiếu; [`CameraError`] nêu từng ca.
    pub(crate) fn look_at(
        eye: impl Into<[f32; 3]>,
        target: impl Into<[f32; 3]>,
        up: impl Into<[f32; 3]>,
        fov_y: f32,
        near: f32,
        far: f32,
    ) -> Result<Self, CameraError> {
        let (eye, target, up) = (eye.into(), target.into(), up.into());
        if !(in_range(&eye) && in_range(&target)) {
            return Err(CameraError::BadPosition);
        }
        if !(FOV_RANGE.0..=FOV_RANGE.1).contains(&fov_y) {
            return Err(CameraError::BadFov);
        }
        if !(near > 0.0 && far > near && far.is_finite()) {
            return Err(CameraError::BadDepthRange);
        }
        let camera = Self {
            eye,
            target,
            up,
            fov_y,
            near,
            far,
        };
        camera.axes()?;
        Ok(camera)
    }

    /// Hệ trục. Lỗi chỉ xảy ra trong [`Self::look_at`]: camera đã dựng thì cùng phép tính này đã đạt.
    fn axes(&self) -> Result<Axes, CameraError> {
        let forward = (DVec3::from_f32(self.target) - self.eye())
            .try_normalize()
            .ok_or(CameraError::NoDirection)?;
        // `try_normalize` cũng từ chối `up` không hữu hạn.
        let up = DVec3::from_f32(self.up).try_normalize();
        let side = forward.cross(up.ok_or(CameraError::BadUp)?);
        let length = side.length();
        if length < 1.0e-6 {
            return Err(CameraError::BadUp);
        }
        let right = side * (1.0 / length);
        Ok(Axes {
            right,
            up: right.cross(forward),
            forward,
        })
    }

    /// Vị trí camera.
    pub(crate) fn eye(&self) -> DVec3 {
        DVec3::from_f32(self.eye)
    }

    /// Khoảng cách tới mặt gần và mặt xa.
    fn depth_range(&self) -> (f64, f64) {
        (f64::from(self.near), f64::from(self.far))
    }

    fn tan_half_fov(&self) -> f64 {
        (f64::from(self.fov_y) * 0.5).tan()
    }

    /// Ma trận từ cảnh sang clip cho đích `size` pixel (depth đảo, `0 ≤ z ≤ w`). `size` có cạnh 0 thì `None`.
    pub(crate) fn view_proj(&self, size: (u32, u32)) -> Option<DMat4> {
        let aspect = aspect(size)?;
        let axes = self.axes().ok()?;
        let (r, u, f) = (axes.right, axes.up, axes.forward);
        let (eye, (near, far)) = (self.eye(), self.depth_range());
        let view = DMat4([
            [r.x, u.x, -f.x, 0.0],
            [r.y, u.y, -f.y, 0.0],
            [r.z, u.z, -f.z, 0.0],
            [-r.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
        ]);
        // Ở khoảng cách d = −z: depth = z_clip / d = near × (far − d) / (d × (far − near)).
        let y = 1.0 / self.tan_half_fov();
        let k = near / (far - near);
        let proj = DMat4([
            [y / aspect, 0.0, 0.0, 0.0],
            [0.0, y, 0.0, 0.0],
            [0.0, 0.0, k, -1.0],
            [0.0, 0.0, k * far, 0.0],
        ]);
        Some(proj * view)
    }

    /// Pixel và depth của điểm `p`; `None` khi điểm nằm ngoài khoảng `[near, far]`.
    #[cfg(test)]
    pub(crate) fn project(&self, p: glam::DVec3, size: (u32, u32)) -> Option<glam::DVec3> {
        let m = glam::DMat4::from(self.view_proj(size)?);
        let forward = glam::DVec3::from(self.axes().ok()?.forward);
        let d = (p - glam::DVec3::from(self.eye())).dot(forward);
        let (near, far) = self.depth_range();
        if !(near..=far).contains(&d) {
            return None;
        }
        let ndc = m.project_point3(p);
        let (w, h) = (f64::from(size.0), f64::from(size.1));
        Some(glam::DVec3::new(
            (ndc.x + 1.0) * 0.5 * w,
            (1.0 - ndc.y) * 0.5 * h,
            ndc.z,
        ))
    }

    /// Điểm trong cảnh của pixel và depth `p`: phép ngược của [`Camera::project`].
    #[cfg(test)]
    pub(crate) fn unproject(&self, p: glam::DVec3, size: (u32, u32)) -> Option<glam::DVec3> {
        let along = self.along(p.x, p.y, size)?;
        let (near, far) = self.depth_range();
        Some(glam::DVec3::from(self.eye()) + along * (near * far / (p.z * (far - near) + near)))
    }

    /// Hướng của tia qua pixel `(x, y)`, tiến 1 đơn vị theo hướng nhìn.
    #[cfg(test)]
    fn along(&self, x: f64, y: f64, size: (u32, u32)) -> Option<glam::DVec3> {
        let aspect = aspect(size)?;
        let ndc = [
            x / f64::from(size.0) * 2.0 - 1.0,
            1.0 - y / f64::from(size.1) * 2.0,
        ];
        let (axes, tan) = (self.axes().ok()?, self.tan_half_fov());
        let [right, up, forward] = [axes.right, axes.up, axes.forward].map(glam::DVec3::from);
        Some(forward + right * (ndc[0] * tan * aspect) + up * (ndc[1] * tan))
    }

    /// Tia từ camera qua điểm pixel `(x, y)`, giới hạn trong khoảng nhìn thấy.
    #[cfg(test)]
    pub(crate) fn ray(&self, x: f64, y: f64, size: (u32, u32)) -> Option<Ray> {
        let along = self.along(x, y, size)?;
        let (near, far) = self.depth_range();
        // `along` tiến 1 đơn vị theo hướng nhìn, nên độ dài của nó đổi khoảng cách tới mặt phẳng thành khoảng cách theo tia.
        let stretch = along.length();
        Some(Ray {
            origin: self.eye().into(),
            dir: along / stretch,
            t_min: near * stretch,
            t_max: far * stretch,
        })
    }
}

/// Tỷ lệ rộng/cao của đích; `None` khi có cạnh 0.
fn aspect(size: (u32, u32)) -> Option<f64> {
    (size.0 > 0 && size.1 > 0).then(|| f64::from(size.0) / f64::from(size.1))
}

/// Chỗ tia chạm lưới.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Hit {
    /// Số thứ tự tam giác trong lưới.
    pub(crate) triangle: usize,
    /// Khoảng cách từ gốc tia, trong không gian cảnh.
    pub(crate) distance: f64,
    /// Điểm chạm, trong không gian cảnh.
    pub(crate) point: glam::DVec3,
}

/// Tích có hướng của hai thành phần x, y. `cross2(a, b)` là số đối đúng từng bit của `cross2(b, a)`.
#[cfg(test)]
fn cross2(a: glam::DVec3, b: glam::DVec3) -> f64 {
    a.x * b.y - a.y * b.x
}

/// Tam giác gần nhất của `mesh` (đặt bằng `model`) mà `ray` chạm, cả hai mặt. Bằng khoảng cách thì lấy tam giác có số
/// thứ tự nhỏ. Kín ở cạnh chung: tia đi đúng cạnh hay đỉnh chung của hai tam giác luôn chạm ít nhất một.
#[cfg(test)]
pub(crate) fn pick(mesh: &MeshData, model: &glam::Mat4, ray: &Ray) -> Option<Hit> {
    // Phép thử kín của Woop, Benthin và Wald (2013): đưa đỉnh về hệ trục của tia, nơi tia là trục z. Hàm cạnh của một cạnh
    // chung tính từ cùng hai điểm nên hai tam giác nhận hai số đối nhau đúng từng bit.
    let model = model.as_dmat4();
    let kz = ray.dir.abs().max_position();
    let (kx, ky) = ((kz + 1) % 3, (kz + 2) % 3);
    let scale = 1.0 / ray.dir[kz];
    let (sx, sy) = (ray.dir[kx] * scale, ray.dir[ky] * scale);
    let local = |i: u32| {
        let p = model.transform_point3(glam::Vec3::from(mesh.positions()[i as usize]).as_dvec3());
        let p = p - ray.origin;
        glam::DVec3::new(p[kx] - sx * p[kz], p[ky] - sy * p[kz], p[kz] * scale)
    };
    let mut best: Option<(usize, f64)> = None;
    for (triangle, corners) in mesh.triangles().iter().enumerate() {
        let [a, b, c] = corners.map(local);
        let edges = glam::DVec3::new(cross2(c, b), cross2(a, c), cross2(b, a));
        if edges.min_element() < 0.0 && edges.max_element() > 0.0 {
            continue;
        }
        let area = edges.element_sum();
        if area == 0.0 {
            continue;
        }
        let distance = edges.dot(glam::DVec3::new(a.z, b.z, c.z)) / area;
        // NaN (ma trận hỏng) không nằm trong khoảng nào.
        if (ray.t_min..=ray.t_max).contains(&distance) && best.is_none_or(|(_, d)| distance < d) {
            best = Some((triangle, distance));
        }
    }
    best.map(|(triangle, distance)| Hit {
        triangle,
        distance,
        point: ray.origin + ray.dir * distance,
    })
}

/// **Experimental.** The perspective camera of a 3D scene, looking from `eye` to `target`.
///
/// The scene is right-handed with Y up in the usual setup; the camera looks along its own −Z. The aspect ratio comes from
/// the size of the cell when it is drawn.
///
/// ```
/// use pavo_engine::graphics::Camera3d;
///
/// let up = [0.0, 1.0, 0.0];
/// let camera = Camera3d::new([0.0, 2.0, 5.0], [0.0; 3], up, 0.8, 0.1, 100.0)?;
/// # let _ = camera;
///
/// // The camera must look at some other point than its own position.
/// assert!(Camera3d::new([0.0; 3], [0.0; 3], up, 0.8, 0.1, 100.0).is_err());
/// # Ok::<(), pavo_engine::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Camera3d(Camera);

impl Camera3d {
    /// Checks the parameters and makes the camera.
    ///
    /// - `fov_y`: vertical opening angle in radians, from 0.01 to 3.13.
    /// - `near`, `far`: distances along the view direction, `0 < near < far`. Whatever lies outside is cut off, and the cut
    ///   is left open.
    /// - `up`: needs neither unit length nor a right angle to the view direction, but must not be parallel to it.
    ///
    /// # Errors
    /// [`Error::InvalidScene`] when the parameters give no projection: `eye` or `target` is not finite or has a coordinate
    /// larger than 1e9 in absolute value, they are the same point, or one of the rules above is broken.
    pub fn new(
        eye: [f32; 3],
        target: [f32; 3],
        up: [f32; 3],
        fov_y: f32,
        near: f32,
        far: f32,
    ) -> Result<Self, Error> {
        let camera = Camera::look_at(eye, target, up, fov_y, near, far)?;
        Ok(Self(camera))
    }

    /// Nhận camera đã kiểm.
    #[cfg(test)]
    pub(crate) const fn from_camera(camera: Camera) -> Self {
        Self(camera)
    }

    /// Phép chiếu cho bộ vẽ.
    pub(crate) fn camera(&self) -> &Camera {
        &self.0
    }
}

/// **Experimental.** One directional light plus ambient light.
///
/// The color of a surface with normal `n` is `color × min(1, ambient + diffuse × max(0, n · l))`, computed in linear
/// color, where `l` is the unit vector along `to_light`.
///
/// No value is refused: a negative or non-finite `diffuse` or `ambient` counts as 0, and a `to_light` that is zero or not
/// finite leaves only the ambient light.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Light3d {
    /// Direction from the scene to the light. Any length but zero.
    pub to_light: [f32; 3],
    /// Strength of the directional light; 1 fully lights a surface that faces it. Negative or non-finite counts as 0.
    pub diffuse: f32,
    /// Strength of the ambient light; 1 fully lights every surface. Negative or non-finite counts as 0.
    pub ambient: f32,
}

impl Light3d {
    /// A light in the direction `to_light`.
    pub fn new(to_light: [f32; 3], diffuse: f32, ambient: f32) -> Self {
        Self {
            to_light,
            diffuse,
            ambient,
        }
    }

    /// Đèn cho bộ vẽ, mọi số đã hữu hạn và không âm theo hợp đồng ở trên.
    pub(crate) fn light(&self) -> Light {
        let strength = |v: f32| {
            if v.is_finite() && v > 0.0 {
                f64::from(v)
            } else {
                0.0
            }
        };
        let finite = self.to_light.iter().all(|c| c.is_finite());
        Light {
            to_light: if finite { self.to_light } else { [0.0; 3] },
            diffuse: strength(self.diffuse),
            ambient: strength(self.ambient),
        }
    }
}

/// **Experimental.** What a texture shows where the coordinates of a mesh leave the range from 0 to 1, in both directions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum TextureWrap {
    /// The image repeats, as is the default in glTF. With [`ImageSampling::Linear`] its opposite edges blend into each
    /// other.
    #[default]
    Repeat,
    /// The texels at the edge go on.
    Clamp,
}

/// **Experimental.** The image on the surface of an [`Object3d`]: a texture of the application and how to read it.
///
/// The texture comes from `create_texture` of the same renderer, like the texture of a 2D image. Where a pixel covers more
/// than 2 texels, up to 4 samples in each direction are averaged, enough for 8 texels per pixel; there are no mipmaps, so a
/// larger image seen from far away, or a pattern that changes at every texel, can still flicker while it moves.
///
/// ```no_run
/// use pavo_engine::geometry::Color;
/// use pavo_engine::graphics::image::{DecodeLimits, decode_png};
/// use pavo_engine::graphics::{MeshData, Object3d, ObjectTexture, TextureWrap};
/// use pavo_engine::offscreen::{OffscreenConfig, OffscreenRenderer};
///
/// let mut renderer = OffscreenRenderer::new(OffscreenConfig::new())?;
/// let png = std::fs::read("wood.png").expect("a PNG file");
/// let wood = renderer.create_texture(&decode_png(&png, &DecodeLimits::default())?)?;
/// let corners = vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
/// let mesh = MeshData::new(corners, vec![[0.0, 0.0, 1.0]; 3], vec![0, 1, 2])?
///     .with_uvs(vec![[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]])?;
/// // White shows the image as it is; another color tints it.
/// let object = Object3d::new(renderer.create_mesh(&mesh)?, Color::WHITE)
///     .with_texture(ObjectTexture::new(wood).with_wrap(TextureWrap::Clamp));
/// # let _ = object;
/// # Ok::<(), pavo_engine::Error>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ObjectTexture {
    /// The texture.
    pub texture: TextureHandle,
    /// How it is sampled.
    pub sampling: ImageSampling,
    /// What lies outside the image.
    pub wrap: TextureWrap,
}

impl ObjectTexture {
    /// `texture`, sampled with [`ImageSampling::Linear`] and repeated.
    pub const fn new(texture: TextureHandle) -> Self {
        Self {
            texture,
            sampling: ImageSampling::Linear,
            wrap: TextureWrap::Repeat,
        }
    }

    /// Sets how the texture is sampled.
    #[must_use]
    pub const fn with_sampling(mut self, sampling: ImageSampling) -> Self {
        self.sampling = sampling;
        self
    }

    /// Sets what lies outside the image.
    #[must_use]
    pub const fn with_wrap(mut self, wrap: TextureWrap) -> Self {
        self.wrap = wrap;
        self
    }
}

/// **Experimental.** One object of a scene: a mesh, where to put it, one opaque color, and possibly an image on it.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct Object3d {
    /// The mesh to draw, created by the renderer that draws the scene. With a dead handle or a failed mesh the object is
    /// skipped and counted in [`Diagnostics::mesh_draws_skipped`](crate::Diagnostics::mesh_draws_skipped); the rest of the
    /// frame is drawn.
    pub mesh: MeshHandle,
    /// Matrix from the mesh to the scene, stored by **columns** as in glTF and WGSL: `transform[3]` is the translation. It
    /// must be finite and its last row must be (0, 0, 0, 1); otherwise the object is skipped and counted. The same happens
    /// when the matrix is so large that its product with the camera overflows `f32`. Mirroring and flattening matrices are
    /// allowed.
    pub transform: [[f32; 4]; 4],
    /// Color of the object. Alpha is ignored: objects are always opaque.
    pub color: Color,
    /// The image on the surface, `None` for the plain color. It is multiplied by [`color`](Self::color) in linear color, so
    /// white shows the image as it is. The object stays opaque: where the image is transparent, its plain color shows.
    ///
    /// The mesh must have texture coordinates ([`MeshData::with_uvs`]). Without them, or with a texture that is destroyed,
    /// failed or from another renderer, the object is skipped and counted like one with a dead mesh.
    pub texture: Option<ObjectTexture>,
}

impl Object3d {
    /// An object of color `color` without an image, placed by the identity matrix.
    pub fn new(mesh: MeshHandle, color: Color) -> Self {
        Self {
            mesh,
            transform: [
                [1.0, 0.0, 0.0, 0.0],
                [0.0, 1.0, 0.0, 0.0],
                [0.0, 0.0, 1.0, 0.0],
                [0.0, 0.0, 0.0, 1.0],
            ],
            color,
            texture: None,
        }
    }

    /// Puts an image on the object, replacing the current one.
    #[must_use]
    pub fn with_texture(self, texture: ObjectTexture) -> Self {
        Self {
            texture: Some(texture),
            ..self
        }
    }

    /// Places the object with `transform` (by columns), replacing the current matrix.
    #[must_use]
    pub fn with_transform(self, transform: [[f32; 4]; 4]) -> Self {
        Self { transform, ..self }
    }

    /// Ma trận đặt vật cho bộ vẽ; `None`: không dùng được, bỏ vật và đếm.
    pub(crate) fn model(&self) -> Option<[[f32; 4]; 4]> {
        Some(self.transform).filter(usable_model)
    }
}

/// **Experimental.** A 3D scene inside one rectangular cell of a 2D frame, drawn with
/// [`Primitive::Scene3d`](crate::display_list::Primitive::Scene3d).
///
/// What the display list draws before the cell lies under it, what comes later lies over it. Inside the cell, objects hide
/// each other by depth and not by their order in the list; only where two surfaces coincide exactly does the earlier
/// object win. Cloning is cheap: the list of objects is shared.
///
/// Neighbors in the list that use the same mesh and the same [`ObjectTexture`] (or none) are drawn with one draw call.
/// Objects are never reordered to make that happen, so a scene with many objects should keep those that share both next to
/// each other. Of two surfaces that coincide exactly, one with an image and one without, either can win.
///
/// Whether the cell gets 4 samples or 1 follows [`Msaa`](crate::graphics::msaa::Msaa) and the budget, for each cell on its
/// own. A cell that has no room at 4 samples is drawn at 1 and counted in
/// [`Diagnostics::effects_degraded`](crate::Diagnostics::effects_degraded); without room for that either it is left out and
/// counted in [`Diagnostics::scenes_skipped`](crate::Diagnostics::scenes_skipped).
///
/// Frame times have been measured on one real GPU (RTX 5060, Vulkan). The image, memory use and a real window have been
/// checked on software adapters at most, and on the web it only compiles.
///
/// ```no_run
/// use pavo_engine::display_list::{DisplayList, Primitive};
/// use pavo_engine::geometry::{Color, Point, Rect, Size};
/// use pavo_engine::graphics::{Camera3d, Light3d, MeshData, Object3d, Scene3dPrimitive};
/// use pavo_engine::offscreen::{OffscreenConfig, OffscreenRenderer};
///
/// let mut renderer = OffscreenRenderer::new(OffscreenConfig::new())?;
/// let mesh = renderer.create_mesh(&MeshData::new(
///     vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
///     vec![[0.0, 0.0, 1.0]; 3],
///     vec![0, 1, 2],
/// )?)?;
/// let camera = Camera3d::new([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0], 0.8, 0.1, 100.0)?;
/// let light = Light3d::new([0.0, 1.0, 1.0], 0.8, 0.2);
/// let cell = Rect::new(Point::new(20.0, 20.0), Size::new(200.0, 150.0));
/// let scene = Scene3dPrimitive::new(cell, camera, light, [Object3d::new(mesh, Color::rgb(0.9, 0.4, 0.1))])
///     .with_background(Color::rgb(0.1, 0.1, 0.15));
/// let mut list = DisplayList::new();
/// list.push(Primitive::Scene3d(scene));
/// # Ok::<(), pavo_engine::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct Scene3dPrimitive {
    /// The cell, in dp.
    pub rect: Rect,
    /// Background color of the cell. Where it is transparent, the 2D content below shows through.
    pub background: Color,
    /// The camera.
    pub camera: Camera3d,
    /// The light.
    pub light: Light3d,
    /// The objects.
    pub objects: Arc<[Object3d]>,
}

impl Scene3dPrimitive {
    /// A scene in the cell `rect` (dp) with a transparent background.
    pub fn new(
        rect: Rect,
        camera: Camera3d,
        light: Light3d,
        objects: impl Into<Arc<[Object3d]>>,
    ) -> Self {
        Self {
            rect,
            background: Color::new(0.0, 0.0, 0.0, 0.0),
            camera,
            light,
            objects: objects.into(),
        }
    }

    /// Sets the background color of the cell.
    #[must_use]
    pub fn with_background(self, background: Color) -> Self {
        Self { background, ..self }
    }
}
