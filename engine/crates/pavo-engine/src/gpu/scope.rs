//! Error scope đồng bộ quanh MỘT khung: gom lỗi hết bộ nhớ và lỗi validation của mọi lệnh GPU chạy trong
//! closure (cấu hình lại bề mặt, lấy texture, cấp phát, vẽ), để báo đúng khung thay vì chỉ in ra stderr.
//!
//! Tạo và cập nhật texture, tạo và ghi nhóm tứ giác, tạo lưới dùng [`with_op_scopes`]: mỗi thao tác một cặp scope, trên web thì kết quả tới sau.
//! Khung của cửa sổ cũng vậy (`surface::window_frame_scopes`), và `frame_check` xếp kết quả theo thứ tự gửi.

use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

use super::web;

/// Lỗi GPU bắt được trong một closure.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct ScopeErrors {
    /// GPU hết bộ nhớ.
    pub(crate) out_of_memory: bool,
    /// Lỗi validation (thông điệp của wgpu).
    pub(crate) validation: Option<String>,
}

impl ScopeErrors {
    /// Lỗi của bước này rồi của bước `later`: hết bộ nhớ ở bước nào cũng tính, lỗi validation giữ cái đầu tiên.
    pub(crate) fn then(self, later: Self) -> Self {
        Self {
            out_of_memory: self.out_of_memory || later.out_of_memory,
            validation: self.validation.or(later.validation),
        }
    }
}

/// Chạy `f` giữa hai error scope (validation, hết bộ nhớ) rồi gom lỗi. Mọi thứ `f` gọi trên `device` đều
/// được bao. Khung của cửa sổ không đưa `present` vào `f`: nó có scope riêng (`surface::present_checked`).
///
/// Trên web không chặn luồng để chờ kết quả được: `f` chạy không có scope và `ScopeErrors` luôn sạch. Lỗi của `f` tới sau
/// qua callback lỗi của device (`GpuHealth`) và được tính vào khung kế tiếp (`surface::late_errors`). Phần vẽ của khung không
/// đi đường đó: nó dùng [`with_op_scopes`], và `frame_check` trả lỗi về đúng khung (ADR 0018 QĐ-9).
pub(crate) fn with_frame_scopes<T>(
    device: &wgpu::Device,
    f: impl FnOnce() -> T,
) -> (T, ScopeErrors) {
    if cfg!(target_arch = "wasm32") {
        return (f(), ScopeErrors::default());
    }
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let value = f();
    let out_of_memory = pollster::block_on(memory.pop()).is_some();
    let validation = pollster::block_on(validation.pop()).map(|e| e.to_string());
    (
        value,
        ScopeErrors {
            out_of_memory,
            validation,
        },
    )
}

/// Như `with_frame_scopes` nhưng chờ kết quả bằng `await`, nên dùng được trên web. Hai `pop` được gọi liền nhau, trước lần
/// chờ đầu tiên: việc khác của device chạy trong lúc chờ không lọt vào scope (ADR 0018 QĐ-9 mục 1).
pub(crate) async fn frame_scopes_async<T>(
    device: &wgpu::Device,
    f: impl FnOnce() -> T,
) -> (T, ScopeErrors) {
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let value = f();
    (value, pop_later(memory, validation).await)
}

/// Lỗi của hai scope, có sau. `Send` ở mọi nơi trừ web.
trait Answer: Future<Output = ScopeErrors> + wgpu::WasmNotSend {}

impl<T: Future<Output = ScopeErrors> + wgpu::WasmNotSend> Answer for T {}

/// Đóng cả hai scope ngay (wgpu 31: `pop` có hiệu lực lúc gọi); chỉ phần đọc kết quả là chờ.
fn pop_later(
    memory: wgpu::ErrorScopeGuard,
    validation: wgpu::ErrorScopeGuard,
) -> Pin<Box<dyn Answer>> {
    let memory = memory.pop();
    let validation = validation.pop();
    #[cfg(all(test, not(target_arch = "wasm32")))]
    let answered = web::answered();
    Box::pin(async move {
        #[cfg(all(test, not(target_arch = "wasm32")))]
        answered.await;
        ScopeErrors {
            out_of_memory: memory.await.is_some(),
            validation: validation.await.map(|e| e.to_string()),
        }
    })
}

/// Lỗi của một thao tác tài nguyên hay một khung.
pub(super) enum OpErrors {
    /// Đã biết (native: ngay trong lời gọi).
    Known(ScopeErrors),
    /// Trình duyệt chưa trả lời.
    Waiting(WaitingErrors),
}

/// Xem [`OpErrors::Waiting`]. `Mutex` chỉ để bộ vẽ vẫn `Sync`: luôn mở bằng `get_mut`, không khoá.
pub(super) struct WaitingErrors(Mutex<Pin<Box<dyn Answer>>>);

impl OpErrors {
    /// Câu trả lời do test điều khiển.
    #[cfg(test)]
    pub(super) fn later(
        answer: impl Future<Output = ScopeErrors> + wgpu::WasmNotSend + 'static,
    ) -> Self {
        Self::Waiting(WaitingErrors(Mutex::new(Box::pin(answer))))
    }

    /// Hỏi kết quả mà không chờ. Chưa có thì trả lại chính nó, và `waker` được gọi khi có.
    pub(super) fn ask(self, waker: &Waker) -> Result<ScopeErrors, Self> {
        let mut waiting = match self {
            Self::Known(errors) => return Ok(errors),
            Self::Waiting(waiting) => waiting,
        };
        let answer = waiting.0.get_mut().unwrap_or_else(|e| e.into_inner());
        match answer.as_mut().poll(&mut Context::from_waker(waker)) {
            Poll::Ready(errors) => Ok(errors),
            Poll::Pending => Err(Self::Waiting(waiting)),
        }
    }
}

/// Chạy một thao tác tài nguyên trong cặp scope của riêng nó (ADR 0018 QĐ-9 mục 7). Native biết kết quả ngay như
/// [`with_frame_scopes`]; web thì không, và `waker` được gọi khi trình duyệt trả lời.
pub(super) fn with_op_scopes<T>(
    device: &wgpu::Device,
    waker: &Waker,
    f: impl FnOnce() -> T,
) -> (T, OpErrors) {
    if web::can_wait() {
        let (value, errors) = with_frame_scopes(device, f);
        return (value, OpErrors::Known(errors));
    }
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let memory = device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
    let value = f();
    let answer = pop_later(memory, validation);
    let errors = OpErrors::Waiting(WaitingErrors(Mutex::new(answer)));
    // Hỏi ngay một lần để `waker` được ghi nhận: không lượt nào khác chắc chắn hỏi trước khi vòng lặp ngủ.
    let errors = errors.ask(waker).map_or_else(|e| e, OpErrors::Known);
    (value, errors)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn software_device() -> Option<wgpu::Device> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let Ok(adapter) =
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..Default::default()
            }))
        else {
            assert!(
                std::env::var_os("PAVO_REQUIRE_GPU").is_none(),
                "PAVO_REQUIRE_GPU set but no software adapter"
            );
            return None;
        };
        let (device, _queue) =
            pollster::block_on(adapter.request_device(&Default::default())).expect("device");
        Some(device)
    }

    fn invalid_texture(device: &wgpu::Device) {
        // Kích thước 0 là lỗi validation của wgpu.
        let _ = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 0,
                height: 4,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
    }

    #[test]
    fn validation_error_inside_the_closure_is_captured() {
        let _gpu = crate::gpu::test_gpu();
        let Some(device) = software_device() else {
            return;
        };
        let ((), errors) = with_frame_scopes(&device, || invalid_texture(&device));
        assert!(errors.validation.is_some(), "{errors:?}");
        assert!(!errors.out_of_memory);
    }

    #[test]
    fn clean_closure_reports_no_errors_and_returns_its_value() {
        let _gpu = crate::gpu::test_gpu();
        let Some(device) = software_device() else {
            return;
        };
        let (value, errors) = with_frame_scopes(&device, || 7);
        assert_eq!(value, 7);
        assert_eq!(errors, ScopeErrors::default());
    }
}
