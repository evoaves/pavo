//! A 3D model with a picture on it, in a `Canvas`. Drag to turn it, scroll to come closer, and change it with a button.
//!
//! Run: `cargo run -p pavo-sdk --example model`.
//!
//! The two models and their pictures are made here, so the example reads no file. An application that shows a file of its
//! own gives the corners, normals, texture coordinates and triangles that it read to `MeshData`. A large file is better
//! read on a thread that then calls `UiCx::proxy` to wake the application.
//!
//! The mesh and the texture belong to the application. It destroys the old ones when it shows another model, and creates
//! them again at `PlatformEvent::GpuRestored`, because a new GPU device has none of them.

use std::f32::consts::{PI, TAU};
use std::hash::{DefaultHasher, Hash, Hasher};

use pavo::app::{
    ButtonState, DecodedImage, EngineError, EventFlow, Msaa, PlatformEvent, PointerButton,
    ScrollDelta, TextureHandle, TextureStatus, UiCx,
};
use pavo::drawing::{
    Camera3d, DisplayList, Light3d, MeshData, MeshHandle, MeshStatus, Object3d, ObjectTexture,
    Point, RectPrimitive, Scene3dPrimitive,
};
use pavo::prelude::*;
use pavo::theme::Color;
use pavo::widgets::{Canvas, CanvasEvent, CanvasPaint};

/// How far the camera can be from the middle of the model.
pub const DISTANCE: (f32, f32) = (2.0, 12.0);
/// How far up and down it can look. Straight from above it would not know which way is up.
const PITCH: f32 = 1.5;
/// The turn for each dp that the pointer moves, in radians.
const TURN: f32 = 0.01;

/// What the widgets and the start can tell the application.
#[derive(Clone)]
pub enum Msg {
    /// Create the model. Sent once, at the start.
    Load,
    /// Show the other model.
    Next,
    /// The button went down here, in the canvas.
    Grab(Point),
    /// The pointer moved here while the button was down.
    Turn(Point),
    /// The button went up, or the canvas lost the pointer.
    Release,
    /// Come closer by this many steps of the wheel, or go away when it is negative.
    Zoom(f32),
}

/// The models of the example.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shape {
    /// Six sides, each with the whole picture.
    Cube,
    /// The picture goes once around it.
    Ball,
}

/// What the application owns on the GPU for one model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Model {
    /// What `UiCx::create_mesh` returned.
    pub mesh: MeshHandle,
    /// What `UiCx::create_texture` returned.
    pub texture: TextureHandle,
}

/// The place of the camera: around the model, above it, and away from it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    /// The angle around the model, in radians.
    pub yaw: f32,
    /// The angle above it, in radians.
    pub pitch: f32,
    /// The distance from its middle.
    pub distance: f32,
}

/// The state of the application.
pub struct Viewer {
    /// The model that is shown.
    pub shape: Shape,
    /// The model on the GPU, or why there is none.
    pub model: Result<Model, String>,
    /// Where the user looks from.
    pub view: View,
    /// Where the button went down, and the view at that moment.
    grabbed: Option<(Point, View)>,
}

impl Default for Viewer {
    fn default() -> Self {
        Self {
            shape: Shape::Cube,
            model: Err("loading".to_owned()),
            view: View {
                yaw: 0.6,
                pitch: 0.4,
                distance: 4.0,
            },
            grabbed: None,
        }
    }
}

impl Ui for Viewer {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Grab(at) => self.grabbed = Some((at, self.view)),
            Msg::Turn(to) => {
                // From the place of the press, so a move that got lost does no harm.
                if let Some((from, view)) = self.grabbed {
                    self.view.yaw = (view.yaw - (to.x - from.x) * TURN) % TAU;
                    self.view.pitch = (view.pitch + (to.y - from.y) * TURN).clamp(-PITCH, PITCH);
                }
            }
            Msg::Release => self.grabbed = None,
            Msg::Zoom(steps) => {
                let distance = self.view.distance * 0.9_f32.powf(steps);
                self.view.distance = distance.clamp(DISTANCE.0, DISTANCE.1);
            }
            Msg::Load | Msg::Next => {} // handled in `on_message`
        }
    }

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Load => self.load(cx),
            Msg::Next => {
                self.shape = match self.shape {
                    Shape::Cube => Shape::Ball,
                    Shape::Ball => Shape::Cube,
                };
                self.load(cx);
            }
            msg => self.update(msg),
        }
    }

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        match event {
            // The window has a new GPU device. The old mesh and the old texture are gone with the old one.
            PlatformEvent::GpuRestored => self.load(cx),
            PlatformEvent::TextureStatus {
                texture,
                status: TextureStatus::Failed(reason),
                ..
            } if self.model.as_ref().is_ok_and(|m| m.texture == *texture) => {
                self.replace(Err(format!("the GPU refused the picture: {reason:?}")), cx);
                cx.request_redraw();
            }
            _ => {}
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<Msg> {
        let (name, next) = match self.shape {
            Shape::Cube => ("A cube", "Show the ball"),
            Shape::Ball => ("A ball", "Show the cube"),
        };
        let status = match &self.model {
            Ok(_) => format!("{name}. Drag to turn it, scroll to come closer."),
            Err(reason) => format!("No model: {reason}"),
        };
        column([
            label(status).wrap(true).with_key("status"),
            self.canvas().accessible_name(name).with_key("model"),
            button(next, Msg::Next).with_key("next"),
        ])
        .fill()
        .padding(Insets::all(16.0))
        .gap(8.0)
    }
}

impl Viewer {
    fn canvas(&self) -> Element<Msg> {
        let (model, view) = (self.model.clone().ok(), self.view);
        // The painter runs again only when this number changes, so everything that it uses is in it. The handles are in it
        // too: after `GpuRestored` they are the only thing that is new.
        let mut key = DefaultHasher::new();
        let angles = [view.yaw, view.pitch, view.distance].map(f32::to_bits);
        (model, angles).hash(&mut key);

        let turning = self.grabbed.is_some();
        let canvas = Canvas::new(move |canvas| paint(model, view, canvas))
            .paint_key(key.finish())
            .focusable(false)
            .on_event(move |event| match event {
                CanvasEvent::PointerButton {
                    button: PointerButton::Primary,
                    state,
                    position,
                    ..
                } => Some(match state {
                    ButtonState::Pressed => Msg::Grab(position),
                    ButtonState::Released => Msg::Release,
                }),
                // The canvas gets the moves outside of it too, as long as the button is down.
                CanvasEvent::PointerMoved { position, .. } if turning => Some(Msg::Turn(position)),
                CanvasEvent::CaptureLost => Some(Msg::Release),
                CanvasEvent::Scroll { delta, .. } => steps(delta).map(Msg::Zoom),
                _ => None,
            });
        Element::canvas(canvas)
    }

    /// Creates the model of `shape` and lets go of the one before.
    fn load(&mut self, cx: &mut UiCx<'_>) {
        let created = create(self.shape, cx);
        self.replace(created, cx);
    }

    fn replace(&mut self, model: Result<Model, String>, cx: &mut UiCx<'_>) {
        if let Ok(old) = std::mem::replace(&mut self.model, model) {
            // After the loss of a GPU device these two are errors, which only say that the old ones are gone already.
            let _ = cx.destroy_mesh(old.mesh);
            let _ = cx.destroy_texture(old.texture);
        }
    }
}

/// The painter. It cannot report an error, so it leaves out what it cannot draw.
fn paint(model: Option<Model>, view: View, canvas: &CanvasPaint<'_>) -> DisplayList {
    let mut list = DisplayList::new();
    list.push_rect(RectPrimitive::new(canvas.rect, canvas.theme.colors.surface));
    // The camera goes around the model, which stays where it is.
    let (up, flat) = view.pitch.sin_cos();
    let (right, front) = view.yaw.sin_cos();
    let eye = [flat * right, up, flat * front].map(|part| part * view.distance);
    let camera = Camera3d::new(eye, [0.0; 3], [0.0, 1.0, 0.0], 0.8, 0.1, 100.0);
    if let (Some(model), Ok(camera)) = (model, camera) {
        // The light comes from the camera. White shows the picture as it is.
        let light = Light3d::new(eye, 0.7, 0.3);
        let object =
            Object3d::new(model.mesh, Color::WHITE).with_texture(ObjectTexture::new(model.texture));
        list.push_scene3d(Scene3dPrimitive::new(canvas.rect, camera, light, [object]));
    }
    list
}

/// The steps of a wheel. A touchpad reports a distance instead.
fn steps(delta: ScrollDelta) -> Option<f32> {
    match delta {
        ScrollDelta::Lines { y, .. } => Some(y),
        ScrollDelta::Points { y, .. } => Some(y / 40.0),
        _ => None,
    }
}

fn create(shape: Shape, cx: &mut UiCx<'_>) -> Result<Model, String> {
    let why = |error: EngineError| error.to_string();
    let picture = picture(shape).map_err(why)?;
    let mesh = cx.create_mesh(&mesh(shape).map_err(why)?).map_err(why)?;
    // No event says what the GPU thinks of a mesh.
    let refused = match cx.mesh_status(mesh) {
        Ok(MeshStatus::Failed(reason)) => Some(format!("the GPU refused the mesh: {reason:?}")),
        _ => None,
    };
    let texture = match refused {
        Some(reason) => Err(reason),
        None => cx.create_texture(&picture).map_err(why),
    };
    if texture.is_err() {
        let _ = cx.destroy_mesh(mesh);
    }
    Ok(Model {
        mesh,
        texture: texture?,
    })
}

fn mesh(shape: Shape) -> Result<MeshData, EngineError> {
    match shape {
        Shape::Cube => cube(),
        Shape::Ball => ball(),
    }
}

/// Every side has four corners of its own, because its normal and its part of the picture differ from those of the others.
fn cube() -> Result<MeshData, EngineError> {
    // For each side the way out of it, the way to its right and the way up.
    const SIDES: [[[f32; 3]; 3]; 6] = [
        [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]],
        [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
        [[0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0]],
        [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
    ];
    let (mut corners, mut normals, mut uvs, mut triangles) = (vec![], vec![], vec![], vec![]);
    for (side, [out, right, up]) in (0_u32..).zip(SIDES) {
        for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            corners.push([0, 1, 2].map(|i| 0.8 * (out[i] + x * right[i] + y * up[i])));
            normals.push(out);
            // The picture starts at its top left corner.
            uvs.push([(1.0 + x) / 2.0, (1.0 - y) / 2.0]);
        }
        triangles.extend([0, 1, 2, 0, 2, 3].map(|corner| side * 4 + corner));
    }
    MeshData::new(corners, normals, triangles)?.with_uvs(uvs)
}

/// Rings from the top to the bottom. The first and the last corner of a ring are at one place, at both ends of the picture.
fn ball() -> Result<MeshData, EngineError> {
    const RINGS: u32 = 24;
    const AROUND: u32 = 48;
    let (mut corners, mut uvs, mut triangles) = (vec![], vec![], vec![]);
    for ring in 0..=RINGS {
        for step in 0..=AROUND {
            let (u, v) = (step as f32 / AROUND as f32, ring as f32 / RINGS as f32);
            let (radius, height) = (v * PI).sin_cos();
            let (x, z) = (u * TAU).sin_cos();
            corners.push([radius * x, height, radius * z]);
            uvs.push([u, v]);
            if ring < RINGS && step < AROUND {
                let here = ring * (AROUND + 1) + step;
                let below = here + AROUND + 1;
                triangles.extend([here, below, below + 1, here, below + 1, here + 1]);
            }
        }
    }
    // On a ball with a radius of 1 the normal of a corner is its place.
    MeshData::new(corners.clone(), corners, triangles)?.with_uvs(uvs)
}

/// Squares in two colours.
fn picture(shape: Shape) -> Result<DecodedImage, EngineError> {
    let (colors, width, height) = match shape {
        Shape::Cube => ([[226, 150, 70, 255], [120, 70, 40, 255]], 64, 64),
        Shape::Ball => ([[240, 240, 240, 255], [40, 110, 200, 255]], 128, 64),
    };
    let squares = (0..height).flat_map(|y| (0..width).map(move |x| (x / 8 + y / 8) % 2));
    let rgba = squares.flat_map(|square| colors[square as usize]).collect();
    DecodedImage::from_rgba8(width, height, rgba)
}

/// The application with everything around its state.
pub fn application() -> Application<Viewer> {
    Application::new("Model", Viewer::default())
        .size(480.0, 480.0)
        // Smooth edges for the model.
        .msaa(Msaa::Auto)
        .on_start(Msg::Load)
}

fn main() -> Result<(), pavo::Error> {
    application().run()
}
