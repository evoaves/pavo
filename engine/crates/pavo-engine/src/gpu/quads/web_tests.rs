//! Nhóm tứ giác theo luật của web: lỗi GPU của lần tạo hay ghi tới sau, và nêu đúng nhóm. Trình duyệt là giả lập
//! ([`Emulated`]); chưa chạy trong trình duyệt thật.

use super::*;
use crate::gpu::format_tests::software_device_with;
use crate::gpu::web::Emulated;
use crate::runtime::resources::TextureTurns;

const REFUSED: Result<QuadGroupStatus, Error> =
    Ok(QuadGroupStatus::Failed(QuadGroupFailure::Validation));
/// `max_buffer_size` của device trong các test này.
const LIMIT: u64 = 1 << 20;

/// Bộ vẽ mà kho nhóm tin nhầm giới hạn buffer, nên nhóm quá lớn bị chính device từ chối.
fn trusting_gpu() -> Option<Gpu> {
    let limits = wgpu::Limits {
        max_buffer_size: LIMIT,
        ..Default::default()
    };
    let (device, queue) = software_device_with(limits)?;
    let mut gpu = Gpu::new(device, queue, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    gpu.quads.max_buffer = u64::MAX;
    Some(gpu)
}

fn quads(count: usize) -> Vec<Quad> {
    vec![Quad::new([0.0, 0.0], [1.0, 1.0], Color::BLACK); count]
}

fn oversized() -> Vec<Quad> {
    quads((LIMIT / GEOMETRY_BYTES) as usize + 1)
}

#[test]
fn a_group_refused_on_the_web_is_named_when_the_browser_answers() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = trusting_gpu() else {
        return;
    };
    let web = Emulated::start();
    let bad = gpu.create_quads(&oversized()).unwrap();
    let good = gpu.create_quads(&quads(4)).unwrap();
    for _ in 0..2 {
        for group in [bad, good] {
            assert_eq!(gpu.quad_group_status(group), Ok(QuadGroupStatus::Pending));
            assert!(gpu.quads.drawable(group).is_some());
        }
        gpu.open_turn();
    }
    web.answer();
    gpu.open_turn();
    assert_eq!(gpu.quad_group_status(bad), REFUSED);
    assert_eq!(gpu.quad_group_status(good), Ok(QuadGroupStatus::Ready));
    assert!(gpu.quads.drawable(bad).is_none());
    assert!(gpu.quads.drawable(good).is_some());

    // Nhóm hỏng không ghi được nữa, và chỉ rời sổ khi bị huỷ.
    for result in [
        gpu.update_quads(bad, 0, &quads(1)),
        gpu.set_quad_colors(bad, 0, &[Color::WHITE]),
        gpu.set_quad_edges(bad, 0, &[QuadEdges::NONE]),
    ] {
        assert!(matches!(result, Err(Error::InvalidHandle(_))), "{result:?}");
    }
    assert_eq!(gpu.quads.pending_release(), 0);
    assert_eq!(gpu.destroy_quads(bad), Ok(()));
    assert_eq!(
        gpu.quads.pending_release(),
        group_bytes(oversized().len()),
        "byte của nhóm hỏng"
    );
    assert!(matches!(
        gpu.quad_group_status(bad),
        Err(Error::InvalidHandle(_))
    ));
}

/// Lần ghi hỏng làm hỏng nhóm của nó, và lần ghi tốt sau đó không xoá lỗi.
#[test]
fn a_write_refused_on_the_web_fails_its_group() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = trusting_gpu() else {
        return;
    };
    let web = Emulated::start();
    let [bad, good] = [(); 2].map(|()| gpu.create_quads(&quads(4)).unwrap());
    web.answer();
    gpu.open_turn();
    // Ghi vào buffer đã `destroy` là lỗi validation.
    gpu.quads.drawable(bad).unwrap().buffers().1.destroy();
    for group in [bad, good] {
        assert_eq!(gpu.quad_group_status(group), Ok(QuadGroupStatus::Ready));
        assert_eq!(gpu.set_quad_colors(group, 0, &[Color::WHITE]), Ok(()));
        assert_eq!(gpu.set_quad_edges(group, 0, &[QuadEdges::NONE]), Ok(()));
        assert_eq!(gpu.quad_group_status(group), Ok(QuadGroupStatus::Pending));
    }
    web.answer();
    gpu.open_turn();
    assert_eq!(gpu.quad_group_status(bad), REFUSED);
    assert_eq!(gpu.quad_group_status(good), Ok(QuadGroupStatus::Ready));
}

/// Buffer cạnh tạo muộn cũng là một lần tạo: bị từ chối thì nhóm hỏng.
#[test]
fn an_edge_buffer_refused_on_the_web_fails_its_group() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = trusting_gpu() else {
        return;
    };
    let web = Emulated::start();
    let group = gpu.create_quads(&quads(4)).unwrap();
    web.answer();
    gpu.open_turn();
    // Nhóm tin nhầm số hình của nó, nên buffer cạnh vượt giới hạn của device.
    let entry = gpu.quads.table.get_mut(group.raw()).unwrap();
    entry.group.count = (LIMIT / EDGE_BYTES) as u32 + 1;
    assert_eq!(gpu.set_quad_edges(group, 0, &[QuadEdges::NONE]), Ok(()));
    web.answer();
    gpu.open_turn();
    assert_eq!(gpu.quad_group_status(group), REFUSED);
}

/// Native biết kết quả ngay: lời gọi trả lỗi và không để lại nhóm nào.
#[test]
fn a_group_refused_on_native_is_an_error_of_the_call() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = trusting_gpu() else {
        return;
    };
    let refused = gpu.create_quads(&oversized());
    assert!(matches!(refused, Err(Error::Device(_))), "{refused:?}");
    assert_eq!(gpu.quads.bytes(), 0);
    let good = gpu.create_quads(&quads(4)).unwrap();
    assert_eq!(gpu.quad_group_status(good), Ok(QuadGroupStatus::Ready));
}
