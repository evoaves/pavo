//! Lưới 3D qua `UiCx` và cảnh 3D trong canvas, không cần GPU: `FakeHost` và `Harness` với GPU giả lập.

use pavo_ui::app::{UiCx, UiHost};
use pavo_ui::components::Element;
use pavo_ui::engine::display_list::{DisplayList, Primitive};
use pavo_ui::engine::geometry::{Color, Size};
use pavo_ui::engine::graphics::image::DecodedImage;
use pavo_ui::engine::graphics::{
    Camera3d, Light3d, MeshData, MeshHandle, MeshStatus, Object3d, Scene3dPrimitive,
};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::engine::{Error, FrameOutcome};
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::{FakeHost, Harness, dump_display_list};
use pavo_ui::widgets::canvas::Canvas;

const WINDOW: Size = Size {
    width: 100.0,
    height: 80.0,
};

fn triangle() -> MeshData {
    let corners = vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    MeshData::new(corners, vec![[0.0, 0.0, 1.0]; 3], vec![0, 1, 2]).expect("mesh")
}

fn pixel() -> DecodedImage {
    DecodedImage::from_rgba8(1, 1, vec![255; 4]).expect("image")
}

#[derive(Clone)]
enum Msg {
    /// Lùi camera thêm 1.
    Back,
    /// Thay lưới bằng lưới mới rồi huỷ lưới cũ.
    Replace,
    Destroy,
}

/// App một cảnh: tạo lưới ở `Resized` đầu tiên và tạo lại ở `GpuRestored`.
struct Viewer {
    mesh: Option<MeshHandle>,
    distance: u8,
    /// Quên tạo lại lưới khi có GPU mới (lỗi của app mà `diagnostics` phải cho thấy).
    forgets: bool,
    log: Vec<String>,
}

impl Viewer {
    fn new(forgets: bool) -> Self {
        Self {
            mesh: None,
            distance: 4,
            forgets,
            log: Vec::new(),
        }
    }

    fn load(&mut self, cx: &mut UiCx<'_>) {
        match cx.create_mesh(&triangle()) {
            Ok(mesh) => {
                assert_eq!(cx.mesh_status(mesh), Ok(MeshStatus::Ready));
                self.mesh = Some(mesh);
            }
            Err(error) => self.log.push(format!("{error:?}")),
        }
    }
}

impl Ui for Viewer {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Back => self.distance += 1,
            Msg::Replace => {
                let old = self.mesh;
                self.load(cx);
                cx.destroy_mesh(old.expect("mesh")).expect("destroy");
            }
            Msg::Destroy => {
                let mesh = self.mesh.expect("mesh");
                cx.destroy_mesh(mesh).expect("destroy");
                let again = cx.destroy_mesh(mesh);
                assert!(matches!(again, Err(Error::InvalidHandle(_))), "{again:?}");
            }
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        match event {
            PlatformEvent::Resized { .. } => self.load(cx),
            PlatformEvent::GpuRestored if !self.forgets => {
                let old = self.mesh.expect("mesh");
                let dead = cx.mesh_status(old);
                assert!(matches!(dead, Err(Error::InvalidHandle(_))), "{dead:?}");
                self.load(cx);
            }
            PlatformEvent::Frame(FrameOutcome::GpuError(error)) => {
                self.log.push(format!("{error:?}"));
                let created = cx.create_mesh(&triangle());
                assert!(matches!(created, Err(Error::DeviceLost(_))), "{created:?}");
            }
            _ => {}
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<Msg> {
        let Some(mesh) = self.mesh else {
            return Element::label("no mesh");
        };
        let distance = f32::from(self.distance);
        let canvas = Canvas::new(move |canvas| {
            let camera = Camera3d::new(
                [0.0, 0.0, distance],
                [0.0; 3],
                [0.0, 1.0, 0.0],
                0.8,
                0.1,
                100.0,
            )
            .expect("camera");
            let light = Light3d::new([0.0, 0.0, 1.0], 0.8, 0.2);
            let objects = [Object3d::new(mesh, Color::WHITE)];
            let mut list = DisplayList::new();
            list.push_scene3d(Scene3dPrimitive::new(canvas.rect, camera, light, objects));
            list
        });
        Element::canvas(canvas.paint_key(key(&(mesh, self.distance))))
    }
}

fn key(value: &impl std::hash::Hash) -> u64 {
    use std::hash::{DefaultHasher, Hasher};
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// Cảnh 3D duy nhất trong khung.
fn scene(list: &DisplayList) -> Scene3dPrimitive {
    fn collect(list: &DisplayList, out: &mut Vec<Scene3dPrimitive>) {
        for primitive in list.iter_flat() {
            match primitive {
                Primitive::Scene3d(scene) => out.push(scene.clone()),
                Primitive::Clip(group) => collect(group.content(), out),
                _ => {}
            }
        }
    }
    let mut scenes = Vec::new();
    collect(list, &mut scenes);
    assert_eq!(scenes.len(), 1, "{}", dump_display_list(list));
    scenes.remove(0)
}

fn start(forgets: bool) -> Harness<Viewer> {
    Harness::builder(Viewer::new(forgets), WINDOW)
        .simulated_gpu(true)
        .start()
}

/// Host không cài các hàm lưới (mặc định của trait), hay không bật GPU giả lập, trả lỗi như với texture.
#[test]
fn a_host_without_a_renderer_refuses_meshes() {
    let mut gpu = FakeHost::new();
    gpu.set_simulated_gpu(true);
    let mesh = gpu.create_mesh(&triangle()).expect("mesh");

    let mut host = FakeHost::new();
    let created = host.create_mesh(&triangle());
    assert!(matches!(created, Err(Error::Device(_))), "{created:?}");
    let status = host.mesh_status(mesh);
    assert!(matches!(status, Err(Error::Device(_))), "{status:?}");
    let destroyed = host.destroy_mesh(mesh);
    assert!(matches!(destroyed, Err(Error::Device(_))), "{destroyed:?}");
    assert_eq!((host.live_meshes(), host.live_textures()), (0, 0));
}

#[test]
fn the_simulated_gpu_also_holds_textures() {
    let mut host = FakeHost::new();
    host.set_simulated_gpu(true);
    let texture = host.create_texture(&pixel()).expect("texture");
    assert!(host.max_texture_dimension().is_some());
    assert_eq!(host.update_texture(texture, (0, 0), &pixel()), Ok(()));
    assert_eq!(host.live_textures(), 1);
    assert_eq!(host.destroy_texture(texture), Ok(()));
    assert_eq!(host.live_textures(), 0);

    // Tắt rồi bật lại là một GPU khác.
    let old = host.create_mesh(&triangle()).expect("mesh");
    host.set_simulated_gpu(false);
    host.set_simulated_gpu(true);
    let status = host.mesh_status(old);
    assert!(matches!(status, Err(Error::InvalidHandle(_))), "{status:?}");
}

#[test]
fn a_mesh_lives_and_dies_through_the_ui_context() {
    let mut ui = start(false);
    assert_eq!(ui.host().live_meshes(), 1);
    let first = ui.app().mesh.expect("mesh");
    assert_eq!(scene(ui.render()).objects[0].mesh, first);

    ui.post([Msg::Replace]);
    let second = ui.app().mesh.expect("mesh");
    assert_ne!(first, second);
    assert_eq!(ui.host().live_meshes(), 1);
    assert_eq!(scene(ui.render()).objects[0].mesh, second);

    ui.post([Msg::Destroy]);
    assert_eq!(ui.host().live_meshes(), 0);
}

/// Khoá vẽ đổi theo camera thì khung sau có camera mới; khung không đổi gì giữ nguyên cảnh.
#[test]
fn a_new_camera_is_in_the_next_frame() {
    let mut ui = start(false);
    let before = scene(ui.render());
    assert_eq!(scene(ui.render()), before);
    ui.post([Msg::Back]);
    let after = scene(ui.presented().expect("frame"));
    assert_ne!(after.camera, before.camera);
    assert_eq!((after.rect, &after.objects), (before.rect, &before.objects));
}

#[test]
fn an_app_creates_its_meshes_again_when_the_gpu_is_back() {
    let mut ui = start(false);
    let old = ui.app().mesh.expect("mesh");

    ui.lose_gpu();
    assert_eq!(ui.app().log.len(), 1, "{:?}", ui.app().log);
    assert!(ui.app().log[0].starts_with("DeviceLost"));
    assert_eq!(ui.host().live_meshes(), 0);

    ui.restore_gpu();
    let new = ui.app().mesh.expect("mesh");
    assert_ne!(old, new);
    assert_eq!(ui.host().live_meshes(), 1);
    // Khung theo sau tự tới, không cần `render`.
    assert_eq!(scene(ui.presented().expect("frame")).objects[0].mesh, new);
    assert_eq!(ui.host().diagnostics().mesh_draws_skipped, 0);
}

/// Như cửa sổ: GPU đang mất thì không có khung nào, mọi yêu cầu vẽ gộp thành một khung sau `GpuRestored`. App tạo lại lưới đúng
/// chỗ thì không bị tính là bỏ vật, kể cả khi test ép một khung giữa lúc mất.
#[test]
fn frames_wait_while_the_gpu_is_lost() {
    let mut ui = start(false);
    let frames = ui.draw_count();
    ui.lose_gpu().post([Msg::Back]).post([Msg::Back]);
    assert_eq!(ui.draw_count(), frames, "a frame without a GPU");
    ui.restore_gpu();
    assert_eq!(ui.draw_count(), frames + 1);
    let shown = scene(ui.presented().expect("frame"));
    assert_eq!(Some(shown.objects[0].mesh), ui.app().mesh);
    assert_eq!(ui.host().mesh_draws_skipped(), 0);

    ui.lose_gpu().render();
    ui.restore_gpu();
    assert_eq!(ui.host().mesh_draws_skipped(), 0);
}

/// App quên tạo lại: vật bị bỏ và được đếm, như bộ vẽ thật.
#[test]
fn a_dead_mesh_is_counted_in_the_diagnostics() {
    let mut ui = start(true);
    ui.render();
    assert_eq!(ui.host().diagnostics().mesh_draws_skipped, 0);
    ui.lose_gpu().restore_gpu();
    let skipped = ui.host().diagnostics().mesh_draws_skipped;
    assert!(skipped > 0);
    ui.render();
    assert_eq!(ui.host().diagnostics().mesh_draws_skipped, skipped + 1);
}

/// Không bật GPU giả lập thì `Harness` chạy như trước: tạo lưới là lỗi, và app phải vẽ được khi thiếu nó.
#[test]
fn without_the_simulated_gpu_a_mesh_is_refused() {
    let ui = Harness::new(Viewer::new(false), WINDOW);
    assert_eq!(ui.app().mesh, None);
    assert!(ui.app().log[0].starts_with("Device("), "{:?}", ui.app().log);
}

#[test]
fn the_dump_names_a_scene() {
    let mut ui = start(false);
    let painted = dump_display_list(ui.render());
    let line = "scene3d 0.00,0.00 100.00x80.00 bg=#00000000 objects=1\n";
    assert!(painted.contains(line), "{painted}");
}
