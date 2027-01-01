//! Đọc mô hình `.glb` (ADR 0020) thành các lưới kèm ma trận và màu của từng vật.
//!
//! Đầu vào không tin cậy: tệp hỏng trả [`LoadError`], không panic, và có trần cỡ tệp, cỡ khối JSON, số vật, số đỉnh, số tam giác.
//!
//! Đọc: cảnh mặc định (không có thì cảnh đầu), cây nút với phép biến đổi, lưới tam giác (`POSITION`, `NORMAL`, chỉ số),
//! `baseColorFactor`, và `baseColorTexture` khi ảnh là PNG nằm trong tệp (`TEXCOORD_n`, bộ lọc, cách lặp). Dữ liệu chỉ lấy từ
//! khối BIN trong tệp. Thiếu pháp tuyến thì tính pháp tuyến phẳng và bỏ tam giác diện tích 0; có pháp tuyến thì chiều đỉnh của tam giác được lật cho khớp (ADR 0020 QĐ-2).
//!
//! Ảnh không đọc được (JPEG, ảnh rời, ảnh hỏng, quá lớn) không làm tệp bị từ chối: vật hiện màu, và [`Part::note`] nói vì sao.
//!
//! Không đọc: `.gltf` rời, URI, accessor `sparse`, strip/fan/điểm/đường, ảnh JPEG, mọi ảnh ngoài ảnh màu, lặp kiểu gương,
//! `KHR_texture_transform`, hoạt hình, xương, morph. Phần mở rộng mà tệp bắt buộc (`extensionsRequired`) thì tệp bị từ chối.
//!
//! Dữ liệu được đọc ở đây thay vì qua `Reader` của `gltf`: bản 1.4.1 không kiểm biên khi lập iterator accessor.

use std::collections::HashMap;
use std::rc::Rc;

use glam::{DVec3, Mat4, Vec3, Vec4};
use gltf::accessor::{DataType, Dimensions};
use gltf::material::AlphaMode;
use gltf::texture::{MagFilter, WrappingMode};

use pavo_engine::Error;
use pavo_engine::display_list::ImageSampling;
use pavo_engine::graphics::image::{DecodeLimits, DecodedImage, decode_png};
use pavo_engine::graphics::{MeshData, TextureWrap};

/// Lưới của tệp: mảng đỉnh để bấm chọn (`MeshData` không cho đọc lại đỉnh), và dữ liệu đã qua phép kiểm của engine.
///
/// Ví dụ không đọc `normals` và `uvs`, test không đọc `data`.
#[derive(Debug)]
#[allow(dead_code)]
pub struct Shape {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Toạ độ ảnh theo đỉnh; rỗng khi vật không có ảnh.
    pub uvs: Vec<[f32; 2]>,
    /// Mỗi ba chỉ số một tam giác.
    pub indices: Vec<u32>,
    pub data: MeshData,
}

/// Một vật của mô hình: một primitive glTF tại một nút.
#[derive(Debug, Clone)]
pub struct Part {
    /// Lưới ở hệ toạ độ riêng. Nhiều nút dùng cùng primitive thì dùng chung một `Shape`.
    pub shape: Rc<Shape>,
    /// Ma trận từ hệ của lưới ra hệ của cảnh.
    pub transform: Mat4,
    /// RGBA **tuyến tính**, trong `[0, 1]`.
    pub base_color: [f32; 4],
    /// Ảnh nhân với `base_color`, nếu đọc được.
    pub picture: Option<Picture>,
    /// Vì sao vật không hiện đúng ảnh mà tệp ghi, nếu có chuyện đó.
    pub note: Option<&'static str>,
}

/// Ảnh màu của một vật và cách đọc nó.
#[derive(Debug, Clone)]
pub struct Picture {
    /// Nhiều vật dùng cùng ảnh thì dùng chung.
    pub image: Rc<DecodedImage>,
    pub sampling: ImageSampling,
    pub wrap: TextureWrap,
}

/// Trần cho một tệp. Đỉnh và tam giác tính trên mọi lưới **khác nhau** của mô hình cộng lại.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub file_bytes: usize,
    /// Cỡ khối JSON (gồm đệm), kiểm trước khi giải mã: cấu trúc giải mã tốn bộ nhớ gấp nhiều lần văn bản.
    pub json_bytes: usize,
    pub parts: usize,
    pub vertices: usize,
    pub triangles: usize,
    /// Byte RGBA8 của mọi ảnh khác nhau cộng lại. Ảnh vượt thì vật của nó hiện màu, tệp không bị từ chối.
    pub image_bytes: u64,
}

impl Limits {
    /// Đề xuất, chưa đo. Số đỉnh và số tam giác là trần của `MeshData::new`.
    pub const DEFAULT: Self = Self {
        file_bytes: 256 << 20,
        json_bytes: 4 << 20,
        parts: 4096,
        vertices: 1 << 22,
        triangles: 1 << 22,
        image_bytes: 256 << 20,
    };
}

/// Lý do một tệp bị từ chối.
#[derive(Debug, Clone, PartialEq)]
pub enum LoadError {
    /// Không phải `.glb` 2.0 đủ byte.
    NotGlb,
    /// JSON sai hoặc không đạt kiểm của `gltf`.
    Invalid(String),
    /// Hợp lệ nhưng bộ đọc này không đọc.
    Unsupported(&'static str),
    /// Accessor trỏ ra ngoài dữ liệu.
    Accessor,
    /// Một nút được tới hai lần: chu trình hoặc nhiều cha.
    NotATree,
    /// Ma trận của nút không hữu hạn hoặc không afin.
    Transform,
    /// Không có vật nào để vẽ.
    NoGeometry,
    /// Vượt [`Limits`].
    TooLarge,
    /// Dữ liệu lưới sai: câu của engine, hoặc của bộ đọc khi nó phải kiểm trước.
    Mesh(String),
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotGlb => write!(f, "không phải tệp .glb 2.0 đủ byte"),
            Self::Invalid(why) => write!(f, "nội dung glTF sai: {why}"),
            Self::Unsupported(what) => write!(f, "bộ đọc này không đọc: {what}"),
            Self::Accessor => write!(f, "accessor trỏ ra ngoài dữ liệu"),
            Self::NotATree => write!(f, "các nút không phải một cây"),
            Self::Transform => write!(f, "ma trận của một nút không dùng được"),
            Self::NoGeometry => write!(f, "không có lưới tam giác nào để vẽ"),
            Self::TooLarge => write!(f, "mô hình quá lớn"),
            Self::Mesh(why) => write!(f, "lưới sai: {why}"),
        }
    }
}

/// Đọc một tệp `.glb` đã ở trong bộ nhớ, với [`Limits::DEFAULT`].
pub fn load(bytes: &[u8]) -> Result<Vec<Part>, LoadError> {
    load_with(bytes, &Limits::DEFAULT)
}

/// Như [`load`], với trần do nơi gọi đưa.
pub fn load_with(bytes: &[u8], limits: &Limits) -> Result<Vec<Part>, LoadError> {
    if bytes.len() > limits.file_bytes {
        return Err(LoadError::TooLarge);
    }
    let (document, bin) = parse(bytes, limits.json_bytes)?;
    let scene = document
        .default_scene()
        .or_else(|| document.scenes().next())
        .ok_or(LoadError::NoGeometry)?;

    let mut reader = Reader {
        bin: &bin,
        vertices_left: limits.vertices,
        triangles_left: limits.triangles,
        image_bytes_left: limits.image_bytes,
        images: HashMap::new(),
    };
    let mut meshes = HashMap::new();
    let mut parts = Vec::new();
    let mut seen = vec![false; document.nodes().len()];
    // Không đệ quy: độ sâu của cây do tệp quyết.
    let mut stack = Vec::new();
    push_nodes(&mut stack, &mut seen, scene.nodes(), Mat4::IDENTITY)?;
    while let Some((node, parent)) = stack.pop() {
        let transform = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        if !transform.is_finite() || transform.row(3) != Vec4::W {
            return Err(LoadError::Transform);
        }
        push_nodes(&mut stack, &mut seen, node.children(), transform)?;
        let Some(mesh) = node.mesh() else { continue };
        for primitive in mesh.primitives() {
            if parts.len() >= limits.parts {
                return Err(LoadError::TooLarge);
            }
            let key = (mesh.index(), primitive.index());
            // Vật liệu thuộc primitive, nên ảnh cũng dùng lại được cùng lưới.
            let (shape, picture, note) = match meshes.get(&key) {
                Some(known) => known,
                None => {
                    let (shape, picture, note) = reader.surface(&document, &primitive)?;
                    meshes.entry(key).or_insert((Rc::new(shape), picture, note))
                }
            };
            let material = primitive.material().pbr_metallic_roughness();
            parts.push(Part {
                shape: Rc::clone(shape),
                transform,
                base_color: material.base_color_factor().map(|c| c.clamp(0.0, 1.0)),
                picture: picture.clone(),
                note: *note,
            });
        }
    }
    if parts.is_empty() {
        return Err(LoadError::NoGeometry);
    }
    Ok(parts)
}

/// Đầu tệp, JSON và khối BIN. `gltf` 1.4.1 có hai chỗ panic với tệp hỏng nên phải kiểm trước khi gọi.
fn parse(bytes: &[u8], json_bytes: usize) -> Result<(gltf::Document, Vec<u8>), LoadError> {
    // 1. `Glb::from_slice` lấy độ dài ghi ở byte 8..12 trừ 12 mà không kiểm.
    let length = bytes
        .get(8..12)
        .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if !bytes.starts_with(b"glTF") || length.is_none_or(|length| length < 12) {
        return Err(LoadError::NotGlb);
    }
    let glb = gltf::binary::Glb::from_slice(bytes).map_err(|_| LoadError::NotGlb)?;
    if glb.json.len() > json_bytes {
        return Err(LoadError::TooLarge);
    }
    let root: gltf::json::Root = gltf::json::deserialize::from_slice(&glb.json)
        .map_err(|e| LoadError::Invalid(e.to_string()))?;
    // 2. Bước kiểm của `gltf` lập chỉ số `accessors[POSITION]` không kiểm biên.
    let accessors = root.accessors.len();
    let dangling = root
        .meshes
        .iter()
        .flat_map(|mesh| &mesh.primitives)
        .any(|p| p.attributes.values().any(|a| a.value() >= accessors));
    if dangling {
        return Err(LoadError::Invalid(
            "thuộc tính trỏ ra ngoài accessors".into(),
        ));
    }
    let document =
        gltf::Document::from_json(root).map_err(|e| LoadError::Invalid(e.to_string()))?;
    Ok((
        document,
        glb.bin.map(|bin| bin.into_owned()).unwrap_or_default(),
    ))
}

/// Xếp các nút con vào ngăn xếp theo thứ tự của tệp. Nút đã xếp rồi thì đây không phải cây.
fn push_nodes<'a>(
    stack: &mut Vec<(gltf::Node<'a>, Mat4)>,
    seen: &mut [bool],
    nodes: impl Iterator<Item = gltf::Node<'a>>,
    parent: Mat4,
) -> Result<(), LoadError> {
    let start = stack.len();
    for node in nodes {
        if std::mem::replace(&mut seen[node.index()], true) {
            return Err(LoadError::NotATree);
        }
        stack.push((node, parent));
    }
    stack[start..].reverse();
    Ok(())
}

/// Kết quả đọc một ảnh: ảnh, hoặc vì sao không có.
type Decoded = Result<Rc<DecodedImage>, &'static str>;

/// Đọc lưới và ảnh từ khối BIN, trừ dần vào ngân sách chung của mô hình.
struct Reader<'b> {
    bin: &'b [u8],
    vertices_left: usize,
    triangles_left: usize,
    image_bytes_left: u64,
    /// Theo chỉ số ảnh, và vật liệu có bỏ alpha của ảnh không.
    images: HashMap<(usize, bool), Decoded>,
}

impl Reader<'_> {
    /// Lưới của `primitive` cùng ảnh màu của nó; câu đi kèm nói vì sao không có ảnh, hay ảnh khác với điều tệp ghi.
    fn surface(
        &mut self,
        document: &gltf::Document,
        primitive: &gltf::Primitive<'_>,
    ) -> Result<(Shape, Option<Picture>, Option<&'static str>), LoadError> {
        let material = primitive.material();
        let pbr = material.pbr_metallic_roughness();
        let Some(info) = pbr.base_color_texture() else {
            return Ok((self.mesh(primitive, None)?, None, None));
        };
        let texture = info.texture();
        let opaque = material.alpha_mode() == AlphaMode::Opaque;
        let image = match self.image(document, texture.source().index(), opaque) {
            Ok(image) => image,
            Err(why) => return Ok((self.mesh(primitive, None)?, None, Some(why))),
        };
        let shape = self.mesh(primitive, Some(info.tex_coord()))?;
        if shape.uvs.is_empty() {
            let why = "toạ độ ảnh thiếu hoặc sai";
            return Ok((shape, None, Some(why)));
        }
        let sampler = texture.sampler();
        let sampling = match sampler.mag_filter() {
            Some(MagFilter::Nearest) => ImageSampling::Nearest,
            _ => ImageSampling::Linear,
        };
        let (wrap, note) = match (sampler.wrap_s(), sampler.wrap_t()) {
            (WrappingMode::Repeat, WrappingMode::Repeat) => (TextureWrap::Repeat, None),
            (WrappingMode::ClampToEdge, WrappingMode::ClampToEdge) => (TextureWrap::Clamp, None),
            _ => (
                TextureWrap::Repeat,
                Some("ảnh lặp kiểu gương, hoặc hai chiều lặp khác nhau: vẽ lặp thường"),
            ),
        };
        let picture = Picture {
            image,
            sampling,
            wrap,
        };
        Ok((shape, Some(picture), note))
    }

    fn image(&mut self, document: &gltf::Document, index: usize, opaque: bool) -> Decoded {
        if let Some(known) = self.images.get(&(index, opaque)) {
            return known.clone();
        }
        let decoded = self.decode(document, index, opaque);
        self.images.insert((index, opaque), decoded.clone());
        decoded
    }

    /// Đọc qua JSON thô: `Image::source` của `gltf` 1.4.1 panic khi ảnh thiếu `mimeType` hay thiếu cả hai nguồn.
    fn decode(&mut self, document: &gltf::Document, index: usize, opaque: bool) -> Decoded {
        let outside = "ảnh không nằm trong tệp";
        let image = document.as_json().images.get(index).ok_or(outside)?;
        let view = image.buffer_view.as_ref().ok_or(outside)?;
        let view = document.views().nth(view.value()).ok_or(outside)?;
        let data = self.view(&view).map_err(|_| outside)?;
        if data.starts_with(&[0xff, 0xd8, 0xff]) {
            return Err("ảnh JPEG: bộ đọc này chỉ đọc PNG");
        }
        let mut limits = DecodeLimits::default();
        limits.max_dimension = 8192;
        limits.max_decoded_bytes = self.image_bytes_left;
        let declared = declared_bytes(data).unwrap_or(0);
        let image = match decode_png(data, &limits) {
            Ok(image) => image,
            Err(Error::Budget(_)) => return Err("ảnh quá lớn"),
            Err(_) => {
                // Ảnh hỏng ở cuối vẫn tốn công giải mã cả ảnh: trừ như ảnh tốt, để công của cả tệp có trần.
                self.image_bytes_left = self.image_bytes_left.saturating_sub(declared);
                return Err("ảnh không phải PNG đọc được");
            }
        };
        self.image_bytes_left -= image.rgba().len() as u64;
        // Vật liệu OPAQUE bỏ alpha của ảnh; engine thì để lộ màu vật ở chỗ trong suốt.
        if !opaque || image.rgba().as_chunks::<4>().0.iter().all(|t| t[3] == 255) {
            return Ok(Rc::new(image));
        }
        let texels = image.rgba().as_chunks::<4>().0.iter();
        let solid = texels.flat_map(|&[r, g, b, _]| [r, g, b, 255]).collect();
        DecodedImage::from_rgba8(image.width(), image.height(), solid)
            .map(Rc::new)
            .map_err(|_| "ảnh quá lớn")
    }

    /// Byte của `view`, sau khi kiểm nó nằm trong khối BIN.
    fn view(&self, view: &gltf::buffer::View<'_>) -> Result<&[u8], LoadError> {
        let buffer = view.buffer();
        if buffer.index() != 0 || !matches!(buffer.source(), gltf::buffer::Source::Bin) {
            return Err(LoadError::Unsupported("buffer ngoài khối BIN"));
        }
        self.bin
            .get(..buffer.length())
            .and_then(|data| data.get(view.offset()..))
            .and_then(|data| data.get(..view.length()))
            .ok_or(LoadError::Accessor)
    }

    /// Bộ toạ độ ảnh `set` của `primitive`; rỗng nếu thiếu, sai kiểu hay không đủ `count` đỉnh.
    fn uvs(&self, primitive: &gltf::Primitive<'_>, set: u32, count: usize) -> Vec<[f32; 2]> {
        let accessor = primitive.get(&gltf::Semantic::TexCoords(set));
        let Some(accessor) = accessor.filter(|a| a.count() == count) else {
            return Vec::new();
        };
        if accessor.dimensions() != Dimensions::Vec2 {
            return Vec::new();
        }
        let (size, read): (usize, fn(&[u8]) -> f32) = match accessor.data_type() {
            DataType::F32 => (4, |b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            DataType::U8 => (1, |b| f32::from(b[0]) / 255.0),
            DataType::U16 => (2, |b| f32::from(u16::from_le_bytes([b[0], b[1]])) / 65535.0),
            _ => return Vec::new(),
        };
        self.elements(&accessor, 2 * size)
            .map(|all| all.map(|e| [read(e), read(&e[size..])]).collect())
            .unwrap_or_default()
    }

    /// `set`: bộ toạ độ ảnh cần đọc, nếu vật có ảnh.
    fn mesh(
        &mut self,
        primitive: &gltf::Primitive<'_>,
        set: Option<u32>,
    ) -> Result<Shape, LoadError> {
        if primitive.mode() != gltf::mesh::Mode::Triangles {
            return Err(LoadError::Unsupported("primitive không phải TRIANGLES"));
        }
        let positions = primitive
            .get(&gltf::Semantic::Positions)
            .ok_or(LoadError::Accessor)?;
        // Kiểm số lượng trước khi cấp phát.
        let vertex_count = positions.count();
        let index_count = primitive.indices().map_or(vertex_count, |a| a.count());
        if vertex_count > self.vertices_left || index_count / 3 > self.triangles_left {
            return Err(LoadError::TooLarge);
        }

        let positions = self.vec3(&positions)?;
        let indices = match primitive.indices() {
            Some(accessor) => self.indices(&accessor)?,
            None => (0..vertex_count as u32).collect(),
        };
        if !indices.len().is_multiple_of(3) {
            return Err(LoadError::Mesh(format!(
                "số chỉ số {} không chia hết cho 3",
                indices.len()
            )));
        }
        if let Some(at) = indices.iter().position(|&i| i as usize >= positions.len()) {
            return Err(LoadError::Mesh(format!(
                "chỉ số {} ở vị trí {at} trỏ ra ngoài mảng đỉnh",
                indices[at]
            )));
        }
        let uvs = set.map_or(Vec::new(), |set| self.uvs(primitive, set, positions.len()));
        let (positions, normals, uvs, indices) = match primitive.get(&gltf::Semantic::Normals) {
            Some(accessor) => {
                if accessor.count() != positions.len() {
                    return Err(LoadError::Mesh(format!(
                        "{} đỉnh nhưng {} pháp tuyến",
                        positions.len(),
                        accessor.count()
                    )));
                }
                let normals = self.vec3(&accessor)?;
                let indices = wind_to_normals(&positions, &normals, indices);
                (positions, normals, uvs, indices)
            }
            None => {
                let (corners, normals) = flat(&positions, &indices);
                let pick = |i: &u32| *i as usize;
                let uvs = match uvs.is_empty() {
                    true => uvs,
                    false => corners.iter().map(|i| uvs[pick(i)]).collect(),
                };
                let positions: Vec<_> = corners.iter().map(|i| positions[pick(i)]).collect();
                let indices = (0..positions.len() as u32).collect();
                (positions, normals, uvs, indices)
            }
        };

        // Tính theo số lớn hơn giữa đọc và giữ, để công đọc cũng có trần.
        let vertices = vertex_count.max(positions.len());
        self.vertices_left = self
            .vertices_left
            .checked_sub(vertices)
            .ok_or(LoadError::TooLarge)?;
        self.triangles_left -= index_count / 3;
        let data = MeshData::new(positions.clone(), normals.clone(), indices.clone());
        let data = data.map_err(|error| match error {
            Error::InvalidScene(why) => LoadError::Mesh(why),
            other => LoadError::Mesh(other.to_string()),
        })?;
        // Toạ độ ảnh không dùng được (NaN, quá lớn) chỉ làm mất ảnh, không mất lưới.
        let mapped = match uvs.is_empty() {
            true => None,
            false => data.clone().with_uvs(uvs.clone()).ok(),
        };
        Ok(Shape {
            positions,
            normals,
            uvs: if mapped.is_some() { uvs } else { Vec::new() },
            indices,
            data: mapped.unwrap_or(data),
        })
    }

    /// Các phần tử `size` byte của một accessor, sau khi kiểm cả dải nằm trong view, view nằm trong khối BIN.
    fn elements(
        &self,
        accessor: &gltf::Accessor<'_>,
        size: usize,
    ) -> Result<impl Iterator<Item = &[u8]>, LoadError> {
        if accessor.sparse().is_some() {
            return Err(LoadError::Unsupported("accessor sparse"));
        }
        let view = accessor.view().ok_or(LoadError::Accessor)?;
        let data = self.view(&view)?;
        let data = data.get(accessor.offset()..).ok_or(LoadError::Accessor)?;
        let stride = view.stride().unwrap_or(size);
        let count = accessor.count();
        let end = match count.checked_sub(1) {
            Some(last) => last.checked_mul(stride).and_then(|at| at.checked_add(size)),
            None => Some(0),
        };
        if stride < size || end.is_none_or(|end| end > data.len()) {
            return Err(LoadError::Accessor);
        }
        Ok((0..count).map(move |i| &data[i * stride..][..size]))
    }

    fn vec3(&self, accessor: &gltf::Accessor<'_>) -> Result<Vec<[f32; 3]>, LoadError> {
        if accessor.data_type() != DataType::F32 || accessor.dimensions() != Dimensions::Vec3 {
            return Err(LoadError::Unsupported("thuộc tính không phải VEC3 f32"));
        }
        let float = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        Ok(self
            .elements(accessor, 12)?
            .map(|e| [float(&e[0..]), float(&e[4..]), float(&e[8..])])
            .collect())
    }

    fn indices(&self, accessor: &gltf::Accessor<'_>) -> Result<Vec<u32>, LoadError> {
        let size = match (accessor.data_type(), accessor.dimensions()) {
            (DataType::U8, Dimensions::Scalar) => 1,
            (DataType::U16, Dimensions::Scalar) => 2,
            (DataType::U32, Dimensions::Scalar) => 4,
            _ => {
                return Err(LoadError::Unsupported(
                    "chỉ số không phải số nguyên không dấu",
                ));
            }
        };
        Ok(self
            .elements(accessor, size)?
            .map(|e| e.iter().rev().fold(0, |n, &b| n << 8 | u32::from(b)))
            .collect())
    }
}

/// Pháp tuyến hình học (chưa chuẩn hoá) của tam giác theo thứ tự đỉnh. `f64`: không tràn, không mất tam giác nhỏ.
fn face(positions: &[[f32; 3]], triangle: &[u32]) -> DVec3 {
    let [a, b, c] = [0, 1, 2].map(|i| Vec3::from(positions[triangle[i] as usize]).as_dvec3());
    (b - a).cross(c - a)
}

/// Lật chiều đỉnh của tam giác quay ngược với pháp tuyến của nó (ADR 0020 QĐ-2).
fn wind_to_normals(
    positions: &[[f32; 3]],
    normals: &[[f32; 3]],
    mut indices: Vec<u32>,
) -> Vec<u32> {
    for triangle in indices.as_chunks_mut::<3>().0 {
        let normal: DVec3 = triangle
            .iter()
            .map(|&i| Vec3::from(normals[i as usize]).as_dvec3())
            .sum();
        if face(positions, triangle).dot(normal) < 0.0 {
            triangle.swap(1, 2);
        }
    }
    indices
}

/// Byte RGBA8 theo cỡ mà header PNG (khối IHDR, luôn đứng đầu) ghi.
fn declared_bytes(png: &[u8]) -> Option<u64> {
    let (sides, _) = png.get(16..24)?.as_chunks::<4>();
    let [width, height] = [sides[0], sides[1]].map(|side| u64::from(u32::from_be_bytes(side)));
    width.checked_mul(height)?.checked_mul(4)
}

/// Mô hình không có pháp tuyến: mỗi tam giác ba đỉnh riêng mang pháp tuyến mặt, bỏ tam giác diện tích 0. Trả đỉnh gốc và pháp
/// tuyến của từng đỉnh mới.
fn flat(positions: &[[f32; 3]], indices: &[u32]) -> (Vec<u32>, Vec<[f32; 3]>) {
    let (mut corners, mut normals) = (Vec::new(), Vec::new());
    for triangle in indices.as_chunks::<3>().0 {
        let face = face(positions, triangle);
        if face == DVec3::ZERO {
            continue;
        }
        let normal = face.normalize_or_zero().as_vec3().to_array();
        corners.extend(triangle);
        normals.extend([normal; 3]);
    }
    (corners, normals)
}
