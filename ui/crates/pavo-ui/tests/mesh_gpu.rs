//! Test GPU của cảnh 3D trong canvas: lưới có ảnh tạo qua `UiCx`, vẽ bằng bộ vẽ phần mềm của engine trên vòng `headless` thật.
//! Test tên `offscreen_*` cần adapter; thiếu thì in `SKIPPED` (với `PAVO_REQUIRE_GPU` là lỗi).

use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx};
use pavo_ui::components::Element;
use pavo_ui::engine::Error;
use pavo_ui::engine::display_list::DisplayList;
use pavo_ui::engine::geometry::{Color, Size};
use pavo_ui::engine::graphics::image::DecodedImage;
use pavo_ui::engine::graphics::texture::TextureHandle;
use pavo_ui::engine::graphics::{
    Camera3d, Light3d, MeshData, MeshHandle, MeshStatus, Object3d, ObjectTexture, Scene3dPrimitive,
};
use pavo_ui::engine::headless::{HeadlessConfig, HeadlessRunner, InputScript, TimeMode};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::widgets::canvas::Canvas;

fn skip(reason: &str) {
    assert!(
        std::env::var_os("PAVO_REQUIRE_GPU").is_none(),
        "PAVO_REQUIRE_GPU đã đặt nhưng không có adapter GPU: {reason}"
    );
    eprintln!("SKIPPED: không có adapter GPU ({reason})");
}

/// Hình vuông cạnh 2 quay mặt về +Z.
fn square() -> MeshData {
    let corners = vec![
        [-1.0, -1.0, 0.0],
        [1.0, -1.0, 0.0],
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
    ];
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    MeshData::new(corners, vec![[0.0, 0.0, 1.0]; 4], vec![0, 1, 2, 0, 2, 3])
        .and_then(|mesh| mesh.with_uvs(uvs))
        .expect("mesh")
}

struct Viewer {
    model: Option<(MeshHandle, TextureHandle)>,
    /// Khoảng cách camera. Gần thì hình vuông phủ cả góc canvas, xa thì chỉ còn ở giữa.
    distance: f32,
    log: Arc<Mutex<Vec<String>>>,
}

impl Viewer {
    fn load(&mut self, cx: &mut UiCx<'_>) -> Result<(), Error> {
        let green = DecodedImage::from_rgba8(1, 1, vec![0, 255, 0, 255])?;
        let (mesh, texture) = (cx.create_mesh(&square())?, cx.create_texture(&green)?);
        assert_eq!(cx.mesh_status(mesh), Ok(MeshStatus::Ready));
        self.model = Some((mesh, texture));
        Ok(())
    }

    fn note(&self, line: impl Into<String>) {
        self.log.lock().expect("log").push(line.into());
    }
}

impl Ui for Viewer {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> Element<()> {
        let Some((mesh, texture)) = self.model else {
            return Element::column(Vec::new());
        };
        let distance = self.distance;
        let canvas = Canvas::new(move |canvas| {
            let up = [0.0, 1.0, 0.0];
            let camera = Camera3d::new([0.0, 0.0, distance], [0.0; 3], up, 0.8, 0.1, 100.0);
            let light = Light3d::new([0.0, 0.0, 1.0], 0.0, 1.0);
            let object =
                Object3d::new(mesh, Color::WHITE).with_texture(ObjectTexture::new(texture));
            let scene =
                Scene3dPrimitive::new(canvas.rect, camera.expect("camera"), light, [object]);
            let mut list = DisplayList::new();
            list.push_scene3d(scene.with_background(Color::rgb(0.0, 0.0, 1.0)));
            list
        });
        let mut key = DefaultHasher::new();
        (mesh, texture, distance.to_bits()).hash(&mut key);
        Element::canvas(canvas.paint_key(key.finish()))
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        match event {
            PlatformEvent::Resized { .. } => {
                if let Err(error) = self.load(cx) {
                    self.note(format!("{error:?}"));
                    cx.exit();
                    return EventFlow::Continue;
                }
                cx.set_timer_after(Duration::from_millis(100))
                    .expect("timer");
            }
            PlatformEvent::Timer(_) => {
                self.distance = 10.0;
                cx.request_redraw();
            }
            PlatformEvent::GpuRestored => {
                let (mesh, _) = self.model.expect("model");
                let dead = cx.mesh_status(mesh);
                assert!(matches!(dead, Err(Error::InvalidHandle(_))), "{dead:?}");
                self.note("restored");
                self.load(cx).expect("load again");
            }
            _ => {}
        }
        EventFlow::Continue
    }
}

/// Khung đầu có ảnh của lưới, camera lùi ra thì góc canvas đổi sang nền, và sau khi GPU mất rồi có lại thì cảnh còn nguyên
/// nhờ app tạo lại trong `GpuRestored`.
#[test]
fn offscreen_a_canvas_draws_a_textured_mesh_and_survives_a_gpu_loss() {
    let log = Arc::new(Mutex::new(Vec::new()));
    let app = Viewer {
        model: None,
        distance: 1.5,
        log: Arc::clone(&log),
    };
    let config = HeadlessConfig::new(Size::new(40.0, 40.0))
        .with_prefer_software(true)
        .with_time(TimeMode::Virtual)
        .with_duration(Some(Duration::from_secs(1)));
    let script = InputScript::new()
        .with_gpu_loss(Duration::from_millis(500))
        .expect("script");
    let mut seen: Vec<([u8; 4], [u8; 4])> = Vec::new();
    let mut frames_after_loss = 0;
    let run = HeadlessRunner::new(config)
        .with_script(script)
        .run(UiApp::new(app), |frame| {
            seen.push((frame.pixel(20, 20), frame.pixel(2, 2)));
            frames_after_loss += usize::from(!log.lock().expect("log").is_empty());
        });
    let notes = log.lock().expect("log").clone();
    if let Some(reason) = notes.iter().find(|line| line.contains("NoAdapter")) {
        return skip(reason);
    }
    run.expect("headless");
    assert_eq!(notes, ["restored"]);
    assert!(frames_after_loss > 0, "không có khung sau khi GPU có lại");
    seen.dedup();
    let (green, blue) = ([0, 255, 0, 255], [0, 0, 255, 255]);
    assert_eq!(seen, [(green, green), (green, blue)]);
}
