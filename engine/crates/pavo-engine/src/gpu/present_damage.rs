//! Vùng đổi báo cho trình ghép khi trình khung cửa sổ (`Queue::present_with_damage`, ADR 0017 1.6 và QĐ-9).
//!
//! Chỉ là gợi ý: texture của bề mặt luôn chứa cả khung. wgpu 31.0.1 dùng nó ở Vulkan có `VK_KHR_incremental_present` và ở EGL
//! có `swap_buffers_with_damage`; DX12, Metal, WGL và web bỏ qua. Danh sách rỗng nghĩa là cả bề mặt đổi.
//!
//! Vùng báo là các vùng mà đường P vừa vẽ lại, tức phần khác với khung VẼ liền trước. Nó chỉ đúng với trình ghép khi khung vẽ đó
//! cũng là khung HIỆN liền trước trên cùng swapchain; [`PresentDamage`] theo dõi điều đó. Không chắc thì báo cả bề mặt.

use crate::damage::PixelBox;

/// Khung vẽ gần nhất có đang hiện trên swapchain hiện tại không.
#[derive(Debug, Default)]
pub(super) struct PresentDamage {
    shown: bool,
    /// Số khung đã trình kèm vùng đổi.
    #[cfg(test)]
    pub(super) hinted: u64,
}

impl PresentDamage {
    /// Swapchain được cấu hình lại hay thay mới, hoặc lần thử không lấy được texture của bề mặt.
    pub(super) fn forget(&mut self) {
        self.shown = false;
    }

    /// Vùng báo cho khung sắp trình, đã vẽ lại `redrawn` (`Gpu::redrawn`; rỗng: vẽ đủ khung, hoặc không vẽ gì).
    pub(super) fn regions(&mut self, redrawn: &[PixelBox]) -> Vec<wgpu::Rect<u32>> {
        #[cfg(test)]
        let trusted = self.shown || mutated(Mutation::TrustEverySwapchain);
        #[cfg(not(test))]
        let trusted = self.shown;
        if !trusted {
            return Vec::new();
        }
        #[cfg(test)]
        let redrawn = if mutated(Mutation::OmitLastRegion) && redrawn.len() > 1 {
            &redrawn[..redrawn.len() - 1]
        } else {
            redrawn
        };
        // Một vùng không đổi được sang toạ độ của wgpu thì bỏ cả danh sách: báo thiếu là sai, báo cả bề mặt thì không.
        let regions: Vec<_> = redrawn
            .iter()
            .map_while(|r| {
                Some(wgpu::Rect {
                    x: u32::try_from(r.x0).ok()?,
                    y: u32::try_from(r.y0).ok()?,
                    w: u32::try_from(r.x1 - r.x0).ok()?,
                    h: u32::try_from(r.y1 - r.y0).ok()?,
                })
            })
            .collect();
        if regions.len() != redrawn.len() {
            return Vec::new();
        }
        #[cfg(test)]
        {
            self.hinted += u64::from(!regions.is_empty());
        }
        regions
    }

    /// Khung vừa vẽ đã trình; `ok`: khung và lời gọi trình không có lỗi GPU.
    pub(super) fn presented(&mut self, ok: bool) {
        self.shown = ok;
    }
}

/// Đột biến của phần báo vùng đổi (chỉ test, theo luồng): `window_scene_tests` hoặc test ở đây phải bắt được.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mutation {
    None,
    /// Báo thiếu vùng cuối.
    OmitLastRegion,
    /// Báo vùng đổi cả khi khung vẽ trước không hiện trên swapchain này.
    TrustEverySwapchain,
}

#[cfg(test)]
thread_local! {
    pub(super) static MUTATION: std::cell::Cell<Mutation> =
        const { std::cell::Cell::new(Mutation::None) };
}

#[cfg(test)]
fn mutated(m: Mutation) -> bool {
    MUTATION.with(|c| c.get() == m)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGION: PixelBox = PixelBox {
        x0: 3,
        y0: 4,
        x1: 10,
        y1: 6,
    };

    /// Chỉ báo vùng khi khung vẽ liền trước đã hiện trên cùng swapchain.
    #[test]
    fn regions_are_reported_only_after_a_shown_frame() {
        let mut damage = PresentDamage::default();
        assert!(damage.regions(&[REGION]).is_empty(), "khung đầu");
        damage.presented(true);
        let one = wgpu::Rect {
            x: 3,
            y: 4,
            w: 7,
            h: 2,
        };
        assert_eq!(damage.regions(&[REGION]), [one]);
        assert!(damage.regions(&[]).is_empty(), "vẽ đủ khung");
        damage.presented(false);
        assert!(damage.regions(&[REGION]).is_empty(), "khung trước lỗi");
        damage.presented(true);
        damage.forget();
        assert!(damage.regions(&[REGION]).is_empty(), "swapchain mới");
        assert_eq!(damage.hinted, 1);
    }

    #[test]
    fn a_region_outside_the_surface_reports_the_whole_surface() {
        let mut damage = PresentDamage::default();
        damage.presented(true);
        let outside = PixelBox { x0: -1, ..REGION };
        assert!(damage.regions(&[REGION, outside]).is_empty());
    }
}
