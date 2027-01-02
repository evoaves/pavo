//! Vẽ chữ: atlas glyph R8 (xếp theo kệ) + pipeline quad có mặt nạ alpha, và atlas RGBA8 (tạo lười,
//! tính vào ngân sách) cho glyph màu (emoji bitmap, COLR).

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use super::admit::{Admit, Item, SceneHolder};
use super::glyph_images::GlyphImages;
use super::glyph_runs::{self, GlyphRuns, RunKey, Written};
use super::instance::{linear_rgba, write_quad};
use super::pipeline::{PerSamples, create_textured_quad_pipeline, texture_sampler_layout};
use crate::damage::{PixelBox, add_glyph_ink, quad_misses};
use crate::display_list::TextPrimitive;
use crate::geometry::Zoom;
use crate::resource::{BYTES_PER_QUAD, Demand, FLOATS_PER_QUAD};
use crate::text::{ExactGlyph, GlyphBitmap, GlyphKey, ImageBox, PlacedGlyph, Raster, Stretch};
use crate::text::{TextContrast, TextSystem, any_size};

/// Shader chữ mặt nạ và chữ màu, kèm phần lấy mẫu ảnh kéo giãn.
pub(super) const TEXT_WGSL: &str = concat!(
    include_str!("glyph_stretch.wgsl"),
    include_str!("text.wgsl")
);
pub(super) const TEXT_COLOR_WGSL: &str = concat!(
    include_str!("glyph_stretch.wgsl"),
    include_str!("text_color.wgsl")
);

/// Cỡ em (pixel) mà ảnh glyph của chữ có mức phóng không hạ xuống dưới khi ảnh lớn hơn không dựng được.
const SMALLEST_RETRY_PX: f32 = 64.0;

/// Độ tăng tương phản của chữ đen ([`contrast`]). Đo với DirectWrite (thang xám, tham số mặc định của Windows, Segoe UI
/// 12–28 px, tỉ lệ 100–200 %): 1,8 cho lệch nhỏ nhất khi trộn tuyến tính.
const DARK_CONTRAST: f32 = 1.8;

/// Độ chói tuyến tính của màu chữ mà từ đó độ tăng bắt đầu giảm, và từ đó thì hết. Bộ vẽ không biết màu nền: chữ tối coi như
/// trên nền sáng. Chữ từ xám vừa trở lên thường nằm trên nền tối, ở đó trộn tuyến tính đã đậm bằng hoặc hơn DirectWrite.
const CONTRAST_FADE: [f32; 2] = [0.12, 0.24];

/// Độ tăng tương phản `k` của glyph màu `color` (tuyến tính): `text.wgsl` đổi độ phủ `c` thành `c(1 + k)/(1 + kc)`, giữ
/// nguyên 0 và 1. Số 0 là không đổi.
fn contrast([r, g, b, _]: [f32; 4]) -> f32 {
    let luminance = 0.2126 * r + 0.7152 * g + 0.0722 * b;
    let [from, to] = CONTRAST_FADE;
    let amount = ((to - luminance) / (to - from)).clamp(0.0, 1.0);
    // Màu không hữu hạn (NaN) cũng về 0.
    if amount > 0.0 {
        DARK_CONTRAST * amount
    } else {
        0.0
    }
}

/// Cạnh atlas (pixel). Đầy thì xoá atlas và dựng lại ở khung sau.
const ATLAS_SIZE: u32 = 2048;
/// Byte của atlas glyph R8.
pub(crate) const ATLAS_BYTES: u64 = ATLAS_SIZE as u64 * ATLAS_SIZE as u64;

/// Cạnh atlas màu RGBA8 (pixel): 4 MiB. Nhỏ hơn atlas mặt nạ vì glyph màu ít và tạo lười.
const COLOR_ATLAS_SIZE: u32 = 1024;
/// Byte của atlas màu khi đã được tạo.
pub(crate) const COLOR_ATLAS_BYTES: u64 = COLOR_ATLAS_SIZE as u64 * COLOR_ATLAS_SIZE as u64 * 4;

#[derive(Debug, Clone)]
struct Shelf {
    y: u32,
    height: u32,
    cursor_x: u32,
}

/// Bộ xếp hình chữ nhật theo kệ ngang.
#[derive(Debug, Clone)]
pub(crate) struct ShelfPacker {
    size: u32,
    shelves: Vec<Shelf>,
    next_y: u32,
}

impl ShelfPacker {
    pub(crate) fn new(size: u32) -> Self {
        Self {
            size,
            shelves: Vec::new(),
            next_y: 0,
        }
    }

    /// Chỗ cho ảnh `width` x `height` trong cả atlas (chỉ test).
    #[cfg(test)]
    pub(crate) fn allocate(&mut self, width: u32, height: u32) -> Option<(u32, u32)> {
        self.allocate_above(self.size, width, height)
    }

    /// Chỗ cho ảnh `width` x `height`; `None` nếu hết chỗ. Không mở kệ mới vượt quá hàng `rows`, trừ kệ đầu tiên: phần dưới để
    /// dành cho ảnh khác.
    fn allocate_above(&mut self, rows: u32, width: u32, height: u32) -> Option<(u32, u32)> {
        if width > self.size || height > self.size {
            return None;
        }
        for shelf in &mut self.shelves {
            if shelf.height >= height && shelf.cursor_x + width <= self.size {
                let x = shelf.cursor_x;
                shelf.cursor_x += width;
                return Some((x, shelf.y));
            }
        }
        let rows = if self.shelves.is_empty() {
            self.size
        } else {
            rows
        };
        if self.next_y + height > rows {
            return None;
        }
        let y = self.next_y;
        self.shelves.push(Shelf {
            y,
            height,
            cursor_x: width,
        });
        self.next_y += height;
        Some((0, y))
    }

    pub(crate) fn reset(&mut self) {
        self.shelves.clear();
        self.next_y = 0;
    }
}

#[derive(Clone, Copy)]
struct Slot {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
    left: i32,
    top: i32,
    /// Nằm ở atlas màu (RGBA) thay vì atlas mặt nạ.
    color: bool,
}

impl Slot {
    /// Quad (pixel vật lý) của ảnh trong ô này cho `glyph`: đặt ở pixel nguyên, hay kéo giãn theo `stretch`.
    fn quad(&self, origin: (i32, i32), glyph: &PlacedGlyph, stretch: Option<Stretch>) -> [f32; 4] {
        let (offset, size) = ((self.left, self.top), (self.width, self.height));
        match stretch {
            None => glyph_quad(origin, glyph, offset, size),
            Some(stretch) => stretch.quad(offset, size),
        }
    }
}

/// Chỗ vẽ của một glyph chưa nạp: ảnh rasterize xong mà nằm ngoài `clip` thì không vào atlas.
struct Spot<'a> {
    origin: (i32, i32),
    glyph: &'a PlacedGlyph,
    clip: PixelBox,
    /// Quad của ảnh vừa bị bỏ vì nằm ngoài.
    hidden: Option<[f32; 4]>,
}

/// Atlas màu RGBA8, chỉ tạo khi gặp glyph màu đầu tiên (và còn ngân sách).
struct ColorAtlas {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
    packer: ShelfPacker,
}

/// Kết quả của `queue_text`.
pub(crate) struct Queued {
    /// Số instance glyph đã ghi.
    pub(crate) glyphs: u32,
    /// Số instance glyph màu đã ghi (vào buffer riêng).
    pub(crate) color_glyphs: u32,
    /// Số glyph/ký tự bỏ vì ngân sách instance (đã cộng vào `glyphs_dropped`).
    pub(crate) over_budget: u64,
    /// Biên pixel (chưa cắt clip) của mọi quad glyph đã ghi, theo `damage::quad_box`; `None` nếu không
    /// ghi quad nào hoặc không được yêu cầu tính (`record_ink` của `queue_text`).
    pub(crate) ink: Option<PixelBox>,
}

/// Giới hạn |toạ độ| pixel của gốc chữ (nhỏ hơn nhiều `i32::MAX`, chừa chỗ cho vị trí glyph).
const COORD_LIMIT: f32 = 1.0e9;

/// Gốc hộp chữ theo pixel vật lý (làm tròn, chặn trong `±COORD_LIMIT`); `None` nếu không hữu hạn (không vẽ).
pub(super) fn text_origin(text: &TextPrimitive, scale: f32) -> Option<(i32, i32)> {
    let (x, y) = (text.origin.x * scale, text.origin.y * scale);
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    // Chặn để cộng với vị trí glyph không tràn i32; chữ ở xa thế này nằm ngoài khung dù sao.
    Some((
        x.round().clamp(-COORD_LIMIT, COORD_LIMIT) as i32,
        y.round().clamp(-COORD_LIMIT, COORD_LIMIT) as i32,
    ))
}

/// Cắt chữ theo chỗ, TRƯỚC khi dàn (dàn chuỗi 1e6 ký tự tốn hàng trăm MB): mỗi glyph tối đa một instance, nên không
/// cần dàn nhiều ký tự hơn số instance còn ghi được trong chỗ `(gpu, cpu)` byte (instance phải vừa CẢ hai). Trả số ký tự
/// vừa chỗ và byte cắt `text` sau chừng ấy ký tự (ranh giới ký tự; `None` khi cả chuỗi vừa). Dùng chung cho đường vẽ
/// ([`TextRenderer::queue_text`], chỗ của phiên nhận chỗ) và lượt tính biên của lớp (`gpu/layer_bounds.rs`, chỗ tối đa
/// của ngân sách), để lượt biên không dàn phần chữ mà đường vẽ không bao giờ dàn.
pub(super) fn budget_cut(text: &str, (room_gpu, room_cpu): (u64, u64)) -> (usize, Option<usize>) {
    let fits =
        usize::try_from(room_gpu.min(room_cpu) / BYTES_PER_QUAD as u64).unwrap_or(usize::MAX);
    (fits, text.char_indices().nth(fits).map(|(cut, _)| cut))
}

/// Quad `[x, y, rộng, cao]` (pixel vật lý) của một glyph: gốc chữ + vị trí bút + lệch của ảnh glyph
/// (`left`, `top`, cỡ ảnh). Một định nghĩa cho cả instance ghi lên GPU lẫn biên damage.
pub(super) fn glyph_quad(
    origin: (i32, i32),
    glyph: &PlacedGlyph,
    (left, top): (i32, i32),
    (width, height): (u32, u32),
) -> [f32; 4] {
    [
        (origin.0 + glyph.x + left) as f32,
        (origin.1 + glyph.y - top) as f32,
        width as f32,
        height as f32,
    ]
}

/// Bút ở ngoài `view` hay cách mép trong không quá một em: glyph có thể nằm ngoài, đáng đo trước khi rasterize.
fn near_edge(key: &GlyphKey, (x, y): (i64, i64), [x0, y0, x1, y1]: [i64; 4]) -> bool {
    let em = f32::from_bits(key.font_size_bits).ceil() as i64;
    x - em < x0 || x + em > x1 || y - em < y0 || y + em > y1
}

/// Chỗ đặt glyph trong target đang dựng: gốc pixel nguyên `origin` của target trong toạ độ khung
/// (target lớp; `(0, 0)` ở gốc và viewport) và hệ số `alpha` nhân vào alpha của màu glyph (lớp lùi; 1 ở nơi khác).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct GlyphPlace {
    pub(crate) origin: (i32, i32),
    pub(crate) alpha: f32,
}

impl GlyphPlace {
    /// Quad (toạ độ khung) dời về toạ độ target và màu (Linear, alpha thẳng) nhân hệ số. Gốc 0 và hệ số 1 không tính
    /// gì. Gốc là số nguyên `<= 2^13` và quad glyph nguyên pixel, nên phép trừ chính xác.
    fn apply(self, quad: [f32; 4], color: [f32; 4]) -> ([f32; 4], [f32; 4]) {
        let mut quad = quad;
        let mut color = color;
        if self.origin != (0, 0) {
            quad[0] -= self.origin.0 as f32;
            quad[1] -= self.origin.1 as f32;
        }
        if self.alpha != 1.0 {
            color[3] *= self.alpha;
        }
        (quad, color)
    }
}

/// Phần của [`TextRenderer`] mà lần phát lại nội dung lớp trả về mốc trước lần dựng đầu: số
/// đếm, cờ glyph bị từ chối, số mục cache glyph (`entries`) và bộ xếp của hai atlas lúc chụp (`packer`; `color_packer`
/// là `None` khi atlas màu chưa có).
#[derive(Debug, Clone)]
pub(super) struct TextMark {
    glyphs_dropped: u64,
    glyphs_unsupported: u64,
    texts_skipped: u64,
    over_budget: u64,
    atlas_full: bool,
    mask_full: bool,
    color_full: bool,
    entries: usize,
    packer: ShelfPacker,
    color_packer: Option<ShelfPacker>,
    runs: u64,
}

/// Một mục của cache glyph: chỗ trong atlas (`None`: glyph không có ảnh, vd. khoảng trắng) và thứ tự chèn (số mục của
/// cache ngay trước khi chèn). Cache chỉ lớn lên bằng chèn ở cuối, chỉ bị xoá hết (đầu khung) hoặc cắt phần đuôi (lần
/// phát lại về bản chụp), nên thứ tự của các mục luôn đúng là `0..số mục` và mục chèn sau một lần chụp có thứ tự `>=` số
/// mục lúc chụp.
#[derive(Clone, Copy)]
struct Cached {
    slot: Option<Slot>,
    order: usize,
}

/// Ảnh glyph có vừa một atlas rỗng cạnh `side` không.
fn fits_atlas(bitmap: &GlyphBitmap, side: u32) -> bool {
    bitmap.width <= side && bitmap.height <= side
}

/// Số hàng atlas cạnh `size` mà một ảnh được mở kệ. Ảnh đã chia đôi `share` lần dùng tới 1/2, 3/4, 7/8... atlas, nên ảnh lớn
/// luôn chừa chỗ cho ảnh nhỏ hơn. `None`: cả atlas.
fn rows_for(size: u32, share: Option<u32>) -> u32 {
    share.map_or(size, |halvings| {
        size - size.checked_shr(halvings + 1).unwrap_or(0)
    })
}

/// Số mục tối đa của cache glyph trước khi bị xoá ở đầu khung kế tiếp.
const MAX_CACHE_ENTRIES: usize = 4096;

/// Glyph đã biết của một `TextSystem`. Id font trong `GlyphKey` chỉ có nghĩa trong `TextSystem` cấp nó
/// (font đầu tiên của mọi hệ có cùng id), nên mỗi hệ có bảng riêng.
#[derive(Default)]
struct GlyphTable {
    /// `None` = glyph không có ảnh (khoảng trắng): nhớ để khỏi rasterize lại.
    slots: HashMap<GlyphKey, Cached>,
    /// Khoá glyph không vẽ được đã biết (để khỏi đọc lại). KHÔNG xoá cùng `slots`: lý do nằm ở font và cỡ chữ, không ở chỗ
    /// còn lại của atlas, và khi atlas đầy thì `slots` bị xoá ở mọi khung. Dọn ở `TextRenderer::remember_unsupported`.
    unsupported: HashSet<GlyphKey>,
    /// Ảnh của chữ có mức phóng không đủ chỗ dù atlas vừa xoá, nên glyph dùng ảnh nhỏ hơn; giá trị: ảnh màu. Nhớ để các
    /// khung sau không dựng lại ảnh đó rồi lại làm đầy atlas. Xoá cùng atlas của nó.
    crowded: HashMap<GlyphKey, bool>,
}

pub(crate) struct TextRenderer {
    /// Pipeline chữ mặt nạ theo số mẫu: biến thể 1 mẫu tạo cùng bộ vẽ.
    pub(super) pipelines: PerSamples<wgpu::RenderPipeline>,
    pub(crate) bind_group: wgpu::BindGroup,
    /// Pipeline chữ màu theo số mẫu, như `pipelines`.
    pub(super) color_pipelines: PerSamples<wgpu::RenderPipeline>,
    pub(super) layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    color_atlas: Option<ColorAtlas>,
    /// Số glyph bỏ riêng vì ngân sách (atlas màu không vừa) trong lần `queue_text` hiện tại.
    over_budget: u64,
    texture: wgpu::Texture,
    packer: ShelfPacker,
    /// Mã của `TextSystem` mà `table` thuộc về.
    owner: u64,
    /// Bảng của hệ chữ đang vẽ: tra mỗi glyph chỉ đụng bảng này, hệ chữ được chọn một lần mỗi primitive.
    table: GlyphTable,
    /// Bảng (không rỗng) của các hệ chữ khác, theo mã hệ. Chung atlas với `table` nên `slots` xoá cùng lúc.
    parked: HashMap<u64, GlyphTable>,
    /// Tổng số mục `slots` và `unsupported` trong `parked`: giới hạn cache tính chung mọi hệ chữ.
    parked_slots: usize,
    parked_unsupported: usize,
    atlas_full: bool,
    /// Chính atlas mặt nạ đã hết chỗ (`atlas_full` khi đó cũng đặt).
    mask_full: bool,
    /// Như `mask_full`, của atlas màu.
    color_full: bool,
    /// Glyph gần nhất bị từ chối vì hết chỗ là glyph màu.
    refused_color: bool,
    /// Trong khung này atlas `[mặt nạ, màu]` có ảnh của chữ phóng còn thu nhỏ được ([`SMALLEST_RETRY_PX`]).
    shrinkable: [bool; 2],
    /// Khung này chia chỗ của atlas `[mặt nạ, màu]` theo cỡ ảnh ([`rows_for`]): khung trước hết chỗ khi chưa chia.
    tight: [bool; 2],
    /// Chỉ trong một lần phát lại nội dung lớp (rỗng ở mọi đường khác): glyph mà lần phát vừa
    /// bị bỏ đã chèn vào cache, đã đưa ra khỏi cache ở [`TextRenderer::begin_replay`], kèm chỗ đã ghi texel. Lần phát lại
    /// đi đúng đường của `main` từ trạng thái lúc chụp; gặp lại một glyph ở đây thì không rasterize, và nếu được cấp
    /// đúng chỗ cũ thì không tải lại (texel còn nguyên, [`TextRenderer::slot`]).
    stale: HashMap<GlyphKey, Option<Slot>>,
    /// Glyph không vẽ được từ khi tạo (atlas đầy hoặc cache đầy), để báo trong `Diagnostics`.
    glyphs_dropped: u64,
    /// Primitive chữ bỏ qua nguyên khối vì cache glyph đã đầy (không dàn chữ).
    texts_skipped: u64,
    /// Byte texel đã ghi vào atlas (R8 và RGBA) từ khi tạo; profiler đọc hiệu hai thời điểm.
    uploaded_bytes: u64,
    /// Glyph màu gặp phải (chưa hỗ trợ), tính mỗi lần xuất hiện.
    glyphs_unsupported: u64,
    /// Khoá glyph màu bị từ chối vì atlas màu không vừa ngân sách: khung sau hỏi lại ngân sách TRƯỚC khi rasterize. Xoá
    /// khi tạo được atlas màu, cùng `slots`, và khi chữ đến từ `TextSystem` khác `refused_by`.
    refused: HashSet<GlyphKey>,
    /// `TextSystem::identity` của các khoá trong `refused` (cùng khoá ở bộ font khác có thể là glyph khác).
    refused_by: (u64, u64),
    /// Ảnh glyph COLR v1 giữ lại trong lúc atlas không chứa hết một khung.
    pub(super) images: GlyphImages,
    /// Atlas vừa bị xoá vì khung trước không vừa: khung này có lẽ cũng vậy, nên giữ ảnh ngay từ đầu khung.
    keep_images: bool,
    /// Ảnh lớn nhất đang có của mỗi glyph ([`any_size`]), để chữ có mức phóng vẽ thay ảnh không nạp được. Chỉ dựng ở lần
    /// thiếu đầu tiên; bỏ khi chỗ trong atlas có thể đổi chủ.
    older: Option<HashMap<GlyphKey, (GlyphKey, Cached)>>,
    /// Khung này bắt đầu bằng lần chỉ xoá atlas màu: atlas mặt nạ và cache còn glyph của các khung trước.
    kept_text: bool,
    /// Quad của các đoạn chữ vẽ ở khung trước. Chúng trỏ vào chỗ trong atlas, nên bỏ khi chỗ đó có thể đổi chủ.
    pub(super) runs: GlyphRuns,
}

impl TextRenderer {
    pub(crate) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("glyph atlas"),
            size: wgpu::Extent3d {
                width: ATLAS_SIZE,
                height: ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor::default());
        let layout = texture_sampler_layout(device);
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glyph atlas"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });
        let mut text = Self {
            pipelines: PerSamples::default(),
            bind_group,
            color_pipelines: PerSamples::default(),
            layout,
            sampler,
            color_atlas: None,
            over_budget: 0,
            texture,
            packer: ShelfPacker::new(ATLAS_SIZE),
            owner: 0,
            table: GlyphTable::default(),
            parked: HashMap::new(),
            parked_slots: 0,
            parked_unsupported: 0,
            atlas_full: false,
            mask_full: false,
            color_full: false,
            refused_color: false,
            shrinkable: [false; 2],
            tight: [false; 2],
            stale: HashMap::new(),
            glyphs_dropped: 0,
            texts_skipped: 0,
            uploaded_bytes: 0,
            glyphs_unsupported: 0,
            refused: HashSet::new(),
            refused_by: (0, 0),
            images: GlyphImages::new(),
            keep_images: false,
            older: None,
            kept_text: false,
            runs: GlyphRuns::default(),
        };
        text.ensure_pipelines(device, format, 1);
        text
    }

    /// Tạo biến thể `samples` mẫu của hai pipeline chữ (mặt nạ, màu) cho đích `format` nếu chưa có.
    pub(super) fn ensure_pipelines(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        samples: u32,
    ) {
        self.pipelines.ensure(samples, |samples| {
            create_textured_quad_pipeline(
                device,
                format,
                &self.layout,
                "text",
                TEXT_WGSL,
                samples,
                None,
            )
        });
        self.color_pipelines.ensure(samples, |samples| {
            create_textured_quad_pipeline(
                device,
                format,
                &self.layout,
                "text color",
                TEXT_COLOR_WGSL,
                samples,
                None,
            )
        });
    }

    /// Byte GPU của atlas màu: 0 cho tới khi có glyph màu đầu tiên.
    pub(crate) fn color_atlas_bytes(&self) -> u64 {
        if self.color_atlas.is_some() {
            COLOR_ATLAS_BYTES
        } else {
            0
        }
    }

    pub(crate) fn color_bind_group(&self) -> Option<&wgpu::BindGroup> {
        self.color_atlas.as_ref().map(|a| &a.bind_group)
    }

    pub(crate) fn glyphs_dropped(&self) -> u64 {
        self.glyphs_dropped
    }

    pub(crate) fn glyphs_unsupported(&self) -> u64 {
        self.glyphs_unsupported
    }

    pub(crate) fn texts_skipped(&self) -> u64 {
        self.texts_skipped
    }

    /// Byte texel đã ghi vào atlas từ khi tạo (cộng dồn).
    pub(crate) fn uploaded_bytes(&self) -> u64 {
        self.uploaded_bytes
    }

    pub(crate) fn set_counters(&mut self, dropped: u64, unsupported: u64, skipped: u64) {
        self.texts_skipped = skipped;
        self.glyphs_dropped = dropped;
        self.glyphs_unsupported = unsupported;
    }

    /// Chụp trước lần dựng đầu của một lớp cần target (bảng phân loại ở
    /// `gpu/context/replay.rs`). Destructure đầy đủ: thêm trường mà không xếp loại (khôi phục hay giữ) là lỗi biên dịch.
    pub(super) fn replay_mark(&self) -> TextMark {
        let Self {
            // Khôi phục: số đếm của nội dung (glyph bỏ, glyph màu chưa hỗ trợ, chữ bỏ nguyên khối), số đếm tạm của
            // lần `queue_text` đang chạy, và cờ glyph mới bị từ chối (cuối khung đòi vẽ lại; lần phát lại gặp lại đúng
            // các glyph bị từ chối của nội dung nó nên tự đặt lại cờ, cờ của lần dựng bị bỏ không đòi vẽ lại thay nó).
            glyphs_dropped,
            glyphs_unsupported,
            texts_skipped,
            over_budget,
            atlas_full,
            mask_full,
            color_full,
            // Khôi phục: cache glyph (mục chèn sau lúc chụp ra khỏi cache) và bộ xếp của hai atlas, nên mọi quyết định
            // vẽ hay bỏ của lần phát lại (cổng cache đầy, trần cache, atlas hết chỗ) là của đường `main` từ trạng thái
            // lúc chụp, không từ trạng thái mà lần dựng bị bỏ để lại.
            table,
            parked_slots,
            packer,
            // Khôi phục: đoạn chữ ghi sau lúc chụp trỏ vào chỗ của các mục đó, nên bị bỏ cùng chúng.
            runs,
            // Giữ: hệ chữ đang chọn và bảng của các hệ khác. Một khung chỉ vẽ bằng một `TextSystem`, nên mục chèn sau lúc chụp
            // chỉ nằm ở `table` lúc phát lại; bảng đã cất chỉ có mục cũ hơn.
            owner: _,
            parked: _,
            parked_unsupported: _,
            // Giữ: khoá bị từ chối vì atlas màu không vừa (chỉ để hỏi ngân sách trước khi rasterize: gặp lại vẫn hỏi, vẫn đếm)
            // và ảnh COLR v1 ở CPU (nội dung theo khoá, tất định).
            refused: _,
            refused_by: _,
            images: _,
            keep_images: _,
            // Bỏ ở `begin_replay`: chỉ là bảng tra của `table`.
            older: _,
            // Giữ: đặt ở đầu khung, không đổi trong khung.
            kept_text: _,
            tight: _,
            // Giữ: lần phát lại gặp cùng glyph theo cùng thứ tự nên tự đặt lại đúng như vậy. `crowded` của `table` cũng thế: ảnh
            // không có chỗ ở lần trước thì ở lần phát lại cũng không.
            shrinkable: _,
            refused_color: _,
            // Giữ: texture của hai atlas và texel đã ghi (glyph đã nạp được cấp lại đúng chỗ cũ thì không tải lại,
            // `replay.rs`); atlas màu đã tạo (chỉ bộ xếp của nó khôi phục); byte texel đã ghi thật; pipeline và tài nguyên.
            color_atlas,
            pipelines: _,
            bind_group: _,
            color_pipelines: _,
            layout: _,
            sampler: _,
            texture: _,
            uploaded_bytes: _,
            // Trạng thái của lần phát lại đang chạy (đặt ở `begin_replay`, xoá ở `end_replay`); rỗng lúc chụp.
            stale: _,
        } = self;
        TextMark {
            glyphs_dropped: *glyphs_dropped,
            glyphs_unsupported: *glyphs_unsupported,
            texts_skipped: *texts_skipped,
            over_budget: *over_budget,
            atlas_full: *atlas_full,
            mask_full: *mask_full,
            color_full: *color_full,
            entries: table.slots.len() + parked_slots,
            packer: packer.clone(),
            color_packer: color_atlas.as_ref().map(|atlas| atlas.packer.clone()),
            runs: runs.mark(),
        }
    }

    /// Trước một lần phát lại: phần khôi phục về `mark`. Mục cache chèn sau lúc chụp chuyển sang `stale` (chỗ đã ghi
    /// texel), bộ xếp atlas về bản chụp (atlas màu tạo sau lúc chụp: bộ xếp rỗng); từ đó tới
    /// [`TextRenderer::end_replay`] lần phát lại đi đúng đường của `main`.
    pub(super) fn begin_replay(&mut self, mark: &TextMark) {
        let TextMark {
            glyphs_dropped,
            glyphs_unsupported,
            texts_skipped,
            over_budget,
            atlas_full,
            mask_full,
            color_full,
            entries,
            packer,
            color_packer,
            runs,
        } = mark;
        self.runs.forget_since(*runs);
        self.glyphs_dropped = *glyphs_dropped;
        self.glyphs_unsupported = *glyphs_unsupported;
        self.texts_skipped = *texts_skipped;
        self.over_budget = *over_budget;
        self.atlas_full = *atlas_full;
        self.mask_full = *mask_full;
        self.color_full = *color_full;
        debug_assert!(
            self.parked
                .values()
                .flat_map(|table| table.slots.values())
                .all(|cached| cached.order < *entries),
            "bảng đã cất có glyph mới hơn bản chụp"
        );
        self.older = None;
        let stale = &mut self.stale;
        stale.clear();
        self.table.slots.retain(|key, cached| {
            let kept = cached.order < *entries;
            if !kept {
                stale.insert(*key, cached.slot);
            }
            kept
        });
        self.packer = packer.clone();
        if let Some(atlas) = &mut self.color_atlas {
            atlas.packer = color_packer
                .clone()
                .unwrap_or_else(|| ShelfPacker::new(COLOR_ATLAS_SIZE));
        }
        #[cfg(test)]
        if super::draw::layer_hooks::replay_skew() {
            let skewed = self.packer.allocate(1, 1);
            debug_assert!(skewed.is_some(), "móc lệch: atlas còn chỗ cho ô 1 × 1");
        }
    }

    /// Sau một lần phát lại: bỏ `stale` (texel của chúng có thể đã bị ghi đè; atlas cấp lại vùng đó như vùng trống).
    pub(super) fn end_replay(&mut self) {
        self.stale.clear();
    }

    /// Số pixel mà ảnh glyph đang chiếm trong hai atlas, và số mục cache có ảnh (chỉ test).
    #[cfg(test)]
    pub(crate) fn atlas_use(&self) -> (u64, usize) {
        let slots = self.table.slots.values().filter_map(|cached| cached.slot);
        let areas = slots.map(|slot| u64::from(slot.width) * u64::from(slot.height));
        areas.fold((0, 0), |(px, count), area| (px + area, count + 1))
    }

    /// Số mục của `stale` (chỉ test).
    #[cfg(test)]
    pub(crate) fn stale_glyphs(&self) -> usize {
        self.stale.len()
    }

    /// Số mục cache glyph của mọi hệ chữ.
    pub(crate) fn cache_entries(&self) -> usize {
        self.table.slots.len() + self.parked_slots
    }

    /// Chọn bảng glyph của hệ chữ `owner`, cất bảng của hệ trước. Glyph đã nạp của cả hai còn nguyên trong atlas.
    fn select(&mut self, owner: u64) {
        if self.owner == owner {
            return;
        }
        self.older = None;
        let next = self.parked.remove(&owner).unwrap_or_default();
        self.parked_slots -= next.slots.len();
        self.parked_unsupported -= next.unsupported.len();
        let last = std::mem::replace(&mut self.table, next);
        let last_owner = std::mem::replace(&mut self.owner, owner);
        // Không cất bảng rỗng: số bảng không vượt số mục, vốn có giới hạn.
        if !last.slots.is_empty() || !last.unsupported.is_empty() {
            self.parked_slots += last.slots.len();
            self.parked_unsupported += last.unsupported.len();
            self.parked.insert(last_owner, last);
        }
    }

    /// Đầu khung: nếu atlas từng đầy thì xoá để dựng lại từ đầu. Trả `true` nếu đã xoá.
    ///
    /// Khung trước cũng bắt đầu bằng một lần xoá mà chỉ atlas màu lại đầy: glyph màu của cảnh không vừa, xoá atlas mặt nạ không
    /// giúp được, nên chỉ xoá phần màu. Lần đầy đầu tiên vẫn xoá cả hai: lần vẽ lại của offscreen cần atlas không còn glyph
    /// của cảnh cũ.
    pub(crate) fn reset_if_overflowed(&mut self) -> bool {
        // Glyph rỗng (khoảng trắng...) cũng được nhớ nên cache có thể phình dù atlas còn chỗ (vd.
        // cỡ chữ đổi liên tục): vượt ngưỡng thì dựng lại từ đầu.
        self.older = None;
        self.runs.begin_frame();
        let reset = self.atlas_full || self.cache_entries() >= MAX_CACHE_ENTRIES;
        // Giữ cách chia qua các khung xoá liền nhau: bỏ giữa chừng thì hai cách chia thay nhau mãi.
        self.tight = [false, true].map(|color| {
            reset && (self.crammed(color) || self.is_tight(color) && self.keep_images)
        });
        self.shrinkable = [false; 2];
        self.kept_text = reset && self.keep_images && !self.text_full();
        if self.kept_text {
            self.reset_color();
        } else if reset {
            self.reset();
        }
        self.keep_images = reset;
        self.images.begin_frame();
        reset
    }

    /// Atlas mặt nạ hay atlas màu (`color`) đã được xoá ở đầu khung này.
    fn cleared(&self, color: bool) -> bool {
        self.keep_images && (color || !self.kept_text)
    }

    fn is_tight(&self, color: bool) -> bool {
        self.tight[usize::from(color)]
    }

    /// Atlas hết chỗ dù vừa xoá, và thu nhỏ ảnh của chữ phóng thì có thêm chỗ.
    fn crammed(&self, color: bool) -> bool {
        let full = if color {
            self.color_full
        } else {
            self.mask_full
        };
        full && self.cleared(color) && self.shrinkable[usize::from(color)]
    }

    /// Cuối khung: vẽ lại sẽ có thêm chỗ, vì khung sau chia chỗ theo cỡ ảnh còn khung này thì chưa. Không đúng mãi ở các khung
    /// xoá atlas liền nhau: mỗi atlas chỉ chuyển sang chia chỗ một lần.
    pub(crate) fn shrinks_next(&self) -> bool {
        [false, true]
            .into_iter()
            .any(|color| self.crammed(color) && !self.is_tight(color))
    }

    /// Atlas mặt nạ hoặc cache glyph đã đầy: chỉ xoá atlas màu thì không đủ.
    fn text_full(&self) -> bool {
        self.mask_full || self.cache_entries() >= MAX_CACHE_ENTRIES
    }

    /// Cuối khung: atlas mặt nạ hoặc cache đầy trong khi còn giữ chữ của các khung trước. Đầu khung sau xoá cả hai atlas, nên
    /// vẽ lại có thể đủ chỗ dù khung trước cũng đầy.
    pub(super) fn kept_text_overflowed(&self) -> bool {
        self.kept_text && self.text_full()
    }

    /// Cuối một lần vẽ khung (chưa submit): atlas chứa đủ khung này thì thả các ảnh glyph giữ ở CPU.
    pub(crate) fn end_frame(&mut self) {
        self.images.end_frame(self.atlas_full);
        self.runs.end_frame();
    }

    /// Áp mức áp lực của sổ bộ nhớ cho phần giữ ở CPU (ngoài khung): ứng dụng bị ẩn thì bỏ hết.
    pub(super) fn fit_memory(&mut self) {
        self.images.fit_memory();
        if self.images.hidden() {
            self.runs.clear();
        }
    }

    /// Nhớ `key` của hệ chữ đang vẽ là không vẽ được. Trần tính chung mọi hệ; đầy thì quên phần của các hệ đang cất trước
    /// (gồm hệ đã thả, không bao giờ quay lại), và chỉ quên phần của hệ đang vẽ khi riêng nó đã đầy.
    fn remember_unsupported(&mut self, key: GlyphKey) {
        if self.table.unsupported.len() + self.parked_unsupported >= MAX_CACHE_ENTRIES {
            self.parked.retain(|_, table| {
                table.unsupported = HashSet::new();
                !table.slots.is_empty()
            });
            self.parked_unsupported = 0;
            if self.table.unsupported.len() >= MAX_CACHE_ENTRIES {
                self.table.unsupported.clear();
            }
        }
        self.table.unsupported.insert(key);
    }

    /// Quên mọi glyph đã nạp của mọi hệ chữ; texture của atlas và `unsupported` giữ nguyên.
    fn reset(&mut self) {
        self.older = None;
        self.runs.clear();
        self.atlas_full = false;
        self.mask_full = false;
        self.color_full = false;
        self.packer.reset();
        if let Some(atlas) = &mut self.color_atlas {
            atlas.packer.reset();
        }
        self.table.slots.clear();
        self.table.crowded.clear();
        self.parked.retain(|_, table| {
            table.slots = HashMap::new();
            table.crowded = HashMap::new();
            !table.unsupported.is_empty()
        });
        self.parked_slots = 0;
        self.refused.clear();
    }

    /// Quên glyph màu đã nạp của mọi hệ chữ; glyph mặt nạ và glyph rỗng giữ nguyên chỗ.
    fn reset_color(&mut self) {
        self.runs.clear();
        self.atlas_full = false;
        self.color_full = false;
        if let Some(atlas) = &mut self.color_atlas {
            atlas.packer.reset();
        }
        let tables = self.parked.values_mut().chain([&mut self.table]);
        let mut order = 0;
        for table in tables {
            table.crowded.retain(|_, color| !*color);
            table
                .slots
                .retain(|_, cached| cached.slot.is_none_or(|slot| !slot.color));
            // Thứ tự phải lại là `0..số mục` ([`Cached`]). Mọi mục còn lại đều cũ hơn mọi bản chụp của khung này, nên thứ tự
            // giữa chúng không quan trọng.
            for cached in table.slots.values_mut() {
                cached.order = order;
                order += 1;
            }
        }
        self.parked
            .retain(|_, table| !table.slots.is_empty() || !table.unsupported.is_empty());
        self.parked_slots = self.parked.values().map(|table| table.slots.len()).sum();
    }

    /// Lượt vẽ gặp lỗi GPU: glyph nạp trong lượt có thể chưa tới atlas, và atlas màu có thể là texture hỏng.
    /// Bỏ atlas màu và quên mọi glyph; khung sau nạp lại từ đầu.
    pub(crate) fn distrust(&mut self) {
        self.color_atlas = None;
        self.reset();
    }

    /// Cuối khung: atlas có hết chỗ trong khung này không. Nếu có, khung này thiếu glyph và cần vẽ
    /// lại; lần `draw` sau sẽ xoá atlas trước.
    pub(crate) fn overflowed(&self) -> bool {
        self.atlas_full
    }

    /// Chiếm hết chỗ của atlas đơn sắc (chỉ test). Glyph đã nạp vẫn dùng được (texture và `slots` giữ
    /// nguyên); glyph mới không còn chỗ nên atlas đầy giữa khung, như khi atlas đầy thật.
    #[cfg(test)]
    pub(crate) fn fill_atlas(&mut self) {
        self.packer = ShelfPacker::new(ATLAS_SIZE);
        let filled = self.packer.allocate(ATLAS_SIZE, ATLAS_SIZE);
        debug_assert!(filled.is_some(), "atlas rỗng phải nhận một ô cỡ cả atlas");
    }

    /// Dàn `text`, nạp glyph còn thiếu vào atlas, ghi instance vào `out`. `admit`: phép nhận chỗ của lớp
    /// (`gpu/admit.rs`) mở lúc primitive bắt đầu: mỗi glyph và atlas màu (nếu cần tạo) xin chỗ ở đó, nên
    /// `R` bị thả TRƯỚC khi tạo atlas hay bỏ glyph mà thả giúp được. Chữ dài hơn chỗ tối đa (không tính
    /// `R`) bị cắt TRƯỚC khi dàn/cấp phát, không phải sau. `record_ink`: có tính biên glyph không (khi bộ vẽ đang ghi
    /// damage, hay đang dựng nội dung một lớp). `place`: gốc và hệ số alpha của target (biên glyph vẫn
    /// tính ở toạ độ khung, trước khi trừ gốc). `clip` (toạ độ khung): glyph nằm hẳn ngoài không ghi quad, nhưng vẫn vào
    /// biên. Đoạn chữ chắc chắn chỉ có glyph ở xa thì không được dàn (`TextSystem::text_misses`). Glyph ở xa `clip` (`TextSystem::glyph_is_far`) bị bỏ hẳn, không vào biên: không rasterize, không
    /// đụng cache hay atlas; glyph của chữ có mức phóng cũng vậy khi nét của nó chắc chắn ngoài `clip`
    /// (`TextSystem::outline_misses`). Glyph khác ngoài `clip` nhưng gần hơn mà chưa có trong atlas thì đo từ nét, không rasterize
    /// (`TextSystem::image_box`); glyph của font màu phải rasterize một lần mới biết cỡ, nhưng không vào atlas.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn queue_text<S: SceneHolder>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        system: &mut TextSystem,
        text: &TextPrimitive,
        scale: f32,
        viewport: (u32, u32),
        clip: PixelBox,
        out: &mut Vec<u8>,
        color_out: &mut Vec<u8>,
        admit: &mut Admit<'_, S>,
        record_ink: bool,
        place: GlyphPlace,
    ) -> Queued {
        let none = Queued {
            glyphs: 0,
            color_glyphs: 0,
            over_budget: 0,
            ink: None,
        };
        self.over_budget = 0;
        // Cache đã đầy trong khung này: mọi glyph mới đằng nào cũng bị bỏ, nên khỏi dàn chữ (đắt:
        // ~0,16–0,34 ms/primitive ở release) mà đếm cả primitive là bị bỏ.
        // Chữ có mức phóng vẫn đi tiếp: glyph nào còn ảnh cỡ khác thì vẽ ảnh đó ([`Self::older`]).
        let zoom = (text.zoom != Zoom::ONE).then_some(text.zoom);
        if self.cache_entries() >= MAX_CACHE_ENTRIES && zoom.is_none() {
            self.atlas_full = true;
            self.texts_skipped += 1;
            return none;
        }
        let Some(origin) = text_origin(text, scale) else {
            return none;
        };
        if text.zoom.stretch().is_none() {
            return none;
        }
        let color = linear_rgba(text.color);
        let enhanced = system.font_config().contrast == TextContrast::Enhanced;
        let atlas = ATLAS_SIZE as f32;
        let mut count = 0;
        let mut color_count = 0;
        let mut ink = None;
        // Ngân sách: cắt chuỗi theo chỗ còn ghi được (kể cả khi thả `R`) trước khi dàn (`budget_cut`).
        // Nhu cầu của ký tự đầu tiên vượt chỗ.
        let past = |allowed: usize| {
            let quads = (allowed as u64).saturating_add(1);
            Demand::instance(quads.saturating_mul(BYTES_PER_QUAD as u64))
        };
        let (mut fits, mut cut) = budget_cut(&text.text, admit.room());
        if cut.is_some() && admit.reclaim(past(fits)) {
            // Attachment rảnh của khung trước chiếm chỗ: đã thả, tính lại TRƯỚC khi cắt.
            (fits, cut) = budget_cut(&text.text, admit.room());
        }
        let mut over_budget = 0_u64;
        let source = match cut {
            Some(cut) => {
                // Ký tự bị cắt cũng là bị bỏ: ký tự đầu tiên bị cắt xin chỗ qua phép nhận chỗ như mọi glyph.
                // Nó không vừa kể cả khi thả `R` (vượt `room`), nên bị từ chối; nếu `R` góp vào phần thiếu
                // GPU thì `R` được thả TRƯỚC khi cắt (bất biến của `gpu/admit.rs`).
                admit.admit(Item::Glyph, past(fits));
                over_budget += text.text[cut..].chars().count() as u64;
                &text.text[..cut]
            }
            None => text.text.as_str(),
        };
        let start = out.len() + color_out.len();
        let spans = crate::text::spans_for_draw(source, &text.spans);
        self.select(system.owner());
        let view = [clip.x0, clip.y0, clip.x1, clip.y1];
        // Sau khi cắt theo ngân sách, nên phần chữ bị cắt vẫn được đếm.
        if system.text_misses(
            source,
            &text.style,
            &spans,
            (scale, text.zoom),
            origin,
            view,
        ) {
            self.glyphs_dropped += over_budget;
            return Queued {
                over_budget,
                ..none
            };
        }
        let (placed, layout) = match zoom {
            None => (
                Some(system.layout_spans(source, &text.style, &spans, scale)),
                None,
            ),
            Some(_) => (
                None,
                system.layout_drawn(source, &text.style, &spans, scale),
            ),
        };
        // Chữ không đổi: chép quad của khung trước. Sau mọi phép tra và đếm ở trên, nên chỉ bớt vòng lặp glyph dưới đây.
        let at = glyph_runs::Spot { origin, clip };
        let run = placed
            .as_ref()
            .filter(|_| cut.is_none())
            .map(|placed| RunKey::new(placed, text.color, place, viewport, enhanced, record_ink));
        if let Some(run) = &run {
            let room = |bytes| admit.fits(Demand::instance(bytes));
            if let Some(queued) = self.runs.reuse(run, at, room, out, color_out) {
                // Nhận chỗ một lần cho cả đoạn: đã biết là vừa.
                let bytes = (out.len() + color_out.len() - start) as u64;
                let fits = bytes == 0 || admit.admit(Item::Glyph, Demand::instance(bytes));
                debug_assert!(fits, "đoạn chữ đã hỏi chỗ trước khi chép");
                return queued;
            }
        }
        let (mask_start, color_start) = (out.len(), color_out.len());
        let skipped = (self.glyphs_dropped, self.glyphs_unsupported);
        // Chưa glyph nào bị bỏ vì vị trí của nó.
        let mut whole = true;
        // Ảnh kéo giãn đặt theo gốc chưa làm tròn: chữ trôi đều với path trong lúc phóng quanh một điểm.
        let exact_origin = (
            f64::from(text.origin.x) * f64::from(scale),
            f64::from(text.origin.y) * f64::from(scale),
        );
        let glyphs = placed.as_deref().unwrap_or_default().iter();
        let glyphs = glyphs.map(|glyph| (*glyph, None, None)).chain(
            layout
                .iter()
                .flat_map(|layout| layout.exact_glyphs())
                .map(|exact| {
                    let image_px = exact.image_px(text.zoom);
                    let (glyph, stretch) = exact.placed(image_px, text.zoom, exact_origin);
                    (glyph, stretch, Some(exact))
                }),
        );
        let mut reach = None;
        for (mut glyph, mut stretch, exact) in glyphs {
            // Trước mọi phép tra cache, nên kết quả (kể cả biên) như nhau dù glyph đã nạp hay chưa.
            let pen = match stretch {
                None => (
                    i64::from(origin.0) + i64::from(glyph.x),
                    i64::from(origin.1) + i64::from(glyph.y),
                ),
                Some(at) => (at.x.floor() as i64, at.y.floor() as i64),
            };
            let mut sized = glyph.key;
            if let Some(exact) = &exact {
                sized.font_size_bits = exact.drawn_px(text.zoom).to_bits();
            }
            if system.glyph_is_far(&sized, pen, view, &mut reach) {
                whole = false;
                continue;
            }
            if exact.is_some() {
                let at = stretch.map_or((pen.0 as f64, pen.1 as f64, 1.0), |s| (s.x, s.y, s.by));
                if system.outline_misses(&glyph.key, at, view) {
                    continue;
                }
            }
            let color = glyph.color.map_or(color, linear_rgba);
            let cached = self.table.slots.get(&glyph.key).map(|cached| cached.slot);
            // Glyph đã nạp nằm ngoài `clip`: bỏ trước khi xin chỗ.
            if let Some(Some(slot)) = &cached {
                let dst = slot.quad(origin, &glyph, stretch);
                if quad_misses(dst, clip) {
                    if record_ink {
                        add_glyph_ink(&mut ink, dst);
                    }
                    whole = false;
                    continue;
                }
            }
            if cached.is_none()
                && exact.is_none()
                && near_edge(&glyph.key, pen, view)
                && let Some(image) = system.image_box(glyph.key)
                // Ảnh lớn hơn atlas đi tiếp: nó được đếm là không vẽ được ở mọi chỗ.
                && image.size.0.max(image.size.1) <= ATLAS_SIZE
            {
                // Khoảng trắng không có ảnh nên xét theo bút; ở trong `clip` thì vào cache như thường.
                let blank = image.is_empty();
                let dst = glyph_quad(origin, &glyph, image.offset, image.size);
                let misses = if blank {
                    pen.0 < view[0] || pen.0 > view[2] || pen.1 < view[1] || pen.1 > view[3]
                } else {
                    quad_misses(dst, clip)
                };
                if misses {
                    if record_ink && !blank {
                        add_glyph_ink(&mut ink, dst);
                    }
                    whole = false;
                    continue;
                }
            }
            let queued_bytes = (out.len() + color_out.len() - start) as u64;
            let need = queued_bytes.saturating_add(BYTES_PER_QUAD as u64);
            if !admit.admit(Item::Glyph, Demand::instance(need)) {
                over_budget += 1;
                continue;
            }
            let slot = match (cached, &exact) {
                (Some(slot), _) => slot,
                (None, None) => {
                    let mut spot = Spot {
                        origin,
                        glyph: &glyph,
                        clip,
                        hidden: None,
                    };
                    let slot = self.slot(
                        queue,
                        device,
                        system,
                        glyph.key,
                        admit,
                        queued_bytes,
                        None,
                        Some(&mut spot),
                    );
                    if let Some(dst) = spot.hidden {
                        whole = false;
                        if record_ink {
                            add_glyph_ink(&mut ink, dst);
                        }
                    }
                    slot
                }
                (None, Some(exact)) => self
                    .zoomed_slot(queue, device, system, exact, text.zoom, admit, queued_bytes)
                    .map(|(key, slot)| {
                        // Ảnh cỡ khác cỡ đã xin: kéo giãn từ chính ảnh đó.
                        if key != glyph.key {
                            glyph.key = key;
                            stretch = Some(exact.stretch_of(&key, text.zoom, exact_origin));
                        }
                        slot
                    }),
            };
            let Some(slot) = slot else {
                continue;
            };
            // Glyph màu giữ nguyên màu của nó: chỉ nhân alpha của màu chữ.
            let (color, atlas) = if slot.color {
                ([1.0, 1.0, 1.0, color[3]], COLOR_ATLAS_SIZE as f32)
            } else {
                (color, atlas)
            };
            let dst = slot.quad(origin, &glyph, stretch);
            if record_ink {
                add_glyph_ink(&mut ink, dst);
            }
            // Glyph vừa nạp: giờ mới biết quad của nó.
            if cached.is_none() && quad_misses(dst, clip) {
                whole = false;
                continue;
            }
            if stretch.is_some() && dst.iter().any(|v| !v.is_finite()) {
                continue;
            }
            let boost = if enhanced && !slot.color {
                contrast(color)
            } else {
                0.0
            };
            let (dst, color) = place.apply(dst, color);
            let (pad, texels) = stretch.map_or((0.0, 0.0), |s| (s.pad() as f32, s.texels() as f32));
            let quad: [f32; FLOATS_PER_QUAD] = [
                dst[0],
                dst[1],
                dst[2],
                dst[3],
                (slot.x as f32 - pad) / atlas,
                (slot.y as f32 - pad) / atlas,
                ((slot.x + slot.width) as f32 + pad) / atlas,
                ((slot.y + slot.height) as f32 + pad) / atlas,
                color[0],
                color[1],
                color[2],
                color[3],
                viewport.0 as f32,
                viewport.1 as f32,
                texels,
                boost,
            ];
            if slot.color {
                write_quad(&quad, color_out);
                color_count += 1;
            } else {
                write_quad(&quad, out);
                count += 1;
            }
        }
        over_budget += self.over_budget;
        // Glyph bị bỏ hay không vẽ được phải được đếm ở mỗi khung, và atlas đầy thì khung sau xoá nó: không giữ. Bố cục mà cache
        // không giữ thì khung sau có vùng nhớ khác, nên giữ cũng không ai dùng.
        if let (Some(run), Some(placed)) = (run, &placed)
            && over_budget == 0
            && !self.atlas_full
            && skipped == (self.glyphs_dropped, self.glyphs_unsupported)
            && Arc::strong_count(placed) > 1
        {
            let written = Written {
                mask: &out[mask_start..],
                color: &color_out[color_start..],
                ink,
                whole,
            };
            self.runs.keep(run, placed, at, &written);
        }
        self.glyphs_dropped += over_budget;
        Queued {
            glyphs: count,
            color_glyphs: color_count,
            over_budget,
            ink,
        }
    }

    /// Ảnh cho một glyph có mức phóng mà ảnh đúng cỡ chưa nạp, kèm khoá của ảnh tìm được. Ảnh lớn không dựng được (vượt atlas,
    /// COLR v1 quá nặng) thì thử cỡ nhỏ dần. Atlas đầy vì còn glyph của các khung trước, hay cache đầy, thì lấy ảnh cỡ khác còn
    /// trong atlas: glyph vẫn đếm là bị bỏ và khung sau dựng lại. Atlas vừa xoá mà vẫn đầy thì khung sau cũng vậy, nên thử cỡ
    /// nhỏ dần và nhớ ảnh không vừa (`GlyphTable::crowded`). `None`: glyph rỗng, hay bị bỏ (đã đếm).
    #[allow(clippy::too_many_arguments)]
    fn zoomed_slot<S: SceneHolder>(
        &mut self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        system: &mut TextSystem,
        exact: &ExactGlyph,
        zoom: Zoom,
        admit: &mut Admit<'_, S>,
        queued_bytes: u64,
    ) -> Option<(GlyphKey, Slot)> {
        let mut image_px = exact.image_px(zoom);
        // Số lần chia đôi cỡ ảnh, và riêng số lần vì hết chỗ.
        let (mut halvings, mut crowdings) = (0, 0);
        loop {
            let key = exact.placed(image_px, zoom, (0.0, 0.0)).0.key;
            if let Some(cached) = self.table.slots.get(&key) {
                return cached.slot.map(|slot| (key, slot));
            }
            let smaller = image_px > SMALLEST_RETRY_PX;
            if smaller && self.table.crowded.contains_key(&key) {
                image_px /= 2.0;
                halvings += 1;
                crowdings += 1;
                continue;
            }
            let dropped = self.glyphs_dropped;
            let full = (self.atlas_full, self.mask_full, self.color_full);
            let share = smaller.then_some(halvings);
            if self.cache_entries() >= MAX_CACHE_ENTRIES {
                // Không rasterize thứ không còn chỗ giữ.
                self.atlas_full = true;
                self.glyphs_dropped += 1;
            } else if let Some(slot) =
                self.slot(queue, device, system, key, admit, queued_bytes, share, None)
            {
                self.shrinkable[usize::from(slot.color)] |= smaller;
                if crowdings > 1 && self.cleared(slot.color) && !self.is_tight(slot.color) {
                    // Glyph đến trước lấy hết chỗ nên glyph này quá mờ: hiện tạm, xin khung sau chia chỗ theo cỡ ảnh.
                    self.shrinkable[usize::from(slot.color)] = true;
                    self.atlas_full = true;
                    self.mask_full |= !slot.color;
                    self.color_full |= slot.color;
                }
                return Some((key, slot));
            } else if self.glyphs_dropped > dropped
                && smaller
                && (self.mask_full || self.color_full)
                && self.cleared(self.refused_color)
            {
                // Chưa bị bỏ: còn cỡ nhỏ hơn để thử.
                self.glyphs_dropped = dropped;
                (self.atlas_full, self.mask_full, self.color_full) = full;
                self.table.crowded.insert(key, self.refused_color);
                image_px /= 2.0;
                halvings += 1;
                crowdings += 1;
                continue;
            }
            if self.glyphs_dropped > dropped {
                return self.older(&key);
            }
            if !smaller || !self.table.unsupported.contains(&key) {
                return None;
            }
            // Còn cỡ nhỏ hơn để thử: chưa phải là không vẽ được.
            self.glyphs_unsupported -= 1;
            image_px /= 2.0;
            halvings += 1;
        }
    }

    /// Ảnh lớn nhất (mới nhất nếu cùng cỡ) của cùng glyph đã có trong atlas khi lần đầu cần tới trong khung.
    fn older(&mut self, key: &GlyphKey) -> Option<(GlyphKey, Slot)> {
        let slots = &self.table.slots;
        let older = self.older.get_or_insert_with(|| {
            let rank = |key: &GlyphKey, cached: &Cached| {
                // Cỡ dương hữu hạn: thứ tự của bit là thứ tự của số.
                (key.font_size_bits, cached.order)
            };
            let mut largest: HashMap<GlyphKey, (GlyphKey, Cached)> = HashMap::new();
            for (key, cached) in slots.iter().filter(|(_, cached)| cached.slot.is_some()) {
                let best = largest.entry(any_size(key)).or_insert((*key, *cached));
                if rank(key, cached) > rank(&best.0, &best.1) {
                    *best = (*key, *cached);
                }
            }
            largest
        });
        let (key, cached) = older.get(&any_size(key))?;
        Some((*key, cached.slot?))
    }

    /// Nạp glyph `key` chưa có trong bảng; `None`: glyph rỗng hoặc bị bỏ (đã đếm). `share`: ảnh của chữ có mức phóng còn thu nhỏ
    /// được, đã chia đôi chừng ấy lần ([`rows_for`]). `spot`: chỗ vẽ; ảnh nằm ngoài thì trả `None` mà không đếm và không xếp vào atlas.
    #[allow(clippy::too_many_arguments)]
    fn slot<S: SceneHolder>(
        &mut self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        system: &mut TextSystem,
        key: GlyphKey,
        admit: &mut Admit<'_, S>,
        queued_bytes: u64,
        share: Option<u32>,
        spot: Option<&mut Spot<'_>>,
    ) -> Option<Slot> {
        if self.table.unsupported.contains(&key) {
            self.glyphs_unsupported += 1;
            return None;
        }
        // Lần phát lại nội dung lớp: glyph mà lần phát bị bỏ đã chèn (`stale`) đi cùng đường dưới đây với ảnh đã biết
        // (cỡ, lệch, loại; không rasterize, texel lấy lại chỉ khi phải tải ở chỗ khác). Ngoài lần phát lại `stale` rỗng.
        let known = if self.stale.is_empty() {
            None
        } else {
            self.stale.remove(&key)
        };
        let fonts = system.identity();
        if known.is_none()
            && self.refused_by == fonts
            && self.refused.contains(&key)
            && !self.admit_color_atlas(device, admit, queued_bytes)
        {
            return None;
        }
        let raster = match known {
            None => match self.images.take(key, fonts) {
                Some(bitmap) => Raster::Color(bitmap),
                None => system.rasterize(key),
            },
            Some(None) => Raster::Empty,
            Some(Some(old)) => {
                let bitmap = GlyphBitmap {
                    width: old.width,
                    height: old.height,
                    left: old.left,
                    top: old.top,
                    // Không có texel: không bao giờ giữ lại trong `images`.
                    painted: false,
                    data: Vec::new(),
                };
                if old.color {
                    Raster::Color(bitmap)
                } else {
                    Raster::Mask(bitmap)
                }
            }
        };
        let (bitmap, color) = match raster {
            Raster::Mask(bitmap) if fits_atlas(&bitmap, ATLAS_SIZE) => (bitmap, false),
            Raster::Color(bitmap) if fits_atlas(&bitmap, COLOR_ATLAS_SIZE) => (bitmap, true),
            Raster::Empty => {
                // Glyph rỗng (khoảng trắng...): nhớ để khỏi rasterize lại, trừ khi cache đã đầy
                // (không mất gì vì không có gì để vẽ).
                if self.cache_entries() < MAX_CACHE_ENTRIES {
                    self.insert_slot(key, None);
                }
                return None;
            }
            Raster::Mask(_) | Raster::Color(_) | Raster::Unsupported => {
                // Glyph màu không vẽ được (vd. SVG), hoặc ảnh lớn hơn cả atlas rỗng: xoá atlas không giúp được, nên không đánh
                // dấu atlas đầy. Không vẽ, nhưng mỗi lần gặp đều đếm (nhớ khoá để khỏi rasterize lại).
                self.remember_unsupported(key);
                self.glyphs_unsupported += 1;
                return None;
            }
        };
        #[cfg(test)]
        let spot = spot.filter(|_| crate::text::hidden_hooks::skips_hidden());
        if let Some(spot) = spot {
            let image = ImageBox {
                offset: (bitmap.left, bitmap.top),
                size: (bitmap.width, bitmap.height),
            };
            let dst = glyph_quad(spot.origin, spot.glyph, image.offset, image.size);
            if quad_misses(dst, spot.clip) {
                system.remember_box(key, image);
                spot.hidden = Some(dst);
                return None;
            }
        }
        let slot = self.place(
            queue,
            device,
            key,
            fonts,
            &bitmap,
            color,
            known,
            system,
            admit,
            queued_bytes,
            share,
        );
        if bitmap.painted && (self.keep_images || self.atlas_full) {
            self.images.keep(key, fonts, bitmap);
        }
        slot
    }

    /// Xếp `bitmap` của `key` vào atlas và ghi texel; `None`: glyph bị bỏ, đã đếm. `known`: chỗ mà lần phát bị bỏ đã cấp
    /// cho glyph này (`bitmap` khi đó không có texel); `None` ở ngoài lần phát lại.
    #[allow(clippy::too_many_arguments)]
    fn place<S: SceneHolder>(
        &mut self,
        queue: &wgpu::Queue,
        device: &wgpu::Device,
        key: GlyphKey,
        fonts: (u64, u64),
        bitmap: &GlyphBitmap,
        color: bool,
        known: Option<Option<Slot>>,
        system: &mut TextSystem,
        admit: &mut Admit<'_, S>,
        queued_bytes: u64,
        share: Option<u32>,
    ) -> Option<Slot> {
        if self.cache_entries() >= MAX_CACHE_ENTRIES {
            // Cache đầy GIỮA khung (vd. 1e6 glyph khác nhau): bỏ glyph này, đếm, và đòi vẽ lại sau
            // khi xoá cache ở đầu khung kế tiếp.
            self.atlas_full = true;
            self.glyphs_dropped += 1;
            return None;
        }
        if color && !self.admit_color_atlas(device, admit, queued_bytes) {
            if self.refused_by != fonts || self.refused.len() >= MAX_CACHE_ENTRIES {
                self.refused.clear();
                self.refused_by = fonts;
            }
            self.refused.insert(key);
            return None;
        }
        let share = share.filter(|_| self.cleared(color) && self.is_tight(color));
        let (texture, packer) = if color {
            let atlas = self.color_atlas.as_mut()?;
            (&atlas.texture, &mut atlas.packer)
        } else {
            (&self.texture, &mut self.packer)
        };
        let Some((x, y)) =
            packer.allocate_above(rows_for(packer.size, share), bitmap.width, bitmap.height)
        else {
            // Hết chỗ: bỏ glyph này, không nhớ (để thử lại sau khi xoá atlas).
            self.atlas_full = true;
            self.mask_full |= !color;
            self.color_full |= color;
            self.refused_color = color;
            self.glyphs_dropped += 1;
            return None;
        };
        let bytes_per_pixel = if color { 4 } else { 1 };
        let Some(bytes_per_row) = bitmap.width.checked_mul(bytes_per_pixel) else {
            self.glyphs_dropped += 1;
            return None;
        };
        // Glyph mà lần phát bị bỏ đã ghi texel đúng ở chỗ vừa cấp: texel còn nguyên, không tải lại. Mọi lần
        // phát của một lớp cấp chỗ từ cùng bản chụp của bộ xếp, chỗ cấp trong một lần phát rời nhau, và `stale` chỉ giữ
        // chỗ của lần phát ngay trước, nên không lần ghi nào sau lần ghi glyph đó chạm vào chỗ này.
        let reused = matches!(known, Some(Some(old)) if (old.x, old.y) == (x, y));
        if !reused {
            // Chỗ khác chỗ cũ: lấy lại ảnh để tải (ảnh COLR v1 còn giữ thì khỏi vẽ lại). Ảnh tất định theo khoá nên cùng cỡ;
            // khác cỡ (không xảy ra) thì bỏ glyph thay vì tải sai cỡ.
            let fresh = match known {
                None => None,
                Some(_) => match self
                    .images
                    .take(key, fonts)
                    .map_or_else(|| system.rasterize(key), Raster::Color)
                {
                    Raster::Mask(fresh) | Raster::Color(fresh)
                        if (fresh.width, fresh.height) == (bitmap.width, bitmap.height) =>
                    {
                        Some(fresh)
                    }
                    _ => {
                        self.glyphs_dropped += 1;
                        return None;
                    }
                },
            };
            let data = &fresh.as_ref().unwrap_or(bitmap).data;
            self.uploaded_bytes = self.uploaded_bytes.saturating_add(data.len() as u64);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x, y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bytes_per_row),
                    rows_per_image: Some(bitmap.height),
                },
                wgpu::Extent3d {
                    width: bitmap.width,
                    height: bitmap.height,
                    depth_or_array_layers: 1,
                },
            );
            if let Some(fresh) = fresh
                && fresh.painted
                && (self.keep_images || self.atlas_full)
            {
                self.images.keep(key, fonts, fresh);
            }
        }
        let slot = Slot {
            x,
            y,
            width: bitmap.width,
            height: bitmap.height,
            left: bitmap.left,
            top: bitmap.top,
            color,
        };
        self.insert_slot(key, Some(slot));
        Some(slot)
    }

    /// Chèn mục mới vào bảng của hệ chữ đang vẽ, thứ tự chèn = tổng số mục của mọi hệ (người gọi đã kiểm trần).
    fn insert_slot(&mut self, key: GlyphKey, slot: Option<Slot>) {
        let order = self.cache_entries();
        self.table.slots.insert(key, Cached { slot, order });
    }

    /// Có atlas màu cho glyph màu đang xét chưa; chưa có thì xin chỗ rồi tạo. `false`: không vừa ngân sách, glyph phải bị
    /// bỏ, đã đếm (vào cả `glyphs_dropped` lẫn `over_budget` ở cuối `queue_text`).
    fn admit_color_atlas<S: SceneHolder>(
        &mut self,
        device: &wgpu::Device,
        admit: &mut Admit<'_, S>,
        queued_bytes: u64,
    ) -> bool {
        if self.color_atlas.is_some() {
            return true;
        }
        // Atlas cùng tồn tại với instance đã dựng (kể cả của primitive này và glyph này) và với `R`:
        // xin chỗ TRƯỚC khi tạo; chỉ vừa khi không có `R` thì `R` bị thả trước (phiên `admit` cộng atlas
        // vào phần giữ, nên các glyph sau thấy nó).
        let demand = Demand {
            gpu: COLOR_ATLAS_BYTES,
            instance: queued_bytes.saturating_add(BYTES_PER_QUAD as u64),
        };
        if !admit.admit(Item::ColorAtlas, demand) {
            self.over_budget += 1;
            return false;
        }
        self.color_atlas = Some(ColorAtlas::new(device, &self.layout, &self.sampler));
        self.refused.clear();
        true
    }
}

impl ColorAtlas {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, sampler: &wgpu::Sampler) -> Self {
        let mips = 1;
        #[cfg(test)]
        let mips =
            mips * super::frame_fault::texture_mips(super::frame_fault::Stage::ColorAtlas, device);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("color glyph atlas"),
            size: wgpu::Extent3d {
                width: COLOR_ATLAS_SIZE,
                height: COLOR_ATLAS_SIZE,
                depth_or_array_layers: 1,
            },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            // Không phải `*Srgb`: shader tự giải nén sRGB sau khi bỏ nhân alpha (xem text_color.wgsl).
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("color glyph atlas"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        Self {
            texture,
            bind_group,
            packer: ShelfPacker::new(COLOR_ATLAS_SIZE),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contrast_is_full_for_dark_text_fades_and_is_zero_for_light_text() {
        let grey = |v: f32| contrast([v, v, v, 1.0]);
        assert_eq!(grey(0.0), DARK_CONTRAST);
        assert_eq!(grey(0.12), DARK_CONTRAST);
        assert!((grey(0.18) - DARK_CONTRAST / 2.0).abs() < 1e-3);
        assert_eq!([grey(0.25), grey(1.0), grey(f32::NAN)], [0.0; 3]);
        // Xanh dương thuần tối dù kênh của nó là 1.
        assert_eq!(contrast([0.0, 0.0, 1.0, 0.0]), DARK_CONTRAST);
    }

    #[test]
    fn packs_left_to_right_on_one_shelf() {
        let mut packer = ShelfPacker::new(100);
        assert_eq!(packer.allocate(30, 10), Some((0, 0)));
        assert_eq!(packer.allocate(30, 8), Some((30, 0)));
    }

    #[test]
    fn opens_new_shelf_when_row_is_full_or_too_tall() {
        let mut packer = ShelfPacker::new(100);
        assert_eq!(packer.allocate(60, 10), Some((0, 0)));
        assert_eq!(packer.allocate(60, 10), Some((0, 10))); // hết ngang
        assert_eq!(packer.allocate(10, 20), Some((0, 20))); // cao hơn mọi kệ
    }

    #[test]
    fn large_images_leave_rows_for_smaller_ones() {
        assert_eq!(
            [Some(0), Some(1), Some(2), None].map(|share| rows_for(1024, share)),
            [512, 768, 896, 1024]
        );
        let mut packer = ShelfPacker::new(100);
        assert_eq!(
            packer.allocate_above(50, 60, 60),
            Some((0, 0)),
            "kệ đầu tiên"
        );
        assert_eq!(packer.allocate_above(75, 60, 30), None);
        assert_eq!(
            packer.allocate_above(75, 30, 30),
            Some((60, 0)),
            "kệ đang có"
        );
        assert_eq!(packer.allocate(60, 30), Some((0, 60)));
    }

    #[test]
    fn returns_none_when_full_or_oversized_then_reset_frees() {
        let mut packer = ShelfPacker::new(20);
        assert_eq!(packer.allocate(21, 1), None);
        assert!(packer.allocate(20, 20).is_some());
        assert_eq!(packer.allocate(1, 1), None);
        packer.reset();
        assert_eq!(packer.allocate(1, 1), Some((0, 0)));
    }
}
