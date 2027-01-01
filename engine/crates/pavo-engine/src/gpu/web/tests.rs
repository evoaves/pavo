//! Các kho tài nguyên theo luật của web, giả lập trên bộ vẽ phần mềm.

use super::super::context::Gpu;
use super::super::frame_check::FrameChecks;
use super::super::frame_fault::{FrameFault, Stage, arm};
use super::super::scope::{ScopeErrors, with_frame_scopes};
use super::super::surface::{begin_attempt, settle_frame, window_frame_scopes};
use super::super::targets::book::{FramePins, TargetDesc, TargetKind};
use super::super::unpremultiply::{frame_with, read_rgba, rgba_bytes, surface_stand_in};
use super::super::window_texture_tests::{image, window, window_for};
use super::super::{Fault, FaultPoint, MAX_PENDING_UPLOAD_BYTES, arm_fault};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use super::Emulated;
use crate::display_list::{DisplayList, PathPrimitive, RectPrimitive, ViewportPrimitive};
use crate::error::Error;
use crate::geometry::{Color, Point, Rect, Size};
use crate::graphics::path::{FillRule, PathBuilder};
use crate::graphics::quads::{Quad, QuadEdges, QuadGroupHandle, QuadGroupStatus};
use crate::graphics::scene3d::{MeshData, MeshHandle, MeshStatus};
use crate::graphics::texture::{TextureFailure, TextureHandle, TextureStatus};
use crate::offscreen::scene3d_tests::{scene3d, small_scene};
use crate::profile::ProfileLevel;
use crate::resource::ResourceBudget;
use crate::runtime::event::PlatformEvent;
use crate::runtime::frame::FrameOutcome;
use crate::runtime::resources::TextureTurns;
use crate::time::Instant;

const TEXEL: [u8; 4] = [1, 2, 3, 255];

fn quads(count: usize) -> Vec<Quad> {
    vec![Quad::new([0.0, 0.0], [1.0, 1.0], Color::BLACK); count]
}

fn group(gpu: &mut Gpu) -> Result<QuadGroupHandle, Error> {
    gpu.create_quads(&quads(100))
}

/// Lưới một tam giác có `vertices` đỉnh: 24 byte mỗi đỉnh, thêm 12 byte chỉ số.
fn mesh_data(vertices: usize) -> MeshData {
    let positions = (0..vertices).map(|i| [i as f32, 0.0, 0.0]).collect();
    MeshData::new(positions, vec![[0.0, 0.0, 1.0]; vertices], vec![0, 1, 2]).unwrap()
}

fn mesh(gpu: &mut Gpu) -> Result<MeshHandle, Error> {
    gpu.create_mesh(&mesh_data(100))
}

/// Đặt trần GPU bằng đúng phần đang giữ.
fn fill(gpu: &mut Gpu) {
    gpu.acct.budget = ResourceBudget::new(gpu.gpu_bytes_held(), u64::MAX);
}

/// Một khung được gửi, rồi GPU báo xong giữa hai sự kiện của trình duyệt.
fn frame_done(gpu: &mut Gpu) {
    let (device, queue) = (gpu.core.device.clone(), gpu.core.queue.clone());
    queue.submit([]);
    gpu.textures.note_submit(&queue);
    gpu.quads.note_submit(&queue);
    gpu.meshes.note_submit(&queue);
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll");
}

/// Tạo khi ngân sách chỉ đủ sau khi byte chờ về: bị từ chối bằng `Error::Budget` nói phải làm gì, không đổi gì, và được nhận
/// sau một khung.
fn refused_until_a_frame<T>(gpu: &mut Gpu, create: impl Fn(&mut Gpu) -> Result<T, Error>) {
    let held = gpu.gpu_bytes_held();
    match create(gpu).map(|_| ()) {
        Err(Error::Budget(message)) => {
            assert!(message.contains("draw a frame"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(gpu.gpu_bytes_held(), held);
    frame_done(gpu);
    assert_eq!(create(gpu).map(|_| ()), Ok(()));
}

#[test]
fn textures_over_the_upload_cap_are_accepted() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let _web = Emulated::start();
    let large = image(4096, TEXEL);
    let first = gpu.create_texture(&large).unwrap();
    assert_eq!(gpu.textures.upload_pending(), MAX_PENDING_UPLOAD_BYTES);
    assert_eq!(gpu.create_texture(&image(1, TEXEL)).map(|_| ()), Ok(()));
    assert_eq!(gpu.update_texture(first, (0, 0), &large), Ok(()));
}

#[test]
fn quads_over_the_upload_cap_are_accepted() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let _web = Emulated::start();
    // 28 byte mỗi hình: một nhóm dưới trần, hai lần ghi thì vượt.
    let half = quads(1_300_000);
    let first = gpu.create_quads(&half).unwrap();
    assert_eq!(gpu.create_quads(&half).map(|_| ()), Ok(()));
    assert_eq!(gpu.update_quads(first, 0, &half), Ok(()));
    assert_eq!(gpu.set_quad_colors(first, 0, &[Color::WHITE]), Ok(()));
}

#[test]
fn meshes_over_the_upload_cap_are_accepted() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let _web = Emulated::start();
    let half = mesh_data(1_500_000);
    gpu.create_mesh(&half).unwrap();
    assert_eq!(gpu.create_mesh(&half).map(|_| ()), Ok(()));
}

#[test]
fn a_store_short_of_its_own_pending_bytes_asks_for_a_frame() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let _web = Emulated::start();

    let old = gpu.create_texture(&image(20, TEXEL)).unwrap();
    fill(&mut gpu);
    gpu.destroy_texture(old).unwrap();
    refused_until_a_frame(&mut gpu, |gpu| gpu.create_texture(&image(20, TEXEL)));

    gpu.acct.budget = ResourceBudget::default();
    let old = group(&mut gpu).unwrap();
    fill(&mut gpu);
    gpu.destroy_quads(old).unwrap();
    refused_until_a_frame(&mut gpu, group);

    gpu.acct.budget = ResourceBudget::default();
    let old = mesh(&mut gpu).unwrap();
    fill(&mut gpu);
    gpu.destroy_mesh(old).unwrap();
    refused_until_a_frame(&mut gpu, mesh);
}

#[test]
fn a_store_short_of_the_pending_bytes_of_another_asks_for_a_frame() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let _web = Emulated::start();
    let old = group(&mut gpu).unwrap();
    fill(&mut gpu);
    gpu.destroy_quads(old).unwrap();
    // 2.412 byte của lưới, dưới 2.800 byte của nhóm.
    refused_until_a_frame(&mut gpu, mesh);
}

/// `buffer` còn dùng được không: wgpu từ chối ghi vào buffer đã `destroy`.
fn buffer_lives(gpu: &Gpu, buffer: &wgpu::Buffer) -> bool {
    let write = || gpu.core.queue.write_buffer(buffer, 0, &[0; 4]);
    with_frame_scopes(&gpu.core.device, write)
        .1
        .validation
        .is_none()
}

/// `texture` còn dùng được không: wgpu từ chối tạo view của texture đã `destroy`.
fn texture_lives(gpu: &Gpu, texture: &wgpu::Texture) -> bool {
    let view = || drop(texture.create_view(&wgpu::TextureViewDescriptor::default()));
    with_frame_scopes(&gpu.core.device, view)
        .1
        .validation
        .is_none()
}

/// Bộ nhớ của mỗi loại tài nguyên sau khi huỷ còn sống không, dù một tay cầm wgpu khác vẫn giữ nó (như đối tượng JS chờ dọn
/// rác): nhóm (ba buffer, kể cả buffer cạnh), lưới (hai buffer), texture, ô của pool.
fn alive_after_destroy(gpu: &mut Gpu) -> [bool; 7] {
    let group = group(gpu).unwrap();
    gpu.set_quad_edges(group, 0, &[QuadEdges::NONE]).unwrap();
    let mesh = mesh(gpu).unwrap();
    let texture = gpu.create_texture(&image(20, TEXEL)).unwrap();
    let mut pins = FramePins::default();
    let device = gpu.core.device.clone();
    let desc = TargetDesc::viewport((8, 8), gpu.targets.output());
    gpu.targets.begin_frame();
    let slot = gpu
        .targets
        .acquire(&device, desc, TargetKind::Viewport, &mut pins)
        .expect("slot");

    let (geometry, colors, edges) = gpu.quads.drawable(group).unwrap().buffers();
    let edges = edges.expect("buffer cạnh").clone();
    let (geometry, colors) = (geometry.clone(), colors.clone());
    let drawn = gpu.meshes.drawable(mesh).unwrap();
    let (vertices, indices) = (drawn.vertices().clone(), drawn.indices().clone());
    let pixels = gpu.textures.gpu_texture(texture).unwrap().clone();
    let target = gpu.targets.view(slot).texture().clone();
    let alive = |gpu: &Gpu| {
        let buffers =
            [&geometry, &colors, &edges, &vertices, &indices].map(|b| buffer_lives(gpu, b));
        let textures = [&pixels, &target].map(|t| texture_lives(gpu, t));
        [
            buffers[0],
            buffers[1],
            buffers[2],
            buffers[3],
            buffers[4],
            textures[0],
            textures[1],
        ]
    };
    assert_eq!(alive(gpu), [true; 7], "trước khi huỷ");

    gpu.destroy_quads(group).unwrap();
    gpu.destroy_mesh(mesh).unwrap();
    gpu.destroy_texture(texture).unwrap();
    gpu.targets.end_frame(Instant::now, pins);
    assert!(gpu.targets.release_idle(&FramePins::EMPTY) > 0);
    alive(gpu)
}

#[test]
fn destroying_a_resource_frees_its_memory_at_once() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let _web = Emulated::start();
    assert_eq!(alive_after_destroy(&mut gpu), [false; 7]);
}

/// Native giữ cách cũ: thả tay cầm là đủ, wgpu trả bộ nhớ khi tay cầm cuối cùng mất và GPU xong.
#[test]
fn native_leaves_freeing_to_the_last_handle() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    assert_eq!(alive_after_destroy(&mut gpu), [true; 7]);
}

/// Vẽ một khung có hai ô 3D rồi gửi (`submit`) hay bỏ nó; trả buffer bản ghi của từng ô còn sống không.
fn records_alive_after_frame(gpu: &mut Gpu, mesh: MeshHandle, submit: bool) -> Vec<bool> {
    const SIDE: u32 = 64;
    let mut list = DisplayList::new();
    for x in [0.0, 32.0] {
        let cell = Rect::new(Point::new(x, 0.0), Size::new(24.0, 24.0));
        list.push(scene3d(small_scene(mesh, cell, 0.3)));
    }
    let device = gpu.core.device.clone();
    let target = surface_stand_in(&device, (SIDE, SIDE));
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let (records, errors) = with_frame_scopes(&device, || {
        let _ = gpu.open_texture_attempt();
        gpu.draw(&view, Color::BLACK, &list, None, 1.0, (SIDE, SIDE));
        let records = gpu.frame_buffers.clone();
        if submit {
            gpu.submit_frame(&Instant::now);
        } else {
            gpu.discard_frame(&Instant::now);
        }
        records
    });
    assert_eq!(errors, Default::default());
    assert_eq!(records.len(), 2, "một buffer mỗi ô");
    assert!(gpu.frame_buffers.is_empty());
    records.iter().map(|b| buffer_lives(gpu, b)).collect()
}

/// Như [`buffer_lives`], cho buffer đỉnh hay chỉ số không ghi được: wgpu từ chối gửi pass dùng buffer đã `destroy`.
fn mesh_buffer_lives(device: &wgpu::Device, queue: &wgpu::Queue, buffer: &wgpu::Buffer) -> bool {
    let target = surface_stand_in(device, (4, 4));
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let submit = || {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations::default(),
            })],
            ..Default::default()
        });
        if buffer.usage().contains(wgpu::BufferUsages::INDEX) {
            pass.set_index_buffer(buffer.slice(..), wgpu::IndexFormat::Uint32);
        } else {
            pass.set_vertex_buffer(0, buffer.slice(..));
        }
        drop(pass);
        queue.submit([encoder.finish()]);
    };
    with_frame_scopes(device, submit).1.validation.is_none()
}

/// Buffer lưới path giữ qua khung được trả ngay khi kho thả chúng, và khi cả bộ vẽ bị thả (đóng cửa sổ).
#[test]
fn kept_path_meshes_are_freed_with_their_store() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let _web = Emulated::start();
    let mut path = PathBuilder::new();
    for k in 0..700 {
        let angle = k as f32 / 700.0 * std::f32::consts::TAU;
        let at = Point::new(32.0 + 20.0 * angle.cos(), 24.0 + 20.0 * angle.sin());
        if k == 0 {
            path.move_to(at);
        } else {
            path.line_to(at);
        }
    }
    path.close();
    let mut list = DisplayList::new();
    list.push_path(PathPrimitive::fill(
        path.finish().expect("path"),
        FillRule::NonZero,
        Color::WHITE,
    ));
    let mut checks = FrameChecks::default();
    let (device, queue) = (gpu.core.device.clone(), gpu.core.queue.clone());
    let alive = |buffers: &[wgpu::Buffer]| -> Vec<bool> {
        (buffers.iter())
            .map(|buffer| mesh_buffer_lives(&device, &queue, buffer))
            .collect()
    };
    let mut keep = |gpu: &mut Gpu, attempt: u64| {
        for k in 0..3 {
            checked_frame(gpu, &mut checks, attempt + k, &list);
        }
        let buffers = gpu.path.buffers.all();
        assert_eq!(alive(&buffers), [true; 2]);
        buffers
    };
    let buffers = keep(&mut gpu, 1);
    gpu.path.release_buffers();
    assert_eq!(alive(&buffers), [false; 2], "kho thả");
    let buffers = keep(&mut gpu, 4);
    drop(gpu);
    assert_eq!(alive(&buffers), [false; 2], "bộ vẽ bị thả");
}

/// Khung bị bỏ đứng giữa hai khung được gửi: huỷ buffer của nó không làm hỏng khung sau.
#[test]
fn the_records_of_3d_cells_are_freed_with_their_frame() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let mesh = mesh(&mut gpu).unwrap();
    let ends = [true, false, true];
    let native = ends.map(|submit| records_alive_after_frame(&mut gpu, mesh, submit));
    assert_eq!(native, [[true; 2]; 3], "native");
    let _web = Emulated::start();
    let web = ends.map(|submit| records_alive_after_frame(&mut gpu, mesh, submit));
    assert_eq!(web, [[false; 2]; 3], "web");
}

/// Huỷ đối tượng của ô pool không đụng khung đang ghi: viewport đổi cỡ và bề mặt đổi cỡ mỗi khung làm pool thả ô liên tục,
/// kể cả giữa khung vì thiếu ngân sách.
#[test]
fn frames_never_use_a_target_that_was_freed() {
    let _gpu = crate::gpu::test_gpu();
    let Some(window) = window_for(wgpu::CompositeAlphaMode::PostMultiplied) else {
        return;
    };
    let (mut gpu, mut post) = (window.gpu, window.post.expect("post-multiplied output"));
    let device = gpu.core.device.clone();
    let _web = Emulated::start();
    for k in 0..12_u32 {
        let size = (64 + k % 3, 64);
        let side = 8.0 + (k % 4) as f32 * 8.0;
        let mut list = DisplayList::new();
        for x in [0.0, 32.0] {
            list.push_viewport(ViewportPrimitive::new(
                Rect::new(Point::new(x, 0.0), Size::new(side, side)),
                Color::WHITE,
                DisplayList::new(),
            ));
        }
        let _ = gpu.open_texture_attempt();
        post.resized(size, &mut gpu.acct);
        // Khung lẻ đủ chỗ cho hai viewport chỉ khi pool thả ô rảnh của khung trước, lúc khung đang mở.
        let cells = 2 * rgba_bytes((side as u32, side as u32));
        gpu.acct.budget = match k % 2 {
            0 => ResourceBudget::default(),
            _ => {
                let kept = gpu.gpu_bytes_held() - gpu.targets.bytes();
                ResourceBudget::new(kept + rgba_bytes(size) + cells + 512, u64::MAX)
            }
        };
        let before = gpu.targets.created();
        let clear = Color::BLACK;
        let (drawn, errors, _) =
            frame_with(&device, &mut gpu, &mut post, size, &list, clear, 1.0, false);
        assert!(drawn.is_some(), "khung {k} bị từ chối");
        assert_eq!(errors, Default::default(), "khung {k}");
        assert_eq!(gpu.targets.created(), before + 2, "khung {k}: hai ô mới");
    }
}

/// Một lượt phát của vòng lặp cửa sổ. Kết quả còn chờ trình duyệt không được đòi thêm lượt: vòng lặp sẽ quay bận.
fn turn(gpu: &mut Gpu) -> Vec<(TextureHandle, TextureStatus)> {
    let until = gpu.open_turn();
    let events = std::iter::from_fn(|| gpu.next_event(until))
        .map(|event| match event {
            PlatformEvent::TextureStatus { texture, status } => (texture, status),
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(!gpu.has_work(until), "vòng lặp quay bận");
    events
}

/// Lỗi của lần tạo hay cập nhật tới đúng texture đó khi trình duyệt trả lời, và trước đó không texture nào `Ready`.
#[test]
fn a_texture_failure_reaches_the_application_when_the_browser_answers() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let web = Emulated::start();
    let good = gpu.create_texture(&image(4, TEXEL)).unwrap();
    arm_fault(FaultPoint::Make, Fault::Validation);
    let bad = gpu.create_texture(&image(4, TEXEL)).unwrap();
    assert_eq!(turn(&mut gpu), [], "chưa có câu trả lời");
    for texture in [good, bad] {
        let status = gpu.textures.status(texture);
        assert_eq!(status, Ok(TextureStatus::Pending));
    }
    web.answer();
    let failed = TextureStatus::Failed(TextureFailure::Validation);
    assert_eq!(
        turn(&mut gpu),
        [(good, TextureStatus::Ready), (bad, failed)]
    );

    // Cập nhật hỏng rồi cập nhật tốt trên cùng texture: vẫn hỏng, một sự kiện.
    arm_fault(FaultPoint::ApplyAfterWrite, Fault::Validation);
    for _ in 0..2 {
        gpu.update_texture(good, (0, 0), &image(1, TEXEL)).unwrap();
    }
    assert_eq!(turn(&mut gpu), []);
    web.answer();
    assert_eq!(turn(&mut gpu), [(good, failed)]);
    assert_eq!(turn(&mut gpu), []);
}

/// Câu trả lời tới lúc không có khung nào vẫn đánh thức vòng lặp.
#[test]
fn the_answer_of_the_browser_wakes_the_loop() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let woken = Arc::new(AtomicU32::new(0));
    let count = Arc::clone(&woken);
    gpu.set_gpu_done_hook(Arc::new(move || {
        count.fetch_add(1, Ordering::Relaxed);
    }));
    let web = Emulated::start();
    let creations: [fn(&mut Gpu); 3] = [
        |gpu| assert!(gpu.create_texture(&image(4, TEXEL)).is_ok()),
        |gpu| assert!(mesh(gpu).is_ok()),
        |gpu| assert!(group(gpu).is_ok()),
    ];
    for create in creations {
        let before = woken.load(Ordering::Relaxed);
        create(&mut gpu);
        turn(&mut gpu);
        assert_eq!(woken.load(Ordering::Relaxed), before);
        web.answer();
        assert!(woken.load(Ordering::Relaxed) > before);
        turn(&mut gpu);
    }
}

#[test]
fn a_resource_destroyed_before_the_answer_reports_nothing() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let web = Emulated::start();
    let kept = gpu.create_texture(&image(4, TEXEL)).unwrap();
    let kept_mesh = mesh(&mut gpu).unwrap();
    let texture = gpu.create_texture(&image(4, TEXEL)).unwrap();
    gpu.update_texture(texture, (0, 0), &image(1, TEXEL))
        .unwrap();
    let old = mesh(&mut gpu).unwrap();
    let kept_group = group(&mut gpu).unwrap();
    let old_group = group(&mut gpu).unwrap();
    turn(&mut gpu);
    gpu.destroy_quads(old_group).unwrap();
    gpu.destroy_texture(texture).unwrap();
    gpu.destroy_mesh(old).unwrap();
    web.answer();
    assert_eq!(turn(&mut gpu), [(kept, TextureStatus::Ready)]);
    assert_eq!(gpu.mesh_status(kept_mesh), Ok(MeshStatus::Ready));
    assert!(matches!(gpu.mesh_status(old), Err(Error::InvalidHandle(_))));
    let status = gpu.quad_group_status(kept_group);
    assert_eq!(status, Ok(QuadGroupStatus::Ready));
    let status = gpu.quad_group_status(old_group);
    assert!(matches!(status, Err(Error::InvalidHandle(_))));
}

/// Device mất thì không chờ trình duyệt trả lời nữa.
#[test]
fn a_lost_device_ends_the_wait_for_an_answer() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut gpu) = window() else { return };
    let _web = Emulated::start();
    let texture = gpu.create_texture(&image(4, TEXEL)).unwrap();
    let group = group(&mut gpu).unwrap();
    assert_eq!(turn(&mut gpu), []);
    gpu.textures.simulate_device_lost();
    let lost = TextureStatus::Failed(TextureFailure::DeviceLost);
    assert_eq!(turn(&mut gpu), [(texture, lost)]);
    let status = gpu.quad_group_status(group);
    assert!(matches!(status, Err(Error::DeviceLost(_))), "{status:?}");
    assert_eq!(gpu.destroy_quads(group), Ok(()));
}

const FRAME: (u32, u32) = (64, 48);

/// Một lần thử khung như `Renderer::render_frame`, không có bề mặt. Trả lỗi biết ngay trong khung, và ảnh.
fn checked_frame(
    gpu: &mut Gpu,
    checks: &mut FrameChecks,
    attempt: u64,
    list: &DisplayList,
) -> (ScopeErrors, wgpu::Texture) {
    let (device, health) = (gpu.core.device.clone(), gpu.textures.health());
    begin_attempt(gpu, &health, attempt, ProfileLevel::Counters);
    if let Some(fresh_attachments) = checks.take_unsettled() {
        gpu.distrust_late_frame(fresh_attachments);
        settle_frame(gpu, None, true);
    }
    let target = surface_stand_in(&device, FRAME);
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());
    let waker = checks.waker().clone();
    let ((), errors) = window_frame_scopes(&device, &health, &waker, || {
        gpu.draw(&view, Color::BLACK, list, None, 1.0, FRAME);
        gpu.submit_frame(&Instant::now);
    });
    let errors = checks.track(attempt, gpu.attachment_retry.is_fresh(), errors);
    settle_frame(gpu, None, errors != ScopeErrors::default());
    gpu.end_attempt();
    (errors, target)
}

/// Trên web lỗi GPU của một khung tới sau khung đó: nó về đúng khung, và tài nguyên hỏng của nó không làm hỏng các khung vẽ sau câu
/// trả lời. Native: cùng lỗi đó được biết ngay trong khung.
#[test]
fn a_frame_failure_reaches_its_own_frame_when_the_browser_answers() {
    let _gpu = crate::gpu::test_gpu();
    let (Some(mut gpu), Some(mut good)) = (window(), window()) else {
        return;
    };
    let mut inside = DisplayList::new();
    inside.push_rect(RectPrimitive::new(
        Rect::new(Point::new(2.0, 2.0), Size::new(9.0, 7.0)),
        Color::WHITE,
    ));
    let mut list = DisplayList::new();
    list.push_viewport(ViewportPrimitive::new(
        Rect::new(Point::new(5.0, 4.0), Size::new(20.0, 16.0)),
        Color::rgb(0.0, 0.0, 1.0),
        inside,
    ));
    let read = |gpu: &Gpu, image| read_rgba(&gpu.core.device, &gpu.core.queue, image);

    let mut checks = FrameChecks::default();
    let (errors, image) = checked_frame(&mut good, &mut checks, 1, &list);
    assert_eq!(errors, ScopeErrors::default());
    let expected = read(&good, &image);
    let break_viewport = |gpu: &Gpu| {
        let health = gpu.textures.health();
        arm(Stage::Viewport, FrameFault::Validation, health);
    };
    good.release_idle_viewports();
    break_viewport(&good);
    let (errors, _) = checked_frame(&mut good, &mut checks, 2, &list);
    assert!(errors.validation.is_some(), "native biết ngay");
    assert!(checks.collect().is_empty());

    let web = Emulated::start();
    break_viewport(&gpu);
    for attempt in [1, 2] {
        assert!(checks.admit(), "lần thử {attempt}");
        let (errors, _) = checked_frame(&mut gpu, &mut checks, attempt, &list);
        assert_eq!(errors, ScopeErrors::default(), "chưa có câu trả lời");
    }
    assert!(checks.collect().is_empty());
    assert!(!checks.admit(), "hai khung chưa có kết quả");
    web.answer();
    // Khung 2 dùng lại texture hỏng của khung 1.
    assert_eq!(checks.collect(), [true, true]);
    for attempt in [1, 2] {
        let late = checks.next_report().expect("khung hỏng");
        assert_eq!(late.attempt, attempt);
        assert!(matches!(
            late.outcome,
            FrameOutcome::GpuError(Error::Device(_))
        ));
    }
    let (_, image) = checked_frame(&mut gpu, &mut checks, 3, &list);
    web.answer();
    assert_eq!(checks.collect(), [false], "khung 3 không dùng lại đồ hỏng");
    assert!(checks.next_report().is_none());
    assert!(
        read(&gpu, &image) == expected,
        "ảnh khác bộ vẽ chưa gặp lỗi"
    );
}
