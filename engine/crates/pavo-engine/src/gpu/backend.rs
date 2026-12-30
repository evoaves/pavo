//! Backend đồ hoạ mà engine xin của wgpu. Biến môi trường `WGPU_BACKEND` chọn backend; các biến `WGPU_*` khác không được
//! đọc.

use super::see_through::Attempt;
use crate::error::Error;

/// Instance wgpu cho mã sản phẩm: các backend của `WGPU_BACKEND`, hoặc mặc định của wgpu khi biến không đặt.
pub(crate) fn wgpu_instance() -> Result<wgpu::Instance, Error> {
    window_instance(Attempt::Opaque)
}

/// Như [`wgpu_instance`], cho lần thử `attempt` mở bộ vẽ của cửa sổ.
pub(super) fn window_instance(attempt: Attempt) -> Result<wgpu::Instance, Error> {
    let mut descriptor = descriptor(wgpu::Backends::from_env())?;
    descriptor.backend_options = backend_options(attempt);
    Ok(wgpu::Instance::new(descriptor))
}

/// Gợi ý cấp phát của mọi device mà engine tạo. Mặc định của wgpu (`Performance`) giữ sẵn khối 128 tới 256 MiB; `MemoryUsage`
/// giữ khối 8 tới 64 MiB. Số đo: `memory_report_tests.rs`.
pub(crate) fn memory_hints() -> wgpu::MemoryHints {
    #[cfg(test)]
    if let Some(hints) = TEST_HINTS.with(|h| h.borrow().clone()) {
        return hints;
    }
    wgpu::MemoryHints::Performance
}

#[cfg(test)]
thread_local! {
    /// Gợi ý thay thế cho device tạo trên luồng này, để phép đo so nhiều gợi ý trong cùng một tệp chạy.
    pub(super) static TEST_HINTS: std::cell::RefCell<Option<wgpu::MemoryHints>> =
        const { std::cell::RefCell::new(None) };
}

/// Cách đưa hình lên cửa sổ (ADR 0025 QĐ-3). DX12 mặc định chỉ có `Opaque`, nên bề mặt trong suốt nào cũng đi qua visual ở đó.
fn backend_options(attempt: Attempt) -> wgpu::BackendOptions {
    let mut options = wgpu::BackendOptions::default();
    if attempt.see_through() {
        options.dx12.presentation_system = wgpu::Dx12SwapchainKind::DxgiFromVisual;
    }
    if attempt == Attempt::SeeThroughVisual {
        options.vulkan.swapchain_kind = wgpu::VulkanSwapchainKind::DxgiFromVisual;
    }
    options
}

/// Cấu hình instance khi `WGPU_BACKEND` cho tập `chosen` (`None`: biến không đặt). Tập rỗng (chuỗi rỗng hoặc không tên nào
/// đúng) là lỗi, không lùi về mặc định: người đặt biến cần biết nó không có tác dụng.
fn descriptor(chosen: Option<wgpu::Backends>) -> Result<wgpu::InstanceDescriptor, Error> {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    if let Some(backends) = chosen {
        if backends.is_empty() {
            return Err(Error::NoAdapter(
                "WGPU_BACKEND names no known backend (use vulkan, dx12, metal or gl)".into(),
            ));
        }
        descriptor.backends = backends;
    }
    Ok(descriptor)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::offscreen::{OffscreenConfig, OffscreenRenderer};
    use wgpu::Backends;

    #[test]
    fn no_choice_keeps_the_default_descriptor() {
        let got = descriptor(None).expect("mặc định");
        let default = wgpu::InstanceDescriptor::new_without_display_handle();
        assert_eq!(format!("{got:?}"), format!("{default:?}"));
    }

    /// Cửa sổ thường giữ cấu hình mặc định của wgpu; bề mặt trong suốt chỉ đổi cách đưa hình lên cửa sổ.
    #[test]
    fn only_see_through_windows_change_the_swapchain() {
        use wgpu::{Dx12SwapchainKind as Dx12, VulkanSwapchainKind as Vulkan};
        for (attempt, dx12, vulkan) in [
            (Attempt::Opaque, Dx12::default(), Vulkan::default()),
            (Attempt::SeeThrough, Dx12::DxgiFromVisual, Vulkan::Native),
            (
                Attempt::SeeThroughVisual,
                Dx12::DxgiFromVisual,
                Vulkan::DxgiFromVisual,
            ),
        ] {
            let mut want = wgpu::InstanceDescriptor::new_without_display_handle().backend_options;
            want.dx12.presentation_system = dx12;
            want.vulkan.swapchain_kind = vulkan;
            let got = backend_options(attempt);
            assert_eq!(format!("{got:?}"), format!("{want:?}"), "{attempt:?}");
        }
    }

    /// Chỉ trường `backends` đổi: tuỳ chọn khác của wgpu giữ mặc định.
    #[test]
    fn a_choice_changes_only_the_backends() {
        for name in ["vulkan", "DX12", "gl, metal", "dx12,không-có"] {
            let chosen = Backends::from_comma_list(name);
            let got = descriptor(Some(chosen)).expect(name);
            let want = wgpu::InstanceDescriptor {
                backends: chosen,
                ..wgpu::InstanceDescriptor::new_without_display_handle()
            };
            assert_eq!(format!("{got:?}"), format!("{want:?}"), "{name}");
        }
    }

    #[test]
    fn a_choice_without_a_known_backend_is_an_error() {
        for name in ["", "không-có", ",", "dx13"] {
            let got = descriptor(Some(Backends::from_comma_list(name)));
            assert!(
                matches!(&got, Err(Error::NoAdapter(m)) if m.contains("WGPU_BACKEND")),
                "{name:?}: {got:?}"
            );
        }
    }

    /// Nửa con của `the_environment_variable_reaches_the_renderer`.
    #[test]
    #[ignore = "chỉ chạy trong tiến trình con có WGPU_BACKEND"]
    fn child_creates_a_renderer() {
        let result = OffscreenRenderer::new(OffscreenConfig::new().with_prefer_software(true));
        println!("RESULT {:?}", result.err());
    }

    /// Biến môi trường thật, đọc ở tiến trình con (đặt biến trong tiến trình này cần `unsafe`). Hai giá trị đều không mở
    /// driver nào, nên tiến trình con không dùng GPU song song với test khác: `noop` hợp lệ nhưng không có adapter.
    #[test]
    fn the_environment_variable_reaches_the_renderer() {
        for (value, want) in [
            ("không-có", "WGPU_BACKEND"),
            ("noop", "vulkan not requested"),
        ] {
            let exe = std::env::current_exe().expect("current_exe");
            let out = std::process::Command::new(&exe)
                .args([
                    "--exact",
                    "gpu::backend::tests::child_creates_a_renderer",
                    "--ignored",
                    "--nocapture",
                ])
                .env("WGPU_BACKEND", value)
                .output()
                .expect("chạy tiến trình con");
            let text = String::from_utf8_lossy(&out.stdout);
            assert!(
                out.status.success()
                    && text.contains("RESULT Some(NoAdapter(")
                    && text.contains(want),
                "WGPU_BACKEND={value}: {text}\n{}",
                String::from_utf8_lossy(&out.stderr)
            );
        }
    }
}
