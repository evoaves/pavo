//! Lưới tam giác, bộ gom đỉnh của lyon có giới hạn, và phép kiểm `scale`, `tolerance`.

use lyon_tessellation as lyon;
use lyon_tessellation::geometry_builder::{
    FillGeometryBuilder, GeometryBuilder, StrokeGeometryBuilder,
};

use crate::error::Error;

use super::prepare::Piece;
use super::work::{
    MAX_CROSSING_PAIRS, MAX_MESH_INDICES, MAX_MESH_VERTICES, MAX_TOLERANCE, MIN_RELATIVE_TOLERANCE,
    MIN_TOLERANCE,
};

/// Lưới tam giác ở pixel vật lý.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Mesh {
    pub(crate) positions: Vec<[f32; 2]>,
    pub(crate) indices: Vec<u32>,
}

impl Mesh {
    /// Thêm đa giác lồi có cạnh `edges`, chia thành quạt tam giác cùng hướng với lưới của lyon.
    pub(super) fn fan(&mut self, edges: &[Piece], turn: i128) {
        let base = self.positions.len() as u32;
        self.positions
            .extend(edges.iter().map(|edge| edge.start.to_array()));
        for k in 1..edges.len() as u32 - 1 {
            let (b, c) = if turn > 0 { (k + 1, k) } else { (k, k + 1) };
            self.indices.extend([base, base + b, base + c]);
        }
    }

    /// Nối `other` vào sau lưới này; quá `limits` thì `Err(Budget)`.
    pub(super) fn append(&mut self, other: &Self, limits: MeshLimits) -> Result<(), Error> {
        let base = self.positions.len();
        if base + other.positions.len() > limits.max_vertices {
            return Err(Error::Budget(
                "path tessellation exceeds the vertex limit".into(),
            ));
        }
        if self.indices.len() + other.indices.len() > limits.max_indices {
            return Err(Error::Budget(
                "path tessellation exceeds the index limit".into(),
            ));
        }
        self.positions.extend_from_slice(&other.positions);
        self.indices
            .extend(other.indices.iter().map(|&i| base as u32 + i));
        Ok(())
    }
}

/// Gom đỉnh/chỉ số, từ chối khi quá `max_vertices` (lyon trả `TooManyVertices`).
pub(super) struct Collector {
    mesh: Mesh,
    limits: MeshLimits,
    /// Đã có tam giác bị từ chối vì quá `max_indices`.
    indices_overflowed: bool,
}

/// Giới hạn kích thước một lưới: đỉnh VÀ chỉ số.
#[derive(Debug, Clone, Copy)]
pub(super) struct MeshLimits {
    pub(super) max_vertices: usize,
    pub(super) max_indices: usize,
    /// Số cặp đoạn chồng hộp bao tối đa khi tô (xem `MAX_CROSSING_PAIRS`).
    pub(super) max_crossing_pairs: u64,
}

impl MeshLimits {
    pub(super) const DEFAULT: Self = Self {
        max_vertices: MAX_MESH_VERTICES,
        max_indices: MAX_MESH_INDICES,
        max_crossing_pairs: MAX_CROSSING_PAIRS,
    };

    pub(super) fn collector(self) -> Collector {
        Collector {
            mesh: Mesh::default(),
            limits: self,
            indices_overflowed: false,
        }
    }
}

impl Collector {
    fn push(&mut self, position: [f32; 2]) -> Result<lyon::VertexId, lyon::GeometryBuilderError> {
        if self.mesh.positions.len() >= self.limits.max_vertices {
            return Err(lyon::GeometryBuilderError::TooManyVertices);
        }
        let id = lyon::VertexId::from_usize(self.mesh.positions.len());
        self.mesh.positions.push(position);
        Ok(id)
    }
}

impl GeometryBuilder for Collector {
    fn add_triangle(&mut self, a: lyon::VertexId, b: lyon::VertexId, c: lyon::VertexId) {
        // `add_triangle` không trả lỗi: ghi cờ và bỏ tam giác, `finish` đổi cờ thành `Err(Budget)`.
        if self.mesh.indices.len().saturating_add(3) > self.limits.max_indices {
            self.indices_overflowed = true;
            return;
        }
        self.mesh
            .indices
            .extend([a.offset(), b.offset(), c.offset()]);
    }
}

impl FillGeometryBuilder for Collector {
    fn add_fill_vertex(
        &mut self,
        vertex: lyon::FillVertex,
    ) -> Result<lyon::VertexId, lyon::GeometryBuilderError> {
        self.push(vertex.position().to_array())
    }
}

impl StrokeGeometryBuilder for Collector {
    fn add_stroke_vertex(
        &mut self,
        vertex: lyon::StrokeVertex,
    ) -> Result<lyon::VertexId, lyon::GeometryBuilderError> {
        self.push(vertex.position().to_array())
    }
}

/// `tolerance` có phân giải được path có cạnh hộp bao `extent` pixel không (điều kiện 2 của module): `tolerance ≥
/// MIN_RELATIVE_TOLERANCE × extent`, nếu không là `InvalidPath`. Phép kiểm DUY NHẤT, dùng chung cho tessellation và cull
/// của bộ vẽ (`gpu/path.rs`): path quá rộng so với tolerance là lỗi của path dù nằm ngoài clip.
pub(crate) fn check_resolution(extent: f64, tolerance: f32) -> Result<(), Error> {
    let floor = extent * MIN_RELATIVE_TOLERANCE;
    if f64::from(tolerance) < floor {
        return Err(Error::InvalidPath(format!(
            "tolerance {tolerance} px is below {floor} px, the resolution of a path {extent} px across"
        )));
    }
    Ok(())
}

pub(super) fn check_scale_and_tolerance(scale: f32, tolerance: f32) -> Result<(), Error> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(Error::InvalidPath(format!(
            "scale {scale} must be finite and positive"
        )));
    }
    if !tolerance.is_finite() || !(MIN_TOLERANCE..=MAX_TOLERANCE).contains(&tolerance) {
        return Err(Error::InvalidPath(format!(
            "tolerance {tolerance} px must be finite and within [{MIN_TOLERANCE}, {MAX_TOLERANCE}]"
        )));
    }
    Ok(())
}

pub(super) fn map_tessellation_error(error: lyon::TessellationError) -> Error {
    match error {
        lyon::TessellationError::GeometryBuilder(lyon::GeometryBuilderError::TooManyVertices) => {
            Error::Budget("path tessellation exceeds the vertex limit".into())
        }
        other => Error::InvalidPath(format!("cannot tessellate path: {other}")),
    }
}

impl Collector {
    /// Lưới kết quả, hoặc `Err(Budget)` nếu có tam giác bị bỏ vì quá giới hạn chỉ số.
    pub(super) fn finish(self) -> Result<Mesh, Error> {
        if self.indices_overflowed {
            return Err(Error::Budget(
                "path tessellation exceeds the index limit".into(),
            ));
        }
        Ok(self.mesh)
    }
}
