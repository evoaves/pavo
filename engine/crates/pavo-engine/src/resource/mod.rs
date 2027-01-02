//! Kế toán tài nguyên GPU/CPU của một bộ vẽ: ngân sách, bộ đếm bỏ/chẩn đoán, số liệu công khai.
//! Chỉ chứa dữ liệu và phép tính thuần (không gọi wgpu), để test trực tiếp; đồ họa ở `gpu/`.
//!
//! Hợp đồng tài nguyên của ADR 0015 (phần thuần CPU): bảng tay cầm có thế hệ
//! (`table::ResourceTable`, QĐ-2) và sổ byte (`ledger::ResourceLedger`, QĐ-4: tầng 1 và tầng 3; tầng 2
//! thuộc G2.5 sau khi M-4 được duyệt). Người dùng ở `gpu/`: kho texture, `TargetPool`/`FramePins` của kế hoạch khung.

// Sổ đã nối vào kho texture và các cache, nhưng còn nhiều phần của hợp đồng (ADR 0015) chưa ai gọi ngoài test: loại
// `LayerCache`, `Readback`, `Atlas`, đường thu bớt cache (`trim_cache`, `touch`) và các số đọc lại. Giữ cho các cache đó.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod ledger;
pub(crate) mod table;

/// Số f32 mỗi instance (hình hoặc glyph): 4 vec4. Hằng này thuộc kế toán tài nguyên (`resource`
/// đứng dưới `gpu`); `gpu` dùng lại, nên `resource` không phụ thuộc `gpu`.
pub(crate) const FLOATS_PER_QUAD: usize = 16;
/// Số byte mỗi instance.
pub(crate) const BYTES_PER_QUAD: usize = FLOATS_PER_QUAD * 4;

/// The TOTAL budget for the resources of one renderer: GPU (instance buffers + target textures + viewport textures +
/// multisampled attachments + glyph atlas + readback buffer) and CPU (copies of instances + the returned image). Above
/// the budget the offscreen renderer returns `Error::Budget`; the window path has no error channel, so it drops what
/// does not fit and counts it in `Diagnostics`.
///
/// The default is 1 GiB of each kind: less than half of the shared GPU memory of the smallest target machine (2 GiB),
/// and enough for a scene of 4.2 million shapes (268 MB) or an 8000x8000 image; it is not a number measured on a
/// reference machine.
///
/// LIMITS (read carefully): this is an ESTIMATE of the resources that the engine manages itself (target + readback
/// buffer + returned image + atlas + viewport textures + instances), NOT an absolute limit on the RAM/VRAM of the whole
/// process (the driver, fonts, the application and the operating system are outside it). On the WINDOW PATH the budget
/// counts the textures of the surface (swapchain) with the ESTIMATE `width × height × bytes/pixel × (frame latency +
/// 1)` and is set with `Context::set_budget`; the offscreen path sets it with `OffscreenRenderer::set_budget`. A
/// surface that only supports the alpha mode `PostMultiplied` also counts the REAL bytes of one intermediate image of
/// the size of the surface while it is held; that image is checked against the budget BEFORE it is created, and when it
/// does not fit, the frame is not drawn and `FrameOutcome::ResourceExhausted` is reported.
///
/// Multisampled attachments (`Msaa::X4`, `Msaa::Auto`) count with their NOMINAL bytes `width × height × bytes/pixel ×
/// 4`, also on a GPU that keeps them in tile memory without using real VRAM. They never make a frame fail or lose a
/// primitive: when they do not fit, the frame is drawn with 1 sample and counted in [`Diagnostics::effects_degraded`].
///
/// NOTE: the budget does NOT know the real VRAM; a GPU with less than the budget can still run out of memory first. The
/// offscreen renderer catches the out of memory error of wgpu (an error scope) and returns `Error::Budget`; the window
/// path catches it with a synchronous scope around allocating and drawing and reports `FrameOutcome::ResourceExhausted`
/// (not checked yet with a real presenting window).
///
/// `#[non_exhaustive]`: outside the crate it cannot be built with a struct literal (not even with `..default`); use
/// `ResourceBudget::new(..)`, so that a field added later does not break your code.
///
/// ```compile_fail,E0639
/// use pavo_engine::ResourceBudget;
///
/// let _ = ResourceBudget { max_gpu_bytes: 1, max_cpu_bytes: 1 };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResourceBudget {
    /// The largest total of GPU bytes.
    pub max_gpu_bytes: u64,
    /// The largest total of CPU bytes for the data of the renderer.
    pub max_cpu_bytes: u64,
}

impl ResourceBudget {
    /// A budget of `max_gpu_bytes` GPU bytes and `max_cpu_bytes` CPU bytes.
    ///
    /// ```
    /// use pavo_engine::ResourceBudget;
    ///
    /// let budget = ResourceBudget::new(1 << 20, 2 << 20).with_max_cpu_bytes(4 << 20);
    /// assert_eq!(budget.max_gpu_bytes, 1 << 20);
    /// assert_eq!(budget.max_cpu_bytes, 4 << 20);
    /// ```
    pub const fn new(max_gpu_bytes: u64, max_cpu_bytes: u64) -> Self {
        Self {
            max_gpu_bytes,
            max_cpu_bytes,
        }
    }

    /// Changes the largest total of GPU bytes.
    #[must_use]
    pub const fn with_max_gpu_bytes(mut self, max_gpu_bytes: u64) -> Self {
        self.max_gpu_bytes = max_gpu_bytes;
        self
    }

    /// Changes the largest total of CPU bytes.
    #[must_use]
    pub const fn with_max_cpu_bytes(mut self, max_cpu_bytes: u64) -> Self {
        self.max_cpu_bytes = max_cpu_bytes;
        self
    }
}

impl Default for ResourceBudget {
    fn default() -> Self {
        Self::new(1 << 30, 1 << 30)
    }
}

/// Counters of what was DROPPED (not drawn), drawn with a fallback (`effects_skipped`) or drawn with lower quality
/// (`effects_degraded`) because of a limit, so that nothing is lost silently. Accumulated since creation.
///
/// `#[non_exhaustive]`: outside the crate it cannot be built with a struct literal (not even with `..default`); use
/// `Diagnostics::default()`, so that a field added later does not break your code.
///
/// ```compile_fail,E0639
/// use pavo_engine::Diagnostics;
///
/// let _ = Diagnostics { glyphs_dropped: 1, ..Diagnostics::default() };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Diagnostics {
    /// Glyphs that could not be drawn: atlas full, cache full or above the budget (also when the 4 MiB RGBA colour
    /// atlas does not fit the budget at the first colour glyph). A glyph of text with a zoom
    /// ([`crate::geometry::Zoom`]) counts here when it lacks a sharp image because the atlas or the cache is full,
    /// although that frame may still show it with a stretched image of another size.
    pub glyphs_dropped: u64,
    /// Text primitives dropped as a whole because the glyph cache was already full in the middle of the frame (the text
    /// is not laid out, so the number of glyphs is not known); the next frame clears the cache, and a redraw is
    /// requested.
    pub texts_skipped: u64,
    /// Glyphs left blank because they cannot be drawn, counted at every appearance: colour glyphs in an
    /// unsupported format, COLR v1 and SVG glyphs that are broken or too complex, SVG glyphs that use a feature the
    /// engine does not draw (text, images, filters, masks, patterns, style sheets, dashes), glyphs larger
    /// than their atlas (2048 pixels on a side, 1024 for colour glyphs), and glyphs whose nested components
    /// exceed the fixed work limit (a broken or hostile font). Bitmap emoji (CBDT, sbix), COLR (v0, v1)
    /// and other SVG glyphs are drawn and NOT counted here.
    pub glyphs_unsupported: u64,
    /// Viewports that were skipped: empty, too large for the texture limit, or above the budget.
    pub viewports_skipped: u64,
    /// Shapes (rectangles) dropped because the instance budget was exceeded.
    pub rects_dropped: u64,
    /// Among the dropped items above, the number dropped SPECIFICALLY because `ResourceBudget` was exceeded.
    pub over_budget: u64,
    /// Nested commands (segments, clip groups, viewports) that were cut from the list at build time because they are
    /// deeper than [`crate::display_list::MAX_SEGMENT_DEPTH`] (with all their content), in the part of the list that is
    /// drawn: each outermost command above the limit counts one, at each draw. Deterministic for a list (like nested
    /// viewports), and it does not mark the frame as "a primitive was dropped" for the damage.
    pub nested_too_deep: u64,
    /// Effects that could not be drawn and took their fallback, one per draw. Today this is only the gradient of a
    /// rectangle (`RectPrimitive::paint`): the rectangle is still drawn, filled with `fill` (same shape, same border),
    /// when the total of gradient stops of the frame is above the limit, when the budget has no room for the gradient
    /// data (but has room for the rectangle), or when the device has no storage buffer in the fragment shader. Unlike
    /// the counters above, nothing is dropped, so it does NOT add to `over_budget` and the offscreen renderer returns
    /// no error for it. A rectangle without room for itself is dropped like a solid one (`rects_dropped`) and does not
    /// count here.
    pub effects_skipped: u64,
    /// Draws that asked for several samples (`Msaa::X4`, or `Msaa::Auto` in a frame with a path) but had to draw the **whole**
    /// 2D part with 1 sample, one per draw: the multisampled attachments do not fit `ResourceBudget`, the GPU has just refused
    /// to allocate them (the renderer waits some frames and tries again), or the frame needs more targets than a frame plan can
    /// hold. The 2D image of that frame is the same as at `Msaa::Off`, byte for byte, and no primitive is left out, so this is
    /// **not** added to `over_budget` and offscreen rendering returns no error because of it. Counted at every profiler level.
    /// Always 0 at `Msaa::Off`, and in frames without a path at `Msaa::Auto` except for the 3D cells below.
    ///
    /// **Experimental.** Each 3D cell (`Primitive::Scene3d`) has its own sample count, apart from the 2D part: a cell that asks
    /// for several samples (`Msaa::X4` or `Msaa::Auto`) but is drawn with 1 adds one here at every draw. Cells left out are
    /// counted in `scenes_skipped`, not here.
    pub effects_degraded: u64,
    /// Paths (`Primitive::Path`) that were not drawn, one per draw: coordinates that overflow after scaling, or a
    /// `StrokeStyle` field that was assigned directly and is invalid (deterministic for a list: does not add to
    /// `over_budget`, offscreen is still `Ok`); a mesh that is too large or lacks budget (adds to `over_budget`,
    /// offscreen returns an error); above the buffer size of the device or a full paint buffer of the layer; or a
    /// device without a storage buffer in the fragment shader. A path outside the clip is not drawn and does NOT count.
    pub paths_dropped: u64,
    /// Paths without a mesh of the right size in this frame because the tessellation work of the frame is used up, one
    /// per draw. If an older mesh of the same path and style is still there (from an earlier zoom or scale), this frame
    /// draws that mesh, stretched; if not, the path is absent. The renderer asks for the next frame by itself (a
    /// limited number of times) to draw the right one; it is not an error and does not add to `over_budget`. Only the
    /// window and headless paths set a work limit per frame; `OffscreenRenderer::render` does not defer paths, so this
    /// is always 0 there.
    pub paths_deferred: u64,
    /// Visible images (`Primitive::Image`) that were not drawn, one per draw: the texture is destroyed, of another
    /// renderer or `Failed`, or the source area is empty after clamping to the texture (these three cases are not
    /// errors, offscreen is still `Ok`), or the budget is short (adds to `over_budget`, offscreen returns an error). An
    /// image that is not visible (an empty target, opacity 0, outside the clip or the target) does NOT count.
    pub images_skipped: u64,
    /// Visible quad groups (`Primitive::Quads`) that were not drawn, counted once per draw: the group was destroyed or
    /// belongs to another renderer, the camera, `min_size` or `outline_width` is not usable (none of these is an error, the
    /// frame is still `Ok`), or the budget has no room (also counted in `over_budget`). **Experimental.**
    pub quad_groups_skipped: u64,
    /// **Experimental.** Objects left out of 3D cells that were drawn, counted at every draw: the mesh handle is dead or
    /// belongs to another renderer, the mesh is `Failed`, or the transform cannot be used (see
    /// [`Object3d::transform`](crate::graphics::Object3d::transform)). This is not an error: it is not added to
    /// `over_budget`, and offscreen rendering still returns `Ok`. Objects of a cell that was left out are not counted here,
    /// nor are those of an unchanged cell that the frame did not redraw.
    pub mesh_draws_skipped: u64,
    /// **Experimental.** 3D cells ([`Primitive::Scene3d`](crate::display_list::Primitive::Scene3d)) left out, counted at
    /// every draw: the cell is empty or larger than a texture may be, `ResourceBudget` has no room for it even at 1 sample,
    /// the frame needs more targets than a frame plan can hold, or the viewport or layer around it was left out (for example
    /// because it is nested in a layer, where viewports and layers are not drawn yet). It is **not** added to
    /// `over_budget`, even when the budget is the reason, and offscreen rendering still returns `Ok`. A cell that cannot be
    /// seen (outside the clip or the target), or that did not change and was not redrawn, is not counted.
    pub scenes_skipped: u64,
}

/// The GPU resources and caches that are held and were allocated; to measure lifetimes, not a drawing API.
///
/// `#[non_exhaustive]`: outside the crate it cannot be built with a struct literal (not even with `..default`); use
/// `ResourceStats::default()`, so that a field added later does not break your code.
///
/// ```compile_fail,E0639
/// use pavo_engine::ResourceStats;
///
/// let _ = ResourceStats { buffers_created: 1, ..ResourceStats::default() };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct ResourceStats {
    /// The number of entries in the glyph cache (also empty glyphs such as a space).
    pub glyph_cache_entries: usize,
    /// The number of viewport textures held in the pool.
    pub viewport_textures: usize,
    /// The total number of viewport textures created since the start.
    pub viewport_textures_created: u64,
    /// The total number of instance buffers, paint buffers (gradient data or path colour records: one buffer per frame
    /// for each layer that has a gradient or a path) and path vertex and index buffers (two buffers per frame for each
    /// layer that has a path, and two once for each large mesh that is kept, see `gpu_path_bytes`) created since the start. Each 3D cell with objects adds one buffer per frame; the buffers
    /// of 3D meshes do NOT count.
    pub buffers_created: u64,
    /// What was dropped because of limits.
    pub diagnostics: Diagnostics,
    /// The GPU bytes that the renderer holds, by its own estimate (the mask atlas + the 4 MiB RGBA colour atlas,
    /// created lazily at the first colour glyph + viewport textures + multisampled attachments with
    /// `Msaa::X4`/`Msaa::Auto` + the retained render target `R` if held + the kept meshes of large paths + the textures,
    /// quad groups and 3D meshes of the application, also those that are destroyed but not finished on the GPU). It
    /// includes `texture_bytes`, `gpu_path_bytes` and `pending_release_bytes`; quad groups and 3D meshes have no number of their own yet.
    pub gpu_bytes_held: u64,
    /// **Experimental.** The number of textures of the application that are not destroyed, including `Pending` and
    /// `Failed` ones.
    pub textures: u64,
    /// **Experimental.** The GPU bytes of the textures counted in `textures`. Without destroyed textures (see
    /// `pending_release_bytes`). Already included in `gpu_bytes_held`.
    pub texture_bytes: u64,
    /// **Experimental.** The bytes of destroyed resources that the engine has not given back to the budget yet: the GPU
    /// is not done, or it is done but the engine has not processed that yet (this happens at a later draw; reading the
    /// numbers does not change this one). Today it only covers textures of the application. It does not overlap with
    /// `texture_bytes`; already included in `gpu_bytes_held`.
    pub pending_release_bytes: u64,
    /// The bytes of the retained render target `R` that is held (`width × height × 4`; 0 without one). Already included
    /// in `gpu_bytes_held`. `R` only exists with `OffscreenConfig::with_retained_target` (ADR 0017, decision 9).
    pub scene_target_bytes: u64,
    /// **Experimental.** The GPU bytes of the render targets that the engine keeps between frames to draw again without
    /// creating them: the targets of layers and viewports, multisampled and depth attachments, and the retained render
    /// target `R`. It includes `scene_target_bytes` and is already included in `gpu_bytes_held`. Targets that no frame
    /// uses are released after a while, so the number goes down again.
    pub gpu_layer_bytes: u64,
    /// **Experimental.** The GPU bytes of the meshes of large paths that the engine keeps between frames, so that a path
    /// that did not change is not uploaded again. Already included in `gpu_bytes_held`. The engine gives them up before
    /// they make anything else miss its room in the budget, when the memory is under pressure, and when the paths are
    /// not drawn for a few frames.
    pub gpu_path_bytes: u64,
    /// The total number of times `R` was allocated (a new texture) since the start.
    pub scene_targets_created: u64,
    /// The total number of full draws into `R` (the path `RenderPath::RetainedFull`, which "seeds" `R` again) since the
    /// start.
    pub scene_seeds: u64,
    /// The total number of copies from `R` to the target since the start.
    pub scene_copies: u64,
    /// The total number of draws that went directly to the target because `R` could not be allocated
    /// (`DirectReason::NoBudget`) since the start.
    pub direct_no_budget_frames: u64,
}

impl ResourceStats {
    /// Số liệu của bộ vẽ này nối tiếp bộ vẽ trước ở cùng cửa sổ: bộ đếm cộng thêm `earlier`, để ứng dụng lấy hiệu số không
    /// bị âm khi GPU được tạo lại; số đang giữ là của riêng bộ vẽ này.
    pub(crate) fn continuing(self, earlier: &Self) -> Self {
        // Liệt kê đủ trường, không `..`: thêm trường mà quên quyết định nó cộng dồn hay không thì không biên dịch.
        let Self {
            glyph_cache_entries: _,
            viewport_textures: _,
            viewport_textures_created,
            buffers_created,
            diagnostics,
            gpu_bytes_held: _,
            textures: _,
            texture_bytes: _,
            pending_release_bytes: _,
            scene_target_bytes: _,
            gpu_layer_bytes: _,
            gpu_path_bytes: _,
            scene_targets_created,
            scene_seeds,
            scene_copies,
            direct_no_budget_frames,
        } = *earlier;
        Self {
            viewport_textures_created: self.viewport_textures_created + viewport_textures_created,
            buffers_created: self.buffers_created + buffers_created,
            diagnostics: self.diagnostics.continuing(&diagnostics),
            scene_targets_created: self.scene_targets_created + scene_targets_created,
            scene_seeds: self.scene_seeds + scene_seeds,
            scene_copies: self.scene_copies + scene_copies,
            direct_no_budget_frames: self.direct_no_budget_frames + direct_no_budget_frames,
            ..self
        }
    }
}

impl Diagnostics {
    /// Như [`ResourceStats::continuing`]; mọi trường ở đây đều là bộ đếm.
    fn continuing(self, earlier: &Self) -> Self {
        let Self {
            glyphs_dropped,
            texts_skipped,
            glyphs_unsupported,
            viewports_skipped,
            rects_dropped,
            over_budget,
            nested_too_deep,
            effects_skipped,
            effects_degraded,
            paths_dropped,
            paths_deferred,
            images_skipped,
            quad_groups_skipped,
            mesh_draws_skipped,
            scenes_skipped,
        } = *earlier;
        Self {
            glyphs_dropped: self.glyphs_dropped + glyphs_dropped,
            texts_skipped: self.texts_skipped + texts_skipped,
            glyphs_unsupported: self.glyphs_unsupported + glyphs_unsupported,
            viewports_skipped: self.viewports_skipped + viewports_skipped,
            rects_dropped: self.rects_dropped + rects_dropped,
            over_budget: self.over_budget + over_budget,
            nested_too_deep: self.nested_too_deep + nested_too_deep,
            effects_skipped: self.effects_skipped + effects_skipped,
            effects_degraded: self.effects_degraded + effects_degraded,
            paths_dropped: self.paths_dropped + paths_dropped,
            paths_deferred: self.paths_deferred + paths_deferred,
            images_skipped: self.images_skipped + images_skipped,
            quad_groups_skipped: self.quad_groups_skipped + quad_groups_skipped,
            mesh_draws_skipped: self.mesh_draws_skipped + mesh_draws_skipped,
            scenes_skipped: self.scenes_skipped + scenes_skipped,
        }
    }
}

/// Phần của một bộ vẽ được chép sang bộ vẽ thay nó khi GPU mất. Mọi thứ khác dựng lại từ đầu.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Handover {
    /// Ngân sách ứng dụng đã đặt.
    pub(crate) budget: ResourceBudget,
    /// Số liệu lúc thả; chỉ các bộ đếm được dùng tiếp ([`ResourceStats::continuing`]).
    pub(crate) counters: ResourceStats,
}

/// ƯỚC TÍNH byte của texture surface: `width × height × bytes_per_pixel × images`, với `images` =
/// `desired_maximum_frame_latency + 1`. Driver/compositor có thể cấp khác; `None` nếu tràn `u64`.
pub(crate) fn surface_bytes_estimate(
    width: u32,
    height: u32,
    bytes_per_pixel: u32,
    images: u32,
) -> Option<u64> {
    u64::from(width)
        .checked_mul(u64::from(height))?
        .checked_mul(u64::from(bytes_per_pixel))?
        .checked_mul(u64::from(images))
}

/// Phần của [`GpuHealth`] sau khoá.
#[derive(Default)]
struct Loss {
    /// Lý do mất device.
    reason: Option<String>,
    /// Lời báo chưa dùng ([`GpuHealth::on_lost`]).
    notify: Option<Box<dyn FnOnce() + Send>>,
}

/// Tình trạng thiết bị GPU của bộ vẽ cửa sổ: mất device (chỉ ghi nhận, `platform::gpu_slot` thay bộ vẽ) và số lỗi
/// không bị scope bắt (lưới an toàn bất đồng bộ; không biết thuộc khung nào). Chia sẻ qua `Arc` với các
/// callback của wgpu (chạy ở luồng khác).
///
/// Mất device có hai trường: cờ nguyên tử `is_lost` (đọc mỗi khung, một lần đọc `Acquire`, không khoá, không cấp
/// phát) và lý do (sau `Mutex`, chỉ đọc khi cờ đã bật). Cờ bật SAU khi lý do đã ghi (`Release`), nên thấy cờ là
/// thấy lý do.
#[derive(Default)]
pub(crate) struct GpuHealth {
    lost: std::sync::Mutex<Loss>,
    is_lost: std::sync::atomic::AtomicBool,
    uncaptured: std::sync::atomic::AtomicU64,
}

impl GpuHealth {
    fn loss(&self) -> std::sync::MutexGuard<'_, Loss> {
        self.lost
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Ghi nhận mất device; lần đầu thắng (lý do gốc) và chạy lời báo của `on_lost`.
    pub(crate) fn record_lost(&self, message: &str) {
        let mut loss = self.loss();
        loss.reason.get_or_insert_with(|| message.to_owned());
        let notify = loss.notify.take();
        // Bật cờ khi còn giữ khoá: `on_lost` thấy lý do thì bên được báo cũng thấy cờ.
        self.is_lost
            .store(true, std::sync::atomic::Ordering::Release);
        drop(loss);
        if let Some(notify) = notify {
            notify();
        }
    }

    /// Đăng ký `notify`: chạy đúng một lần khi device mất, trên luồng ghi nhận nó; device đã mất thì chạy ngay. Chỉ giữ
    /// lời báo đăng ký sau cùng.
    pub(crate) fn on_lost(&self, notify: impl FnOnce() + Send + 'static) {
        let mut loss = self.loss();
        if loss.reason.is_none() {
            loss.notify = Some(Box::new(notify));
            return;
        }
        drop(loss);
        notify();
    }

    /// Device đã mất chưa: một lần đọc nguyên tử, không khoá, không cấp phát (gọi được mỗi khung).
    pub(crate) fn is_lost(&self) -> bool {
        self.is_lost.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Lý do mất device nếu đã mất. Device còn: chỉ đọc cờ (như [`GpuHealth::is_lost`]).
    pub(crate) fn lost_message(&self) -> Option<String> {
        if !self.is_lost() {
            return None;
        }
        self.loss().reason.clone()
    }

    /// Đếm một lỗi lọt ra ngoài mọi error scope và ghi ra stderr.
    pub(crate) fn record_uncaptured(&self, message: &str) {
        self.uncaptured
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        eprintln!("pavo-engine: uncaptured GPU error: {message}");
    }

    /// Số lỗi không bị scope bắt từ khi tạo.
    pub(crate) fn uncaptured_count(&self) -> u64 {
        self.uncaptured.load(std::sync::atomic::Ordering::Relaxed)
    }
}

/// Trạng thái kế toán của MỘT bộ vẽ (không dùng chung giữa các bộ vẽ): ngân sách, phần đang giữ ngoài
/// bộ vẽ trong khung này, chẩn đoán và bộ đếm buffer. Mọi phép cộng dùng `saturating_*`.
#[derive(Debug, Default)]
pub(crate) struct Accounting {
    pub(crate) budget: ResourceBudget,
    /// Byte GPU/CPU đã giữ ngoài bộ vẽ (đích offscreen, buffer đọc về, ảnh trả về) trong khung này.
    pub(crate) reserved_gpu: u64,
    pub(crate) reserved_cpu: u64,
    /// Byte instance (bản sao CPU) mà các lớp NGOÀI đang giữ trong khi một viewport lồng dựng lớp trong.
    pub(crate) pending_instance: u64,
    /// ƯỚC TÍNH byte texture của surface (swapchain) ở đường cửa sổ; 0 ở offscreen (đích đã tính riêng).
    pub(crate) surface_bytes: u64,
    /// Byte THỰC của đích trung gian của bề mặt `PostMultiplied` đang giữ (0 nếu không có, và luôn 0 ở mode
    /// khác và ở offscreen). Chỉ `PostMultipliedOutput` ghi, cùng lúc với lúc nó thả hay tạo texture đó.
    pub(crate) staging_bytes: u64,
    pub(crate) diagnostics: Diagnostics,
    /// Số buffer instance đã tạo từ đầu (mỗi khung/lớp tạo mới; đo chi phí cấp phát).
    pub(crate) buffers_created: std::sync::atomic::AtomicU64,
}

/// Phần của [`Accounting`] mà lần phát lại nội dung lớp trả về mốc trước lần dựng đầu (bảng
/// phân loại ở `gpu/context/replay.rs`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct AccountingMark {
    diagnostics: Diagnostics,
}

impl Accounting {
    /// Chụp trước lần dựng đầu của một lớp cần target. Destructure đầy đủ: thêm trường mà không xếp loại (khôi phục
    /// hay giữ) là lỗi biên dịch.
    pub(crate) fn replay_mark(&self) -> AccountingMark {
        let Self {
            // Khôi phục: mọi chẩn đoán là số đếm của nội dung (cả trường thêm sau này của `Diagnostics`).
            diagnostics,
            // Giữ: cấu hình và byte giữ ngoài lần dựng (đặt ngoài phần dựng instance).
            budget: _,
            reserved_gpu: _,
            reserved_cpu: _,
            surface_bytes: _,
            staging_bytes: _,
            // Giữ: chỗ đang giữ thật của build cha (cộng rồi trừ cân bằng quanh mỗi lần dựng), không phải số đếm.
            pending_instance: _,
            // Giữ: buffer tạo thật (không tạo trong lúc dựng).
            buffers_created: _,
        } = self;
        AccountingMark {
            diagnostics: *diagnostics,
        }
    }

    /// Trước một lần phát lại: phần khôi phục về `mark`.
    pub(crate) fn begin_replay(&mut self, mark: &AccountingMark) {
        let AccountingMark { diagnostics } = *mark;
        self.diagnostics = diagnostics;
    }
}

/// Nhu cầu chỗ của MỘT bước sắp làm trong lúc vẽ (xem [`Accounting::admission`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct Demand {
    /// Byte GPU cố định sẽ cấp (texture viewport, atlas màu, đích, texture của ứng dụng).
    pub(crate) gpu: u64,
    /// Byte instance sẽ thêm vào lớp đang dựng (nằm cả ở CPU lẫn GPU).
    pub(crate) instance: u64,
}

impl Demand {
    /// Chỉ instance (`bytes` byte).
    pub(crate) const fn instance(bytes: u64) -> Self {
        Self {
            gpu: 0,
            instance: bytes,
        }
    }
}

/// Kết quả của [`Accounting::admission`]: phép kiểm xét cả render target bền vững `R` (byte thả được).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Admission {
    /// Vừa khi vẫn giữ `R`.
    Fits,
    /// Chỉ vừa khi thả `R`.
    FitsAfterShed,
    /// Không vừa kể cả khi thả `R`. `scene_short`: phần GPU cộng `R` cũng vượt trần (đang giữ `R` thì `R`
    /// góp vào phần thiếu).
    NoFit {
        /// Phần GPU cộng `R` vượt trần.
        scene_short: bool,
    },
}

impl Accounting {
    /// Phép kiểm chỗ DUY NHẤT của bộ vẽ (bất biến target `R`: thả `R` trước khi tạo hay bỏ): `demand` có vừa
    /// trần `ResourceBudget` cùng mọi thứ đang cùng tồn tại không. `held`: byte GPU đang giữ KHÔNG gồm
    /// `R`; `scene`: byte `R` (0 khi không có); `used_here`: instance đã dựng của lớp này. Tổng GPU = phần
    /// giữ ngoài bộ vẽ + `held` + instance của các lớp ngoài + `used_here` + nhu cầu; CPU chỉ nhìn instance
    /// (`R` không tốn CPU, nên thả `R` không bao giờ giúp phía CPU).
    ///
    /// Khi `R` vắng (`scene = 0`) kết quả chỉ là `Fits` hoặc `NoFit` và trùng [`Accounting::fits`]; bộ vẽ
    /// khi đó KHÔNG gọi hàm này (nhánh "`R` vắng" của `gpu/admit.rs` dùng phép so có sẵn trước khi có target `R`).
    #[inline]
    pub(crate) fn admission(
        &self,
        held: u64,
        scene: u64,
        used_here: u64,
        demand: Demand,
    ) -> Admission {
        #[cfg(test)]
        ADMISSIONS.with(|n| n.set(n.get() + 1));
        let (gpu, cpu_ok) = self.totals(held, used_here, demand);
        let fits_without = cpu_ok && gpu <= self.budget.max_gpu_bytes;
        let fits_with_scene = gpu.saturating_add(scene) <= self.budget.max_gpu_bytes;
        match (fits_without, fits_with_scene) {
            (true, true) => Admission::Fits,
            (true, false) => Admission::FitsAfterShed,
            (false, with) => Admission::NoFit { scene_short: !with },
        }
    }

    /// [`Accounting::admission`] cho phép chọn số mẫu (`gpu/samples.rs`, I-11 của MSAA): `None` nếu tổng GPU (gồm
    /// `R`) hay tổng CPU tràn `u64`. `admission` cộng bão hoà, nên với trần `u64::MAX` nó coi tổng tràn là vừa.
    pub(crate) fn checked_admission(
        &self,
        held: u64,
        scene: u64,
        used_here: u64,
        demand: Demand,
    ) -> Option<Admission> {
        let live = self
            .pending_instance
            .checked_add(used_here)?
            .checked_add(demand.instance)?;
        self.reserved_cpu.checked_add(live)?;
        self.reserved_gpu
            .checked_add(held)?
            .checked_add(scene)?
            .checked_add(live)?
            .checked_add(demand.gpu)?;
        Some(self.admission(held, scene, used_here, demand))
    }

    /// Phía GPU có thiếu chỗ cho `demand` khi vẫn giữ `R` (`scene` byte) không: chỉ khi đó thả byte GPU mới giúp được.
    pub(crate) fn gpu_short(&self, held: u64, scene: u64, used_here: u64, demand: Demand) -> bool {
        let (gpu, _) = self.totals(held, used_here, demand);
        gpu.saturating_add(scene) > self.budget.max_gpu_bytes
    }

    /// `demand` có vừa trần khi KHÔNG có `R` không: cùng phép tính với [`Accounting::admission`] (`scene =
    /// 0`), không bộ đếm. Phép kiểm texture viewport của bộ vẽ khi `R` vắng (như trước khi có target `R`).
    pub(crate) fn fits(&self, held: u64, used_here: u64, demand: Demand) -> bool {
        let (gpu, cpu_ok) = self.totals(held, used_here, demand);
        cpu_ok && gpu <= self.budget.max_gpu_bytes
    }

    /// Tổng GPU (không gồm `R`) sau `demand`, và phía CPU có vừa không. Phép tính chung của
    /// [`Accounting::admission`] và [`Accounting::fits`].
    #[inline]
    fn totals(&self, held: u64, used_here: u64, demand: Demand) -> (u64, bool) {
        let live = self
            .pending_instance
            .saturating_add(used_here)
            .saturating_add(demand.instance);
        let gpu = self
            .reserved_gpu
            .saturating_add(held)
            .saturating_add(live)
            .saturating_add(demand.gpu);
        let cpu_ok = self.reserved_cpu.saturating_add(live) <= self.budget.max_cpu_bytes;
        (gpu, cpu_ok)
    }

    /// Byte instance còn có thể thêm vào lớp hiện tại khi KHÔNG có `R` (nhỏ hơn của hai chỗ trong
    /// [`Accounting::headroom_split`]). Phép kiểm mỗi hình của bộ vẽ khi `R` vắng (như trước khi có target `R`).
    pub(crate) fn headroom(&self, gpu_held: u64, used_here: u64) -> u64 {
        let (gpu, cpu) = self.headroom_split(gpu_held, used_here);
        gpu.min(cpu)
    }

    /// Byte instance còn ghi được vào lớp hiện tại (KHÔNG tính `R`), tách RIÊNG chỗ GPU và chỗ CPU (theo
    /// thứ tự `(gpu, cpu)`): để cắt trước chuỗi chữ dài (ký tự vượt chỗ này không bao giờ vừa), và là chỗ
    /// của phiên nhận chỗ khi `R` vắng (`gpu/admit.rs`, tính một lần mỗi phiên).
    pub(crate) fn headroom_split(&self, gpu_held: u64, used_here: u64) -> (u64, u64) {
        let live = self.pending_instance.saturating_add(used_here);
        let gpu = self
            .budget
            .max_gpu_bytes
            .saturating_sub(self.reserved_gpu.saturating_add(gpu_held));
        let cpu = self.budget.max_cpu_bytes.saturating_sub(self.reserved_cpu);
        (gpu.saturating_sub(live), cpu.saturating_sub(live))
    }

    /// Phần giữ cố định (`gpu_held`: atlas + viewport + ƯỚC TÍNH surface) cộng phần giữ ngoài bộ vẽ đã vượt
    /// hạn GPU chưa. Khác `headroom`: kể cả khi khung rỗng (không có gì để bỏ) vẫn báo vượt.
    pub(crate) fn gpu_over_budget(&self, gpu_held: u64) -> bool {
        self.reserved_gpu.saturating_add(gpu_held) > self.budget.max_gpu_bytes
    }

    /// Quên phần giữ ngoài bộ vẽ sau mỗi lần `render`.
    pub(crate) fn clear_reservations(&mut self) {
        self.reserved_gpu = 0;
        self.reserved_cpu = 0;
    }
}

#[cfg(test)]
thread_local! {
    /// Số lần luồng này gọi [`Accounting::admission`] (đo khối lượng việc tất định, không theo đồng hồ).
    static ADMISSIONS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Số lần luồng này đã gọi [`Accounting::admission`] (chỉ test; cộng dồn, người đọc lấy hiệu).
#[cfg(test)]
pub(crate) fn admission_calls() -> u64 {
    ADMISSIONS.with(std::cell::Cell::get)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn accounting(max_gpu: u64, max_cpu: u64) -> Accounting {
        Accounting {
            budget: ResourceBudget {
                max_gpu_bytes: max_gpu,
                max_cpu_bytes: max_cpu,
            },
            ..Accounting::default()
        }
    }

    const NO_FIT: Admission = Admission::NoFit { scene_short: true };

    #[test]
    fn admission_subtracts_reserved_held_and_live() {
        let mut a = accounting(1000, 1000);
        a.reserved_gpu = 100;
        a.pending_instance = 50;
        // GPU: 1000 - (100 + 200 held) = 700; trừ live (50 + 30) còn 620 byte instance.
        assert_eq!(
            a.admission(200, 0, 30, Demand::instance(620)),
            Admission::Fits
        );
        assert_eq!(a.admission(200, 0, 30, Demand::instance(621)), NO_FIT);
        assert_eq!(a.headroom_split(200, 30), (620, 920));
    }

    #[test]
    fn admission_uses_both_gpu_and_cpu_and_never_overflows() {
        let mut a = accounting(1000, 100);
        a.reserved_cpu = 90;
        assert_eq!(a.admission(0, 0, 0, Demand::instance(10)), Admission::Fits);
        // Thiếu CPU: phần GPU (kể cả `R`) vẫn vừa nên `R` không góp vào phần thiếu.
        assert_eq!(
            a.admission(0, 500, 0, Demand::instance(11)),
            Admission::NoFit { scene_short: false }
        );
        assert_eq!(a.admission(u64::MAX, 0, 0, Demand::instance(1)), NO_FIT);
        assert_eq!(
            a.admission(0, u64::MAX, 0, Demand::default()),
            Admission::FitsAfterShed
        );
    }

    /// `R` là phần thả được: vừa khi có `R` ⇒ `Fits`; chỉ vừa khi không có ⇒ `FitsAfterShed`; không vừa cả
    /// khi không có ⇒ `NoFit`, kèm `R` có góp vào phần thiếu GPU không.
    #[test]
    fn admission_classifies_the_scene_target() {
        let a = accounting(1000, 1000);
        let d = Demand {
            gpu: 300,
            instance: 100,
        };
        assert_eq!(a.admission(500, 100, 0, d), Admission::Fits);
        assert_eq!(a.admission(500, 101, 0, d), Admission::FitsAfterShed);
        assert_eq!(a.admission(601, 100, 0, d), NO_FIT);
        assert_eq!(
            a.admission(601, 0, 0, d),
            Admission::NoFit { scene_short: true }
        );
    }

    #[test]
    fn viewport_demand_counts_the_blit_instance_on_both_sides() {
        let blit = BYTES_PER_QUAD as u64;
        let a = accounting(1000 + blit, 1000);
        let viewport = |bytes| Demand {
            gpu: bytes,
            instance: blit,
        };
        assert_eq!(a.admission(0, 0, 0, viewport(1000)), Admission::Fits);
        assert_eq!(a.admission(0, 0, 0, viewport(1001)), NO_FIT);
        // CPU chỉ nhìn instance (blit + đã dựng), không nhìn texture.
        let b = accounting(u64::MAX, blit - 1);
        assert_eq!(
            b.admission(0, 0, 0, viewport(0)),
            Admission::NoFit { scene_short: false }
        );
    }

    #[test]
    fn clearing_reservations_keeps_budget_and_diagnostics() {
        let mut a = accounting(10, 10);
        a.reserved_gpu = 5;
        a.reserved_cpu = 6;
        a.diagnostics.over_budget = 3;
        a.clear_reservations();
        assert_eq!((a.reserved_gpu, a.reserved_cpu), (0, 0));
        assert_eq!(a.budget.max_gpu_bytes, 10);
        assert_eq!(a.diagnostics.over_budget, 3);
    }

    /// Mọi trường mang giá trị khác nhau, để trường nào chép nhầm cũng lộ.
    #[test]
    fn counters_continue_and_held_amounts_do_not() {
        let stats = |k: u64| ResourceStats {
            glyph_cache_entries: k as usize,
            viewport_textures: 2 * k as usize,
            viewport_textures_created: 3 * k,
            buffers_created: 4 * k,
            diagnostics: Diagnostics {
                glyphs_dropped: 5 * k,
                texts_skipped: 6 * k,
                glyphs_unsupported: 7 * k,
                viewports_skipped: 8 * k,
                rects_dropped: 9 * k,
                over_budget: 10 * k,
                nested_too_deep: 11 * k,
                effects_skipped: 12 * k,
                effects_degraded: 13 * k,
                paths_dropped: 14 * k,
                paths_deferred: 15 * k,
                images_skipped: 22 * k,
                quad_groups_skipped: 26 * k,
                mesh_draws_skipped: 27 * k,
                scenes_skipped: 28 * k,
            },
            gpu_bytes_held: 16 * k,
            scene_target_bytes: 17 * k,
            gpu_layer_bytes: 29 * k,
            gpu_path_bytes: 30 * k,
            scene_targets_created: 18 * k,
            scene_seeds: 19 * k,
            scene_copies: 20 * k,
            direct_no_budget_frames: 21 * k,
            textures: 23 * k,
            texture_bytes: 24 * k,
            pending_release_bytes: 25 * k,
        };
        let now = stats(1);
        assert_eq!(
            now.continuing(&stats(100)),
            ResourceStats {
                glyph_cache_entries: now.glyph_cache_entries,
                viewport_textures: now.viewport_textures,
                gpu_bytes_held: now.gpu_bytes_held,
                textures: now.textures,
                texture_bytes: now.texture_bytes,
                pending_release_bytes: now.pending_release_bytes,
                scene_target_bytes: now.scene_target_bytes,
                gpu_layer_bytes: now.gpu_layer_bytes,
                gpu_path_bytes: now.gpu_path_bytes,
                ..stats(101)
            }
        );
    }

    #[test]
    fn surface_estimate_is_width_height_bpp_times_images() {
        assert_eq!(
            surface_bytes_estimate(1280, 720, 4, 3),
            Some(1280 * 720 * 4 * 3)
        );
        assert_eq!(surface_bytes_estimate(0, 720, 4, 3), Some(0));
        assert_eq!(surface_bytes_estimate(1, 1, 4, 1), Some(4));
        assert_eq!(
            surface_bytes_estimate(8192, 8192, 4, 3),
            Some(8192 * 8192 * 4 * 3)
        );
    }

    #[test]
    fn surface_estimate_overflow_is_none() {
        assert_eq!(
            surface_bytes_estimate(u32::MAX, u32::MAX, u32::MAX, u32::MAX),
            None
        );
    }

    #[test]
    fn surface_bytes_shrink_the_headroom() {
        let mut a = accounting(1000, 1000);
        a.surface_bytes = 400;
        // Cùng truy vấn với `gpu_held` đã gồm surface do Gpu cộng vào; ở đây kiểm Accounting giữ giá trị.
        assert_eq!(a.surface_bytes, 400);
        assert_eq!(a.headroom_split(400, 0), (600, 1000));
    }

    /// W-10: lời báo mất device chạy đúng một lần, kể cả khi device mất trước lúc đăng ký.
    #[test]
    fn losing_the_device_notifies_once_whatever_the_order() {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU32, Ordering};
        for lost_first in [false, true] {
            let h = GpuHealth::default();
            let calls = Arc::new(AtomicU32::new(0));
            let counter = Arc::clone(&calls);
            if lost_first {
                h.record_lost("driver reset");
            }
            h.on_lost(move || {
                counter.fetch_add(1, Ordering::Relaxed);
            });
            assert_eq!(calls.load(Ordering::Relaxed), u32::from(lost_first));
            h.record_lost("driver reset");
            h.record_lost("second");
            assert_eq!(calls.load(Ordering::Relaxed), 1, "lost_first={lost_first}");
        }
    }

    #[test]
    fn health_records_loss_once_and_counts_uncaptured() {
        let h = GpuHealth::default();
        assert_eq!(h.lost_message(), None);
        assert!(!h.is_lost());
        h.record_lost("driver reset");
        assert!(h.is_lost());
        h.record_lost("second");
        assert_eq!(h.lost_message().as_deref(), Some("driver reset"));
        h.record_uncaptured("oom");
        h.record_uncaptured("oom");
        assert_eq!(h.uncaptured_count(), 2);
    }

    /// Giữ cố định (atlas + viewport + ƯỚC TÍNH surface) đã vượt hạn GPU thì báo vượt, kể cả khi khung rỗng.
    #[test]
    fn held_bytes_over_the_gpu_budget_are_detected() {
        let mut a = accounting(1000, 1000);
        assert!(!a.gpu_over_budget(1000));
        assert!(a.gpu_over_budget(1001));
        a.reserved_gpu = 10;
        assert!(a.gpu_over_budget(991));
        assert!(!a.gpu_over_budget(990));
        assert!(a.gpu_over_budget(u64::MAX), "không tràn số");
    }
}
