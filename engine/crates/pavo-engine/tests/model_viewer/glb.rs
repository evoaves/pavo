//! Test bộ đọc `.glb`. Mọi tệp mẫu được dựng tại chỗ từ chuỗi JSON và byte, không lấy mô hình của ai.

use std::rc::Rc;

use glam::{Mat4, Vec3};
use pavo_engine::display_list::ImageSampling;
use pavo_engine::graphics::TextureWrap;

use super::viewer::glb::{Limits, LoadError, Part, load, load_with};
use super::viewer::orbit::Orbit;
use super::viewer::pick::{Mesh, Object, pick, scene_bounds};

/// Hình vuông cạnh 1 trong mặt XY, nhìn từ +Z thấy ngược chiều kim đồng hồ.
const QUAD: [[f32; 3]; 4] = [
    [0.0, 0.0, 0.0],
    [1.0, 0.0, 0.0],
    [1.0, 1.0, 0.0],
    [0.0, 1.0, 0.0],
];
const INDICES: [u16; 6] = [0, 1, 2, 0, 2, 3];

const DOC: &str = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0]}],"nodes":[{"mesh":0}],
"meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"indices":2}]}],
"buffers":[{"byteLength":108}],
"bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":48},
{"buffer":0,"byteOffset":96,"byteLength":12}],
"accessors":[{"bufferView":0,"componentType":5126,"count":4,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
{"bufferView":1,"componentType":5126,"count":4,"type":"VEC3"},
{"bufferView":2,"componentType":5123,"count":6,"type":"SCALAR"}]}"#;

fn floats(values: &[[f32; 3]]) -> Vec<u8> {
    values
        .iter()
        .flatten()
        .flat_map(|v| v.to_le_bytes())
        .collect()
}

fn quad_bin() -> Vec<u8> {
    let mut bin = floats(&QUAD);
    bin.extend(floats(&[[0.0, 0.0, 1.0]; 4]));
    bin.extend(INDICES.iter().flat_map(|i| i.to_le_bytes()));
    bin
}

/// Đóng gói `.glb`: đầu tệp 12 byte, khối JSON, khối BIN (bỏ khi rỗng), mỗi khối đệm cho đủ bội 4.
fn glb(json: &str, bin: &[u8]) -> Vec<u8> {
    let mut chunks = Vec::new();
    for (kind, data, pad) in [(b"JSON", json.as_bytes(), b' '), (b"BIN\0", bin, 0)] {
        if data.is_empty() {
            continue;
        }
        let len = data.len().next_multiple_of(4);
        chunks.extend((len as u32).to_le_bytes());
        chunks.extend(kind);
        chunks.extend(data);
        chunks.resize(chunks.len() + len - data.len(), pad);
    }
    let mut file = b"glTF".to_vec();
    file.extend(2u32.to_le_bytes());
    file.extend((12 + chunks.len() as u32).to_le_bytes());
    file.extend(chunks);
    file
}

/// `DOC` với một đoạn được thay. Đoạn cũ phải có thật, để test không xanh giả.
fn doc(from: &str, to: &str) -> String {
    assert!(DOC.contains(from), "DOC không có {from}");
    DOC.replacen(from, to, 1)
}

fn quad(json: &str) -> Result<Vec<Part>, LoadError> {
    load(&glb(json, &quad_bin()))
}

/// Lỗi của một tệp bị từ chối (`Part` không so sánh được).
fn refused(result: Result<Vec<Part>, LoadError>) -> LoadError {
    result.expect_err("tệp phải bị từ chối")
}

fn one(json: &str, bin: &[u8]) -> Part {
    let parts = load(&glb(json, bin)).expect("tệp hợp lệ");
    assert_eq!(parts.len(), 1);
    parts[0].clone()
}

#[test]
fn a_quad_becomes_one_mesh() {
    let part = one(DOC, &quad_bin());
    assert_eq!(part.shape.positions, QUAD);
    assert_eq!(part.shape.normals, [[0.0, 0.0, 1.0]; 4]);
    assert_eq!(part.shape.indices, [0, 1, 2, 0, 2, 3]);
    assert_eq!(part.transform, Mat4::IDENTITY);
    assert_eq!(part.base_color, [1.0; 4]);
}

#[test]
fn node_transforms_compose_and_instances_share_one_mesh() {
    let json = doc(
        r#""nodes":[{"mesh":0}]"#,
        r#""nodes":[{"mesh":0,"translation":[1,0,0],"children":[1]},{"mesh":0,"scale":[2,2,2]}]"#,
    );
    let parts = quad(&json).unwrap();
    assert_eq!(parts.len(), 2);
    let at = |i: usize| parts[i].transform.transform_point3(Vec3::ONE);
    assert_eq!(at(0), Vec3::new(2.0, 1.0, 1.0));
    assert_eq!(at(1), Vec3::new(3.0, 2.0, 2.0));
    assert!(Rc::ptr_eq(&parts[0].shape, &parts[1].shape));
}

#[test]
fn a_node_matrix_is_read_by_columns() {
    let json = doc(
        r#"{"mesh":0}"#,
        r#"{"mesh":0,"matrix":[1,0,0,0, 0,1,0,0, 0,0,1,0, 5,6,7,1]}"#,
    );
    let part = one(&json, &quad_bin());
    assert_eq!(
        part.transform,
        Mat4::from_translation(Vec3::new(5.0, 6.0, 7.0))
    );
}

#[test]
fn the_material_gives_the_base_colour() {
    let json = doc(r#""indices":2"#, r#""indices":2,"material":0"#).replacen(
        r#""scene":0,"#,
        r#""scene":0,"materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.5,0.25,0,1]}}],"#,
        1,
    );
    assert_eq!(one(&json, &quad_bin()).base_color, [0.5, 0.25, 0.0, 1.0]);
}

#[test]
fn indices_may_be_bytes_words_or_absent() {
    for (kind, width) in [(5121, 1), (5125, 4)] {
        let mut bin = quad_bin()[..96].to_vec();
        bin.extend(
            INDICES
                .iter()
                .flat_map(|&i| u32::from(i).to_le_bytes()[..width].to_vec()),
        );
        let json = doc("5123", &kind.to_string())
            .replace(
                r#""byteLength":12}"#,
                &format!(r#""byteLength":{}}}"#, 6 * width),
            )
            .replace("108", &bin.len().to_string());
        assert_eq!(one(&json, &bin).shape.indices, [0, 1, 2, 0, 2, 3]);
    }
    // Không có `indices`: ba đỉnh liền nhau là một tam giác.
    let json = doc(r#","indices":2"#, "").replace(r#""count":4"#, r#""count":3"#);
    assert_eq!(one(&json, &quad_bin()).shape.indices, [0, 1, 2]);
}

#[test]
fn interleaved_attributes_follow_the_stride() {
    let mut bin = Vec::new();
    for p in QUAD {
        bin.extend(floats(&[p, [0.0, 0.0, 1.0]]));
    }
    bin.extend(&quad_bin()[96..]);
    let json = doc(
        r#"{"buffer":0,"byteOffset":0,"byteLength":48},{"buffer":0,"byteOffset":48,"byteLength":48}"#,
        r#"{"buffer":0,"byteLength":96,"byteStride":24},{"buffer":0,"byteLength":96,"byteStride":24}"#,
    )
    .replace(
        r#"{"bufferView":1,"#,
        r#"{"bufferView":1,"byteOffset":12,"#,
    );
    let part = one(&json, &bin);
    assert_eq!(part.shape.positions, QUAD);
    assert_eq!(part.shape.normals, [[0.0, 0.0, 1.0]; 4]);
}

#[test]
fn missing_normals_are_computed_flat_and_degenerate_triangles_are_dropped() {
    // Tam giác thứ hai là (0, 0, 0): diện tích 0.
    let mut bin = quad_bin();
    bin[102..].copy_from_slice(&[0; 6]);
    let part = one(&doc(r#","NORMAL":1"#, ""), &bin);
    assert_eq!(part.shape.positions, QUAD[..3]);
    assert_eq!(part.shape.normals, [[0.0, 0.0, 1.0]; 3]);
    assert_eq!(part.shape.indices, [0, 1, 2]);

    bin[96..].copy_from_slice(&[0; 12]);
    let error = refused(load(&glb(&doc(r#","NORMAL":1"#, ""), &bin)));
    assert_eq!(
        error,
        LoadError::Mesh("mesh has no vertices or no triangles".into())
    );
}

#[test]
fn winding_is_turned_to_match_the_normals() {
    // Pháp tuyến hướng −Z trong khi thứ tự đỉnh cho mặt +Z (ADR 0020 QĐ-2: bộ đọc tệp sửa chiều đỉnh).
    let mut bin = quad_bin();
    bin[48..96].copy_from_slice(&floats(&[[0.0, 0.0, -1.0]; 4]));
    let part = one(DOC, &bin);
    assert_eq!(part.shape.indices, [0, 2, 1, 0, 3, 2]);
}

#[test]
fn a_loaded_part_can_be_picked() {
    let json = doc(r#"{"mesh":0}"#, r#"{"mesh":0,"translation":[-0.5,-0.5,0]}"#);
    let part = one(&json, &quad_bin());
    let shape = &part.shape;
    let mesh = Mesh::new(shape.positions.clone(), shape.indices.clone()).unwrap();
    let object = Object {
        mesh: &mesh,
        transform: part.transform.to_cols_array_2d(),
    };
    let bounds = scene_bounds(&[object]).unwrap();
    let view = Orbit::fit(bounds, (64, 64)).unwrap().view();
    // Lệch khỏi đường chéo chung của hai tam giác.
    let ray = view.ray(34.0, 33.0, (64, 64)).unwrap();
    let hit = pick(&[object], &ray).expect("tia giữa khung trúng hình vuông");
    assert_eq!((hit.object, hit.triangle), (0, 0));
    assert!(hit.point.z.abs() < 1e-6, "{}", hit.point);
}

#[test]
fn what_is_not_a_complete_glb_is_rejected() {
    let file = glb(DOC, &quad_bin());
    assert_eq!(refused(load(b"")), LoadError::NotGlb);
    assert_eq!(refused(load(DOC.as_bytes())), LoadError::NotGlb);
    for len in 0..file.len() {
        assert!(load(&file[..len]).is_err(), "cắt còn {len} byte");
    }
    // Độ dài trong đầu tệp nhỏ hơn chính đầu tệp.
    let mut short = file.clone();
    for length in 0..12u32 {
        short[8..12].copy_from_slice(&length.to_le_bytes());
        assert_eq!(refused(load(&short)), LoadError::NotGlb, "length {length}");
    }
}

#[test]
fn references_outside_the_document_are_rejected() {
    for (from, to) in [
        (r#""POSITION":0"#, r#""POSITION":9"#),
        (r#""NORMAL":1"#, r#""NORMAL":9"#),
        (r#""indices":2"#, r#""indices":9"#),
        (r#""bufferView":0"#, r#""bufferView":9"#),
        (r#""buffer":0"#, r#""buffer":9"#),
        (r#""nodes":[0]"#, r#""nodes":[9]"#),
        (r#"{"mesh":0}"#, r#"{"mesh":9}"#),
        (r#""scene":0"#, r#""scene":9"#),
    ] {
        match quad(&doc(from, to)) {
            Err(LoadError::Invalid(why)) => assert!(!why.is_empty(), "{to}"),
            result => panic!("{to}: {result:?}"),
        }
    }
}

#[test]
fn data_outside_the_binary_chunk_is_rejected() {
    for (from, to) in [
        (r#""count":4"#, r#""count":5"#),
        (r#""count":4"#, r#""count":4,"byteOffset":4"#),
        (r#""count":6"#, r#""count":7"#),
        (r#""byteOffset":96"#, r#""byteOffset":100"#),
        (r#""byteOffset":96"#, r#""byteOffset":18446744073709551615"#),
        (
            r#""count":6"#,
            r#""count":6,"byteOffset":18446744073709551615"#,
        ),
        (r#""byteLength":108"#, r#""byteLength":200"#),
        (r#""byteLength":48}"#, r#""byteLength":48,"byteStride":8}"#),
    ] {
        assert_eq!(refused(quad(&doc(from, to))), LoadError::Accessor, "{to}");
    }
    assert_eq!(refused(load(&glb(DOC, b""))), LoadError::Accessor);
}

#[test]
fn features_the_loader_does_not_read_are_refused() {
    for (from, to) in [
        (
            r#"{"byteLength":108}"#,
            r#"{"byteLength":108,"uri":"a.bin"}"#,
        ),
        (r#""indices":2"#, r#""indices":2,"mode":1"#),
        (
            r#""count":6"#,
            r#""count":6,"sparse":{"count":1,"indices":{"bufferView":2,"componentType":5123},"values":{"bufferView":0}}"#,
        ),
        (r#""componentType":5126"#, r#""componentType":5123"#),
        (r#""type":"VEC3"}"#, r#""type":"VEC2"}"#),
        (r#""componentType":5123"#, r#""componentType":5126"#),
    ] {
        match quad(&doc(from, to)) {
            Err(LoadError::Unsupported(why)) => assert!(!why.is_empty(), "{to}"),
            result => panic!("{to}: {result:?}"),
        }
    }
    let json = doc(
        r#""scene":0,"#,
        r#""scene":0,"extensionsUsed":["KHR_draco_mesh_compression"],"extensionsRequired":["KHR_draco_mesh_compression"],"#,
    );
    assert!(matches!(quad(&json), Err(LoadError::Invalid(_))));
}

#[test]
fn bad_geometry_and_bad_graphs_are_errors() {
    let mut bin = quad_bin();
    bin[106] = 200;
    let error = refused(load(&glb(DOC, &bin)));
    assert!(
        matches!(&error, LoadError::Mesh(why) if why.contains("200")),
        "{error}"
    );
    let mut bin = quad_bin();
    bin[..4].copy_from_slice(&f32::NAN.to_le_bytes());
    let error = refused(load(&glb(DOC, &bin)));
    assert!(
        matches!(&error, LoadError::Mesh(why) if why.contains("position 0")),
        "{error}"
    );
    for nodes in [
        r#"{"mesh":0,"children":[0]}"#,
        r#"{"mesh":0,"children":[1]},{"children":[0]}"#,
        r#"{"children":[1,1]},{"mesh":0}"#,
    ] {
        assert_eq!(
            refused(quad(&doc(r#"{"mesh":0}"#, nodes))),
            LoadError::NotATree,
            "{nodes}"
        );
    }
    for node in [
        r#"{"mesh":0,"matrix":[1,0,0,1, 0,1,0,0, 0,0,1,0, 0,0,0,1]}"#,
        r#"{"mesh":0,"translation":[1e39,0,0]}"#,
        r#"{"scale":[1e30,1e30,1e30],"children":[1]},{"mesh":0,"scale":[1e30,1e30,1e30]}"#,
    ] {
        assert_eq!(
            refused(quad(&doc(r#"{"mesh":0}"#, node))),
            LoadError::Transform,
            "{node}"
        );
    }
    assert_eq!(
        refused(quad(&doc(r#"{"mesh":0}"#, "{}"))),
        LoadError::NoGeometry
    );
}

#[test]
fn limits_stop_a_file_before_it_grows() {
    let file = glb(DOC, &quad_bin());
    let exact = Limits {
        file_bytes: file.len(),
        json_bytes: DOC.len().next_multiple_of(4),
        parts: 1,
        vertices: 4,
        triangles: 2,
        image_bytes: 0,
    };
    assert!(load_with(&file, &exact).is_ok());
    for limits in [
        Limits {
            file_bytes: file.len() - 1,
            ..exact
        },
        Limits {
            json_bytes: exact.json_bytes - 1,
            ..exact
        },
        Limits { parts: 0, ..exact },
        Limits {
            vertices: 3,
            ..exact
        },
        Limits {
            triangles: 1,
            ..exact
        },
    ] {
        assert_eq!(
            refused(load_with(&file, &limits)),
            LoadError::TooLarge,
            "{limits:?}"
        );
    }
    // Hai primitive trỏ cùng dữ liệu: trần tính trên cả mô hình, không phải từng lưới.
    let primitive = r#"{"attributes":{"POSITION":0,"NORMAL":1},"indices":2}"#;
    let twice = glb(
        &doc(primitive, &format!("{primitive},{primitive}")),
        &quad_bin(),
    );
    let roomy = Limits {
        file_bytes: twice.len(),
        json_bytes: twice.len(),
        parts: 2,
        vertices: 8,
        triangles: 4,
        image_bytes: 0,
    };
    assert_eq!(load_with(&twice, &roomy).unwrap().len(), 2);
    for limits in [
        Limits {
            vertices: 7,
            ..roomy
        },
        Limits {
            triangles: 3,
            ..roomy
        },
    ] {
        assert_eq!(
            refused(load_with(&twice, &limits)),
            LoadError::TooLarge,
            "{limits:?}"
        );
    }
}

#[test]
fn an_oversized_json_chunk_is_rejected_before_it_is_parsed() {
    let cap = Limits::DEFAULT.json_bytes;
    // Không phải JSON: `TooLarge` thay vì `Invalid` nghĩa là chưa giải mã.
    let junk = glb(&"x".repeat(cap + 1), &quad_bin());
    assert_eq!(refused(load(&junk)), LoadError::TooLarge);
    let at_cap = glb(
        &(DOC.to_owned() + &" ".repeat(cap - DOC.len())),
        &quad_bin(),
    );
    assert!(load(&at_cap).is_ok());
}

#[test]
fn no_single_byte_damage_makes_the_loader_panic() {
    let file = glb(DOC, &quad_bin());
    let mut damaged = file.clone();
    for at in 0..file.len() {
        let old = file[at];
        for new in [
            0,
            1,
            b'0',
            b'9',
            b'"',
            b'}',
            0x7f,
            0xff,
            old ^ 1,
            old ^ 0x80,
        ] {
            damaged[at] = new;
            let _ = load(&damaged);
        }
        damaged[at] = old;
    }
}

// ---- ảnh ----

/// Toạ độ ảnh của từng góc [`QUAD`].
const UVS: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
/// Hai texel, một trong nửa chừng.
const TEXELS: [u8; 8] = [200, 100, 50, 255, 10, 20, 30, 128];

fn png_file() -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, 2, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&TEXELS).unwrap();
    writer.finish().unwrap();
    file
}

/// Hình vuông có vật liệu mang ảnh `image`, toạ độ ảnh `uvs` ở view 3, ảnh ở view 4. `edit` sửa JSON trước khi đóng gói.
fn pictured(uvs: &[u8], image: &[u8], edit: impl Fn(String) -> String) -> Vec<u8> {
    let mut bin = quad_bin();
    bin.extend(uvs);
    let at = bin.len();
    bin.extend(image);
    let json = doc(
        r#""scene":0,"#,
        r#""scene":0,"materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.5,0.25,0,1],"baseColorTexture":{"index":0}}}],
"textures":[{"source":0}],"images":[{"bufferView":4,"mimeType":"image/png"}],"#,
    );
    let json = json
        .replace(r#""indices":2"#, r#""indices":2,"material":0"#)
        .replace(r#""NORMAL":1"#, r#""NORMAL":1,"TEXCOORD_0":3"#)
        .replace(
            r#""byteLength":12}"#,
            &format!(
                r#""byteLength":12}},{{"buffer":0,"byteOffset":108,"byteLength":{}}},{{"buffer":0,"byteOffset":{at},"byteLength":{}}}"#,
                uvs.len(),
                image.len()
            ),
        )
        .replace(
            r#""count":6,"type":"SCALAR"}"#,
            r#""count":6,"type":"SCALAR"},{"bufferView":3,"componentType":5126,"count":4,"type":"VEC2"}"#,
        )
        .replace(r#""byteLength":108}]"#, &format!(r#""byteLength":{}}}]"#, bin.len()));
    glb(&edit(json), &bin)
}

fn uv_bytes(uvs: &[[f32; 2]]) -> Vec<u8> {
    uvs.iter().flatten().flat_map(|v| v.to_le_bytes()).collect()
}

/// Phần duy nhất của tệp có ảnh PNG, JSON thay `from` bằng `to`.
fn pictured_part(from: &str, to: &str) -> Part {
    let file = pictured(&uv_bytes(&UVS), &png_file(), |json| {
        assert!(json.contains(from), "JSON không có {from}");
        json.replacen(from, to, 1)
    });
    let parts = load(&file).expect("tệp hợp lệ");
    assert_eq!(parts.len(), 1);
    parts[0].clone()
}

#[test]
fn an_embedded_png_lands_on_the_mesh() {
    let part = pictured_part("", "");
    assert_eq!(part.note, None);
    assert_eq!(part.base_color, [0.5, 0.25, 0.0, 1.0]);
    assert_eq!(part.shape.uvs, UVS);
    assert_eq!(part.shape.positions, QUAD);
    let picture = part.picture.expect("có ảnh");
    assert_eq!((picture.image.width(), picture.image.height()), (2, 1));
    assert_eq!(picture.sampling, ImageSampling::Linear);
    assert_eq!(picture.wrap, TextureWrap::Repeat);
    // Vật liệu mặc định là OPAQUE: alpha của ảnh không dùng.
    assert_eq!(picture.image.rgba(), [200, 100, 50, 255, 10, 20, 30, 255]);
}

#[test]
fn a_material_that_uses_alpha_keeps_the_alpha_of_its_image() {
    for mode in ["BLEND", "MASK"] {
        let to = format!(r#""materials":[{{"alphaMode":"{mode}","#);
        let part = pictured_part(r#""materials":[{"#, &to);
        assert_eq!(part.picture.unwrap().image.rgba(), TEXELS, "{mode}");
    }
}

#[test]
fn the_sampler_sets_filter_and_wrap() {
    let (near, repeat) = (ImageSampling::Nearest, TextureWrap::Repeat);
    for (sampler, sampling, wrap, noted) in [
        (r#""magFilter":9728"#, near, repeat, false),
        (
            r#""magFilter":9729,"minFilter":9984"#,
            ImageSampling::Linear,
            repeat,
            false,
        ),
        (
            r#""magFilter":9728,"wrapS":33071,"wrapT":33071"#,
            near,
            TextureWrap::Clamp,
            false,
        ),
        (r#""magFilter":9728,"wrapS":33071"#, near, repeat, true),
        (
            r#""magFilter":9728,"wrapS":33648,"wrapT":33648"#,
            near,
            repeat,
            true,
        ),
    ] {
        let to = format!(r#""samplers":[{{{sampler}}}],"textures":[{{"source":0,"sampler":0}}]"#);
        let part = pictured_part(r#""textures":[{"source":0}]"#, &to);
        let picture = part.picture.expect(sampler);
        assert_eq!(
            (picture.sampling, picture.wrap),
            (sampling, wrap),
            "{sampler}"
        );
        assert_eq!(part.note.is_some(), noted, "{sampler}: {:?}", part.note);
    }
}

/// Ảnh không đọc được thì vật hiện màu, kèm một câu nói vì sao; tệp không bị từ chối.
#[test]
fn an_image_that_cannot_be_read_leaves_the_colour_and_a_note() {
    let plain = |file: &[u8], case: &str| {
        let parts = load(file).unwrap_or_else(|e| panic!("{case}: {e}"));
        assert!(parts[0].picture.is_none(), "{case}");
        assert!(parts[0].shape.uvs.is_empty(), "{case}");
        assert_eq!(parts[0].base_color, [0.5, 0.25, 0.0, 1.0], "{case}");
        parts[0]
            .note
            .unwrap_or_else(|| panic!("{case}: không có câu nào"))
    };
    let uvs = uv_bytes(&UVS);
    let same = |json: String| json;
    let jpeg = [0xff, 0xd8, 0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F'];
    let png = png_file();
    let to_jpeg = |json: String| json.replace("image/png", "image/jpeg");
    for file in [pictured(&uvs, &jpeg, to_jpeg), pictured(&uvs, &jpeg, same)] {
        assert!(plain(&file, "JPEG").contains("JPEG"));
    }
    plain(&pictured(&uvs, &png[..png.len() / 2], same), "PNG cụt");
    plain(&pictured(&uvs, b"GIF89a", same), "loại khác");
    let edited = |from: &'static str, to: &'static str| {
        pictured(&uvs, &png, move |json| {
            assert!(json.contains(from), "JSON không có {from}");
            json.replacen(from, to, 1)
        })
    };
    let image = r#"{"bufferView":4,"mimeType":"image/png"}"#;
    plain(&edited(image, r#"{"uri":"wood.png"}"#), "ảnh rời");
    plain(&edited(image, "{}"), "ảnh không có nguồn");
    plain(&edited(r#","TEXCOORD_0":3"#, ""), "thiếu toạ độ");
    plain(
        &edited(r#"{"index":0}"#, r#"{"index":0,"texCoord":1}"#),
        "thiếu bộ toạ độ 1",
    );
    plain(
        &edited(r#""type":"VEC2""#, r#""type":"SCALAR""#),
        "toạ độ sai kiểu",
    );
    let broken = uv_bytes(&[[0.0, f32::NAN]; 4]);
    plain(&pictured(&broken, &png, same), "toạ độ NaN");

    let file = pictured(&uvs, &png, same);
    let limits = |image_bytes| Limits {
        image_bytes,
        ..Limits::DEFAULT
    };
    let parts = load_with(&file, &limits(7)).unwrap();
    assert!(parts[0].picture.is_none() && parts[0].note.is_some());
    assert!(load_with(&file, &limits(8)).unwrap()[0].picture.is_some());
    // Không ghi `mimeType` mà byte là PNG thì vẫn đọc.
    let parts = load(&edited(image, r#"{"bufferView":4}"#)).unwrap();
    assert!(parts[0].picture.is_some());
}

/// Ảnh hỏng cũng tốn công giải mã, nên cũng trừ vào trần: một tệp nhỏ không bắt được bộ đọc giải mã mãi.
#[test]
fn a_broken_image_uses_up_the_image_budget_too() {
    let good = png_file();
    let broken = &good[..good.len() / 2];
    let primitive = |material: u32| {
        format!(
            r#"{{"attributes":{{"POSITION":0,"NORMAL":1,"TEXCOORD_0":3}},"indices":2,"material":{material}}}"#
        )
    };
    let material = |texture: u32| {
        format!(r#"{{"pbrMetallicRoughness":{{"baseColorTexture":{{"index":{texture}}}}}}}"#)
    };
    // Vật đầu mang ảnh hỏng, vật sau mang ảnh tốt nằm ngay sau ảnh hỏng trong cùng khối.
    let images = [broken, &good].concat();
    let at = quad_bin().len() + uv_bytes(&UVS).len();
    let file = pictured(&uv_bytes(&UVS), &images, |json| {
        let whole = format!(r#""byteOffset":{at},"byteLength":{}}}"#, images.len());
        let split = format!(
            r#""byteOffset":{at},"byteLength":{}}},{{"buffer":0,"byteOffset":{},"byteLength":{}}}"#,
            broken.len(),
            at + broken.len(),
            good.len()
        );
        assert!(json.contains(&whole) && json.contains(&primitive(0)));
        json.replace(&whole, &split)
            .replace(&primitive(0), &format!("{},{}", primitive(0), primitive(1)))
            .replace(
                r#""materials":["#,
                &format!(r#""materials":[{},{},"#, material(0), material(1)),
            )
            .replace(
                r#""textures":[{"source":0}]"#,
                r#""textures":[{"source":0},{"source":1}]"#,
            )
            .replace(
                r#""images":[{"bufferView":4,"mimeType":"image/png"}]"#,
                r#""images":[{"bufferView":4},{"bufferView":5}]"#,
            )
    });
    let shown = |image_bytes| {
        let limits = Limits {
            image_bytes,
            ..Limits::DEFAULT
        };
        let parts = load_with(&file, &limits).unwrap();
        parts
            .iter()
            .map(|p| p.picture.is_some())
            .collect::<Vec<_>>()
    };
    // Mỗi ảnh ghi cỡ 2×1, tức 8 byte.
    assert_eq!(shown(16), [false, true]);
    assert_eq!(shown(15), [false, false]);
}

#[test]
fn image_coordinates_may_be_normalized_integers_of_another_set() {
    for (kind, width) in [(5121, 1), (5123, 2)] {
        let whole = UVS.iter().flatten();
        let uvs: Vec<u8> = whole
            .flat_map(|&v| vec![if v == 1.0 { 0xff } else { 0 }; width])
            .collect();
        let file = pictured(&uvs, &png_file(), |json| {
            json.replace(
                r#""componentType":5126,"count":4,"type":"VEC2""#,
                &format!(r#""componentType":{kind},"normalized":true,"count":4,"type":"VEC2""#),
            )
            .replace("TEXCOORD_0", "TEXCOORD_2")
            .replace(r#"{"index":0}"#, r#"{"index":0,"texCoord":2}"#)
        });
        let parts = load(&file).unwrap();
        assert_eq!(parts[0].note, None, "{kind}");
        assert_eq!(parts[0].shape.uvs, UVS, "{kind}");
    }
}

/// Không có pháp tuyến thì đỉnh được tách theo tam giác: toạ độ ảnh phải đi theo đúng góc của nó.
#[test]
fn flat_triangles_keep_the_image_coordinates_of_their_corners() {
    let part = pictured_part(r#""NORMAL":1,"#, "");
    assert!(part.picture.is_some());
    let corner = |i: u16| (QUAD[usize::from(i)], UVS[usize::from(i)]);
    let want: Vec<_> = INDICES.into_iter().map(corner).collect();
    let (positions, uvs) = (part.shape.positions.iter(), part.shape.uvs.iter());
    let got: Vec<_> = positions.copied().zip(uvs.copied()).collect();
    assert_eq!(got, want);
}

#[test]
fn objects_share_an_image_that_is_decoded_once() {
    let primitive =
        r#"{"attributes":{"POSITION":0,"NORMAL":1,"TEXCOORD_0":3},"indices":2,"material":0}"#;
    let file = pictured(&uv_bytes(&UVS), &png_file(), |json| {
        assert!(json.contains(primitive));
        json.replace(primitive, &format!("{primitive},{primitive}"))
    });
    let limits = Limits {
        image_bytes: 8,
        ..Limits::DEFAULT
    };
    let parts = load_with(&file, &limits).unwrap();
    let images: Vec<_> = parts.iter().map(|p| p.picture.as_ref().unwrap()).collect();
    assert_eq!(images.len(), 2);
    assert!(Rc::ptr_eq(&images[0].image, &images[1].image));
}

#[test]
fn no_single_byte_damage_of_a_pictured_file_makes_the_loader_panic() {
    let file = pictured(&uv_bytes(&UVS), &png_file(), |json| json);
    let mut damaged = file.clone();
    for at in 0..file.len() {
        let old = file[at];
        for new in [0, b'0', b'9', b'"', b'}', 0xff, old ^ 1, old ^ 0x80] {
            damaged[at] = new;
            let _ = load(&damaged);
        }
        damaged[at] = old;
    }
}
