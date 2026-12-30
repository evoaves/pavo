//! Đo bộ nhớ GPU mà allocator của wgpu giữ, và giá thời gian, giữa các gợi ý cấp phát (`backend::memory_hints`). Đường cửa
//! sổ, đích 1920 × 1080 thay cho ảnh của swapchain. Chạy tay, mỗi test một tiến trình, adapter theo `WGPU_BACKEND` và driver
//! của máy:
//!
//! ```sh
//! PAVO_HINTS=performance cargo test --release -p pavo-engine --lib memory_report_stages -- --ignored --nocapture
//! PAVO_HINTS=memory      cargo test --release -p pavo-engine --lib memory_report_stages -- --ignored --nocapture
//! cargo test --release -p pavo-engine --lib offscreen_hints_times -- --ignored --nocapture
//! cargo test --release -p pavo-engine --lib memory_hints_times -- --ignored --nocapture
//! cargo test --release -p pavo-engine --lib first_use_costs -- --ignored --nocapture
//! ```
//!
//! Bộ nhớ của tiến trình và VRAM do driver đếm chỉ đọc được trên Linux (`/proc/self`). Swapchain thật do driver cấp, ngoài
//! allocator của wgpu, nên không có trong báo cáo.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::backend::{TEST_HINTS, wgpu_instance};
use super::context::Gpu;
use super::growth_tests::text_system;
use super::lock::lock_gpu;
use super::scope::with_frame_scopes;
use super::surface::{WindowGpu, begin_attempt, settle_frame, window_gpu};
use super::unpremultiply::{FORMAT, surface_stand_in};
use crate::display_list::layer::{LayerPrimitive, LayerShape};
use crate::display_list::{
    ClipGroup, ClipShape, DisplayList, ImagePrimitive, PathPrimitive, Primitive, RectPrimitive,
    TextPrimitive, ViewportPrimitive,
};
use crate::geometry::{Color, Point, Rect, Size};
use crate::graphics::effect::{BackdropFilter, BoxShadow, EffectEntry};
use crate::graphics::image::DecodedImage;
use crate::graphics::msaa::Msaa;
use crate::graphics::path::{FillRule, PathBuilder};
use crate::graphics::texture::TextureHandle;
use crate::graphics::{Camera3d, Light3d, MeshData, MeshHandle, Object3d, Scene3dPrimitive};
use crate::memory::MemoryLedger;
use crate::profile::ProfileLevel;
use crate::resource::GpuHealth;
use crate::text::{TextStyle, TextSystem};
use crate::time::Instant;

const SIZE: (u32, u32) = (1920, 1080);
const IMAGES: usize = 24;

/// Các gợi ý được so: hai gợi ý có sẵn của wgpu, và khối device nhỏ nhất 16, 32, 64 MiB (khối host bằng một nửa).
const HINTS: [&str; 5] = ["performance", "memory", "manual16", "manual32", "manual64"];

fn hints(name: &str) -> wgpu::MemoryHints {
    const MIB: u64 = 1024 * 1024;
    let manual = |smallest: u64| wgpu::MemoryHints::Manual {
        suballocated_device_memory_block_size: smallest * MIB..256 * MIB,
    };
    match name {
        "performance" => wgpu::MemoryHints::Performance,
        "memory" => wgpu::MemoryHints::MemoryUsage,
        "manual16" => manual(16),
        "manual32" => manual(32),
        "manual64" => manual(64),
        other => panic!("gợi ý lạ {other}, chọn một trong {HINTS:?}"),
    }
}

/// Chạy `f` với device mới dùng gợi ý `name`.
fn with_hints<T>(name: &str, f: impl FnOnce() -> T) -> T {
    TEST_HINTS.with(|h| h.replace(Some(hints(name))));
    let value = f();
    TEST_HINTS.with(|h| h.replace(None));
    value
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(Point::new(x, y), Size::new(w, h))
}

fn adapter() -> wgpu::Adapter {
    let instance = wgpu_instance().expect("instance");
    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
        .expect("adapter")
}

/// Bộ vẽ của cửa sổ và một texture đứng thay ảnh của swapchain.
struct Rig {
    gpu: Box<Gpu>,
    health: Arc<GpuHealth>,
    target: Option<wgpu::Texture>,
    frame: u64,
}

impl Rig {
    fn open(adapter: &wgpu::Adapter, hints: &str) -> Self {
        let health = Arc::new(GpuHealth::default());
        let alpha = [wgpu::CompositeAlphaMode::Opaque];
        let window = with_hints(hints, || {
            window_gpu(adapter, &[FORMAT], &alpha, Msaa::Off, &health)
        });
        let WindowGpu { mut gpu, post, .. } = window.expect("bộ vẽ");
        assert!(post.is_none(), "bề mặt đặc vẽ thẳng");
        gpu.attach_memory(&MemoryLedger::new()).expect("sổ");
        Self {
            gpu,
            health,
            target: None,
            frame: 0,
        }
    }

    /// Vẽ một khung rồi chờ GPU xong.
    fn draw(&mut self, list: &DisplayList, text: &mut TextSystem) {
        self.frame += 1;
        let device = self.gpu.core.device.clone();
        let target = self
            .target
            .get_or_insert_with(|| surface_stand_in(&device, SIZE));
        let gpu = &mut self.gpu;
        let level = ProfileLevel::Counters;
        assert_eq!(
            begin_attempt(gpu, &self.health, self.frame, level),
            Default::default()
        );
        gpu.open_texture_attempt();
        let (_, errors) = with_frame_scopes(&device, || {
            let view = target.create_view(&wgpu::TextureViewDescriptor::default());
            gpu.draw_to_surface(&view, target, Color::BLACK, list, Some(text), 1.0, SIZE);
            gpu.submit_frame(&Instant::now);
        });
        assert_eq!(errors, Default::default());
        settle_frame(gpu, None, false);
        gpu.end_attempt();
        self.wait();
    }

    fn wait(&self) {
        let device = &self.gpu.core.device;
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
    }

    fn images(&mut self, count: usize, side: u32) -> Vec<TextureHandle> {
        let pixels = image(side);
        (0..count)
            .map(|_| self.gpu.create_texture(&pixels).expect("texture"))
            .collect()
    }
}

fn image(side: u32) -> DecodedImage {
    let bytes = [200, 120, 40, 255].repeat((side * side) as usize);
    DecodedImage::from_rgba8(side, side, bytes).expect("ảnh")
}

/// Lưới phẳng `side` × `side` đỉnh.
fn mesh(side: u32) -> MeshData {
    let at = |i: u32| 2.0 * i as f32 / (side - 1) as f32 - 1.0;
    let vertices = (0..side * side).map(|i| [at(i % side), at(i / side), 0.0]);
    let corners = (0..(side - 1) * (side - 1)).flat_map(|i| {
        let a = i / (side - 1) * side + i % (side - 1);
        [a, a + 1, a + side, a + 1, a + side + 1, a + side]
    });
    let normals = vec![[0.0, 0.0, 1.0]; (side * side) as usize];
    MeshData::new(vertices.collect(), normals, corners.collect()).expect("lưới")
}

/// Ứng dụng bình thường: 40 dòng chữ và 100 hình bo góc.
fn text_scene() -> DisplayList {
    let mut list = DisplayList::new();
    for i in 0..100 {
        let at = rect(
            (i % 10) as f32 * 190.0,
            (i / 10) as f32 * 100.0,
            180.0,
            90.0,
        );
        list.push_rect(RectPrimitive::new(at, Color::rgb(0.2, 0.3, 0.5)).rounded(6.0));
    }
    for i in 0..40 {
        list.push_text(TextPrimitive::new(
            Point::new(20.0, 10.0 + i as f32 * 26.0),
            format!("Dòng {i}: Tiếng Việt Ặ ữ Đ đ, Nguyễn Thị Ánh Tuyết 0123456789"),
            Color::WHITE,
            TextStyle::new(16.0),
        ));
    }
    list
}

fn cell_3d(mesh: MeshHandle, at: Rect) -> Primitive {
    let camera = Camera3d::new([1.0, 1.0, 3.0], [0.0; 3], [0.0, 1.0, 0.0], 0.7, 0.1, 50.0);
    let light = Light3d::new([0.5, 1.0, 0.8], 0.85, 0.2);
    let object = Object3d::new(mesh, Color::rgb(0.8, 0.4, 0.2));
    Primitive::Scene3d(Scene3dPrimitive::new(
        at,
        camera.expect("camera"),
        light,
        vec![object],
    ))
}

fn layer(at: Rect, content: DisplayList) -> LayerPrimitive {
    LayerPrimitive::new(content)
        .expect("lớp")
        .with_shape(LayerShape::rounded_rect(at, 12.0).expect("hình"))
        .with_opacity(0.7)
}

/// Cảnh nặng: chữ, `images`, tám lớp mờ lồng đôi, ba tấm nền mờ, một ô 3D lớn (4 mẫu).
fn heavy_scene(images: &[TextureHandle], mesh: MeshHandle) -> DisplayList {
    let mut list = text_scene();
    for (i, &texture) in images.iter().enumerate() {
        let at = rect((i % 8) as f32 * 240.0, (i / 8) as f32 * 240.0, 230.0, 230.0);
        list.push_image(ImagePrimitive::new(texture, at));
    }
    list.push(cell_3d(mesh, rect(300.0, 100.0, 1200.0, 800.0)));
    for i in 0..8 {
        let at = rect(i as f32 * 100.0, i as f32 * 40.0, 900.0, 600.0);
        let mut inner = DisplayList::new();
        inner.push_rect(RectPrimitive::new(at, Color::rgb(0.1, 0.6, 0.3)));
        let mut content = DisplayList::new();
        content.push_rect(RectPrimitive::new(at, Color::rgb(0.6, 0.6, 0.3)));
        content.push_layer(layer(at, inner));
        list.push_layer(layer(at, content));
    }
    for i in 0..3 {
        list.push_layer(panel(rect(100.0 + i as f32 * 600.0, 500.0, 500.0, 400.0)));
    }
    list
}

fn panel(at: Rect) -> LayerPrimitive {
    layer(at, DisplayList::new())
        .with_effect_entries([EffectEntry::Backdrop(BackdropFilter::new(12.0))])
        .expect("tấm")
}

/// Tổng các dòng `key` (KiB) của một tệp `/proc`, ra MiB.
fn proc_mib(path: &str, keys: &[&str]) -> Option<f64> {
    let text = std::fs::read_to_string(path).ok()?;
    let kib = text.lines().filter_map(|line| {
        let (key, rest) = line.split_once(':')?;
        let value = rest.split_whitespace().next()?;
        keys.contains(&key).then(|| value.parse::<f64>().ok())?
    });
    Some(kib.sum::<f64>() / 1024.0)
}

/// Bộ nhớ `drm-*` của tiến trình do driver kernel đếm, mỗi client một lần, MiB.
fn drm() -> BTreeMap<String, f64> {
    let mut clients: BTreeMap<String, BTreeMap<String, f64>> = BTreeMap::new();
    for entry in std::fs::read_dir("/proc/self/fdinfo")
        .into_iter()
        .flatten()
        .flatten()
    {
        let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
        let fields: Vec<_> = text.lines().filter_map(|l| l.split_once(':')).collect();
        let Some((_, id)) = fields.iter().find(|(k, _)| *k == "drm-client-id") else {
            continue;
        };
        let kinds = [
            "drm-memory-vram",
            "drm-memory-gtt",
            "drm-total-vram",
            "drm-total-gtt",
        ];
        let sizes = fields
            .iter()
            .filter(|(k, _)| kinds.contains(k))
            .map(|(k, v)| {
                let mut words = v.split_whitespace();
                let value: f64 = words.next().and_then(|n| n.parse().ok()).unwrap_or(0.0);
                let scale = match words.next() {
                    Some("KiB") => 1.0 / 1024.0,
                    Some("MiB") => 1.0,
                    _ => 1.0 / (1024.0 * 1024.0),
                };
                ((*k).to_owned(), value * scale)
            });
        clients.insert(id.trim().to_owned(), sizes.collect());
    }
    let mut total = BTreeMap::new();
    for (key, value) in clients.into_values().flatten() {
        *total.entry(key).or_default() += value;
    }
    total
}

fn process(stage: &str) {
    let rss = proc_mib("/proc/self/status", &["VmRSS"]);
    let private = proc_mib(
        "/proc/self/smaps_rollup",
        &["Private_Clean", "Private_Dirty"],
    );
    println!(
        "PROC  {stage:<22} rss {rss:.1?} MiB, private {private:.1?} MiB, drm {:.1?}",
        drm()
    );
}

fn report(stage: &str, device: &wgpu::Device) {
    let report = device.generate_allocator_report().expect("báo cáo");
    println!(
        "ALLOC {stage:<22} allocated {:.1} MiB in {}, reserved {:.1} MiB in {} blocks",
        mib(report.total_allocated_bytes),
        report.allocations.len(),
        mib(report.total_reserved_bytes),
        report.blocks.len(),
    );
    for block in &report.blocks {
        let mut inside: Vec<_> = report.allocations[block.allocations.clone()]
            .iter()
            .collect();
        inside.sort_by_key(|a| std::cmp::Reverse(a.size));
        let used: u64 = inside.iter().map(|a| a.size).sum();
        let mut largest = String::new();
        for a in inside.iter().take(5) {
            largest += &format!(" [{} {:.2}]", a.name, mib(a.size));
        }
        println!(
            "      block {:>6.1} MiB, used {:>6.2} in {:>3}:{largest}",
            mib(block.size),
            mib(used),
            inside.len()
        );
    }
    process(stage);
}

/// Báo cáo ở từng lúc của một cửa sổ, với gợi ý của `PAVO_HINTS`.
#[test]
#[ignore = "đo, chạy tay (release)"]
fn memory_report_stages() {
    let hints = std::env::var("PAVO_HINTS").expect("đặt PAVO_HINTS");
    let _gpu = lock_gpu();
    println!("== hints {hints}");
    process("trước khi mở");
    let mut text = text_system();
    process("có font");
    let adapter = adapter();
    println!("adapter {:?}", adapter.get_info());
    process("có adapter");
    let mut rig = Rig::open(&adapter, &hints);
    rig.wait();
    let device = rig.gpu.core.device.clone();
    report("vừa tạo", &device);
    let words = text_scene();
    rig.draw(&words, &mut text);
    report("một khung chữ", &device);
    for _ in 0..30 {
        rig.draw(&words, &mut text);
    }
    report("31 khung chữ", &device);
    let images = rig.images(IMAGES, 1024);
    let mesh = rig.gpu.create_mesh(&mesh(300)).expect("lưới");
    let heavy = heavy_scene(&images, mesh);
    rig.draw(&heavy, &mut text);
    report("một khung nặng", &device);
    for _ in 0..10 {
        rig.draw(&heavy, &mut text);
    }
    report("11 khung nặng", &device);
    for texture in images {
        rig.gpu.destroy_texture(texture).expect("huỷ");
    }
    rig.gpu.destroy_mesh(mesh).expect("huỷ lưới");
    for _ in 0..5 {
        rig.draw(&words, &mut text);
    }
    std::thread::sleep(std::time::Duration::from_secs(6));
    for _ in 0..5 {
        rig.gpu.maintain_idle(Instant::now());
        rig.draw(&words, &mut text);
    }
    report("bỏ cảnh nặng, rảnh 6 s", &device);
}

fn quantile(sorted: &[f64], q: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * q).round() as usize]
}

/// Mỗi vòng chạy `run(vòng, i)` một lần cho từng `HINTS[i]`, xoay vòng và đảo chiều để không gợi ý nào luôn đứng trước. Bỏ `warm`
/// vòng đầu, đo `rounds` vòng.
fn compare(label: &str, warm: usize, rounds: usize, mut run: impl FnMut(usize, usize)) {
    const N: usize = HINTS.len();
    let mut times = [const { Vec::new() }; N];
    for round in 0..warm + rounds {
        for at in 0..N {
            let at = if round % 2 == 0 { at } else { N - 1 - at };
            let which = (at + round / 2) % N;
            let start = Instant::now();
            run(round, which);
            if round >= warm {
                times[which].push(start.elapsed().as_secs_f64() * 1e3);
            }
        }
    }
    for (name, mut v) in HINTS.iter().zip(times) {
        v.sort_by(f64::total_cmp);
        println!(
            "TIME  {label:<28} {name:<11} n={:<4} min {:>8.3} p25 {:>8.3} p50 {:>8.3} p75 {:>8.3} p95 {:>8.3} ms",
            v.len(),
            v[0],
            quantile(&v, 0.25),
            quantile(&v, 0.5),
            quantile(&v, 0.75),
            quantile(&v, 0.95),
        );
    }
}

/// Thời gian mở và vẽ của các gợi ý, xen kẽ trong cùng một tiến trình.
#[test]
#[ignore = "đo, chạy tay (release)"]
fn memory_hints_times() {
    let _gpu = lock_gpu();
    let adapter = adapter();
    println!("adapter {:?}", adapter.get_info());
    let mut text = text_system();
    let words = text_scene();
    compare("tạo bộ vẽ", 2, 30, |_, i| {
        drop(Rig::open(&adapter, HINTS[i]));
    });
    compare("tạo bộ vẽ + khung đầu", 2, 30, |_, i| {
        Rig::open(&adapter, HINTS[i]).draw(&words, &mut text);
    });

    let mut rigs = HINTS.map(|name| Rig::open(&adapter, name));
    compare("khung chữ", 20, 300, |_, i| {
        rigs[i].draw(&words, &mut text);
    });
    let small = image(256);
    compare("tạo + huỷ 32 texture 256²", 5, 100, |_, i| {
        churn(&mut rigs[i], &small, 32, &mut text);
    });
    let medium = image(1024);
    compare("tạo + huỷ 8 texture 1024²", 5, 100, |_, i| {
        churn(&mut rigs[i], &medium, 8, &mut text);
    });
    let large = image(4096);
    compare("tạo + huỷ 1 texture 4096²", 2, 30, |_, i| {
        churn(&mut rigs[i], &large, 1, &mut text);
    });
    compare("viewport đổi cỡ mỗi khung", 5, 150, |round, i| {
        let side = 400.0 + (round % 60) as f32 * 10.0;
        let mut list = DisplayList::new();
        let at = rect(0.0, 0.0, side * 1.5, side);
        list.push_viewport(ViewportPrimitive::new(at, Color::WHITE, text_scene()));
        rigs[i].draw(&list, &mut text);
    });
    let heavy = rigs.each_mut().map(|rig| {
        let images = rig.images(IMAGES, 1024);
        let mesh = rig.gpu.create_mesh(&mesh(300)).expect("lưới");
        heavy_scene(&images, mesh)
    });
    compare("cảnh nặng", 5, 100, |_, i| {
        rigs[i].draw(&heavy[i], &mut text);
    });
}

/// Tạo `count` texture, vẽ chúng, rồi huỷ.
fn churn(rig: &mut Rig, pixels: &DecodedImage, count: usize, text: &mut TextSystem) {
    let mut list = DisplayList::new();
    let textures: Vec<_> = (0..count)
        .map(|_| rig.gpu.create_texture(pixels).expect("texture"))
        .collect();
    for (i, &texture) in textures.iter().enumerate() {
        let at = rect((i % 8) as f32 * 100.0, (i / 8) as f32 * 100.0, 90.0, 90.0);
        list.push_image(ImagePrimitive::new(texture, at));
    }
    rig.draw(&list, text);
    for texture in textures {
        rig.gpu.destroy_texture(texture).expect("huỷ");
    }
}

/// Mỗi loại hình: khung đầu tốn hơn khung sau bao nhiêu (tạo pipeline muộn), và phần đang tạo lúc mở. Mỗi lượt một device mới.
/// Tắt cache shader trên đĩa của driver (Mesa: `MESA_SHADER_CACHE_DISABLE=true`) để thấy giá lần đầu thật.
#[test]
#[ignore = "đo, chạy tay (release)"]
fn first_use_costs() {
    const ROUNDS: usize = 11;
    let _gpu = lock_gpu();
    let adapter = adapter();
    println!("adapter {:?}", adapter.get_info());
    let mut text = text_system();
    let mut costs: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let vram = || drm().get("drm-memory-vram").copied().unwrap_or(f64::NAN);
    for _ in 0..ROUNDS {
        for (name, ms) in construction(&adapter) {
            costs.entry(format!("lúc mở: {name}")).or_default().push(ms);
        }
        for (kind, name) in KINDS.iter().enumerate() {
            let mut rig = Rig::open(&adapter, "memory");
            // Đích và mọi buffer dùng chung đã có trước khi đo.
            rig.draw(&text_scene(), &mut text);
            let list = one_kind(&mut rig, kind);
            let before = (rig.allocated(), vram());
            let first = timed(|| rig.draw(&list, &mut text));
            let after = (rig.allocated(), vram());
            let again = (0..5).map(|_| timed(|| rig.draw(&list, &mut text)));
            let again = again.fold(f64::INFINITY, f64::min);
            for (what, value) in [
                ("ms lần đầu trừ lần sau", first - again),
                ("MiB cấp thêm", mib(after.0) - mib(before.0)),
                ("MiB VRAM thêm", after.1 - before.1),
            ] {
                costs
                    .entry(format!("muộn: {name}, {what}"))
                    .or_default()
                    .push(value);
            }
        }
    }
    for (name, mut values) in costs {
        values.sort_by(f64::total_cmp);
        println!(
            "COST  {name:<52} p50 {:>8.3} min {:>8.3} max {:>8.3} n={}",
            quantile(&values, 0.5),
            values[0],
            values[values.len() - 1],
            values.len()
        );
    }
}

impl Rig {
    fn allocated(&self) -> u64 {
        let report = self.gpu.core.device.generate_allocator_report();
        report.expect("báo cáo").total_allocated_bytes
    }
}

fn timed(f: impl FnOnce()) -> f64 {
    let start = Instant::now();
    f();
    start.elapsed().as_secs_f64() * 1e3
}

/// Thời gian từng phần của việc tạo bộ vẽ, mili giây.
fn construction(adapter: &wgpu::Adapter) -> Vec<(&'static str, f64)> {
    let mut parts = Vec::new();
    let mut device = None;
    let ms = timed(|| {
        let request = adapter.request_device(&wgpu::DeviceDescriptor {
            memory_hints: super::memory_hints(),
            ..Default::default()
        });
        device = Some(pollster::block_on(request).expect("device"));
    });
    parts.push(("device", ms));
    let (device, _queue) = device.expect("device");
    let output = super::targets::output_format(FORMAT).expect("định dạng");
    let health = Arc::new(GpuHealth::default());
    let ms = timed(|| {
        drop(super::pipeline::create_rect_pipeline(
            &device, FORMAT, 1, false, None,
        ))
    });
    parts.push(("pipeline hình", ms));
    let ms = timed(|| drop(super::text_render::TextRenderer::new(&device, FORMAT)));
    parts.push(("hai pipeline chữ + atlas", ms));
    let ms = timed(|| {
        drop(super::targets::TargetPool::new(
            &device, FORMAT, output, health,
        ))
    });
    parts.push(("pipeline ghép viewport", ms));
    let atlas = wgpu::TextureDescriptor {
        label: Some("atlas"),
        size: wgpu::Extent3d {
            width: 2048,
            height: 2048,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    };
    parts.push((
        "riêng atlas 2048²",
        timed(|| drop(device.create_texture(&atlas))),
    ));
    parts.push(("cả bộ vẽ", timed(|| drop(Rig::open(adapter, "memory")))));
    parts
}

const KINDS: [&str; 9] = [
    "không gì mới",
    "bóng",
    "ảnh",
    "path",
    "viewport",
    "clip bo góc",
    "lớp",
    "tấm nền mờ",
    "3D",
];

fn one_kind(rig: &mut Rig, kind: usize) -> DisplayList {
    let at = rect(100.0, 100.0, 300.0, 200.0);
    let ink = Color::rgb(0.9, 0.7, 0.1);
    let mut list = DisplayList::new();
    let mut plain = DisplayList::new();
    plain.push_rect(RectPrimitive::new(at, ink));
    match kind {
        0 => list = plain,
        1 => {
            let shadow = BoxShadow::new(Point::new(0.0, 4.0), 8.0, ink);
            list.push_rect(RectPrimitive::new(at, ink).with_shadow(shadow));
        }
        2 => {
            let texture = rig.images(1, 64)[0];
            list.push_image(ImagePrimitive::new(texture, at));
        }
        3 => {
            let mut path = PathBuilder::new();
            path.move_to(at.origin);
            path.line_to(Point::new(400.0, 150.0));
            path.line_to(Point::new(150.0, 300.0));
            path.close();
            let path = path.finish().expect("path");
            list.push_path(PathPrimitive::fill(path, FillRule::NonZero, ink));
        }
        4 => list.push_viewport(ViewportPrimitive::new(at, ink, plain)),
        5 => {
            list.push_clip(ClipGroup::new(ClipShape::rounded_rect(at, 12.0), plain).expect("clip"))
        }
        6 => list.push_layer(layer(at, plain)),
        7 => list.push_layer(panel(at)),
        _ => {
            let mesh = rig.gpu.create_mesh(&mesh(3)).expect("lưới");
            list.push(cell_3d(mesh, at));
        }
    }
    list
}

#[cfg(test)]
mod offscreen_path {
    use super::*;
    use crate::offscreen::{OffscreenConfig, OffscreenRenderer};

    /// Vẽ offscreen ba cỡ rồi đọc ảnh về: mỗi lượt tạo và thả một buffer đọc về cỡ của ảnh (1 tới 8 MiB).
    #[test]
    #[ignore = "đo, chạy tay (release)"]
    fn offscreen_hints_times() {
        let mut text = text_system();
        let words = text_scene();
        let mut renderers = HINTS.map(|name| {
            with_hints(name, || OffscreenRenderer::new(OffscreenConfig::new())).expect("bộ vẽ")
        });
        println!("adapter {}", renderers[0].adapter_name());
        for (width, height) in [(640.0, 400.0), (1280.0, 800.0), (1920.0, 1080.0)] {
            let size = Size::new(width, height);
            compare(&format!("offscreen {width}x{height}"), 10, 200, |_, i| {
                renderers[i]
                    .render(&words, size, 1.0, Color::BLACK, Some(&mut text))
                    .expect("vẽ");
            });
        }
    }
}
