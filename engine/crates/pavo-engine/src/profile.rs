//! The frame profiler (ADR 0017, decisions 14, 14.1 and 15): the measurements of ONE frame attempt ([`FrameStats`]),
//! the measuring level ([`ProfileLevel`]) and a p50/p95/p99 table built from a series of `FrameStats`
//! ([`FrameReport`]).
//!
//! Plain data: this module does not know `wgpu`/`winit`, so `runtime`, `gpu`, `platform`, `headless` and `offscreen`
//! can all use it. The engine keeps **no** frame history: a tool collects its own series of `FrameStats` (reading
//! `Context::frame_stats` at each event, or `OffscreenRenderer::last_frame_stats` after each `render`) and passes it to
//! [`FrameReport::from_stats`].
//!
//! Frame identity (decision 14.1): `frame_attempt_id` grows by exactly one each time the engine **starts** an attempt
//! (at the start of the dispatch of `RedrawRequested`, before the app is called; with `OffscreenRenderer`, at each call
//! of `render`), including attempts that are skipped, fail or are retried. `presented_frame_id` is a second counter
//! that only grows when the attempt calls present (offscreen: when `render` returns an `Ok` image). Ids start at 1; `0`
//! means that no attempt has ended yet.

use std::fmt;
use std::time::Duration;

use crate::damage::Damage;
use crate::text::TextSystem;
use crate::time::Instant;

/// The measuring level of the profiler. Set it with `Context::set_profile_level` (a deferred command, applied from the
/// NEXT attempt) or `OffscreenConfig::with_profile_level`. Default [`ProfileLevel::Counters`].
///
/// The frame identity (`frame_attempt_id`, `presented_frame_id`) and `outcome` are always recorded at every level,
/// `Off` included: the UI needs them to match its numbers with those of the engine.
///
/// ```
/// use pavo_engine::profile::ProfileLevel;
///
/// assert_eq!(ProfileLevel::default(), ProfileLevel::Counters);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum ProfileLevel {
    /// Publishes no counters and no times: only the ids and `outcome`. It does not call `Instant::now`, does not read
    /// the text counters and does not use GPU timestamps. (This is a promise of the profiler; the target pool reads the
    /// clock once at the end of a frame while it holds temporary targets, ADR 0015, decision 5.)
    Off,
    /// Deterministic counters (primitives, draw calls, instance bytes, uploaded bytes, created buffers, shaping...). It
    /// does not call `Instant::now`. (This is a promise of the profiler; the target pool reads the clock once at the
    /// end of a frame while it holds temporary targets, ADR 0015, decision 5.)
    #[default]
    Counters,
    /// Like `Counters`, plus the CPU time of each phase (`Instant::now` around each phase).
    Timings,
    /// Like `Timings`, plus GPU time by timestamp queries (only when the device has `TIMESTAMP_QUERY`). In a window the
    /// GPU numbers arrive 1 to 3 attempts LATE, and the profiler never blocks to wait for the GPU.
    GpuTimings,
}

impl ProfileLevel {
    /// Có công bố bộ đếm không (mọi mức trừ `Off`).
    pub(crate) const fn counts(self) -> bool {
        !matches!(self, Self::Off)
    }

    /// Có đo thời gian CPU không (`Timings`, `GpuTimings`).
    pub(crate) const fn times(self) -> bool {
        matches!(self, Self::Timings | Self::GpuTimings)
    }

    /// Có đo thời gian GPU không (`GpuTimings`).
    pub(crate) const fn gpu_times(self) -> bool {
        matches!(self, Self::GpuTimings)
    }
}

/// The result of ONE frame attempt, in more detail than `FrameOutcome` (decision 14.1). The public `FrameOutcome` does
/// not change; this type only serves the profiler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum FrameAttemptOutcome {
    /// Presented without an error. Has a `presented_frame_id`.
    Presented,
    /// Presented, but the glyph atlas overflowed: the frame lacks glyphs and the engine asks for one more attempt. Has
    /// a `presented_frame_id`.
    PresentedNeedsRetry,
    /// Present was called, but an error scope reported an error (`GpuError`/`ResourceExhausted` after present). Has a
    /// `presented_frame_id`.
    PresentedWithError,
    /// The app did not call `draw`/`clear` in `RedrawRequested`: the previous frame stays, and there is nothing to
    /// present.
    #[default]
    NotDrawn,
    /// The window is covered or has a size of 0.
    SkippedHidden,
    /// The damage is empty and the engine skipped present. For a later damage path; the engine still presents when the
    /// damage is empty (ADR 0017, question Q2), so today it does not produce this variant.
    SkippedNoDamage,
    /// Getting the surface texture reported `Lost` (the surface was configured again).
    SurfaceLost,
    /// Getting the surface texture reported `Outdated` (the surface was configured again).
    SurfaceOutdated,
    /// Getting the surface texture timed out.
    SurfaceTimeout,
    /// An error before present: a GPU or validation error, out of memory, above the budget, device lost. Offscreen:
    /// every `render` that returns `Err`.
    Failed,
}

impl FrameAttemptOutcome {
    /// Mọi biến thể theo thứ tự khai báo (thứ tự in của [`FrameReport`]).
    const ALL: [Self; 10] = [
        Self::Presented,
        Self::PresentedNeedsRetry,
        Self::PresentedWithError,
        Self::NotDrawn,
        Self::SkippedHidden,
        Self::SkippedNoDamage,
        Self::SurfaceLost,
        Self::SurfaceOutdated,
        Self::SurfaceTimeout,
        Self::Failed,
    ];

    /// `true` if the attempt called present (the three `Presented*` variants).
    ///
    /// ```
    /// use pavo_engine::profile::FrameAttemptOutcome;
    ///
    /// assert!(FrameAttemptOutcome::PresentedNeedsRetry.presented());
    /// assert!(!FrameAttemptOutcome::SurfaceLost.presented());
    /// ```
    pub const fn presented(self) -> bool {
        matches!(
            self,
            Self::Presented | Self::PresentedNeedsRetry | Self::PresentedWithError
        )
    }

    /// A short, stable name (used in the table of [`FrameReport`]).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Presented => "Presented",
            Self::PresentedNeedsRetry => "PresentedNeedsRetry",
            Self::PresentedWithError => "PresentedWithError",
            Self::NotDrawn => "NotDrawn",
            Self::SkippedHidden => "SkippedHidden",
            Self::SkippedNoDamage => "SkippedNoDamage",
            Self::SurfaceLost => "SurfaceLost",
            Self::SurfaceOutdated => "SurfaceOutdated",
            Self::SurfaceTimeout => "SurfaceTimeout",
            Self::Failed => "Failed",
        }
    }
}

/// How one frame was drawn (ADR 0017, decision 9). Every path puts the WHOLE frame in the destination.
///
/// The retained target `R` exists only with `OffscreenConfig::with_retained_target` (windows have no such
/// flag yet and always use [`RenderPath::Direct`]).
///
/// ```
/// use pavo_engine::profile::RenderPath;
///
/// assert_eq!(RenderPath::default(), RenderPath::Direct);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum RenderPath {
    /// D: draws the whole list straight to the destination (`LoadOp::Clear`). No copy.
    #[default]
    Direct,
    /// F: draws the whole list to `R` (`LoadOp::Clear`), then copies `R` to the destination. `R` becomes valid.
    RetainedFull,
    /// P: clears and redraws only the damaged regions of `R` (`LoadOp::Load`), then copies `R`.
    RetainedPartial,
    /// C: draws nothing and only copies `R` (nothing changed).
    RetainedCopyOnly,
}

/// Why a draw took [`RenderPath::Direct`] (ADR 0017, decision 9.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum DirectReason {
    /// Damage rendering is off (the default; every window frame in this version), or the device of the renderer was
    /// lost: from then on `R` is not allocated again (create a new renderer to get it back). It is also the reason for
    /// the fallback when the internal frame plan is rejected (a bug of the engine; a debug build stops with
    /// `debug_assert`): a release build then draws that frame directly instead of dropping it; that case has no reason
    /// of its own.
    Disabled,
    /// `R` could not be allocated: the hard limit `ResourceBudget` or the `GpuLayer` quota of the ledger refused, even
    /// after evicting unused entries and asking again (ADR 0017, decision 12.3, step 3). The next frame asks again by
    /// itself.
    NoBudget,
    /// Large damage (`a ≥ T_partial`) lasted for several frames in a row: draws directly and saves the copy.
    /// `T_partial` and the number of frames are temporary internal parameters; they cannot be configured and are not
    /// part of the stable API.
    LargeDamageStreak,
    /// The last few times the retained target was redrawn in full, no later frame reused it: large and small
    /// changes keep alternating, the main layer uses several samples, or every frame drops a primitive. Drawing
    /// directly saves the copy. The target is tried again once enough later frames could have reused it, and that
    /// number grows after each unused attempt. The exact numbers are internal and not part of the stable API.
    UnusedTarget,
    /// The frame changes the size: `R` is not allocated for a size that may soon change again; the first frame that
    /// does not change the size allocates it again.
    Resizing,
}

/// The state of the retained render target `R` (ADR 0017, decision 9.1).
///
/// ```
/// use pavo_engine::profile::SceneTargetState;
///
/// assert_eq!(SceneTargetState::default(), SceneTargetState::Absent);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum SceneTargetState {
    /// No texture; holds no bytes.
    #[default]
    Absent,
    /// There is a texture, but its content does not match the frame drawn last (for example that frame was drawn
    /// directly, had a GPU error, or dropped a primitive): the next frame draws the whole frame into `R`.
    Stale,
    /// The content of `R` equals the image of a full draw of the latest frame.
    Valid,
}

/// The GPU time of an attempt that submitted draw commands. In a window the number arrives LATE: the sample is attached
/// to the `FrameStats` of the attempt that is ending when the number arrives, while `attempt_id` is the id of the
/// attempt that SUBMITTED it (decision 14.1). A tool matches by `attempt_id`, not by position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct GpuSample {
    /// The `frame_attempt_id` of the attempt that submitted the measured passes.
    pub attempt_id: u64,
    /// The total GPU time (ns) of the measured render passes in that attempt (the main pass and each viewport pass,
    /// each from its first timestamp to its last one).
    pub ns: u64,
}

/// The measurements of ONE frame attempt that has ended. Read them with `Context::frame_stats` (the latest attempt that
/// has ended, a snapshot taken at the start of the event) or `OffscreenRenderer::last_frame_stats`.
///
/// The counters (`primitives` … `layout_cache_hits`) are deterministic for the same scene and the same cache state, so
/// a test can use them as a gate. The times (`*_ns`) are `None` when the level is below [`ProfileLevel::Timings`] or
/// when the phase does not happen on this path (for example `acquire_ns`/`present_ns` offscreen). Do not use times as a
/// CI gate (ADR 0017, decision 16).
///
/// `#[non_exhaustive]`: outside the crate it is read-only; use `FrameStats::default()` when you need an empty value.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub struct FrameStats {
    /// The id of the attempt (from 1; grows by exactly one per attempt, including attempts that are skipped, fail or
    /// are retried). `0`: no attempt has ended yet.
    pub frame_attempt_id: u64,
    /// `Some(id)` if THIS attempt presented (ids from 1, growing only on present); `None` if not.
    pub presented_frame_id: Option<u64>,
    /// The result of the attempt.
    pub outcome: FrameAttemptOutcome,
    /// The level when the attempt started (a counter of 0 at `Off` means "not measured", not "none").
    pub level: ProfileLevel,
    /// The number of primitives visited while building instances (including `Clip` and every primitive nested in a clip
    /// or viewport; also primitives dropped because of the budget).
    pub primitives: u64,
    /// The number of draw calls (after batching) of all passes.
    pub batches: u64,
    /// Number of render passes: one for the main layer plus one per viewport drawn. A window surface whose
    /// compositor multiplies alpha itself (`PostMultiplied`) adds one last pass that divides by alpha.
    /// The main layer takes several passes when the frame is split so that sibling layers or viewports can share one
    /// temporary target.
    ///
    /// With a retained target the count depends on [`FrameStats::render_path`]. A
    /// [`RenderPath::RetainedPartial`] frame draws only the viewports that touch the damage and adds one 1 × 1
    /// pass that prepares the clear color. A [`RenderPath::RetainedCopyOnly`] frame has 0 passes. Copying the
    /// retained target is not a render pass and is never counted.
    pub passes: u32,
    /// The bytes of instance data that were built (shapes, glyphs, colour glyphs, viewport blits), plus the bytes of
    /// gradient data (the paint buffer: 16 B per gradient plus 20 B per stop; a gradient shared inside one layer counts
    /// once), plus the bytes of paths (each path drawn: 12 B per vertex, 4 B per index and a 32 B colour record in the
    /// paint buffer).
    pub instance_bytes: u64,
    /// The bytes uploaded to the GPU: instance data (including the paint buffer and the vertices and indices of paths)
    /// plus the texel bytes written to the glyph atlas. The mesh of a large path that the GPU still has from an earlier
    /// frame (`ResourceStats::gpu_path_bytes`) is not uploaded again: it counts in `instance_bytes` and not here.
    pub bytes_uploaded: u64,
    /// The number of INSTANCE buffers, paint buffers (gradient data or path colour records, one buffer per layer that
    /// has a gradient or a path) and path vertex and index buffers (two per layer that has a path, fewer when the GPU
    /// still has the meshes, and two for each large mesh that starts to be kept) that the GPU created
    /// in the attempt (the same counter as `ResourceStats::buffers_created`, as the difference over the attempt).
    /// Without the offscreen readback buffer and the buffers of the profiler itself.
    pub buffers_created: u64,
    /// The number of effects drawn with their fallback in the attempt (the same meaning as
    /// `Diagnostics::effects_skipped`, as the difference over the attempt; an attempt that draws again because the
    /// glyph atlas was full only counts the later draw).
    pub effects_skipped: u64,
    /// 1 when the attempt asked for several samples (`Msaa::X4`, or `Msaa::Auto` in a frame with a path) but had to draw the
    /// whole 2D part with 1 sample, plus 1 for each 3D cell drawn with fewer samples than it asked for. The same meaning as
    /// `Diagnostics::effects_degraded`, for this attempt only; an attempt that draws again because the glyph atlas was full
    /// counts only the last draw. Always 0 at `Msaa::Off`, and in frames with neither a path nor a 3D cell at `Msaa::Auto`.
    pub effects_degraded: u64,
    /// The number of analytic shadows (`RectPrimitive::shadow`, `inner_shadow`; outer + inner) drawn in the attempt. A
    /// shadow that is skipped (alpha 0, an empty shadow shape, a sharp shadow without an offset; a quad outside the
    /// clip) or takes its fallback because of the budget (`effects_skipped`) does not count. An attempt that draws
    /// again because the glyph atlas was full only counts the later draw.
    pub shadows: u32,
    /// How many times text was really shaped in the attempt (including `Context::measure_text` of the app in
    /// `RedrawRequested` and the drawing path; layouts taken from the cache do not count).
    pub shapes: u64,
    /// How many times a text layout came from the cache in the attempt.
    pub layout_cache_hits: u64,
    /// The CPU time (ns) of the whole attempt: in a window, from the start of the dispatch of `RedrawRequested` (before
    /// the app is called) until after present; offscreen, the whole call of `render` (including reading the image back
    /// to the CPU).
    pub frame_ns: Option<u64>,
    /// The CPU time (ns) to build instances, record commands and submit, without `upload_ns`. It includes writing the
    /// glyph atlas.
    pub encode_ns: Option<u64>,
    /// The CPU time (ns) to create instance buffers and copy instance data to the GPU. The vertices of
    /// large paths are computed while they are copied, so that work counts here and not in `encode_ns`.
    pub upload_ns: Option<u64>,
    /// The CPU time (ns) spent waiting for `get_current_texture` (window only; includes waiting for vsync or a free
    /// frame).
    pub acquire_ns: Option<u64>,
    /// The CPU time (ns) of the present call (window only).
    pub present_ns: Option<u64>,
    /// The time (ns) between this present and the previous one (same renderer); `None` if the attempt did not present,
    /// if it is the first present, or if the previous present was not timed.
    pub present_interval_ns: Option<u64>,
    /// The LATEST GPU sample that arrived in this attempt (it may belong to an earlier attempt, see [`GpuSample`]).
    /// Only at the level `GpuTimings`: samples that arrive after the level was lowered are collected but not published.
    pub gpu: Option<GpuSample>,
    /// The number of GPU samples that were submitted but are not published in this attempt: older samples that arrived
    /// together with `gpu` (only the latest is kept), samples whose readback failed (a map error or no access to the
    /// memory), and samples not collected yet when a window frame hit a GPU error (the whole query ring is dropped).
    /// These kinds do not have separate counters. It does NOT include passes that were not measured because the query
    /// ring was full or because of the limit on passes: those have no sample and count in `gpu_passes_untimed`. Only
    /// counted at `GpuTimings`.
    pub gpu_samples_dropped: u32,
    /// The number of passes of this attempt without a GPU measurement, because it exceeds the largest number of passes
    /// per attempt or because the whole query ring is still busy (the GPU is several frames behind the CPU).
    pub gpu_passes_untimed: u32,
    /// Damage (ADR 0017, decision 8): `true` if the damage of this attempt is the WHOLE frame: the first frame of the
    /// renderer (or the first after an attempt at level `Off`), a new size, scale or clear color, a new text
    /// system or text generation, a glyph atlas that was cleared or is full, a primitive dropped in the previous
    /// or this draw, or duplicate segment keys. Only a renderer with a retained target
    /// (`OffscreenConfig::with_retained_target`) uses damage to draw less; every other renderer reports it and
    /// still draws the whole frame. `false` when the attempt draws nothing (`NotDrawn`, `Skipped*`, `Surface*`).
    pub full_redraw: bool,
    /// The number of damage rectangles (physical pixels) compared with the previous draw of the same renderer, AFTER
    /// MERGING: the damaged regions are merged into at most K rectangles (K = 8; the merge threshold of 25 % is still
    /// temporary), which may overlap and together cover every damaged pixel. Whole frame: 1. Nothing changed, or the
    /// attempt does not draw: 0.
    pub damage_rects: u32,
    /// The number of physical pixels in the UNION of the damaged regions BEFORE merging (each pixel counts once): the
    /// real damaged area, without the extra area from merging. Whole frame: width × height.
    pub damage_px: u64,
    /// The number of physical pixels in the union of the damage rectangles AFTER merging (`damage_rects` rectangles,
    /// each pixel counts once): `damage_px` plus the extra area from merging, always `>= damage_px`. Whole frame: width
    /// × height. 0 when the attempt does not draw or at the level `Off`.
    pub damage_px_merged: u64,
    /// The number of duplicate segment keys in the list of this attempt (ADR 0017, decision 8): at each level (the root
    /// of the list or the content of one segment; a segment in a clip group belongs to the level that holds the group),
    /// each segment whose key was already seen on an earlier segment of the same level counts one; summed over all
    /// levels. If it is not 0, the damage is the whole frame (`full_redraw`), in EVERY attempt that still has duplicate
    /// keys, even when the sequence of keys is the same as last time and when the duplicates are in a branch that did
    /// not change. It does not include segments in the content of a viewport (one block) and segments in a clip group
    /// that is entirely outside the target (the renderer skips it and draws nothing). Only computed at a level other
    /// than `Off`. An attempt that draws the list twice (offscreen draws once more when the glyph atlas fills up in the
    /// middle of a frame) reports the number of the later draw and does not add the two: it is still the number of
    /// duplicate keys of that one list.
    pub duplicate_segment_keys: u32,
    /// The number of regions (distinct pixel boxes, BEFORE merging) added to the damage because the texture of an image
    /// drawn last time changed its content, failed (`TextureStatus::Failed`) or was destroyed (ADR 0015, decisions 12
    /// and 13), whether or not the list changed. An image in a viewport counts the box of the whole viewport. Counted
    /// before merging, so it may be larger than `damage_rects`. `Pending` to `Ready` and a call that returned an error
    /// add no region. 0 when the damage is the whole frame (`full_redraw`), when the attempt does not draw and at the
    /// level `Off`.
    pub resource_damage_rects: u32,
    /// The path of the last draw in the attempt (ADR 0017, decision 9.2). `None` if the attempt does not draw or at the
    /// level `Off`.
    pub render_path: Option<RenderPath>,
    /// The reason when `render_path` is `Some(RenderPath::Direct)`; `None` in every other case.
    pub direct_reason: Option<DirectReason>,
    /// `a` of ADR 0017, decision 9: `damage_px_merged / (physical width × height)`, in `[0, 1]`; `1.0` when the damage
    /// is the whole frame (`full_redraw`). It describes the damage, not the path: a
    /// [`RenderPath::RetainedFull`] frame can have any value, even `0.0` when nothing changed but the retained
    /// target could not be reused. For diagnosis only: the path is chosen with exact integers. `0.0` when the
    /// attempt draws nothing or at level `Off`.
    pub damage_fraction: f32,
    /// The state of `R` after the attempt (always `Absent` when `R` is not enabled). `Absent` at the level `Off`.
    pub scene_target: SceneTargetState,
    /// The bytes of `R` held after the attempt (`width × height × 4`; 0 when `Absent` or at the level `Off`).
    pub scene_target_bytes: u64,
    /// The number of render target textures that the renderer created in the attempt (ADR 0015, decision 12): viewport
    /// textures, multisampled attachments (only with `Msaa::X4`, and in a pass with a path with `Msaa::Auto`) and `R`
    /// (every slot of the target pool, temporary and retained). A frame that reuses textures kept from an earlier frame
    /// creates none (`0`). `0` at the level `Off`.
    pub targets_created: u64,
    /// The peak bytes of temporary targets (viewport textures, and multisampled attachments with `Msaa::X4` or
    /// `Msaa::Auto`) that the plan of the attempt needs at the same time (ADR 0015, decision 12): at each pass, the
    /// total bytes of the temporary targets that are within their lifetime (from their first use to their last use in
    /// the plan), and then the largest of these; an attempt that draws again (the glyph atlas was full) takes the
    /// larger value of the two draws. `R` does not count. `0` at the level `Off`, and with `Msaa::Off` when there is no
    /// viewport.
    pub transient_peak_bytes: u64,
    /// The quota debt of pinned targets (ADR 0015, decision 14), measured at the end of the frame BEFORE it is paid:
    /// the bytes above the `GpuLayer` quota that could not be given back during the frame because the frame was using
    /// the target, that is, `max(0, held − quota)` of `R` when `R` is pinned, plus the part above the quota of the
    /// viewport pool that sits in textures in use. The quota only goes down in the middle of a frame when the ledger
    /// changes (pressure, another cache registers); normally this is `0`. The debt is paid right after, at the end of
    /// the attempt: unused textures above the quota are released, and an `R` above the quota is dropped (the next frame
    /// draws directly). `0` at the level `Off`.
    pub pinned_over_quota_bytes: u64,
    /// Số lớp ghép qua target trong lần vẽ cuối của lần thử. `pub(crate)` tới
    /// đợt công khai của lớp. `0` ở mức `Off`.
    pub(crate) layers: u32,
    /// Số lớp làm phẳng (vẽ thẳng vào cha, D-L L4) trong lần vẽ cuối của lần thử. `pub(crate)` tới đợt công khai của lớp.
    pub(crate) layers_flattened: u32,
    /// Số lớp bị bỏ vì không vẽ gì (`opacity == 0`, ngoài clip/đích, nội dung rỗng, mực rỗng sau dựng; D-L L1, L2, L3,
    /// L6) trong lần vẽ cuối của lần thử. Lớp lùi không vào ba bộ đếm lớp mà cộng `effects_skipped`. `pub(crate)` tới đợt công khai của lớp.
    pub(crate) layers_culled: u32,
}

/// Bộ đếm và thời gian phía GPU của một lần thử, do bộ vẽ (`gpu`/`offscreen`) điền.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FrameWork {
    pub(crate) primitives: u64,
    pub(crate) batches: u64,
    pub(crate) passes: u32,
    /// Số lần gửi lệnh lên queue trong lần thử (`Gpu::submit_frame`). Nội bộ, không ra
    /// `FrameStats` (Q-1). Không gồm `queue.submit([])` của thang thu hồi texture (`gpu/progress.rs`,
    /// `wait_idle`): việc đó nằm ngoài lệnh vẽ của khung (RA-17).
    pub(crate) submits: u32,
    pub(crate) instance_bytes: u64,
    /// Phần của `instance_bytes` nằm sẵn trong buffer giữ từ khung trước (lưới path), không tải lên. Không ra
    /// `FrameStats`.
    pub(crate) bytes_kept: u64,
    pub(crate) bytes_uploaded: u64,
    pub(crate) buffers_created: u64,
    pub(crate) effects_skipped: u64,
    /// 1 nếu lần vẽ cuối của lần thử xin nhiều mẫu mà vẽ 1 mẫu vì thiếu chỗ hoặc đang chờ sau lỗi cấp attachment
    /// (đặt lại ở đầu mỗi lần vẽ, như `shadows`).
    pub(crate) effects_degraded: u64,
    /// Bóng đã vẽ trong lần vẽ cuối của lần thử (đặt lại ở đầu mỗi lần vẽ, `Gpu::draw_frame`).
    pub(crate) shadows: u32,
    pub(crate) encode_ns: Option<u64>,
    pub(crate) upload_ns: Option<u64>,
    pub(crate) acquire_ns: Option<u64>,
    pub(crate) present_ns: Option<u64>,
    /// Lúc present xong (chỉ đo ở `Timings` trở lên), để tính `present_interval_ns`.
    pub(crate) presented_at: Option<Instant>,
    pub(crate) gpu: Option<GpuSample>,
    pub(crate) gpu_samples_dropped: u32,
    pub(crate) gpu_passes_untimed: u32,
    /// Damage của lần vẽ cuối trong lần thử (toàn khung thắng nếu lần thử vẽ nhiều lần, xem
    /// [`FrameWork::add_damage`]).
    pub(crate) full_redraw: bool,
    pub(crate) damage_rects: u32,
    pub(crate) damage_px: u64,
    pub(crate) damage_px_merged: u64,
    pub(crate) duplicate_segment_keys: u32,
    pub(crate) resource_damage_rects: u32,
    /// Đường, lý do và `a` của lần vẽ cuối trong lần thử; trạng thái và byte của `R` sau lần vẽ đó.
    pub(crate) render_path: Option<RenderPath>,
    pub(crate) direct_reason: Option<DirectReason>,
    pub(crate) damage_fraction: f32,
    pub(crate) scene_target: SceneTargetState,
    pub(crate) scene_target_bytes: u64,
    /// Texture target pool tạo trong lần thử (hiệu bộ đếm của pool).
    pub(crate) targets_created: u64,
    /// Đỉnh byte target tạm của kế hoạch (lớn nhất qua các lần vẽ của lần thử).
    pub(crate) transient_peak_bytes: u64,
    /// Nợ hạn mức của target bị pin, đo cuối khung trước khi trả (lớn nhất qua các lần vẽ của lần thử).
    pub(crate) pinned_over_quota_bytes: u64,
    /// Ba bộ đếm lớp của lần vẽ cuối (ghi đè ở mỗi lần vẽ, như `shadows`).
    pub(crate) layers: u32,
    pub(crate) layers_flattened: u32,
    pub(crate) layers_culled: u32,
}

impl FrameWork {
    /// Ghi damage của một lần vẽ. Một lần thử có thể vẽ hai lần (offscreen vẽ lại khi atlas đầy); ảnh trả
    /// về là của lần sau, nhưng nếu một lần là toàn khung thì cả lần thử là toàn khung. Số khoá trùng là
    /// của list vẽ lần sau (cùng list với lần đầu): ghi đè, KHÔNG cộng, để một khoá trùng không bị đếm hai
    /// lần khi vẽ lại.
    ///
    /// Các số là của `Damage` cùng tên; `damage.rects` là các hình SAU gộp.
    pub(crate) fn add_damage(&mut self, damage: &Damage) {
        self.duplicate_segment_keys = damage.duplicate_keys;
        let full = damage.full.is_some();
        if self.full_redraw && !full {
            return;
        }
        self.full_redraw = full;
        self.damage_rects = u32::try_from(damage.rects.len()).unwrap_or(u32::MAX);
        self.damage_px = damage.px;
        self.damage_px_merged = damage.px_merged;
        self.resource_damage_rects = damage.resource_rects;
    }

    /// Trước một lần phát lại nội dung lớp (bảng phân loại ở `gpu/context/replay.rs`): bộ đếm
    /// của nội dung về `mark` (bản chụp trước lần dựng đầu), lần phát lại tự đếm phần của nó. Destructure đầy đủ: thêm
    /// trường mà không xếp loại (khôi phục hay giữ) là lỗi biên dịch.
    pub(crate) fn begin_replay(&mut self, mark: &FrameWork) {
        let Self {
            // Khôi phục: số đếm của nội dung đã dựng (`primitives`, `shadows` tăng trong lúc dựng; phần còn lại chỉ đặt
            // sau phần dựng, khôi phục không đổi gì).
            primitives,
            shadows,
            batches,
            passes,
            instance_bytes,
            bytes_kept,
            effects_skipped,
            effects_degraded,
            full_redraw,
            damage_rects,
            damage_px,
            damage_px_merged,
            resource_damage_rects,
            duplicate_segment_keys,
            render_path,
            direct_reason,
            damage_fraction,
            scene_target,
            scene_target_bytes,
            layers,
            layers_flattened,
            layers_culled,
            // Giữ: sự kiện và thời gian thật của lần thử (submit, byte tải, buffer và target tạo, thời gian, mẫu GPU).
            submits: _,
            bytes_uploaded: _,
            buffers_created: _,
            targets_created: _,
            transient_peak_bytes: _,
            pinned_over_quota_bytes: _,
            encode_ns: _,
            upload_ns: _,
            acquire_ns: _,
            present_ns: _,
            presented_at: _,
            gpu: _,
            gpu_samples_dropped: _,
            gpu_passes_untimed: _,
        } = self;
        *primitives = mark.primitives;
        *shadows = mark.shadows;
        *batches = mark.batches;
        *passes = mark.passes;
        *instance_bytes = mark.instance_bytes;
        *bytes_kept = mark.bytes_kept;
        *effects_skipped = mark.effects_skipped;
        *effects_degraded = mark.effects_degraded;
        *full_redraw = mark.full_redraw;
        *damage_rects = mark.damage_rects;
        *damage_px = mark.damage_px;
        *damage_px_merged = mark.damage_px_merged;
        *resource_damage_rects = mark.resource_damage_rects;
        *duplicate_segment_keys = mark.duplicate_segment_keys;
        *render_path = mark.render_path;
        *direct_reason = mark.direct_reason;
        *damage_fraction = mark.damage_fraction;
        *scene_target = mark.scene_target;
        *scene_target_bytes = mark.scene_target_bytes;
        *layers = mark.layers;
        *layers_flattened = mark.layers_flattened;
        *layers_culled = mark.layers_culled;
    }
}

/// Cộng `elapsed` vào một trường thời gian (ns, bão hoà).
pub(crate) fn add_ns(field: &mut Option<u64>, elapsed: Duration) {
    let ns = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
    *field = Some(field.unwrap_or(0).saturating_add(ns));
}

/// Bộ đếm chữ cộng dồn của `TextSystem` tại một thời điểm.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct TextCounters {
    shapes: u64,
    hits: u64,
}

impl TextCounters {
    /// Đọc bộ đếm của `text` nếu mức đo có bộ đếm; ngược lại số 0 (không đọc gì).
    pub(crate) fn read(text: Option<&TextSystem>, level: ProfileLevel) -> Self {
        match text {
            Some(text) if level.counts() => Self {
                shapes: text.stats().shapes,
                hits: text.layout_cache_hits(),
            },
            _ => Self::default(),
        }
    }
}

/// Lần thử đang chạy.
#[derive(Debug, Clone, Copy)]
struct Attempt {
    id: u64,
    level: ProfileLevel,
    started: Option<Instant>,
    text: TextCounters,
}

/// Cấp id khung và dựng `FrameStats` cho một bộ vẽ (cửa sổ, headless hoặc `OffscreenRenderer`). Không
/// biết GPU: bộ vẽ đưa phần của nó qua [`FrameWork`]. Không giữ lịch sử, chỉ lần thử gần nhất.
#[derive(Debug, Default)]
pub(crate) struct FrameProfiler {
    level: ProfileLevel,
    attempts: u64,
    presents: u64,
    /// Lúc present gần nhất ĐÃ ĐO (mức `Timings` trở lên); `None` khi lần present trước không đo.
    last_present: Option<Instant>,
    current: Option<Attempt>,
    last: FrameStats,
}

impl FrameProfiler {
    pub(crate) fn new(level: ProfileLevel) -> Self {
        Self {
            level,
            ..Self::default()
        }
    }

    /// Mức đo của lần thử kế tiếp.
    pub(crate) fn level(&self) -> ProfileLevel {
        self.level
    }

    /// Đổi mức đo; lần thử đang chạy (nếu có) giữ mức cũ.
    pub(crate) fn set_level(&mut self, level: ProfileLevel) {
        self.level = level;
    }

    /// Bắt đầu một lần thử và trả id của nó. `now` chỉ được gọi khi mức đo có thời gian. Lần thử trước
    /// chưa kết thúc (không xảy ra ở engine) bị bỏ, không có `FrameStats`; id của nó vẫn đã dùng.
    pub(crate) fn begin(&mut self, now: impl FnOnce() -> Instant, text: TextCounters) -> u64 {
        self.attempts += 1;
        self.current = Some(Attempt {
            id: self.attempts,
            level: self.level,
            started: self.level.times().then(now),
            text,
        });
        self.attempts
    }

    /// Id của lần thử đang chạy (giữa `begin` và `finish`).
    pub(crate) fn current(&self) -> Option<u64> {
        self.current.map(|a| a.id)
    }

    /// Mức đo của lần thử đang chạy (mức của lần thử kế tiếp nếu không có lần nào đang chạy). Dùng để đọc
    /// bộ đếm chữ lúc kết thúc theo đúng mức lúc bắt đầu, dù app vừa đổi mức trong lần thử này.
    pub(crate) fn attempt_level(&self) -> ProfileLevel {
        self.current.map_or(self.level, |a| a.level)
    }

    /// Web: kết quả GPU của lần thử `attempt` tới sau khi nó kết thúc, và là lỗi. Chỉ sửa được số liệu của lần thử gần nhất, vì số
    /// của các lần trước không được giữ.
    pub(crate) fn fail_late(&mut self, attempt: u64) {
        if self.last.frame_attempt_id == attempt && self.last.outcome.presented() {
            self.last.outcome = FrameAttemptOutcome::PresentedWithError;
        }
    }

    /// Kết thúc lần thử đang chạy với `outcome` và phần GPU `work`; trả `FrameStats` của nó (cũng là
    /// giá trị [`FrameProfiler::last`] từ giờ). Không có lần thử đang chạy thì không đổi gì.
    pub(crate) fn finish(
        &mut self,
        outcome: FrameAttemptOutcome,
        work: FrameWork,
        text: TextCounters,
        now: impl FnOnce() -> Instant,
    ) -> FrameStats {
        let Some(attempt) = self.current.take() else {
            return self.last;
        };
        let presented_frame_id = outcome.presented().then(|| {
            self.presents += 1;
            self.presents
        });
        let level = attempt.level;
        let end = level.times().then(now);
        let mut present_interval_ns = None;
        if presented_frame_id.is_some() {
            // Lần thử không đo thời gian cắt chuỗi: lần present đo kế tiếp không có khoảng.
            let at = if level.times() {
                work.presented_at.or(end)
            } else {
                None
            };
            if let (Some(at), Some(previous)) = (at, self.last_present) {
                present_interval_ns = Some(nanos(at.saturating_duration_since(previous)));
            }
            self.last_present = at;
        }
        let counted = level.counts();
        let pick = |value: u64| if counted { value } else { 0 };
        let stats = FrameStats {
            frame_attempt_id: attempt.id,
            presented_frame_id,
            outcome,
            level,
            primitives: pick(work.primitives),
            batches: pick(work.batches),
            passes: if counted { work.passes } else { 0 },
            instance_bytes: pick(work.instance_bytes),
            bytes_uploaded: pick(work.bytes_uploaded),
            buffers_created: pick(work.buffers_created),
            effects_skipped: pick(work.effects_skipped),
            effects_degraded: pick(work.effects_degraded),
            shadows: if counted { work.shadows } else { 0 },
            shapes: pick(text.shapes.saturating_sub(attempt.text.shapes)),
            layout_cache_hits: pick(text.hits.saturating_sub(attempt.text.hits)),
            frame_ns: attempt
                .started
                .zip(end)
                .map(|(start, end)| nanos(end.saturating_duration_since(start))),
            encode_ns: work.encode_ns.filter(|_| level.times()),
            upload_ns: work.upload_ns.filter(|_| level.times()),
            acquire_ns: work.acquire_ns.filter(|_| level.times()),
            present_ns: work.present_ns.filter(|_| level.times()),
            present_interval_ns,
            // Mẫu GPU chỉ được công bố ở `GpuTimings`. Hạ mức khi còn mẫu đang bay thì bộ vẽ vẫn thu mẫu
            // về (vòng query không rò) nhưng bản ghi mức thấp hơn không mang chúng (`Off`: chỉ id và outcome).
            gpu: work.gpu.filter(|_| level.gpu_times()),
            gpu_samples_dropped: if level.gpu_times() {
                work.gpu_samples_dropped
            } else {
                0
            },
            gpu_passes_untimed: work.gpu_passes_untimed,
            full_redraw: counted && work.full_redraw,
            damage_rects: if counted { work.damage_rects } else { 0 },
            damage_px: pick(work.damage_px),
            damage_px_merged: pick(work.damage_px_merged),
            duplicate_segment_keys: if counted {
                work.duplicate_segment_keys
            } else {
                0
            },
            resource_damage_rects: if counted {
                work.resource_damage_rects
            } else {
                0
            },
            render_path: work.render_path.filter(|_| counted),
            direct_reason: work.direct_reason.filter(|_| counted),
            damage_fraction: if counted { work.damage_fraction } else { 0.0 },
            scene_target: if counted {
                work.scene_target
            } else {
                SceneTargetState::Absent
            },
            scene_target_bytes: pick(work.scene_target_bytes),
            targets_created: pick(work.targets_created),
            transient_peak_bytes: pick(work.transient_peak_bytes),
            pinned_over_quota_bytes: pick(work.pinned_over_quota_bytes),
            layers: if counted { work.layers } else { 0 },
            layers_flattened: if counted { work.layers_flattened } else { 0 },
            layers_culled: if counted { work.layers_culled } else { 0 },
        };
        self.last = stats;
        stats
    }

    /// `FrameStats` của lần thử gần nhất đã kết thúc (`default()` nếu chưa có).
    pub(crate) fn last(&self) -> FrameStats {
        self.last
    }
}

fn nanos(d: Duration) -> u64 {
    u64::try_from(d.as_nanos()).unwrap_or(u64::MAX)
}

/// p50/p95/p99 (nearest rank: element number `⌈p·n/100⌉` of the sorted series) and the maximum of a series of ns
/// values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Percentiles {
    /// The number of samples.
    pub count: u64,
    /// The median (ns).
    pub p50: u64,
    /// The 95th percentile (ns).
    pub p95: u64,
    /// The 99th percentile (ns).
    pub p99: u64,
    /// The largest value (ns).
    pub max: u64,
}

impl Percentiles {
    /// The percentiles of `values` (in any order); `None` if it is empty.
    ///
    /// ```
    /// use pavo_engine::profile::Percentiles;
    ///
    /// let p = Percentiles::of((1..=100).collect()).unwrap();
    /// assert_eq!((p.p50, p.p95, p.p99, p.max), (50, 95, 99, 100));
    /// assert!(Percentiles::of(Vec::new()).is_none());
    /// ```
    pub fn of(mut values: Vec<u64>) -> Option<Self> {
        if values.is_empty() {
            return None;
        }
        values.sort_unstable();
        let n = values.len();
        let rank = |p: usize| values[(p * n).div_ceil(100).max(1) - 1];
        Some(Self {
            count: n as u64,
            p50: rank(50),
            p95: rank(95),
            p99: rank(99),
            max: values[n - 1],
        })
    }
}

/// A summary of a series of [`FrameStats`] (the `frame_report` tool, decision 14.1).
///
/// - Records with the same `frame_attempt_id` (for example a tool that reads `Context::frame_stats` in several events
///   in a row) count once; a record with the id `0` (no attempt yet) is dropped.
/// - A gap in the ids is an attempt that the tool failed to read: it is counted in `missing_attempts` and not
///   interpolated.
/// - CPU times only use attempts with a `presented_frame_id`; the others are counted separately by `outcome`.
/// - GPU times are matched by `GpuSample::attempt_id`: a sample of a presented attempt that is in the series goes into
///   `gpu_ns`, and every other sample is counted in `gpu_samples_unmatched`.
/// - A GPU sample only covers the passes that were measured (at most 16 per attempt). The number of passes without a
///   measurement is in `gpu_passes_untimed` of the original attempt (not of the attempt that carries the late sample);
///   a sample of an attempt with unmeasured passes still goes into `gpu_ns`, but is counted in `gpu_partial` and
///   `gpu_passes_untimed`, so that the reader knows that `gpu_ns` is partial there.
/// - An attempt with unmeasured passes and WITHOUT any GPU sample in the series (for example the whole query ring was
///   busy, so no pass was measured, or the sample was dropped or has not arrived) does not go into `gpu_ns`; such
///   attempts are summed separately in `gpu_unsampled` and `gpu_unsampled_passes_untimed`, so that the unmeasured
///   passes do not disappear from the report.
///
/// ```
/// use pavo_engine::profile::{FrameReport, FrameStats};
///
/// let report = FrameReport::from_stats(&[FrameStats::default()]);
/// assert_eq!(report.attempts, 0);
/// println!("{report}");
/// ```
#[derive(Debug, Clone, PartialEq, Default)]
#[non_exhaustive]
pub struct FrameReport {
    /// The number of distinct attempts in the series.
    pub attempts: u64,
    /// The number of attempts that presented.
    pub presented: u64,
    /// The number of attempts by `outcome` (only the results that occur, in the declaration order of the enum).
    pub outcomes: Vec<(FrameAttemptOutcome, u64)>,
    /// The number of missing ids between the smallest and the largest id of the series.
    pub missing_attempts: u64,
    /// The CPU time of the whole attempt (`frame_ns`).
    pub frame_ns: Option<Percentiles>,
    /// The time between two presents in a row.
    pub present_interval_ns: Option<Percentiles>,
    /// The encode phase.
    pub encode_ns: Option<Percentiles>,
    /// The upload phase.
    pub upload_ns: Option<Percentiles>,
    /// The acquire phase (window).
    pub acquire_ns: Option<Percentiles>,
    /// The present phase (window).
    pub present_ns: Option<Percentiles>,
    /// The GPU time of presented attempts, matched by `GpuSample::attempt_id`.
    pub gpu_ns: Option<Percentiles>,
    /// The number of distinct GPU samples seen.
    pub gpu_samples: u64,
    /// The number of GPU samples that match no presented attempt of the series.
    pub gpu_samples_unmatched: u64,
    /// The sum of `gpu_samples_dropped` over the series.
    pub gpu_samples_dropped: u64,
    /// The number of samples in `gpu_ns` whose original attempt has passes without a GPU measurement: their `gpu_ns` is
    /// the time of only a part of the frame and cannot be compared directly with samples of all passes.
    pub gpu_partial: u64,
    /// The total number of unmeasured passes (`FrameStats::gpu_passes_untimed`) of the original attempts counted in
    /// `gpu_partial`.
    pub gpu_passes_untimed: u64,
    /// The number of attempts (of any `outcome`) that have passes without a GPU measurement and for which no GPU sample
    /// in the series carries their `attempt_id`: the whole query ring was busy, so no pass was measured, or the sample
    /// was dropped or had not arrived when the series ended. This differs from `gpu_partial` (attempts that HAVE a
    /// sample which covers only a part of the passes).
    pub gpu_unsampled: u64,
    /// The sum of `FrameStats::gpu_passes_untimed` over the attempts counted in `gpu_unsampled`.
    pub gpu_unsampled_passes_untimed: u64,
}

impl FrameReport {
    /// Summarizes `stats` (in any order, duplicates allowed).
    pub fn from_stats(stats: &[FrameStats]) -> Self {
        let mut seen = std::collections::BTreeMap::new();
        for s in stats.iter().filter(|s| s.frame_attempt_id != 0) {
            seen.entry(s.frame_attempt_id).or_insert(*s);
        }
        let mut samples = std::collections::BTreeMap::new();
        for s in stats {
            if let Some(gpu) = s.gpu {
                samples.entry(gpu.attempt_id).or_insert(gpu.ns);
            }
        }
        let unique: Vec<FrameStats> = seen.values().copied().collect();
        let presented: Vec<&FrameStats> = unique
            .iter()
            .filter(|s| s.presented_frame_id.is_some())
            .collect();
        let series = |field: fn(&FrameStats) -> Option<u64>| {
            Percentiles::of(presented.iter().filter_map(|&s| field(s)).collect())
        };
        let missing_attempts = match (seen.keys().next(), seen.keys().next_back()) {
            (Some(first), Some(last)) => (last - first + 1) - unique.len() as u64,
            _ => 0,
        };
        let mut gpu = Vec::new();
        let mut unmatched = 0;
        let mut gpu_partial = 0;
        let mut gpu_passes_untimed = 0;
        for (attempt, ns) in &samples {
            match seen.get(attempt) {
                Some(s) if s.presented_frame_id.is_some() => {
                    gpu.push(*ns);
                    // Số pass không đo thuộc lần thử gốc `attempt`, không thuộc bản ghi mang mẫu về.
                    if s.gpu_passes_untimed > 0 {
                        gpu_partial += 1;
                        gpu_passes_untimed += u64::from(s.gpu_passes_untimed);
                    }
                }
                _ => unmatched += 1,
            }
        }
        let (mut gpu_unsampled, mut gpu_unsampled_passes_untimed) = (0, 0);
        for s in unique
            .iter()
            .filter(|s| s.gpu_passes_untimed > 0 && !samples.contains_key(&s.frame_attempt_id))
        {
            gpu_unsampled += 1;
            gpu_unsampled_passes_untimed += u64::from(s.gpu_passes_untimed);
        }
        Self {
            attempts: unique.len() as u64,
            presented: presented.len() as u64,
            outcomes: FrameAttemptOutcome::ALL
                .iter()
                .map(|&o| (o, unique.iter().filter(|s| s.outcome == o).count() as u64))
                .filter(|&(_, n)| n > 0)
                .collect(),
            missing_attempts,
            frame_ns: series(|s| s.frame_ns),
            present_interval_ns: series(|s| s.present_interval_ns),
            encode_ns: series(|s| s.encode_ns),
            upload_ns: series(|s| s.upload_ns),
            acquire_ns: series(|s| s.acquire_ns),
            present_ns: series(|s| s.present_ns),
            gpu_ns: Percentiles::of(gpu),
            gpu_samples: samples.len() as u64,
            gpu_samples_unmatched: unmatched,
            gpu_samples_dropped: unique
                .iter()
                .map(|s| u64::from(s.gpu_samples_dropped))
                .sum(),
            gpu_partial,
            gpu_passes_untimed,
            gpu_unsampled,
            gpu_unsampled_passes_untimed,
        }
    }
}

/// A Markdown table: a summary line, then one row per phase (ms, 3 decimals). A phase without numbers prints `—`.
impl fmt::Display for FrameReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let outcomes: Vec<String> = self
            .outcomes
            .iter()
            .map(|(o, n)| format!("{} {n}", o.as_str()))
            .collect();
        writeln!(
            f,
            "lần thử {}, present {}, id thiếu {}; kết quả: {}",
            self.attempts,
            self.presented,
            self.missing_attempts,
            if outcomes.is_empty() {
                "—".to_string()
            } else {
                outcomes.join(", ")
            }
        )?;
        writeln!(
            f,
            "mẫu GPU {}, không ghép được {}, bị bỏ {}",
            self.gpu_samples, self.gpu_samples_unmatched, self.gpu_samples_dropped
        )?;
        if self.gpu_partial > 0 {
            writeln!(
                f,
                "GPU đo MỘT PHẦN: {} mẫu thiếu pass (tổng {} pass không đo); số GPU của các mẫu đó \
                 thấp hơn thời gian thật của khung",
                self.gpu_partial, self.gpu_passes_untimed
            )?;
        }
        if self.gpu_unsampled > 0 {
            writeln!(
                f,
                "GPU BỎ ĐO: {} lần thử có pass không đo mà không có mẫu GPU (tổng {} pass không đo); \
                 các lần thử đó không có mặt trong hàng GPU",
                self.gpu_unsampled, self.gpu_unsampled_passes_untimed
            )?;
        }
        writeln!(f)?;
        writeln!(f, "| pha | n | p50 ms | p95 ms | p99 ms | max ms |")?;
        writeln!(f, "|---|---:|---:|---:|---:|---:|")?;
        let rows = [
            ("khung (CPU)", self.frame_ns),
            ("khoảng present", self.present_interval_ns),
            ("encode", self.encode_ns),
            ("upload", self.upload_ns),
            ("acquire", self.acquire_ns),
            ("present", self.present_ns),
            ("GPU", self.gpu_ns),
        ];
        let ms = |ns: u64| ns as f64 / 1e6;
        for (name, p) in rows {
            let name = if name == "GPU" && self.gpu_partial > 0 {
                format!(
                    "GPU (một phần: {}/{})",
                    self.gpu_partial,
                    self.gpu_ns.map_or(0, |g| g.count)
                )
            } else {
                name.to_string()
            };
            match p {
                Some(p) => writeln!(
                    f,
                    "| {name} | {} | {:.3} | {:.3} | {:.3} | {:.3} |",
                    p.count,
                    ms(p.p50),
                    ms(p.p95),
                    ms(p.p99),
                    ms(p.max)
                )?,
                None => writeln!(f, "| {name} | 0 | — | — | — | — |")?,
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    fn work_presented(at: Instant) -> FrameWork {
        FrameWork {
            primitives: 3,
            presented_at: Some(at),
            ..FrameWork::default()
        }
    }

    #[test]
    fn ids_count_every_attempt_and_only_presents_get_a_present_id() {
        let base = Instant::now();
        let mut p = FrameProfiler::new(ProfileLevel::Timings);
        let script = [
            (FrameAttemptOutcome::Presented, Some(1)),
            (FrameAttemptOutcome::SurfaceLost, None),
            (FrameAttemptOutcome::NotDrawn, None),
            (FrameAttemptOutcome::PresentedNeedsRetry, Some(2)),
            (FrameAttemptOutcome::Failed, None),
            (FrameAttemptOutcome::PresentedWithError, Some(3)),
        ];
        for (i, (outcome, present)) in script.into_iter().enumerate() {
            let t = at(base, i as u64 * 10);
            let id = p.begin(|| t, TextCounters::default());
            assert_eq!(id, i as u64 + 1);
            assert_eq!(p.current(), Some(id));
            let s = p.finish(
                outcome,
                work_presented(at(base, i as u64 * 10 + 4)),
                TextCounters::default(),
                || at(base, i as u64 * 10 + 5),
            );
            assert_eq!(p.current(), None);
            assert_eq!((s.frame_attempt_id, s.presented_frame_id), (id, present));
            assert_eq!(s.outcome, outcome);
            assert_eq!(s.frame_ns, Some(5_000_000));
            assert_eq!(p.last(), s);
        }
    }

    #[test]
    fn present_interval_spans_skipped_attempts_and_needs_two_measured_presents() {
        let base = Instant::now();
        let mut p = FrameProfiler::new(ProfileLevel::Timings);
        let run = |p: &mut FrameProfiler, outcome, present_ms: u64| {
            p.begin(|| base, TextCounters::default());
            p.finish(
                outcome,
                work_presented(at(base, present_ms)),
                TextCounters::default(),
                || at(base, present_ms),
            )
        };
        assert_eq!(
            run(&mut p, FrameAttemptOutcome::Presented, 0).present_interval_ns,
            None
        );
        let skipped = run(&mut p, FrameAttemptOutcome::SkippedHidden, 8);
        assert_eq!(skipped.present_interval_ns, None);
        let second = run(&mut p, FrameAttemptOutcome::Presented, 16);
        assert_eq!(second.present_interval_ns, Some(16_000_000));
        // Một lần present không đo (mức Counters) cắt chuỗi: lần đo kế tiếp không có khoảng.
        p.set_level(ProfileLevel::Counters);
        let unmeasured = run(&mut p, FrameAttemptOutcome::Presented, 33);
        assert_eq!(unmeasured.present_interval_ns, None);
        assert_eq!(unmeasured.frame_ns, None);
        p.set_level(ProfileLevel::Timings);
        assert_eq!(
            run(&mut p, FrameAttemptOutcome::Presented, 50).present_interval_ns,
            None
        );
        assert_eq!(
            run(&mut p, FrameAttemptOutcome::Presented, 66).present_interval_ns,
            Some(16_000_000)
        );
    }

    #[test]
    fn off_keeps_ids_and_outcome_but_publishes_no_counters_or_times() {
        let mut p = FrameProfiler::new(ProfileLevel::Off);
        let mut called = false;
        p.begin(
            || {
                called = true;
                Instant::now()
            },
            TextCounters::default(),
        );
        let work = FrameWork {
            primitives: 9,
            batches: 2,
            passes: 1,
            encode_ns: Some(7),
            ..FrameWork::default()
        };
        let s = p.finish(
            FrameAttemptOutcome::Presented,
            work,
            TextCounters { shapes: 4, hits: 2 },
            || panic!("Off không được đọc đồng hồ"),
        );
        assert!(!called, "Off không được đọc đồng hồ");
        assert_eq!(s.frame_attempt_id, 1);
        assert_eq!(s.presented_frame_id, Some(1));
        assert_eq!((s.primitives, s.batches, s.passes, s.shapes), (0, 0, 0, 0));
        assert_eq!((s.encode_ns, s.frame_ns), (None, None));
    }

    #[test]
    fn level_change_applies_from_the_next_attempt() {
        let mut p = FrameProfiler::new(ProfileLevel::Counters);
        p.begin(Instant::now, TextCounters::default());
        p.set_level(ProfileLevel::Off);
        let s = p.finish(
            FrameAttemptOutcome::NotDrawn,
            FrameWork {
                primitives: 1,
                ..FrameWork::default()
            },
            TextCounters::default(),
            Instant::now,
        );
        assert_eq!((s.level, s.primitives), (ProfileLevel::Counters, 1));
        p.begin(Instant::now, TextCounters::default());
        let s = p.finish(
            FrameAttemptOutcome::NotDrawn,
            FrameWork::default(),
            TextCounters::default(),
            Instant::now,
        );
        assert_eq!(s.level, ProfileLevel::Off);
    }

    /// Mẫu GPU về trễ sau khi hạ mức: chỉ `GpuTimings` công bố; mức thấp hơn (nhất là `Off`: chỉ id và
    /// outcome) không mang mẫu hay số mẫu bị bỏ.
    #[test]
    fn a_late_gpu_sample_is_only_published_at_gpu_timings() {
        let late = FrameWork {
            gpu: Some(GpuSample {
                attempt_id: 1,
                ns: 500,
            }),
            gpu_samples_dropped: 2,
            ..FrameWork::default()
        };
        for (level, published) in [
            (ProfileLevel::Off, false),
            (ProfileLevel::Counters, false),
            (ProfileLevel::Timings, false),
            (ProfileLevel::GpuTimings, true),
        ] {
            let mut p = FrameProfiler::new(ProfileLevel::GpuTimings);
            p.begin(Instant::now, TextCounters::default());
            p.set_level(level);
            // Lần thử 1 bắt đầu ở `GpuTimings`; đổi mức chỉ áp từ lần thử kế tiếp.
            p.finish(
                FrameAttemptOutcome::NotDrawn,
                FrameWork::default(),
                TextCounters::default(),
                Instant::now,
            );
            p.begin(Instant::now, TextCounters::default());
            let s = p.finish(
                FrameAttemptOutcome::NotDrawn,
                late,
                TextCounters::default(),
                Instant::now,
            );
            assert_eq!(s.level, level);
            assert_eq!(s.gpu.is_some(), published, "{level:?}");
            assert_eq!(
                s.gpu_samples_dropped,
                if published { 2 } else { 0 },
                "{level:?}"
            );
        }
    }

    #[test]
    fn text_counters_are_deltas_over_the_attempt() {
        let mut p = FrameProfiler::new(ProfileLevel::Counters);
        p.begin(
            Instant::now,
            TextCounters {
                shapes: 10,
                hits: 5,
            },
        );
        let s = p.finish(
            FrameAttemptOutcome::Presented,
            FrameWork::default(),
            TextCounters {
                shapes: 13,
                hits: 9,
            },
            Instant::now,
        );
        assert_eq!((s.shapes, s.layout_cache_hits), (3, 4));
    }

    /// Web: lỗi tới muộn sửa kết quả của đúng lần thử đó, và chỉ khi nó còn là lần thử gần nhất.
    #[test]
    fn a_late_failure_changes_only_its_own_attempt() {
        let mut p = FrameProfiler::default();
        let attempt = |p: &mut FrameProfiler, outcome| {
            p.begin(Instant::now, TextCounters::default());
            p.finish(
                outcome,
                FrameWork::default(),
                TextCounters::default(),
                Instant::now,
            )
        };
        let first = attempt(&mut p, FrameAttemptOutcome::Presented);
        p.fail_late(first.frame_attempt_id);
        let failed = FrameStats {
            outcome: FrameAttemptOutcome::PresentedWithError,
            ..first
        };
        assert_eq!(p.last(), failed);
        let second = attempt(&mut p, FrameAttemptOutcome::Presented);
        p.fail_late(first.frame_attempt_id);
        assert_eq!(p.last(), second);
        let hidden = attempt(&mut p, FrameAttemptOutcome::SkippedHidden);
        p.fail_late(hidden.frame_attempt_id);
        assert_eq!(p.last(), hidden, "khung không trình thì giữ lý do của nó");
    }

    #[test]
    fn finish_without_begin_changes_nothing() {
        let mut p = FrameProfiler::default();
        let s = p.finish(
            FrameAttemptOutcome::Presented,
            FrameWork::default(),
            TextCounters::default(),
            Instant::now,
        );
        assert_eq!(s, FrameStats::default());
    }

    #[test]
    fn percentiles_use_nearest_rank() {
        let p = Percentiles::of(vec![5]).unwrap();
        assert_eq!((p.count, p.p50, p.p95, p.p99, p.max), (1, 5, 5, 5, 5));
        let p = Percentiles::of(vec![4, 1, 3, 2]).unwrap();
        assert_eq!((p.p50, p.p95, p.p99, p.max), (2, 4, 4, 4));
        let p = Percentiles::of((1..=1000).rev().collect()).unwrap();
        assert_eq!((p.p50, p.p95, p.p99), (500, 950, 990));
    }

    fn stats(id: u64, present: Option<u64>, outcome: FrameAttemptOutcome) -> FrameStats {
        FrameStats {
            frame_attempt_id: id,
            presented_frame_id: present,
            outcome,
            frame_ns: Some(id * 1_000_000),
            ..FrameStats::default()
        }
    }

    #[test]
    fn report_dedups_counts_gaps_and_matches_gpu_samples_by_attempt() {
        use FrameAttemptOutcome as O;
        let mut s1 = stats(1, Some(1), O::Presented);
        let s2 = stats(2, None, O::SurfaceLost);
        let mut s4 = stats(4, Some(2), O::Presented);
        let mut s5 = stats(5, None, O::NotDrawn);
        // Mẫu về trễ: lần thử 4 mang mẫu của lần thử 1; lần thử 5 mang mẫu của 4 và bỏ một mẫu.
        s4.gpu = Some(GpuSample {
            attempt_id: 1,
            ns: 700,
        });
        s5.gpu = Some(GpuSample {
            attempt_id: 4,
            ns: 900,
        });
        s5.gpu_samples_dropped = 1;
        // Mẫu của một lần thử không có trong chuỗi (công cụ bắt đầu đọc muộn).
        s1.gpu = Some(GpuSample {
            attempt_id: 0,
            ns: 5,
        });
        let report = FrameReport::from_stats(&[s1, s1, s2, s4, s5, s5, FrameStats::default()]);
        assert_eq!(report.attempts, 4);
        assert_eq!(report.presented, 2);
        assert_eq!(report.missing_attempts, 1, "id 3 bị lỡ, không nội suy");
        assert_eq!(
            report.outcomes,
            vec![(O::Presented, 2), (O::NotDrawn, 1), (O::SurfaceLost, 1)]
        );
        let frame = report.frame_ns.unwrap();
        assert_eq!(
            (frame.count, frame.p50, frame.max),
            (2, 1_000_000, 4_000_000)
        );
        let gpu = report.gpu_ns.unwrap();
        assert_eq!((gpu.count, gpu.p50, gpu.max), (2, 700, 900));
        assert_eq!(report.gpu_samples, 3);
        assert_eq!(report.gpu_samples_unmatched, 1);
        assert_eq!(report.gpu_samples_dropped, 1);
        let text = report.to_string();
        assert!(text.contains("| khung (CPU) | 2 | 1.000 |"), "{text}");
        assert!(text.contains("| acquire | 0 | — |"), "{text}");
        assert!(text.contains("SurfaceLost 1"), "{text}");
    }

    #[test]
    fn report_flags_gpu_samples_whose_origin_attempt_had_untimed_passes() {
        use FrameAttemptOutcome as O;
        // Lần thử 1 có 20 pass: 16 được đo, 4 không. Mẫu của nó về trễ ở lần thử 2 (bản ghi 2 không có
        // pass nào bị bỏ): số pass không đo phải lấy từ lần thử gốc 1, không từ bản ghi mang mẫu.
        let mut s1 = stats(1, Some(1), O::Presented);
        s1.gpu_passes_untimed = 4;
        let mut s2 = stats(2, Some(2), O::Presented);
        s2.gpu = Some(GpuSample {
            attempt_id: 1,
            ns: 100,
        });
        let mut s3 = stats(3, Some(3), O::Presented);
        s3.gpu = Some(GpuSample {
            attempt_id: 2,
            ns: 300,
        });
        let report = FrameReport::from_stats(&[s1, s2, s3]);
        assert_eq!(report.gpu_ns.unwrap().count, 2);
        assert_eq!((report.gpu_partial, report.gpu_passes_untimed), (1, 4));
        let text = report.to_string();
        assert!(text.contains("GPU đo MỘT PHẦN: 1 mẫu"), "{text}");
        assert!(text.contains("tổng 4 pass không đo"), "{text}");
        assert!(text.contains("| GPU (một phần: 1/2) | 2 |"), "{text}");
        // Mọi pass được đo thì không có cờ và hàng giữ tên cũ.
        let full = FrameReport::from_stats(&[stats(1, Some(1), O::Presented), s2]);
        assert_eq!((full.gpu_partial, full.gpu_passes_untimed), (0, 0));
        let text = full.to_string();
        assert!(!text.contains("MỘT PHẦN"), "{text}");
        assert!(text.contains("| GPU | 1 |"), "{text}");
    }

    /// Cả vòng query bận: `FrameTimer::begin` trả `false`, mọi pass của lần thử đếm vào
    /// `gpu_passes_untimed` và không có mẫu nào mang id của nó. Số này không được biến mất khỏi báo cáo.
    #[test]
    fn report_counts_untimed_passes_of_attempts_that_have_no_gpu_sample() {
        use FrameAttemptOutcome as O;
        let mut s1 = stats(1, Some(1), O::Presented);
        s1.gpu_passes_untimed = 3; // vòng đầy: không mẫu nào của lần thử 1
        let mut s2 = stats(2, Some(2), O::Presented);
        s2.gpu_passes_untimed = 2; // cũng không mẫu
        let mut s3 = stats(3, Some(3), O::Presented);
        s3.gpu_passes_untimed = 4; // có mẫu về trễ ở lần thử 4 và chỉ phủ một phần
        let mut s4 = stats(4, Some(4), O::Presented);
        s4.gpu = Some(GpuSample {
            attempt_id: 3,
            ns: 50,
        });
        let report = FrameReport::from_stats(&[s1, s2, s3, s4]);
        assert!(report.gpu_ns.is_some());
        assert_eq!((report.gpu_partial, report.gpu_passes_untimed), (1, 4));
        assert_eq!(
            (report.gpu_unsampled, report.gpu_unsampled_passes_untimed),
            (2, 5),
            "lần thử 1 và 2 không có mẫu; lần thử 3 đã có mẫu một phần nên không đếm lại"
        );
        let text = report.to_string();
        assert!(text.contains("GPU BỎ ĐO: 2 lần thử"), "{text}");
        assert!(text.contains("tổng 5 pass không đo"), "{text}");
        // Không mẫu GPU nào trong cả chuỗi: hàng GPU rỗng nhưng số pass bỏ đo vẫn hiện.
        let only = FrameReport::from_stats(&[s1, s2]);
        assert!(only.gpu_ns.is_none());
        assert_eq!(
            (
                only.gpu_partial,
                only.gpu_unsampled,
                only.gpu_unsampled_passes_untimed
            ),
            (0, 2, 5)
        );
        assert!(only.to_string().contains("| GPU | 0 | —"));
        // Không có pass bỏ đo thì không có dòng cảnh báo.
        let clean = FrameReport::from_stats(&[stats(1, Some(1), O::Presented)]);
        assert_eq!(clean.gpu_unsampled, 0);
        assert!(!clean.to_string().contains("BỎ ĐO"));
    }

    #[test]
    fn all_outcomes_are_listed_once_and_presented_matches_the_table() {
        use std::collections::HashSet;
        let names: HashSet<_> = FrameAttemptOutcome::ALL
            .iter()
            .map(|o| o.as_str())
            .collect();
        assert_eq!(names.len(), FrameAttemptOutcome::ALL.len());
        let presented: Vec<_> = FrameAttemptOutcome::ALL
            .iter()
            .filter(|o| o.presented())
            .collect();
        assert_eq!(presented.len(), 3);
    }
}
