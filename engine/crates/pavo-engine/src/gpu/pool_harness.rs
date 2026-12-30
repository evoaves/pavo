//! Bộ vẽ của cửa sổ trên adapter phần mềm, không bề mặt, cho test hẹn bảo trì của vòng lặp (`platform/maintenance`): vẽ khung
//! có viewport, thả texture của nó, và đọc hay điều khiển tiến độ GPU của pool. Device, callback và `poll` đều thật.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use super::context::Gpu;
use super::format_tests::software_device;
use super::unpremultiply::{FORMAT, surface_stand_in};
use crate::display_list::layer::LayerPrimitive;
use crate::display_list::{DisplayList, RectPrimitive, ViewportPrimitive};
use crate::geometry::{Color, Point, Rect, Size};
use crate::memory::MemoryLedger;
use crate::resource::{GpuHealth, ResourceBudget};
use crate::time::Instant;

const SIZE: (u32, u32) = (64, 48);
/// Byte của texture viewport 20×20, 4 byte mỗi pixel.
pub(crate) const VIEWPORT_BYTES: u64 = 20 * 20 * 4;

/// Báo hoàn tất của GPU cho các submit của một thế hệ device.
pub(crate) struct Reports(Arc<AtomicU64>);

impl Reports {
    /// Callback (lặp hay muộn) báo xong mọi submit.
    pub(crate) fn repeat(&self) {
        self.0.fetch_max(u64::MAX, Ordering::Release);
    }
}

pub(crate) struct PoolWindow {
    pub(crate) gpu: Gpu,
    pub(crate) health: Arc<GpuHealth>,
}

impl PoolWindow {
    /// `None` (in `SKIPPED`): máy không có adapter phần mềm.
    pub(crate) fn open() -> Option<Self> {
        let (device, queue) = software_device()?;
        let health = Arc::new(GpuHealth::default());
        let lost = Arc::clone(&health);
        device.set_device_lost_callback(move |reason, message| {
            lost.record_lost(&format!("{reason:?}: {message}"));
        });
        let mut gpu = Gpu::with_health(device, queue, FORMAT, Arc::clone(&health)).expect("bộ vẽ");
        gpu.attach_memory(&MemoryLedger::new()).expect("sổ");
        Some(Self { gpu, health })
    }

    /// Một khung có submit lúc `now`, theo thứ tự của `Renderer::render`; `viewport`: có một viewport 20×20.
    pub(crate) fn frame(&mut self, viewport: bool, now: Instant) {
        let mut list = DisplayList::new();
        if viewport {
            list.push_viewport(ViewportPrimitive::new(
                Rect::new(Point::default(), Size::new(20.0, 20.0)),
                Color::WHITE,
                DisplayList::new(),
            ));
        }
        self.submit(&list, now);
    }

    /// Danh sách một lớp cần target (hai hình chồng nhau).
    pub(crate) fn layer_list() -> DisplayList {
        let mut content = DisplayList::new();
        for x in [4.0, 12.0] {
            let shape = Rect::new(Point::new(x, 4.0), Size::new(16.0, 16.0));
            content.push_rect(RectPrimitive::new(shape, Color::WHITE));
        }
        let layer = LayerPrimitive::new(content).expect("độ sâu lớp");
        let mut list = DisplayList::new();
        list.push_layer(layer.with_opacity(0.5));
        list
    }

    /// Một khung có submit lúc `now` với [`Self::layer_list`].
    pub(crate) fn layer_frame(&mut self, now: Instant) {
        self.submit(&Self::layer_list(), now);
    }

    /// Một lần thử khung hỏng trước khi vẽ (bề mặt mất, khung bị từ chối): không gửi gì.
    pub(crate) fn fail_frame(&mut self, now: Instant) {
        self.gpu.open_layer_retry(&|| now);
        self.gpu.close_layer_retry(&|| now);
    }

    /// Số lớp thiếu chất lượng của khung gần nhất.
    pub(crate) fn short_layers(&self) -> usize {
        self.gpu.layer_retry.short()
    }

    /// `(thứ tự của lớp, số nấc bị từ chối)` của các lớp thiếu chất lượng ở khung gần nhất.
    pub(crate) fn rungs(&self) -> Vec<(u32, u32)> {
        self.gpu.layer_retry.rungs()
    }

    pub(crate) fn set_budget(&mut self, budget: ResourceBudget) {
        self.gpu.acct.budget = budget;
    }

    /// Trần GPU chỉ còn `spare` byte cho target và instance của một khung.
    pub(crate) fn set_spare(&mut self, spare: u64) {
        let held = self.gpu.held_outside_pool();
        self.set_budget(ResourceBudget::new(held + spare, u64::MAX));
    }

    /// Một khung vẽ `list` và gửi lúc `now`.
    pub(crate) fn submit(&mut self, list: &DisplayList, now: Instant) {
        self.submit_between(list, now, now);
    }

    /// Một khung bắt đầu lúc `opened` và gửi lúc `now`.
    pub(crate) fn submit_between(&mut self, list: &DisplayList, opened: Instant, now: Instant) {
        self.gpu.open_layer_retry(&|| opened);
        self.gpu.open_texture_attempt();
        let target = surface_stand_in(&self.gpu.core.device, SIZE);
        let view = target.create_view(&wgpu::TextureViewDescriptor::default());
        self.gpu.draw(&view, Color::BLACK, list, None, 1.0, SIZE);
        self.gpu.submit_frame(&|| now);
        self.gpu.close_layer_retry(&|| now);
    }

    /// Điểm kiểm ngoài khung lúc `now`: texture rảnh quá tuổi bị thả.
    pub(crate) fn fit(&mut self, now: Instant) {
        self.gpu.fit_memory(|| now);
    }

    /// GPU xong mọi việc, ngoài engine: callback chạy, chủ sổ chưa biết.
    pub(crate) fn finish_gpu(&self) {
        let waited = self.gpu.core.device.poll(wgpu::PollType::Wait {
            submission_index: None,
            timeout: None,
        });
        waited.expect("the GPU finishes");
    }

    /// Mất device thật; callback của nó có thể chạy ngay hoặc trong lần `poll` kế tiếp.
    pub(crate) fn destroy_device(&self) {
        self.gpu.core.device.destroy();
    }

    /// Byte của texture đã thả mà sổ pool còn chờ GPU.
    pub(crate) fn pending(&self) -> u64 {
        self.gpu.targets.book().ledger().pending_release()
    }

    pub(crate) fn withhold_reports(&mut self, withheld: bool) {
        self.gpu.targets.withhold_reports(withheld);
    }

    /// (số lần hẹn đã `poll`, số lần báo mất device cho sổ)
    pub(crate) fn counts(&self) -> (u64, u64) {
        self.gpu.targets.progress_counts()
    }

    pub(crate) fn reports(&self) -> Reports {
        Reports(self.gpu.targets.progress_cell())
    }
}
