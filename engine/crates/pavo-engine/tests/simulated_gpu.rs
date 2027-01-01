//! `SimulatedGpu` nhìn từ ngoài crate: cùng quy tắc tay cầm và cùng lỗi như bộ vẽ thật, không cần GPU.

use pavo_engine::Error;
use pavo_engine::display_list::{DisplayList, Primitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::graphics::{
    Camera3d, Light3d, MeshData, MeshStatus, Object3d, ObjectTexture, Scene3dPrimitive,
    SimulatedGpu,
};

fn triangle() -> MeshData {
    let corners = vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]];
    MeshData::new(corners, vec![[0.0, 0.0, 1.0]; 3], vec![0, 1, 2]).expect("mesh")
}

fn image(width: u32, height: u32) -> DecodedImage {
    let bytes = vec![255; width as usize * height as usize * 4];
    DecodedImage::from_rgba8(width, height, bytes).expect("image")
}

#[test]
fn a_destroyed_handle_and_one_of_another_gpu_are_invalid() {
    let mut gpu = SimulatedGpu::new();
    let mut other = SimulatedGpu::new();
    let mesh = gpu.create_mesh(&triangle()).expect("mesh");
    let foreign = other.create_mesh(&triangle()).expect("mesh");
    assert_ne!(mesh, foreign);
    assert_eq!(gpu.mesh_status(mesh), Ok(MeshStatus::Ready));
    assert!(matches!(
        gpu.mesh_status(foreign),
        Err(Error::InvalidHandle(_))
    ));

    assert_eq!(gpu.destroy_mesh(mesh), Ok(()));
    assert!(matches!(
        gpu.destroy_mesh(mesh),
        Err(Error::InvalidHandle(_))
    ));
    // Ô được dùng lại, nhưng tay cầm cũ không sống lại.
    let next = gpu.create_mesh(&triangle()).expect("mesh");
    assert_ne!(mesh, next);
    assert!(gpu.mesh_status(mesh).is_err());
    assert_eq!((gpu.live_meshes(), gpu.live_textures()), (1, 0));
}

#[test]
fn a_texture_update_has_to_fit() {
    let mut gpu = SimulatedGpu::new();
    let side = gpu.max_texture_dimension().expect("a limit");
    assert!(matches!(
        gpu.create_texture(&image(side + 1, 1)),
        Err(Error::InvalidSize(_))
    ));
    let texture = gpu.create_texture(&image(4, 2)).expect("texture");
    assert_eq!(gpu.update_texture(texture, (2, 1), &image(2, 1)), Ok(()));
    assert!(matches!(
        gpu.update_texture(texture, (3, 1), &image(2, 1)),
        Err(Error::InvalidSize(_))
    ));
    assert_eq!(gpu.destroy_texture(texture), Ok(()));
    assert!(matches!(
        gpu.update_texture(texture, (0, 0), &image(1, 1)),
        Err(Error::InvalidHandle(_))
    ));
}

/// Như cửa sổ: trong lúc mất, tạo là `DeviceLost` và huỷ là `Ok`; có lại thì mọi tay cầm cũ đã chết.
#[test]
fn a_loss_kills_every_handle() {
    let mut gpu = SimulatedGpu::new();
    let mesh = gpu.create_mesh(&triangle()).expect("mesh");
    let texture = gpu.create_texture(&image(1, 1)).expect("texture");

    gpu.lose();
    let lost = |error| matches!(error, Error::DeviceLost(_));
    assert!(gpu.create_mesh(&triangle()).is_err_and(lost));
    assert!(gpu.mesh_status(mesh).is_err_and(lost));
    assert!(gpu.create_texture(&image(1, 1)).is_err_and(lost));
    assert!(
        gpu.update_texture(texture, (0, 0), &image(1, 1))
            .is_err_and(lost)
    );
    assert_eq!(gpu.destroy_mesh(mesh), Ok(()));
    assert_eq!(gpu.destroy_texture(texture), Ok(()));
    assert_eq!(gpu.max_texture_dimension(), None);
    assert_eq!((gpu.live_meshes(), gpu.live_textures()), (0, 0));

    gpu.restore();
    let dead = |error| matches!(error, Error::InvalidHandle(_));
    assert!(gpu.mesh_status(mesh).is_err_and(dead));
    assert!(gpu.destroy_mesh(mesh).is_err_and(dead));
    assert!(gpu.destroy_texture(texture).is_err_and(dead));
    let again = gpu.create_mesh(&triangle()).expect("mesh");
    assert_ne!(again, mesh);

    // GPU không mất thì `restore` không đổi gì.
    gpu.restore();
    assert_eq!(gpu.mesh_status(again), Ok(MeshStatus::Ready));
}

#[test]
fn an_object_is_drawn_only_with_what_it_needs() {
    let mut gpu = SimulatedGpu::new();
    let plain = gpu.create_mesh(&triangle()).expect("mesh");
    let uvs = vec![[0.0, 1.0], [1.0, 1.0], [0.5, 0.0]];
    let mapped = triangle().with_uvs(uvs).expect("uvs");
    let mapped = gpu.create_mesh(&mapped).expect("mesh");
    let texture = gpu.create_texture(&image(1, 1)).expect("texture");
    let with_image =
        |mesh| Object3d::new(mesh, Color::WHITE).with_texture(ObjectTexture::new(texture));

    assert!(gpu.draws(&Object3d::new(plain, Color::WHITE)));
    assert!(gpu.draws(&with_image(mapped)));
    assert!(!gpu.draws(&with_image(plain)), "no texture coordinates");
    let broken = Object3d::new(plain, Color::WHITE).with_transform([[f32::NAN; 4]; 4]);
    assert!(!gpu.draws(&broken));

    gpu.destroy_texture(texture).expect("destroy");
    assert!(!gpu.draws(&with_image(mapped)), "a dead texture");
    gpu.lose();
    assert!(!gpu.draws(&Object3d::new(plain, Color::WHITE)));
}

#[test]
fn push_scene3d_adds_the_scene_on_top() {
    let mesh = SimulatedGpu::new().create_mesh(&triangle()).expect("mesh");
    let camera = Camera3d::new([0.0, 0.0, 4.0], [0.0; 3], [0.0, 1.0, 0.0], 0.8, 0.1, 100.0);
    let scene = Scene3dPrimitive::new(
        Rect::new(Point::new(1.0, 2.0), Size::new(30.0, 20.0)),
        camera.expect("camera"),
        Light3d::new([0.0, 1.0, 1.0], 0.8, 0.2),
        [Object3d::new(mesh, Color::WHITE)],
    );
    let mut list = DisplayList::new();
    list.push_scene3d(scene.clone());
    let mut expected = DisplayList::new();
    expected.push(Primitive::Scene3d(scene));
    assert_eq!(list, expected);
}
