//! Pass 3D trên adapter phần mềm so với bộ vẽ chuẩn ở CPU. Dung sai: `graphics::scene3d_ref`, phần "So với GPU".

use std::sync::Arc;

use glam::{DVec2, DVec3, Mat4, Vec3};

use super::*;
use crate::gpu::plan::{PlanEnv, PlanPath};
use crate::gpu::scope::with_frame_scopes;
use crate::gpu::targets::book::TargetUsage;
use crate::gpu::targets::output_format;
use crate::graphics::image::DecodedImage;
use crate::graphics::math3d::tests::{Numbers, assert_same32};
use crate::graphics::path_ref::Mode;
use crate::graphics::scene3d::tests::cube;
use crate::graphics::scene3d::{Light3d, MeshData, MeshStatus};
use crate::graphics::scene3d_ref::Picture;
use crate::graphics::scene3d_ref::tests::{Case, TARGET, cases, textured_cases, with_quad_uvs};
use crate::graphics::texture::{TextureHandle, linear_to_srgb};
use crate::resource::{GpuHealth, ResourceBudget};
use crate::time::Instant;

mod fit;
mod timing_tests;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const SIZE: (u32, u32) = (TARGET.width, TARGET.height);

struct Rig {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pool: TargetPool,
    meshes: MeshStore,
    textures: TextureStore,
    pass: ScenePass,
}

/// Kết quả một lần vẽ.
struct Drawn {
    pixels: Vec<[u8; 4]>,
    skipped: u64,
    /// Byte target của pool trong khung.
    target_bytes: u64,
}

impl Rig {
    fn new() -> Option<Self> {
        Self::with_limits(wgpu::Limits::default())
    }

    fn with_limits(limits: wgpu::Limits) -> Option<Self> {
        let (device, queue) = crate::gpu::format_tests::software_device_with(limits)?;
        Some(Self::on(device, queue))
    }

    fn on(device: wgpu::Device, queue: wgpu::Queue) -> Self {
        let output = output_format(FORMAT).unwrap();
        let health = Arc::new(GpuHealth::default());
        let max_dimension = device.limits().max_texture_dimension_2d;
        Self {
            pool: TargetPool::new(&device, FORMAT, output, Default::default()),
            meshes: MeshStore::new(&device, Arc::clone(&health)),
            textures: TextureStore::new(&device, max_dimension, health),
            pass: ScenePass::new(FORMAT),
            device,
            queue,
        }
    }

    fn mesh(&mut self, mesh: &MeshData) -> MeshHandle {
        let budget = ResourceBudget::default();
        self.meshes
            .create(&self.device, &self.queue, budget, mesh)
            .unwrap()
    }

    fn texture(&mut self, image: &DecodedImage) -> TextureHandle {
        let budget = ResourceBudget::default();
        self.textures
            .create(&self.device, &self.queue, budget, image)
            .unwrap()
    }

    /// Lập kế hoạch một khung có một ô 3D mà lớp chính đọc, kiểm kế hoạch, vẽ ô đó và đọc ảnh về.
    fn draw(&mut self, samples: u32, clear: [f64; 4], scene: &Scene<'_>) -> Drawn {
        let (drawn, errors) = with_frame_scopes(&self.device.clone(), || {
            self.draw_unscoped(samples, clear, scene)
        });
        assert_eq!(errors, Default::default());
        drawn
    }

    fn draw_unscoped(&mut self, samples: u32, clear: [f64; 4], scene: &Scene<'_>) -> Drawn {
        let mut pins = FramePins::default();
        let mut plan = FramePlan::new();
        self.pool.begin_frame();
        let mut result = TargetDesc::viewport(SIZE, self.pool.output());
        result.usage = result.usage.union(TargetUsage::COPY_SRC);
        let cell = SceneCell {
            result,
            samples,
            clear,
            objects: scene.objects.len(),
        };
        let image = cell
            .plan(&mut plan, &self.device, &mut self.pool, &mut pins)
            .unwrap();
        plan.root(
            PlanPath::Direct,
            LayerIndex(1),
            [0.0; 4],
            vec![image],
            SIZE,
            None,
        );
        plan.validate(&PlanEnv {
            surface: TargetDesc::viewport(SIZE, self.pool.output()),
            scene_valid: false,
            pool: self.pool.book(),
            pins: &pins,
        })
        .expect("kế hoạch hợp lệ");

        let mut encoder = self.device.create_command_encoder(&Default::default());
        let frame = SceneFrame {
            device: &self.device,
            queue: &self.queue,
            pool: &self.pool,
            plan: &plan,
            meshes: &self.meshes,
            textures: &self.textures,
            timestamps: None,
        };
        let layout = self.textures.bind_layout();
        self.pass
            .ensure(&self.device, layout, samples, scene.objects);
        let encoded = self
            .pass
            .encode(&mut encoder, &frame, &plan.passes()[0], scene);
        let skipped = encoded.skipped;
        let TargetRef::Transient(id) = image else {
            panic!("ảnh của ô 3D là target tạm");
        };
        let view = self
            .pool
            .view(plan.transients()[usize::from(id.0)].slot)
            .clone();
        let stride = (SIZE.0 * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("scene3d readback"),
            size: u64::from(stride * SIZE.1),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            view.texture().as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(stride),
                    rows_per_image: None,
                },
            },
            view.texture().size(),
        );
        self.queue.submit([encoder.finish()]);
        let (sender, receiver) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = sender.send(r);
        });
        self.device
            .poll(wgpu::PollType::wait_indefinitely())
            .unwrap();
        receiver.recv().unwrap().unwrap();
        let bytes = buffer.slice(..).get_mapped_range().unwrap();
        let rows = bytes.chunks(stride as usize);
        let pixels = rows
            .flat_map(|row| row[..SIZE.0 as usize * 4].as_chunks::<4>().0.to_vec())
            .collect();
        let target_bytes = self.pool.bytes();
        self.pool.end_frame(Instant::now, pins);
        Drawn {
            pixels,
            skipped,
            target_bytes,
        }
    }
}

fn samples_of(mode: Mode) -> u32 {
    mode.count() as u32
}

fn draw_case(rig: &mut Rig, case: &Case, mode: Mode) -> Drawn {
    let handles: Vec<_> = case.meshes.iter().map(|m| rig.mesh(m)).collect();
    let pictures: Vec<_> = (0..case.objects.len())
        .map(|i| {
            let picture = case.picture(i)?;
            let texture = ObjectTexture::new(rig.texture(&picture.image));
            Some(
                texture
                    .with_sampling(picture.sampling)
                    .with_wrap(picture.wrap),
            )
        })
        .collect();
    let objects: Vec<_> = case
        .objects
        .iter()
        .zip(pictures)
        .map(|(&(mesh, model, color), texture)| SceneObject {
            mesh: handles[mesh],
            model: model.to_cols_array_2d(),
            color,
            texture,
        })
        .collect();
    let scene = Scene {
        camera: &case.camera,
        light: &case.light,
        objects: &objects,
    };
    rig.draw(samples_of(mode), case.clear, &scene)
}

#[test]
fn the_gpu_draws_what_the_cpu_reference_draws() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    let mut wrong = Vec::new();
    for case in cases().into_iter().chain(textured_cases()) {
        for mode in Mode::ALL {
            let drawn = draw_case(&mut rig, &case, mode);
            assert_eq!(drawn.skipped, 0);
            let result = case.compare(mode, &drawn.pixels);
            println!(
                "MEASURED scene3d {} {mode:?}: có vật {}, không chắc {}, sai {}",
                case.name,
                result.covered,
                result.uncertain,
                result.failures.len()
            );
            assert!(result.within_gate());
            if let Some(first) = result.failures.first() {
                wrong.push((case.name, mode, result.failures.len(), *first));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// Cảnh một màu cho mỗi vật: chỉ có ánh sáng nền.
fn draw_flat(rig: &mut Rig, samples: u32, objects: &[SceneObject]) -> Drawn {
    let camera = Camera::look_at(Vec3::Z * 4.0, Vec3::ZERO, Vec3::Y, 0.8, 0.1, 100.0).unwrap();
    let light = Light {
        to_light: [0.0, 0.0, 1.0],
        diffuse: 0.0,
        ambient: 1.0,
    };
    let scene = Scene {
        camera: &camera,
        light: &light,
        objects,
    };
    rig.draw(samples, [0.0; 4], &scene)
}

const RED: [f64; 3] = [1.0, 0.0, 0.0];
const GREEN: [f64; 3] = [0.0, 1.0, 0.0];

#[test]
fn of_two_coincident_objects_the_first_wins_everywhere() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    let mesh = rig.mesh(&cube(1.0));
    let model = (Mat4::from_rotation_y(0.5) * Mat4::from_rotation_x(0.3)).to_cols_array_2d();
    let object = |color| SceneObject {
        mesh,
        model,
        color,
        texture: None,
    };
    for samples in [1, 4] {
        for (first, second, channel) in [(RED, GREEN, 0), (GREEN, RED, 1)] {
            let drawn = draw_flat(&mut rig, samples, &[object(first), object(second)]);
            let covered = drawn.pixels.iter().filter(|p| p[3] > 0);
            assert!(covered.clone().count() > 300);
            assert!(
                covered.clone().all(|p| p[1 - channel] == 0),
                "{samples} mẫu"
            );
        }
    }
}

#[test]
fn unusable_objects_are_skipped_and_counted_and_the_rest_is_drawn() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    let mesh = rig.mesh(&cube(1.0));
    let dead = rig.mesh(&cube(1.0));
    rig.meshes.destroy(dead).unwrap();
    let good = SceneObject {
        mesh,
        model: Mat4::IDENTITY.to_cols_array_2d(),
        color: GREEN,
        texture: None,
    };
    let mut projective = Mat4::IDENTITY;
    projective.x_axis.w = 0.1;
    let with = |model: Mat4| SceneObject {
        model: model.to_cols_array_2d(),
        color: RED,
        ..good
    };
    let objects = [
        with(Mat4::from_scale(Vec3::splat(f32::NAN))),
        with(projective),
        // Hữu hạn, nhưng tích với ma trận camera tràn `f32`.
        with(Mat4::from_scale(Vec3::splat(f32::MAX))),
        SceneObject {
            mesh: dead,
            color: RED,
            ..good
        },
        good,
    ];
    let mixed = draw_flat(&mut rig, 4, &objects);
    let alone = draw_flat(&mut rig, 4, &[good]);
    assert_eq!((mixed.skipped, alone.skipped), (4, 0));
    assert!(mixed.pixels == alone.pixels);
    assert!(alone.pixels.contains(&[0, 255, 0, 255]));
}

/// Ảnh `side`×`side` là bàn cờ trắng đen, ô `square` texel.
fn checkers(side: u32, square: u32) -> DecodedImage {
    let texels = (0..side).flat_map(|y| (0..side).map(move |x| (x, y)));
    let texels = texels.flat_map(|(x, y)| {
        let white = (x / square + y / square).is_multiple_of(2);
        let value = if white { 255 } else { 0 };
        [value, value, value, 255]
    });
    DecodedImage::from_rgba8(side, side, texels.collect()).unwrap()
}

/// QĐ-15: bàn cờ ô 2 texel, 6,8 texel mỗi pixel, ra xám gần đều. Một mẫu mỗi pixel thì ra từ đen tới trắng.
#[test]
fn a_picture_seen_from_far_away_is_averaged() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    let mesh = rig.mesh(&with_quad_uvs(&cube(1.0), 0.0, 1.0));
    let texture = ObjectTexture::new(rig.texture(&checkers(256, 2)));
    let object = SceneObject {
        mesh,
        model: Mat4::IDENTITY.to_cols_array_2d(),
        color: [1.0; 3],
        texture: Some(texture),
    };
    for samples in [1, 4] {
        let drawn = draw_flat(&mut rig, samples, &[object]);
        // Mặt trước của khối phủ 37,8 pixel quanh tâm đích.
        for y in 8..40 {
            for x in 16..48 {
                let pixel = drawn.pixels[(y * SIZE.0 + x) as usize];
                // Xám tuyến tính 0,5 là 188.
                let gray = pixel[..3].iter().all(|c| c.abs_diff(188) <= 12);
                assert!(gray, "{samples} mẫu ({x}, {y}): {pixel:?}");
            }
        }
    }
}

/// QĐ-15, từng pixel: số mẫu tính riêng cho mỗi chiều, và các mẫu rải đều quanh tâm pixel. Tường nhìn thẳng nên bước uv là hằng
/// số, mọi phần cứng tính đạo hàm như nhau.
#[test]
fn a_shrunk_picture_averages_evenly_spaced_samples_around_the_pixel() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    const SIDE: u32 = 64;
    // Mỗi kênh là sóng tam giác chu kỳ 16 texel: dời mẫu một texel đổi 15 mã.
    let wave = |v: u32| (110 + 15 * (v % 16).min(16 - v % 16)) as u8;
    let texels = (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (x, y)));
    let texels = texels.flat_map(|(x, y)| [wave(x), wave(y), wave(x + y), 255]);
    let picture = Picture {
        image: DecodedImage::from_rgba8(SIDE, SIDE, texels.collect()).unwrap(),
        sampling: ImageSampling::Linear,
        wrap: TextureWrap::Repeat,
    };
    let texture = ObjectTexture::new(rig.texture(&picture.image));
    // `draw_flat`: camera cách tường 4, góc mở 0,8.
    let pixel = 8.0 * 0.4_f64.tan() / f64::from(SIZE.1);
    let centre = DVec2::new(f64::from(SIZE.0), f64::from(SIZE.1)) / 2.0;
    // Bước sang pixel phải và pixel dưới, tính bằng texel, cùng số mẫu của mỗi chiều.
    for (right, down, taps) in [
        ([7.6, 0.5], [-0.3, 1.5], [4, 1]),
        ([1.5, -0.3], [0.5, 7.6], [1, 4]),
        ([2.0, 2.2], [-3.9, 3.6], [2, 3]),
        ([14.0, 1.0], [0.4, 11.0], [4, 4]),
    ] {
        let (right, down) = (DVec2::from_array(right), DVec2::from_array(down));
        let uv = |p: DVec2| (right * p.x + down * p.y) / f64::from(SIDE);
        let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0_f32]];
        let uvs = corners.map(|[x, y]| {
            let at = DVec2::new(f64::from(x), -f64::from(y)) / pixel + centre;
            uv(at).as_vec2().to_array()
        });
        let positions = corners.map(|[x, y]| [x, y, 0.0]).to_vec();
        let mesh = MeshData::new(positions, vec![[0.0, 0.0, 1.0]; 4], vec![0, 1, 2, 0, 2, 3]);
        let mesh = mesh.unwrap().with_uvs(uvs.to_vec()).unwrap();
        let object = SceneObject {
            mesh: rig.mesh(&mesh),
            model: Mat4::IDENTITY.to_cols_array_2d(),
            color: [1.0; 3],
            texture: Some(texture),
        };
        for samples in [1, 4] {
            let drawn = draw_flat(&mut rig, samples, &[object]);
            // Tường phủ 28 pixel quanh tâm đích.
            for (x, y) in (12..36).flat_map(|y| (20..44).map(move |x| (x, y))) {
                // Cạnh chung của hai tam giác: ở 4 mẫu, `centroid` dời điểm lấy về phần mỗi tam giác phủ.
                if x + y + 1 == (SIZE.0 + SIZE.1) / 2 {
                    continue;
                }
                let at = DVec2::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                let spread = |i: u32, n: u32| (f64::from(i) + 0.5) / f64::from(n) - 0.5;
                let mut sum = DVec3::ZERO;
                for (i, j) in (0..taps[1]).flat_map(|j| (0..taps[0]).map(move |i| (i, j))) {
                    let step = DVec2::new(spread(i, taps[0]), spread(j, taps[1]));
                    sum += picture.at(uv(at + step));
                }
                let mean = (sum / f64::from(taps[0] * taps[1])).to_array();
                let want = mean.map(|c| (linear_to_srgb(c) * 255.0).round() as u8);
                let got = drawn.pixels[(y * SIZE.0 + x) as usize];
                let close = want.iter().zip(got).all(|(w, g)| w.abs_diff(g) <= 2);
                assert!(
                    close,
                    "{taps:?} {samples} mẫu ({x}, {y}): {got:?} khác {want:?}"
                );
            }
        }
    }
}

/// Vật có ảnh mà lưới không có toạ độ ảnh, hay ảnh đã huỷ, của kho khác: bỏ và đếm. Vật không ảnh và vật có ảnh tốt vẫn vẽ.
#[test]
fn objects_whose_picture_cannot_be_drawn_are_skipped_and_counted() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    let plain = rig.mesh(&cube(0.5));
    let mapped = rig.mesh(&with_quad_uvs(&cube(0.5), 0.0, 1.0));
    let image = checkers(4, 4);
    let [good, dead] = [(); 2].map(|()| rig.texture(&image));
    rig.textures.destroy(dead).unwrap();
    let health = Arc::new(GpuHealth::default());
    let mut other = TextureStore::new(&rig.device, 64, health);
    let budget = ResourceBudget::default();
    let foreign = other
        .create(&rig.device, &rig.queue, budget, &image)
        .unwrap();
    let object = |mesh, x: f32, texture: Option<TextureHandle>| SceneObject {
        mesh,
        model: Mat4::from_translation(Vec3::X * x).to_cols_array_2d(),
        color: GREEN,
        texture: texture.map(ObjectTexture::new),
    };
    // Lưới có toạ độ mà vật không có ảnh thì vẽ màu đặc.
    let drawable = [object(mapped, -1.0, None), object(mapped, 1.0, Some(good))];
    let mut all = vec![
        object(plain, 0.0, Some(good)),
        object(mapped, 0.0, Some(dead)),
        object(mapped, 0.0, Some(foreign)),
    ];
    all.splice(1..1, drawable);
    for samples in [1, 4] {
        let mixed = draw_flat(&mut rig, samples, &all);
        let alone = draw_flat(&mut rig, samples, &drawable);
        assert_eq!((mixed.skipped, alone.skipped), (3, 0), "{samples} mẫu");
        assert!(mixed.pixels == alone.pixels, "{samples} mẫu");
        assert!(alone.pixels.contains(&[0, 255, 0, 255]));
    }
}

#[test]
fn an_empty_scene_is_only_the_background() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    for samples in [1, 4] {
        let drawn = draw_flat(&mut rig, samples, &[]);
        assert!(drawn.pixels.iter().all(|p| *p == [0; 4]));
    }
}

#[test]
fn a_cell_costs_the_bytes_of_the_budget_table() {
    // ADR 0020 QĐ-6: 36 byte mỗi pixel ở 4 mẫu, 8 byte ở 1 mẫu.
    let _gpu = crate::gpu::test_gpu();
    for (samples, per_pixel) in [(1, 8), (4, 36)] {
        let Some(mut rig) = Rig::new() else { return };
        let drawn = draw_flat(&mut rig, samples, &[]);
        assert_eq!(
            drawn.target_bytes,
            per_pixel * u64::from(SIZE.0) * u64::from(SIZE.1)
        );
    }
}

#[test]
fn a_cell_that_does_not_fit_the_plan_is_an_error() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    // Ô 4 mẫu cần ba target; kế hoạch chỉ nhận hai.
    let mut plan = FramePlan::limited(Some(2));
    let mut pins = FramePins::default();
    rig.pool.begin_frame();
    let cell = SceneCell {
        result: TargetDesc::viewport(SIZE, rig.pool.output()),
        samples: 4,
        clear: [0.0; 4],
        objects: 0,
    };
    let planned = cell.plan(&mut plan, &rig.device, &mut rig.pool, &mut pins);
    assert_eq!(
        planned,
        Err(SceneTargetError::Declare(DeclareError::TooMany))
    );
    assert!(plan.passes().is_empty());
    rig.pool.end_frame(Instant::now, pins);
}

#[test]
fn a_scene_whose_records_exceed_the_device_buffer_limit_is_refused_before_the_gpu_sees_it() {
    let _gpu = crate::gpu::test_gpu();
    let limits = wgpu::Limits {
        max_buffer_size: 1 << 16,
        ..wgpu::Limits::default()
    };
    let Some(mut rig) = Rig::with_limits(limits) else {
        return;
    };
    // 144 byte mỗi vật: 455 vật là 65.520 byte, 456 vật là 65.664 byte.
    let object = SceneObject {
        mesh: rig.mesh(&cube(1.0)),
        model: Mat4::IDENTITY.to_cols_array_2d(),
        color: GREEN,
        texture: None,
    };
    let full = draw_flat(&mut rig, 1, &[object; 455]);
    assert_eq!(full.skipped, 0);
    assert!(full.pixels.contains(&[0, 255, 0, 255]));

    for objects in [456, usize::MAX] {
        let mut plan = FramePlan::new();
        let mut pins = FramePins::default();
        rig.pool.begin_frame();
        let cell = SceneCell {
            result: TargetDesc::viewport(SIZE, rig.pool.output()),
            samples: 1,
            clear: [0.0; 4],
            objects,
        };
        let planned = cell.plan(&mut plan, &rig.device, &mut rig.pool, &mut pins);
        assert_eq!(planned, Err(SceneTargetError::TooManyObjects));
        // Từ chối trước khi khai gì, nên kế hoạch vẫn dùng được cho phần 2D.
        assert!(plan.transients().is_empty() && plan.passes().is_empty());
        rig.pool.end_frame(Instant::now, pins);
    }
}

/// Lưới phẳng ở đúng trần, 2²² đỉnh và 2²² tam giác, phủ hình vuông [-1, 1]² ở z = 0.
fn largest_mesh() -> MeshData {
    use crate::graphics::scene3d::{MAX_MESH_TRIANGLES, MAX_MESH_VERTICES};
    const SIDE: u32 = 2048;
    let at = |i: u32| i as f32 / (SIDE - 1) as f32 * 2.0 - 1.0;
    let positions: Vec<_> = (0..SIDE * SIDE)
        .map(|i| [at(i % SIDE), at(i / SIDE), 0.0])
        .collect();
    assert_eq!(positions.len(), MAX_MESH_VERTICES);
    let cells = (0..SIDE - 1).flat_map(|y| (0..SIDE - 1).map(move |x| y * SIDE + x));
    let indices: Vec<u32> = cells
        .flat_map(|a| [a, a + 1, a + SIDE + 1, a, a + SIDE + 1, a + SIDE])
        .take(3 * MAX_MESH_TRIANGLES)
        .collect();
    let normals = vec![[0.0, 0.0, 1.0]; positions.len()];
    let mesh = MeshData::new(positions, normals, indices).unwrap();
    assert_eq!(mesh.triangles().len(), MAX_MESH_TRIANGLES);
    mesh
}

/// Lưới ở đúng trần (ADR 0020 QĐ-4): tạo được trên device giới hạn mặc định và vẽ được. Chạy tay: tốn khoảng 0,5 GB RAM.
#[test]
#[ignore = "lưới 144 MiB"]
fn the_largest_mesh_can_be_created_and_drawn() {
    let _gpu = crate::gpu::test_gpu();
    let Some(mut rig) = Rig::new() else { return };
    let mesh = largest_mesh();
    let handle = rig.mesh(&mesh);
    assert_eq!(rig.meshes.status(handle).unwrap(), MeshStatus::Ready);
    assert_eq!(rig.meshes.bytes(), 144 << 20);
    let object = SceneObject {
        mesh: handle,
        model: Mat4::IDENTITY.to_cols_array_2d(),
        color: RED,
        texture: None,
    };
    let drawn = draw_flat(&mut rig, 4, &[object]);
    let covered = drawn.pixels.iter().filter(|p| p[0] == 255).count();
    println!("MEASURED scene3d lưới ở trần: {covered} pixel");
    assert!(covered > 300);
}

/// Bản ghi viết bằng `glam`: cùng công thức với `record`.
fn glam_record(
    view_proj: glam::DMat4,
    model: Mat4,
    light: &Light3d,
    color: [f64; 3],
) -> Option<[f32; RECORD_FLOATS]> {
    if !(model.is_finite() && model.row(3) == glam::Vec4::W) {
        return None;
    }
    let model = model.as_dmat4();
    let clip = (view_proj * model).as_mat4();
    if !clip.is_finite() {
        return None;
    }
    let linear = glam::DMat3::from_mat4(model);
    let normals = [
        linear.y_axis.cross(linear.z_axis),
        linear.z_axis.cross(linear.x_axis),
        linear.x_axis.cross(linear.y_axis),
    ];
    let largest = normals.map(|c| c.abs().max_element());
    let largest = largest.into_iter().fold(0.0, f64::max);
    let scale = if largest > 0.0 { 1.0 / largest } else { 0.0 };
    let to_light = Vec3::from(light.to_light).as_dvec3().normalize_or_zero();

    let mut out = Vec::from(clip.to_cols_array());
    for normal in normals {
        out.extend((normal * scale).as_vec3().extend(0.0).to_array());
    }
    out.extend(color.map(|c| c as f32));
    out.push(light.diffuse);
    out.extend(to_light.as_vec3().to_array());
    out.push(light.ambient);
    Some(out.try_into().unwrap())
}

/// Thứ GPU nhận được cho mỗi vật trùng từng bit với công thức viết bằng `glam`, và cùng những vật bị bỏ.
#[test]
fn records_match_the_same_formula_in_glam_bit_for_bit() {
    let mut numbers = Numbers::new(7);
    let (mut kept, mut refused, mut flat) = (0, 0, 0);
    let mesh = crate::graphics::scene3d::tests::handle(0);
    for _ in 0..20_000 {
        let eye = Vec3::from([(); 3].map(|()| numbers.tame() as f32));
        let Ok(camera) = Camera::look_at(eye, Vec3::ZERO, Vec3::Y, 0.8, 0.1, 100.0) else {
            continue;
        };
        let view_proj = camera
            .view_proj((1 + numbers.below(3000) as u32, 700))
            .unwrap();
        let mut model = numbers.matrix32();
        if numbers.below(4) > 0 {
            for (i, column) in model.iter_mut().enumerate() {
                column[3] = if i == 3 { 1.0 } else { 0.0 };
            }
        }
        if numbers.below(8) == 0 {
            // Vật bẹp thành đoạn thẳng hay điểm: pháp tuyến nào cũng bằng 0, không được chia cho 0.
            model[1] = [0.0; 4];
            model[2] = if numbers.below(2) == 0 {
                model[0]
            } else {
                [0.0; 4]
            };
        }
        let light = Light3d::new([(); 3].map(|()| numbers.tame() as f32), 0.75, 0.25);
        let color = [0.1, 0.6, 1.0];
        let object = SceneObject {
            mesh,
            model,
            color,
            texture: None,
        };
        let got = record(&view_proj, &object, &light.light());
        let model = Mat4::from_cols_array_2d(&model);
        let want = glam_record(view_proj.into(), model, &light, color);
        assert_eq!(got.is_some(), want.is_some(), "{model}");
        match got.zip(want) {
            Some((got, want)) => {
                assert_same32(&got, &want);
                kept += 1;
                flat += usize::from(got[16..28] == [0.0; 12]);
            }
            None => refused += 1,
        }
    }
    assert!(
        kept > 1000 && refused > 1000 && flat > 500,
        "{kept}, {refused}, {flat}"
    );
}
