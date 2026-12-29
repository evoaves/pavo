//! Tiêm lỗi GPU thật cho test (lỗi validation thật trong scope của thao tác, panic), theo luồng.
//! Ngoài test là hàm rỗng.

/// Chỗ tiêm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Point {
    /// Đầu bước cuối còn có thể lỗi của lần tạo hay cập nhật, ngay trước khi đọc sức khoẻ device.
    Prepare,
    /// Trong `make`, sau khi tạo đối tượng, trước khi ghi.
    Make,
    /// Trong `apply`, sau khi ghi.
    ApplyAfterWrite,
    /// Ngay sau `poll` của `poll_checked` (rút tiến độ hay chờ GPU), chỗ wgpu panic khi mất device.
    Poll,
}

/// Việc tiêm ở một chỗ.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Fault {
    /// Gây một lỗi validation thật (tạo texture rộng 0) trong scope của thao tác.
    Validation,
    /// Texture của lần tạo hỏng thật (0 mức mip): dùng nó trong lệnh vẽ là lỗi validation của cả khung.
    BrokenTexture,
    /// Panic (unwind không in thông điệp).
    Panic,
    /// Huỷ device rồi chờ callback mất device của nó: device mất **giữa** lời gọi.
    DeviceLost,
    /// Kết quả error scope của thao tác báo hết bộ nhớ: đi qua đúng đường
    /// phân loại và công bố của lỗi OOM thật, tất định trên mọi adapter.
    OutOfMemory,
}

#[cfg(test)]
std::thread_local! {
    static ARMED: std::cell::Cell<Option<(Point, Fault)>> = const { std::cell::Cell::new(None) };
}

/// Tiêm `fault` ở lần kế tiếp luồng này đi qua `point` (một lần).
#[cfg(test)]
pub(crate) fn arm(point: Point, fault: Fault) {
    ARMED.set(Some((point, fault)));
}

#[cfg(test)]
pub(super) fn hit(point: Point, device: &wgpu::Device) {
    let Some((armed, fault)) = ARMED.get() else {
        return;
    };
    if armed != point || matches!(fault, Fault::OutOfMemory | Fault::BrokenTexture) {
        return;
    }
    ARMED.set(None);
    match fault {
        Fault::Validation => {
            let _ = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("injected validation error"),
                size: wgpu::Extent3d {
                    width: 0,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: super::textures::TEXTURE_FORMAT,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
        }
        Fault::Panic => std::panic::resume_unwind(Box::new("injected GPU-side panic")),
        Fault::DeviceLost => {
            device.destroy();
            let _ = device.poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(super::progress::GPU_WAIT_LIMIT),
            });
        }
        Fault::OutOfMemory => unreachable!("left armed for `scope`"),
        Fault::BrokenTexture => unreachable!("taken by `mips`"),
    }
}

/// Số mức mip của texture tạo ở `point`: 0 (không hợp lệ) nếu đã tiêm `BrokenTexture` ở đó (một lần), ngược lại 1.
#[cfg(test)]
pub(super) fn mips(point: Point) -> u32 {
    if ARMED.get() == Some((point, Fault::BrokenTexture)) {
        ARMED.set(None);
        return 0;
    }
    1
}

/// Kết quả error scope của thao tác ở `point`: nếu đã tiêm `OutOfMemory` ở đó thì báo hết bộ nhớ
/// (một lần).
#[cfg(test)]
pub(super) fn scope(point: Point, errors: &mut super::scope::OpErrors) {
    if let super::scope::OpErrors::Known(errors) = errors
        && ARMED.get() == Some((point, Fault::OutOfMemory))
    {
        ARMED.set(None);
        errors.out_of_memory = true;
    }
}

#[cfg(not(test))]
#[inline]
pub(super) fn mips(_: Point) -> u32 {
    1
}

#[cfg(not(test))]
#[inline]
pub(super) fn hit(_: Point, _: &wgpu::Device) {}

#[cfg(not(test))]
#[inline]
pub(super) fn scope(_: Point, _: &mut super::scope::OpErrors) {}
