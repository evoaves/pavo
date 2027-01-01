//! API 3D (ADR 0020) nhìn từ ngoài crate: phần không cần GPU. Ảnh mẫu ở `image.rs`; vòng đời lưới và bộ đếm ở test đơn vị của
//! `headless` và `offscreen`.

use std::sync::Arc;

use pavo_engine::Error;
use pavo_engine::display_list::{DisplayList, ImageSampling, Primitive};
use pavo_engine::geometry::{Color, Point, Rect, Size};
use pavo_engine::graphics::image::DecodedImage;
use pavo_engine::graphics::texture::TextureHandle;
use pavo_engine::graphics::{
    Camera3d, Light3d, MeshData, MeshHandle, Object3d, ObjectTexture, Scene3dPrimitive, TextureWrap,
};
use pavo_engine::offscreen::{OffscreenConfig, OffscreenRenderer};

const UP: [f32; 3] = [0.0, 1.0, 0.0];

fn triangle(indices: Vec<u32>) -> Result<MeshData, Error> {
    let corners = vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    MeshData::new(corners, vec![[0.0, 0.0, 1.0]; 3], indices)
}

fn camera(eye: [f32; 3], fov_y: f32) -> Result<Camera3d, Error> {
    Camera3d::new(eye, [0.0; 3], UP, fov_y, 0.1, 100.0)
}

/// Chuỗi của `Error::InvalidScene` trong `result`.
fn refusal<T: std::fmt::Debug>(result: Result<T, Error>) -> String {
    match result {
        Err(Error::InvalidScene(detail)) => detail,
        other => panic!("không phải InvalidScene: {other:?}"),
    }
}

/// QĐ-7: lỗi lưới và lỗi camera dùng chung một biến thể; chữ nói cái nào sai và vì sao.
#[test]
fn a_refused_mesh_or_camera_is_an_invalid_scene_that_says_why() {
    assert!(triangle(vec![0, 1, 2]).is_ok());
    let detail = refusal(triangle(vec![0, 1, 3]));
    assert!(detail.starts_with("mesh index 3"), "{detail}");
    assert!(refusal(triangle(vec![0, 1])).starts_with("mesh "));
    let empty = MeshData::new(Vec::new(), Vec::new(), Vec::new());
    assert!(refusal(empty).starts_with("mesh "));

    assert!(camera([0.0, 0.0, 3.0], 0.8).is_ok());
    let detail = refusal(camera([0.0; 3], 0.8));
    assert!(detail.starts_with("camera eye"), "{detail}");
    assert!(refusal(camera([0.0, 0.0, 3.0], f32::NAN)).contains("fov_y"));

    let shown = Error::InvalidScene("mesh is bad".into()).to_string();
    assert_eq!(shown, "invalid 3D scene: mesh is bad");
}

/// Toạ độ ảnh: một cặp cho mỗi đỉnh, hữu hạn; chữ của lỗi nói sai gì.
#[test]
fn texture_coordinates_are_checked_like_the_mesh() -> Result<(), Error> {
    let mesh = triangle(vec![0, 1, 2])?;
    assert!(mesh.clone().with_uvs(vec![[0.0, 1.0]; 3]).is_ok());
    let detail = refusal(mesh.clone().with_uvs(vec![[0.0, 1.0]; 2]));
    assert_eq!(detail, "mesh has 3 positions but 2 uvs");
    let detail = refusal(mesh.with_uvs(vec![[0.0, 0.0], [0.0, f32::NAN], [0.0, 0.0]]));
    assert!(detail.starts_with("mesh uv 1 "), "{detail}");
    Ok(())
}

/// Ảnh trên vật dựng và sửa được từ ngoài crate; mặc định lọc tuyến tính và lặp, vật mới không có ảnh.
#[test]
fn an_object_takes_a_texture_from_outside_the_crate() {
    fn paint(mesh: MeshHandle, texture: TextureHandle) -> Object3d {
        let plain = Object3d::new(mesh, Color::WHITE);
        assert_eq!(plain.texture, None);
        let mut image = ObjectTexture::new(texture);
        assert_eq!(image.sampling, ImageSampling::Linear);
        assert_eq!(image.wrap, TextureWrap::Repeat);
        assert_eq!(image.wrap, TextureWrap::default());
        image = image.with_sampling(ImageSampling::Nearest);
        plain.with_texture(image.with_wrap(TextureWrap::Clamp))
    }
    let mut r = match OffscreenRenderer::new(OffscreenConfig::new().with_prefer_software(true)) {
        Ok(renderer) => renderer,
        Err(e @ Error::NoAdapter(_)) if std::env::var_os("PAVO_REQUIRE_GPU").is_none() => {
            eprintln!("SKIPPED: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let mesh = triangle(vec![0, 1, 2]).unwrap();
    let mesh = r.create_mesh(&mesh).unwrap();
    let image = DecodedImage::from_rgba8(1, 1, vec![255; 4]).unwrap();
    let texture = r.create_texture(&image).unwrap();
    let object = paint(mesh, texture);
    let shown = object.texture.unwrap();
    assert_eq!(shown.texture, texture);
    assert_eq!(shown.sampling, ImageSampling::Nearest);
    assert_eq!(shown.wrap, TextureWrap::Clamp);
}

/// Cảnh dựng được từ ngoài crate, sửa được qua trường công khai, và đi vào danh sách vẽ. Nền mặc định trong suốt.
#[test]
fn a_scene_is_built_and_edited_from_outside_the_crate() -> Result<(), Error> {
    let cell = Rect::new(Point::new(10.0, 10.0), Size::new(80.0, 60.0));
    let light = Light3d::new([0.0, 1.0, 1.0], 0.75, 0.25);
    let objects: Vec<Object3d> = Vec::new();
    let mut scene = Scene3dPrimitive::new(cell, camera([0.0, 0.0, 3.0], 0.8)?, light, objects);
    assert_eq!(scene.background.a, 0.0);
    assert!(scene.objects.is_empty());
    scene.camera = camera([3.0, 0.0, 0.0], 0.8)?;
    scene.light.diffuse = 0.5;
    let shared = scene.clone().with_background(Color::BLACK);
    assert!(Arc::ptr_eq(&shared.objects, &scene.objects));
    assert_ne!(shared, scene);

    let mut list = DisplayList::new();
    list.push(Primitive::Scene3d(scene.clone()));
    match list.iter().next() {
        Some(Primitive::Scene3d(kept)) => assert_eq!(*kept, scene),
        other => panic!("{other:?}"),
    }
    Ok(())
}
