//! Toàn bộ phần GPU của engine (wgpu), chia theo trách nhiệm:
//!
//! - `context`: thiết bị, hàng đợi và trạng thái riêng của một bộ vẽ (`Gpu`); `draw`: dựng và submit một lớp.
//! - `surface`: bề mặt cửa sổ (`Renderer`); `recovery`: phản ứng khi mất khung; `frame`: kết quả một khung;
//!   `unpremultiply`: pass cuối chia alpha cho bề mặt `PostMultiplied`.
//! - `release`: thả device của một GPU đã mất mà không làm sập hay treo tiến trình.
//! - `backend`: backend đồ hoạ xin của wgpu (`WGPU_BACKEND`).
//! - `see_through`: bề mặt của cửa sổ có vật liệu nền (ADR 0025), và ba lần thử mở bộ vẽ cho nó.
//! - `scope`: error scope đồng bộ (hết bộ nhớ, validation) quanh một khung. `frame_check`: trên web, ghép câu trả lời tới sau với
//!   đúng khung của nó và chốt các khung theo thứ tự gửi (ADR 0018 QĐ-9).
//! - `pipeline`, `batch`, `instance`, `target`, `clip`: pipeline dùng chung, gộp lượt vẽ, mã hoá instance, kích thước đích, vùng clip (scissor).
//!   Clip bo góc: `clip::rounded` là số học, luật bỏ hình thừa và bản ghi; `clip::pipelines` là biến thể có
//!   clip của mọi pipeline (`clip.wgsl`).
//! - `paint`: buffer paint của gradient (mã hoá, dedupe trong lớp, trần stop của khung, lý do lùi).
//! - `image`: đặt quad ảnh, kẹp vùng nguồn, toạ độ texel, instance; pipeline và sampler của ảnh.
//! - `path`: phần CPU của bộ vẽ path (cache lưới, tolerance, cull, ngân sách tessellation của khung, ghi đỉnh và
//!   chỉ số). `path_buffers`: buffer GPU của lưới path lớn giữ qua khung (trần, tuổi, nhường chỗ khi thiếu ngân sách).
//! - `shadow`: bóng giải tích của hình chữ nhật (quy về pixel, điều kiện bỏ, instance của `shadow.wgsl`).
//! - `effect_bounds`: biên cộng dồn của chuỗi hiệu ứng (`effect_chain_bounds`, ADR 0019 QĐ-12), nguồn duy nhất của
//!   lề hiệu ứng: quad bóng của hình và lề `Blur`/`DropShadow` của lớp. `blur_plan` (thuần CPU):
//!   σ px, bậc hạ mẫu, nhân Gaussian, tầm theo bậc và `reach`. `effect_plan` (thuần CPU):
//!   chuỗi hiệu dụng, target `T` và thang hạ của một lớp có hiệu ứng; `effect_passes`: target trung gian và danh
//!   sách pass của nó trong kế hoạch khung. `effect_draw`: ô uniform, pipeline và encode các pass đó (`effect.wgsl`).
//!   `draw::layer` gọi chúng cho lớp không hình; lớp có hình chờ mặt nạ của lớp.
//! - `backdrop_plan` (thuần CPU): hạng của lớp có `Backdrop` và hàm đọc gốc; vùng thu, byte, bảng quyết định và thang hạ
//!   (chỉ test, chưa nối vào bộ vẽ). `backdrop_pass` (chỉ test, chưa nối vào bộ vẽ): uniform và pipeline của lệnh ghép tầng nền.
//!   `compose` (chỉ test, chưa nối vào bộ vẽ): đuôi `ColorMatrix`/`Noise`, lệnh ghép lớp không `Backdrop` và pass
//!   riêng của hai bộ lọc đó (`compose.wgsl`, `effect.wgsl`, hàm chung ở `filter.wgsl`).
//! - `text_render`, `timer`: atlas glyph, đo thời gian GPU đồng bộ (benchmark offscreen); `frame_timer`: vòng
//!   timestamp không chặn của profiler (ADR 0017 QĐ-15).
//! - `glyph_images`, `glyph_runs`: phần giữ qua khung ở CPU của bộ vẽ chữ: ảnh glyph COLR v1 khi atlas đầy, và quad của các
//!   đoạn chữ không đổi.
//! - `textures`: kho texture của ứng dụng (ADR 0013), byte qua sổ của chính kho.
//! - `store`: sổ byte, mốc submit và ghi nhận mất device chung của các kho; `progress`: mốc submit, trần upload chờ và các lần `poll` hay chờ GPU có hạn mà các kho dùng chung; `fault`: chỗ tiêm lỗi
//!   GPU của test trong các đường đó (ngoài test là hàm rỗng).
//! - `meshes` (ADR 0020): kho lưới 3D của ứng dụng, byte qua sổ của chính kho;
//!   `scene3d`: pass 3D có depth, vẽ các lưới đó vào target tạm (`scene3d.wgsl`).
//! - `quads` (ADR 0023): kho nhóm tứ giác của ứng dụng và pipeline của chúng (`quads.wgsl`, `quads_edges.wgsl`); lệnh vẽ ở `draw/quads.rs`.
//! - `reclaim`: kho texture, kho lưới 3D và kho nhóm tứ giác lấy lại byte chờ GPU của nhau khi thiếu ngân sách.
//! - `retained`: render target bền vững `R` (ADR 0017 QĐ-9): máy trạng thái thuần (`retained::policy`),
//!   texture và cache `pavo.scene_target` trong sổ cái bộ nhớ; `admit`: phép nhận chỗ duy nhất của bộ vẽ
//!   (thả `R` trước khi tạo tài nguyên hay bỏ primitive).
//! - `partial`: lượt vẽ của đường P (chỉ vùng hỏng của `R`: xoá rồi vẽ lại các lượt cắt vùng, `clear.wgsl`).
//! - `scene_output`: đưa `R` lên đích của khung (chép, hoặc blit `scene_blit.wgsl`) và đường cửa sổ có `R`, sau cờ
//!   nội bộ; `window_scene_tests` (chỉ test): ảnh của nó so từng byte với vẽ thẳng.
//! - `present_damage`: vùng đổi báo cho trình ghép khi trình khung cửa sổ.
//! - `plan`, `targets`: kế hoạch khung kiểm trên CPU trước khi encode (`FramePlan`, luật K1–K13) và
//!   pool target (`TargetPool`: texture viewport, attachment nhiều mẫu, pipeline ghép) dựng trên sổ thuần CPU `targets::book`.
//! - `samples`: chọn số mẫu của khung theo ngân sách (nhánh N1–N4, thuần CPU) và thời gian chờ sau khi cấp
//!   attachment lỗi.
//! - `layer_bounds`, `layer_decide` (thuần CPU): lượt biên nội dung của một lớp (`content_bounds`) và
//!   bảng quyết định D-L (`decide`); bộ vẽ gọi chúng ở `draw::layer` (vẽ lớp một tầng); `layer_plan_tests` (chỉ
//!   test): cây target hậu tố của kế hoạch so với mô hình CPU độc lập và số đo lượt biên.
//! - `retry` (thuần CPU, chưa nối vào khung): lịch thử lại chất lượng của lớp bị lùi hay hạ (bảng R-L);
//!   `retry::book`: lịch theo từng phần tử (bảng R-E).
//! - `effect_budget` (chỉ test, chưa nối vào khung): ngân sách hiệu dụng của target hiệu ứng sau OOM thật
//!   (`B_eff`, ADR 0019 8.2).
//! - `web`: hai luật mà các kho theo khi chạy trên WebGPU của trình duyệt (không chờ GPU, huỷ đối tượng ngay).
//! - `lock`: khoá toàn cục tuần tự hoá vòng đời device (offscreen và test đơn vị tạo device).
//! - `limits_probe` (chỉ test): ĐO-WEBGPU, nhu cầu storage buffer của gradient so với `Limits::default()`.
//! - `msaa_probe_tests` (chỉ test): dò khả năng 4 mẫu của adapter bằng wgpu thuần (định dạng, vị trí
//!   mẫu, resolve sRGB, scissor), nạp phép dò scissor dùng chung ở `tests/common/scissor_probe.rs`.
//! - `srgb_probe_tests` (chỉ test): đo sai số giải mã và làm tròn sRGB của adapter phần mềm.
//! - `damage_tests` (chỉ test): mô hình CPU tham chiếu của damage, đi cùng đường hình học với `draw`.
//! - `format_tests` (chỉ test): trần cứng với đích 8 byte mỗi pixel (`Rgba16Float`), byte theo
//!   định dạng thật.
//! - `frame_fault` (chỉ test): lỗi GPU tiêm vào từng chặng của một lượt vẽ.
//! - `pipeline_tests` (chỉ test): bảng pipeline theo số mẫu (`PerSamples`) và số pipeline bộ vẽ tạo
//!   ở cấu hình `Off`.
//! - `window_fault_tests` (chỉ test): khung cửa sổ gặp lỗi GPU báo đúng loại và không làm hỏng các khung sau.
//! - `window_msaa_tests` (chỉ test): đường cửa sổ ở `Msaa::X4` không cần cửa sổ thật: khả năng 4 mẫu
//!   của định dạng bề mặt thật, attachment tạo trong khung lỗi, bề mặt `PostMultiplied` (ảnh so với `Off`, đích trung
//!   gian và attachment rảnh).
//! - `service`: `ResourceService` cho `Gpu`, để `Context` của cửa sổ gọi được kho texture;
//!   `service_tests` (chỉ test): ma trận trạng thái × lời gọi của hợp đồng.
//! - `window_texture_tests` (chỉ test): kho texture trên đường cửa sổ: đầu lần thử vẽ (phân giải rồi lấy damage).
//!
//! Module riêng tư: bên ngoài chỉ dùng các tên `pub(crate)` re-export ở đây. Phụ thuộc trong module đi một
//! chiều từ `surface`/`draw` xuống các module lá (`instance`, `target`, `recovery`, `pipeline`, `batch`).

mod admit;
#[cfg(test)]
mod backdrop_pass;
mod backdrop_plan;
mod backend;
mod batch;
#[cfg(test)]
pub(crate) use batch::{MAPPED_BYTES, PATH_CPU_BYTES, ROOT_RECT_ALLOCS};
mod blur_plan;
mod clip;
#[cfg(test)]
mod compose;
mod context;
#[cfg(test)]
pub(crate) mod damage_tests;
mod draw;
mod effect_bounds;
#[cfg(test)]
mod effect_budget;
mod effect_draw;
mod effect_passes;
mod effect_plan;
mod fault;
#[cfg(test)]
mod format_tests;
mod frame;
mod frame_check;
#[cfg(test)]
pub(crate) mod frame_fault;
mod frame_timer;
mod glyph_images;
mod glyph_runs;
#[cfg(test)]
pub(crate) use glyph_runs::hooks as glyph_run_hooks;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod growth_tests;
mod image;
mod instance;
mod layer_bounds;
mod layer_decide;
#[cfg(test)]
mod layer_plan_tests;
#[cfg(test)]
mod limits_probe;
mod lock;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod memory_report_tests;
mod meshes;
#[cfg(test)]
pub(crate) mod msaa_probe_tests;
mod paint;
#[cfg(test)]
pub(crate) use paint::ENCODES;
mod partial;
mod path;
mod path_buffers;
mod pipeline;
#[cfg(test)]
mod pipeline_tests;
mod plan;
#[cfg(test)]
pub(crate) mod pool_harness;
mod present_damage;
mod progress;
mod quads;
mod reclaim;
mod recovery;
mod release;
mod retained;
mod retry;
mod samples;
mod scene3d;
mod scene_output;
mod scene_reads;
mod scope;
mod see_through;
mod service;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod service_tests;
mod shadow;
#[cfg(test)]
mod srgb_probe_tests;
mod store;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) mod submit_index_tests;
mod surface;
mod target;
mod targets;
mod text_render;
mod textures;
mod timer;
mod unpremultiply;
mod web;
#[cfg(test)]
mod window_fault_tests;
#[cfg(test)]
mod window_msaa_tests;
#[cfg(test)]
mod window_recovery_tests;
#[cfg(test)]
#[cfg(not(target_arch = "wasm32"))]
mod window_scene_tests;
#[cfg(test)]
mod window_texture_tests;

pub(crate) use admit::Item as AdmitItem;
#[cfg(test)]
pub(crate) use admit::log as admit_log;
#[cfg(test)]
pub(crate) use admit::probe as admit_probe;
pub(crate) use backend::{memory_hints, wgpu_instance};
pub(crate) use context::Gpu;
#[cfg(test)]
pub(crate) use draw::{
    LayerCheck, LayerDenial, PlanFault, SceneCounters, layer_hooks, set_test_blit_tint, share_hooks,
};
#[cfg(test)]
pub(crate) use effect_draw::hooks as effect_hooks;
#[cfg(test)]
pub(crate) use fault::{Fault, Point as FaultPoint, arm as arm_fault};
pub(crate) use frame::{drawn_outcome, offscreen_result};
#[cfg(test)]
pub(crate) use frame::{
    presented_attempt_outcome, surface_attempt_outcome, surface_failure_outcome,
};
pub(crate) use frame_check::LateFrame;
#[cfg(test)]
pub(crate) use layer_decide::Row as LayerRow;
pub(crate) use lock::lock_gpu;
#[cfg(test)]
#[cfg_attr(target_arch = "wasm32", allow(unused_imports))]
pub(crate) use lock::{
    recv_behind_the_gpu_lock, set_destroy_hook, set_lock_hook, test_gpu, test_watchdog,
};
#[cfg(test)]
pub(crate) use paint::PaintFallback;
#[cfg(test)]
pub(crate) use partial::{MUTATION as PARTIAL_MUTATION, Mutation as PartialMutation};
pub(crate) use path::FRAME_TESSELLATION_UNITS;
#[cfg(test)]
pub(crate) use path::{
    MAX_CHAIN_RESTARTS, MeshPlace, PathCounters, RedrawValve, append_mesh, effective_tolerance,
};
#[cfg(test)]
pub(crate) use plan::{FramePlan, PassWork, TargetRef};
#[cfg(test)]
pub(crate) use progress::MAX_PENDING_UPLOAD_BYTES;
#[cfg(test)]
pub(crate) use scene_reads::tests::{panel, plain_layer};
// Chỉ test của `platform` dùng hai tên này (logic phục hồi nằm trong `Renderer`).
#[cfg(test)]
pub(crate) use recovery::{MAX_FRAME_RETRIES, recovery_after};
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use release::REFUSE_DROP;
#[cfg(all(test, any(windows, target_os = "linux")))]
pub(crate) use release::STUCK_DRIVER;
pub(crate) use release::{
    Released, abandon_release, lock_gpu_unless_stuck, panic_text, safe_to_drop,
};
#[cfg(test)]
pub(crate) use retained::policy::{
    MUTATION, Mutation, PathCaps, RETRY_AFTER_FRAMES, mutated as retained_mutated,
};
#[cfg(test)]
pub(crate) use retained::{
    SCENE_TARGET_NAME, drop_log as scene_drop_log, select_log as scene_select_log,
    set_reserve_first,
};
pub(crate) use scene_reads::scene_readers;
#[cfg(test)]
#[cfg(any(windows, target_os = "linux"))]
pub(crate) use see_through::OPAQUE_SURFACES;
pub(crate) use see_through::log_material;
// Mô hình CPU của bóng: test ngẫu nhiên GPU của `offscreen` dùng làm tham chiếu (số đoạn lớn).
#[cfg(test)]
pub(crate) use shadow::model as shadow_model;
#[cfg(test)]
pub(crate) use srgb_probe_tests::{
    adapter_errors, measure_errors, measure_exact_blend, off_the_tie,
};
pub(crate) use surface::{Card, CreateError, Renderer, check_card};
pub(crate) use target::checked_target_size;
#[cfg(test)]
pub(crate) use targets::book::{MSAA_SAMPLES, TargetDesc, TargetFormat, TargetUsage};
pub(crate) use targets::require_msaa;
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) use textures::Observed;

/// Phần mã không test của tệp nguồn `source`: cắt ở module test cuối tệp (`#[cfg(test)]` ngay trước `mod tests
/// {`). So theo dòng (đọc được cả tệp CRLF). Dùng cho test quét nguồn (S-1, QĐ-15).
#[cfg(test)]
pub(crate) fn non_test_lines(source: &str) -> Vec<&str> {
    let lines: Vec<&str> = source.lines().collect();
    let end = lines
        .windows(2)
        .position(|w| {
            w[0].trim() == "#[cfg(test)]"
                && w[1].trim_start().starts_with("mod tests")
                && w[1].trim_end().ends_with('{')
        })
        .unwrap_or(lines.len());
    lines[..end].to_vec()
}

/// Phần mã không test của vòng lặp cửa sổ (`platform`), ghép theo thứ tự cố định để test quét nguồn cắt được từng hàm.
#[cfg(test)]
pub(crate) fn window_loop_lines() -> Vec<&'static str> {
    [
        include_str!("../platform/dispatch.rs"),
        include_str!("../platform/runner.rs"),
        include_str!("../platform/host.rs"),
        include_str!("../platform/mod.rs"),
        include_str!("../platform/events.rs"),
    ]
    .into_iter()
    .flat_map(non_test_lines)
    .collect()
}
