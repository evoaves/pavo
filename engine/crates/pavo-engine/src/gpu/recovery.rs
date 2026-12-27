//! Phục hồi khi không lấy được khung từ bề mặt, và giới hạn vẽ lại (bề mặt, atlas glyph).

/// Cần xử lý gì với kết quả lấy texture của bề mặt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FrameStatus {
    /// Có khung để vẽ.
    Ready,
    /// Bề mặt mất: tạo lại từ cửa sổ, cấu hình rồi vẽ lại (wgpu đòi vậy, cấu hình lại bề mặt cũ không đủ).
    Recreate,
    /// Bề mặt lỗi thời: cấu hình lại rồi vẽ lại.
    Reconfigure,
    /// Hết thời gian chờ khung: thử lại.
    Retry,
    /// Bị che hoặc lỗi validation: bỏ khung này, không thử lại (tránh vòng lặp quay; cửa sổ hiện lại
    /// sẽ phát sự kiện vẽ).
    Drop,
}

fn frame_status(result: &wgpu::CurrentSurfaceTexture) -> FrameStatus {
    match result {
        wgpu::CurrentSurfaceTexture::Success(_) | wgpu::CurrentSurfaceTexture::Suboptimal(_) => {
            FrameStatus::Ready
        }
        wgpu::CurrentSurfaceTexture::Lost => FrameStatus::Recreate,
        wgpu::CurrentSurfaceTexture::Outdated => FrameStatus::Reconfigure,
        wgpu::CurrentSurfaceTexture::Timeout => FrameStatus::Retry,
        _ => FrameStatus::Drop,
    }
}

/// Số lần vẽ lại liên tiếp tối đa sau khi mất khung (tránh vòng lặp vô tận khi bề mặt hỏng hẳn).
pub(crate) const MAX_FRAME_RETRIES: u32 = 3;

/// Việc phải làm sau khi lấy texture của bề mặt thất bại.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Recovery {
    /// Tạo lại bề mặt từ cửa sổ trước khi cấu hình.
    pub(crate) recreate: bool,
    /// Cấu hình lại bề mặt.
    pub(crate) reconfigure: bool,
    /// Vẽ lại khung này (nếu không, chế độ theo sự kiện sẽ để màn hình trống tới sự kiện sau).
    pub(crate) redraw: bool,
}

/// Phản ứng với kết quả `get_current_texture` không có khung; `failures_before` là số lần thất bại
/// liên tiếp cùng loại trước lần này (`FrameFailures::before`).
pub(crate) fn recovery_after(
    result: &wgpu::CurrentSurfaceTexture,
    failures_before: u32,
) -> Recovery {
    let may_retry = failures_before < MAX_FRAME_RETRIES;
    match frame_status(result) {
        FrameStatus::Recreate => Recovery {
            recreate: true,
            reconfigure: true,
            redraw: may_retry,
        },
        FrameStatus::Reconfigure => Recovery {
            recreate: false,
            reconfigure: true,
            redraw: may_retry,
        },
        FrameStatus::Retry => Recovery {
            recreate: false,
            reconfigure: false,
            redraw: may_retry,
        },
        FrameStatus::Ready | FrameStatus::Drop => Recovery {
            recreate: false,
            reconfigure: false,
            redraw: false,
        },
    }
}

/// Các lần liên tiếp không lấy được khung, từ khung lấy được gần nhất. `Lost` đếm riêng: hết lượt của nó thì cả bộ vẽ bị thay và
/// ứng dụng mất texture (`rebuild_reason`), nên lần bị che hay hết giờ không được dùng hộ lượt đó.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct FrameFailures {
    lost: u32,
    other: u32,
}

impl FrameFailures {
    /// Số lần thất bại trước lần `result` này, để so với `MAX_FRAME_RETRIES`.
    pub(super) fn before(self, result: &wgpu::CurrentSurfaceTexture) -> u32 {
        match frame_status(result) {
            FrameStatus::Recreate => self.lost,
            _ => self.other,
        }
    }

    /// Ghi thêm lần thất bại `result`.
    pub(super) fn note(&mut self, result: &wgpu::CurrentSurfaceTexture) {
        match frame_status(result) {
            FrameStatus::Recreate => self.lost += 1,
            _ => self.other += 1,
        }
    }

    /// Một loại đã hết lượt thử: vòng liên tục thôi tự vẽ.
    pub(super) fn exhausted(self) -> bool {
        self.lost.max(self.other) >= MAX_FRAME_RETRIES
    }
}

/// Bề mặt báo `Suboptimal`: khung vẫn được present, rồi khung sau cấu hình lại bề mặt để driver chọn lại (vd. màn hình xoay
/// 180° mà cỡ không đổi). Chỉ một lần cho mỗi cỡ: có driver báo như vậy ở mọi khung.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct SuboptimalSurface {
    /// Cỡ đã được cấu hình lại vì lý do này.
    retried: Option<(u32, u32)>,
}

impl SuboptimalSurface {
    /// Giá trị `configured` sau khi present một khung; `None`: khung sau phải cấu hình lại.
    pub(super) fn after_present(
        &mut self,
        configured: Option<(u32, u32)>,
        suboptimal: bool,
    ) -> Option<(u32, u32)> {
        if !suboptimal || configured.is_none() || configured == self.retried {
            return configured;
        }
        self.retried = configured;
        None
    }
}

/// Vẽ lại khi atlas đầy chỉ một lần; lần thứ hai liên tiếp vẫn đầy thì dừng (tránh vòng lặp vô tận).
///
/// Ngoại lệ `more_room`: khung sau chắc chắn có thêm chỗ, vì khung này còn giữ chữ của cảnh cũ
/// (`TextRenderer::kept_text_overflowed`; khung vẽ lại bắt đầu với hai atlas rỗng nên không đặt hai khung liền) hoặc chưa chia
/// chỗ cho ảnh glyph của chữ phóng (`TextRenderer::shrinks_next`; mỗi atlas một lần trong chuỗi khung đầy).
pub(super) fn should_retry(previous_overflowed: bool, overflowed: bool, more_room: bool) -> bool {
    overflowed && (!previous_overflowed || more_room)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_retries_once_then_stops() {
        assert!(should_retry(false, true, false));
        assert!(!should_retry(true, true, false));
        assert!(!should_retry(true, false, false));
        assert!(!should_retry(false, false, false));
        assert!(should_retry(true, true, true), "khung sau có thêm chỗ");
    }

    /// Bề mặt `Suboptimal` được cấu hình lại ở khung sau, một lần cho mỗi cỡ dù driver báo ở mọi khung.
    #[test]
    fn a_suboptimal_surface_is_reconfigured_once_per_size() {
        let (small, large) = (Some((800, 600)), Some((1024, 768)));
        let mut surface = SuboptimalSurface::default();
        assert_eq!(surface.after_present(small, false), small);
        assert_eq!(surface.after_present(small, true), None);
        for _ in 0..3 {
            assert_eq!(surface.after_present(small, true), small, "vòng lặp");
        }
        assert_eq!(surface.after_present(large, true), None, "cỡ mới");
        assert_eq!(surface.after_present(large, true), large);
        // Khung lỗi đã xoá `configured`: chưa tính là đã thử cỡ nào.
        let mut surface = SuboptimalSurface::default();
        assert_eq!(surface.after_present(None, true), None);
        assert_eq!(surface.after_present(small, true), None);
    }

    #[test]
    fn lost_recreates_and_outdated_reconfigures() {
        assert_eq!(
            frame_status(&wgpu::CurrentSurfaceTexture::Lost),
            FrameStatus::Recreate
        );
        assert_eq!(
            frame_status(&wgpu::CurrentSurfaceTexture::Outdated),
            FrameStatus::Reconfigure
        );
    }

    /// W-9: wgpu đòi tạo lại bề mặt khi `Lost`; `Outdated` chỉ cần cấu hình lại. Hết lượt thử vẫn tạo lại, để khung do một sự
    /// kiện sau gây ra có bề mặt mới.
    #[test]
    fn only_a_lost_surface_is_recreated() {
        use wgpu::CurrentSurfaceTexture as T;
        for failures in [0, MAX_FRAME_RETRIES] {
            assert!(recovery_after(&T::Lost, failures).recreate);
            assert!(recovery_after(&T::Lost, failures).reconfigure);
            for other in [T::Outdated, T::Timeout, T::Occluded, T::Validation] {
                assert!(!recovery_after(&other, failures).recreate, "{other:?}");
            }
        }
    }

    #[test]
    fn lost_and_outdated_request_a_redraw_after_reconfigure() {
        use wgpu::CurrentSurfaceTexture as T;
        for result in [T::Lost, T::Outdated] {
            let recovery = recovery_after(&result, 0);
            assert!(recovery.reconfigure, "{result:?} must reconfigure");
            assert!(
                recovery.redraw,
                "{result:?} must redraw the frame that was dropped"
            );
        }
    }

    #[test]
    fn timeout_retries_but_occluded_and_validation_do_not_spin() {
        use wgpu::CurrentSurfaceTexture as T;
        assert!(recovery_after(&T::Timeout, 0).redraw);
        assert!(!recovery_after(&T::Occluded, 0).redraw);
        assert!(!recovery_after(&T::Validation, 0).redraw);
        assert!(!recovery_after(&T::Occluded, 0).reconfigure);
    }

    #[test]
    fn recovery_gives_up_after_consecutive_failures() {
        use wgpu::CurrentSurfaceTexture as T;
        assert!(recovery_after(&T::Lost, MAX_FRAME_RETRIES - 1).redraw);
        assert!(!recovery_after(&T::Lost, MAX_FRAME_RETRIES).redraw);
        // Vẫn cấu hình lại để lần sau (do sự kiện khác) có thể thành công.
        assert!(recovery_after(&T::Lost, MAX_FRAME_RETRIES).reconfigure);
    }

    /// Hết lượt vì `Lost` thì cả bộ vẽ bị thay và texture của ứng dụng mất: lần bị che hay hết giờ trước đó không được tính vào.
    #[test]
    fn a_lost_surface_has_its_own_retries() {
        use wgpu::CurrentSurfaceTexture as T;
        for other in [T::Occluded, T::Timeout, T::Outdated, T::Validation] {
            let mut failures = FrameFailures::default();
            for _ in 0..MAX_FRAME_RETRIES {
                failures.note(&other);
            }
            assert!(failures.exhausted(), "{other:?}");
            assert_eq!(failures.before(&T::Lost), 0, "{other:?}");
            assert_eq!(failures.before(&T::Timeout), MAX_FRAME_RETRIES);
        }
    }

    /// Bề mặt lúc `Lost` lúc hết giờ vẫn dừng: mỗi loại có trần riêng, loại kia không đặt lại nó.
    #[test]
    fn alternating_failures_still_stop() {
        use wgpu::CurrentSurfaceTexture as T;
        let mut failures = FrameFailures::default();
        let mut redraws = 0;
        for _ in 0..50 {
            for result in [T::Lost, T::Timeout] {
                let redraw = recovery_after(&result, failures.before(&result)).redraw;
                redraws += u32::from(redraw);
                failures.note(&result);
            }
        }
        assert_eq!(redraws, 2 * MAX_FRAME_RETRIES);
        assert!(failures.exhausted());
    }

    #[test]
    fn occluded_is_dropped_and_timeout_is_retried() {
        assert_eq!(
            frame_status(&wgpu::CurrentSurfaceTexture::Occluded),
            FrameStatus::Drop
        );
        assert_eq!(
            frame_status(&wgpu::CurrentSurfaceTexture::Timeout),
            FrameStatus::Retry
        );
    }
}
