//! Test vẽ glyph SVG trên tài liệu dựng tay: ghép tài liệu vào `PavoTestSvg.ttf` rồi rasterize glyph của U+E000.

use super::gzip_samples::{DYNAMIC, FIXED, STORED};
use crate::text::raster::GlyphBitmap;
use crate::text::{Raster, TextStyle, TextSystem};

const BASE: &[u8] = include_bytes!("../../../tests/fonts/PavoTestSvg.ttf");
/// Cỡ chữ: 1 em (1000 đơn vị) là 100 pixel.
const SIZE: f32 = 100.0;

/// `PavoTestSvg.ttf` với tài liệu `document` cho glyph 1.
fn font(document: &[u8]) -> Vec<u8> {
    let mut font = BASE.to_vec();
    font.resize(font.len().next_multiple_of(4), 0);
    let start = font.len();
    let len = u32::try_from(document.len()).unwrap();
    let mut table = vec![0, 0];
    table.extend(10_u32.to_be_bytes());
    table.extend([0; 4]);
    // Một bản ghi: glyph 1..=1, tài liệu ngay sau bản ghi.
    table.extend([0, 1, 0, 1, 0, 1]);
    table.extend(14_u32.to_be_bytes());
    table.extend(len.to_be_bytes());
    table.extend(document);
    let tables = usize::from(u16::from_be_bytes([font[4], font[5]]));
    let record = (0..tables)
        .map(|i| 12 + 16 * i)
        .find(|at| font[*at..].starts_with(b"SVG "))
        .unwrap();
    font[record + 8..record + 12].copy_from_slice(&u32::try_from(start).unwrap().to_be_bytes());
    font[record + 12..record + 16]
        .copy_from_slice(&u32::try_from(table.len()).unwrap().to_be_bytes());
    font.extend(table);
    font
}

fn raster(document: &[u8]) -> Raster {
    let mut system = TextSystem::with_font_data(font(document)).unwrap();
    let placed = system.layout("\u{E000}", &TextStyle::new(SIZE), 1.0);
    assert_eq!(placed.len(), 1);
    system.rasterize(placed[0].key)
}

/// `body` nằm trong glyph của một tài liệu có toạ độ là đơn vị font (gốc ở đường cơ sở, y hướng xuống).
fn wrapped(body: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink">{body}</svg>"#
    )
}

fn drawn(document: &[u8]) -> GlyphBitmap {
    match raster(document) {
        Raster::Color(bitmap) => bitmap,
        Raster::Mask(_) => panic!("hình đơn sắc: {}", String::from_utf8_lossy(document)),
        Raster::Empty => panic!("rỗng: {}", String::from_utf8_lossy(document)),
        Raster::Unsupported => panic!("bị từ chối: {}", String::from_utf8_lossy(document)),
    }
}

fn glyph(body: &str) -> GlyphBitmap {
    drawn(wrapped(&format!(r#"<g id="glyph1">{body}</g>"#)).as_bytes())
}

fn refused(document: &str) -> bool {
    matches!(raster(document.as_bytes()), Raster::Unsupported)
}

/// Pixel ở `(x, y)` tính từ bút, y hướng xuống; ngoài ảnh là trong suốt.
fn at(bitmap: &GlyphBitmap, x: i32, y: i32) -> [u8; 4] {
    let (x, y) = (x - bitmap.left, y + bitmap.top);
    let (w, h) = (bitmap.width as i32, bitmap.height as i32);
    if x < 0 || y < 0 || x >= w || y >= h {
        return [0; 4];
    }
    bitmap.data.as_chunks::<4>().0[(y * w + x) as usize]
}

#[track_caller]
fn near(got: [u8; 4], want: [u8; 4], tolerance: u8, what: &str) {
    let close = got
        .iter()
        .zip(want)
        .all(|(g, w)| g.abs_diff(w) <= tolerance);
    assert!(close, "{what}: {got:?}, cần {want:?}");
}

const NONE: [u8; 4] = [0; 4];
const RED: [u8; 4] = [255, 0, 0, 255];
const BLUE: [u8; 4] = [0, 0, 255, 255];
const GREEN: [u8; 4] = [0, 128, 0, 255];

#[test]
fn a_rectangle_is_drawn_in_font_units_from_the_baseline() {
    let bitmap = glyph(r#"<rect x="100" y="-700" width="500" height="600" fill="red"/>"#);
    assert_eq!((bitmap.left, bitmap.top), (10, 70));
    assert_eq!((bitmap.width, bitmap.height), (50, 60));
    assert!(bitmap.data.as_chunks::<4>().0.iter().all(|p| *p == RED));
}

#[test]
fn a_view_box_is_fitted_to_the_em_square() {
    // Khung nhìn là ô 1 em có góc trên trái ở bút; 10 đơn vị của viewBox là 1 em.
    let document =
        r#"<svg id="glyph1" viewBox="0 10 10 10"><rect y="10" width="5" height="2"/></svg>"#;
    let bitmap = drawn(document.as_bytes());
    assert_eq!((bitmap.left, bitmap.top), (0, 0));
    assert_eq!((bitmap.width, bitmap.height), (50, 20));
    // Khung dẹt: canh giữa theo chiều thừa.
    let document = r#"<svg id="glyph1" viewBox="0 0 10 5"><rect width="10" height="5"/></svg>"#;
    let bitmap = drawn(document.as_bytes());
    assert_eq!((bitmap.top, bitmap.width, bitmap.height), (-25, 100, 50));
}

#[test]
fn only_the_element_of_the_glyph_is_drawn_with_what_it_inherits() {
    let document = wrapped(
        r#"<rect width="900" height="900" fill="blue"/>
           <g fill="red" transform="translate(100 0)">
             <rect width="900" height="900" fill="blue"/>
             <g id="glyph1"><rect y="-100" width="100" height="100"/></g>
           </g>"#,
    );
    let bitmap = drawn(document.as_bytes());
    assert_eq!((bitmap.left, bitmap.width, bitmap.height), (10, 10, 10));
    assert_eq!(at(&bitmap, 15, -5), RED);
}

#[test]
fn every_path_command_is_followed() {
    // Cùng một ô vuông 10..50 viết bằng nhiều cách.
    for d in [
        "M100-500H500V-100H100Z",
        "m100,-500 400,0 0,400 -400,0z",
        "M100 -500h400v400h-400z",
        "M1e2-5E2L500-500 500-100 100-100",
        "M100-500C200-500 300-500 500-500S500-300 500-100Q300-100 100-100z",
        "M100-500l400 0l0 400l-4e2 0zm0 0z",
    ] {
        let bitmap = glyph(&format!(r#"<path fill="red" d="{d}"/>"#));
        for (x, y, want) in [
            (12, -48, RED),
            (48, -12, RED),
            (30, -30, RED),
            (8, -30, NONE),
        ] {
            assert_eq!(at(&bitmap, x, y), want, "{d} ở ({x}, {y})");
        }
    }
    // Nửa đĩa: cung viết liền cờ; `sweep` 1 đi theo chiều kim đồng hồ trên màn hình, tức qua phía trên.
    for (d, up) in [
        ("M100-300a200 200 0 01400 0z", true),
        ("M100-300A200,200,0,0,0,500,-300", false),
    ] {
        let bitmap = glyph(&format!(r#"<path fill="red" d="{d}"/>"#));
        let (above, below) = (at(&bitmap, 30, -45), at(&bitmap, 30, -15));
        assert_eq!(
            (above, below),
            if up { (RED, NONE) } else { (NONE, RED) },
            "{d}"
        );
    }
}

/// Điểm điều khiển phản chiếu chỉ có sau một đường cong cùng loại, và có ở cả lần lặp không ghi lại chữ lệnh.
#[test]
fn smooth_curves_reflect_only_a_curve_of_their_kind() {
    let cubic = super::path::path("M0 0C0 10 10 10 10 0S20-10 20 0 30 10 30 0").unwrap();
    let long = super::path::path("M0 0C0 10 10 10 10 0C10-10 20-10 20 0C20 10 30 10 30 0").unwrap();
    assert_eq!(format!("{cubic:?}"), format!("{long:?}"));
    let after_line = super::path::path("M0 0L10 0S20 10 20 0").unwrap();
    let long = super::path::path("M0 0L10 0C10 0 20 10 20 0").unwrap();
    assert_eq!(format!("{after_line:?}"), format!("{long:?}"));
}

#[test]
fn basic_shapes_cover_what_they_should() {
    for (body, inside, outside) in [
        (
            r#"<circle cx="300" cy="-300" r="200"/>"#,
            (30, -30),
            (12, -48),
        ),
        (
            r#"<ellipse cx="300" cy="-300" rx="200" ry="100"/>"#,
            (13, -30),
            (30, -45),
        ),
        (
            r#"<rect x="100" y="-500" width="400" height="400" rx="150"/>"#,
            (30, -48),
            (11, -49),
        ),
        (
            r#"<polygon points="100,-500 500,-500 100,-100"/>"#,
            (12, -45),
            (45, -15),
        ),
        (
            r#"<line x1="100" y1="-300" x2="500" y2="-300" stroke="black" stroke-width="100"/>"#,
            (30, -33),
            (30, -40),
        ),
    ] {
        let bitmap = glyph(body);
        assert_eq!(at(&bitmap, inside.0, inside.1), [0, 0, 0, 255], "{body}");
        assert_eq!(at(&bitmap, outside.0, outside.1), NONE, "{body}");
    }
}

#[test]
fn the_fill_rule_decides_whether_a_nested_square_is_a_hole() {
    let d = "M0-900H900V0H0zM300-600H600V-300H300z";
    for (rule, middle) in [("nonzero", RED), ("evenodd", NONE)] {
        let bitmap = glyph(&format!(r#"<path fill="red" fill-rule="{rule}" d="{d}"/>"#));
        assert_eq!(at(&bitmap, 45, -45), middle, "{rule}");
        assert_eq!(at(&bitmap, 10, -45), RED, "{rule}");
    }
}

#[test]
fn a_stroke_is_drawn_over_the_fill_and_follows_the_transform() {
    let bitmap = glyph(
        r#"<rect x="10" y="-60" width="50" height="50" transform="scale(10)"
            style="fill:red;stroke:blue;stroke-width:10"/>"#,
    );
    // Nét rộng 10 pixel nằm giữa cạnh ở x = 10.
    assert_eq!((bitmap.left, bitmap.width), (5, 60));
    assert_eq!(at(&bitmap, 7, -30), BLUE);
    assert_eq!(at(&bitmap, 13, -30), BLUE);
    assert_eq!(at(&bitmap, 30, -30), RED);
}

#[test]
fn colours_are_read_in_every_notation() {
    for (color, want) in [
        ("#f00", RED),
        ("#ff0000", RED),
        ("#FF000080", [128, 0, 0, 128]),
        ("rgb(255, 0, 0)", RED),
        ("rgb(100% 0% 0% / 50%)", [128, 0, 0, 128]),
        ("rgba(255,0,0,0.5)", [128, 0, 0, 128]),
        ("Green", GREEN),
        // Font không có bảng CPAL: dùng màu dự phòng.
        ("var(--color0, blue)", BLUE),
        // Không ai đặt `color`: "màu chữ" là xám cố định, như COLR.
        ("currentColor", [128, 128, 128, 255]),
    ] {
        let bitmap = glyph(&format!(
            r#"<rect width="900" height="900" fill="{color}"/>"#
        ));
        near(at(&bitmap, 45, 45), want, 1, color);
    }
    let bitmap =
        glyph(r#"<g color="blue"><rect width="900" height="900" fill="currentColor"/></g>"#);
    assert_eq!(at(&bitmap, 45, 45), BLUE);
}

#[test]
fn group_opacity_applies_once_to_overlapping_shapes() {
    let two = r#"<rect width="600" height="900" fill="red"/><rect x="300" width="600" height="900" fill="red"/>"#;
    let group = glyph(&format!(r#"<g opacity="0.5">{two}</g>"#));
    let each = glyph(&format!(r#"<g fill-opacity="0.5">{two}</g>"#));
    for x in [10, 45, 80] {
        near(at(&group, x, 45), [128, 0, 0, 128], 1, "cả nhóm");
    }
    near(at(&each, 45, 45), [191, 0, 0, 191], 1, "từng hình");
}

#[test]
fn gradients_follow_their_units_transform_and_inherited_stops() {
    let stops = r#"<linearGradient id="s"><stop offset="0" stop-color="red"/>
        <stop offset="100%" style="stop-color:blue"/></linearGradient>"#;
    for (name, gradient) in [
        (
            "theo hộp bao",
            r##"<linearGradient id="a" xlink:href="#s"/>"##,
        ),
        (
            "theo toạ độ",
            r##"<linearGradient id="a" href="#s" gradientUnits="userSpaceOnUse" x1="100" x2="900"/>"##,
        ),
        (
            "có biến đổi",
            r##"<linearGradient id="a" href="#s" gradientUnits="userSpaceOnUse" x1="0" x2="1" gradientTransform="translate(100) scale(800)"/>"##,
        ),
    ] {
        let bitmap = glyph(&format!(
            r#"<defs>{stops}{gradient}</defs><rect x="100" width="800" height="900" fill="url(#a)"/>"#
        ));
        near(at(&bitmap, 10, 45), RED, 6, name);
        near(at(&bitmap, 50, 45), [127, 0, 128, 255], 3, name);
        near(at(&bitmap, 89, 45), BLUE, 6, name);
    }
    // Hộp bao rất nhỏ trước khi phóng: hình học của gradient không được mất vì số quá nhỏ.
    let bitmap = glyph(&format!(
        r##"{stops}<radialGradient id="r" href="#s" r="0.5"/>
            <circle cx=".01" cy=".01" r=".01" transform="scale(45000)" fill="url(#r)"/>"##
    ));
    near(at(&bitmap, 45, 45), RED, 8, "tâm");
    near(at(&bitmap, 67, 45), [127, 0, 128, 255], 6, "nửa bán kính");
    near(at(&bitmap, 88, 45), BLUE, 12, "mép");
}

#[test]
fn the_bounding_box_of_a_gradient_ignores_control_points() {
    // Đỉnh của đường cong ở 3/4 chiều cao điểm điều khiển: hộp bao cao 300, không phải 400.
    let bitmap = glyph(
        r#"<linearGradient id="a" x2="0" y2="1"><stop stop-color="red"/><stop offset="1" stop-color="blue"/>
           </linearGradient><path fill="url(#a)" d="M0 0C0-400 900-400 900 0z"/>"#,
    );
    near(at(&bitmap, 45, -29), RED, 16, "đỉnh");
    near(at(&bitmap, 45, -1), BLUE, 10, "đáy");
}

#[test]
fn use_draws_the_target_with_its_own_position_and_style() {
    let bitmap = glyph(
        r##"<defs><g id="dot"><rect width="100" height="100"/></g></defs>
            <use href="#dot" x="100" fill="red"/><use xlink:href="#dot" x="100" transform="translate(200)" fill="blue"/>"##,
    );
    assert_eq!((bitmap.left, bitmap.width), (10, 30));
    assert_eq!(
        (at(&bitmap, 15, 5), at(&bitmap, 25, 5), at(&bitmap, 35, 5)),
        (RED, NONE, BLUE)
    );
}

#[test]
fn a_clip_path_keeps_only_what_is_inside() {
    let bitmap = glyph(
        r#"<clipPath id="c"><circle cx="450" cy="450" r="200"/></clipPath>
           <g clip-path="url(#c)"><rect width="900" height="900" fill="red"/></g>"#,
    );
    assert_eq!((at(&bitmap, 45, 45), at(&bitmap, 10, 45)), (RED, NONE));
}

#[test]
fn hidden_elements_and_editor_data_leave_no_ink() {
    let bitmap = glyph(
        r#"<!-- ghi chú --><title>x</title><sodipodi:namedview id="n"/>
           <rect width="900" height="900" display="none"/><rect width="900" height="900" visibility="hidden"/>
           <rect width="900" height="900" fill="none"/><rect width="100" height="100" fill="red"/>"#,
    );
    assert_eq!((bitmap.width, bitmap.height), (10, 10));
    let empty = wrapped(r#"<g id="glyph1"/>"#);
    assert!(matches!(raster(empty.as_bytes()), Raster::Empty));
}

/// Thứ không vẽ đúng được thì cả glyph để trống và được đếm, không vẽ thiếu.
#[test]
fn what_cannot_be_drawn_correctly_is_refused_whole() {
    let rect = r#"<rect width="900" height="900" fill="red"/>"#;
    for body in [
        r#"<text>a</text>"#,
        r#"<image href="a.png"/>"#,
        r#"<style>rect{fill:blue}</style>"#,
        r#"<rect width="9" height="9" filter="url(#f)"/>"#,
        r#"<rect width="9" height="9" style="mask:url(#m)"/>"#,
        r#"<rect width="9" height="9" stroke="red" stroke-dasharray="1 2"/>"#,
        r#"<rect width="9" height="9" fill="url(#nowhere)"/>"#,
        r#"<rect width="9" height="9" fill="hsl(1 2% 3%)"/>"#,
        r#"<rect width="9cm" height="9"/>"#,
        r#"<path d="M0 0L1"/>"#,
        r#"<path d="L1 1"/>"#,
        r#"<path d="M0 0L1e30 1"/>"#,
        r##"<g id="a"><use href="#a"/></g>"##,
        r##"<use href="other.svg#a"/>"##,
    ] {
        assert!(
            refused(&wrapped(&format!(r#"<g id="glyph1">{rect}{body}</g>"#))),
            "{body}"
        );
    }
    for document in [
        "",
        "<svg",
        r#"<svg><g id="glyph1"></svg>"#,
        r#"<!DOCTYPE svg [<!ENTITY a "b">]><svg id="glyph1"/>"#,
        // Không có phần tử của glyph 1.
        r#"<svg><g id="glyph2"><rect width="9" height="9"/></g></svg>"#,
    ] {
        assert!(refused(document), "{document}");
    }
}

/// Mỗi mức gọi mức dưới mười lần: 10^12 hình nếu đi hết.
#[test]
fn an_exploding_use_tree_is_refused_within_a_step_limit() {
    let mut defs = String::from(r#"<rect id="a0" width="9" height="9"/>"#);
    for level in 1..=12 {
        let calls = format!(r##"<use href="#a{}"/>"##, level - 1).repeat(10);
        defs.push_str(&format!(r#"<g id="a{level}">{calls}</g>"#));
    }
    assert!(refused(&wrapped(&format!(
        r##"<defs>{defs}</defs><use id="glyph1" href="#a12"/>"##
    ))));
}

#[test]
fn a_gzipped_document_is_drawn_like_the_plain_one() {
    for (name, data) in [
        ("bảng riêng", DYNAMIC),
        ("bảng cố định", FIXED),
        ("không nén", STORED),
    ] {
        let bitmap = drawn(data);
        assert_eq!((bitmap.width, bitmap.height), (90, 90), "{name}");
        assert_eq!(at(&bitmap, 4, -45), RED, "{name}");
        assert_eq!(at(&bitmap, 85, -45), [246, 0, 0, 255], "{name}");
        // Cắt ở mọi chỗ, hay hỏng một byte bất kỳ: không panic, không lặp vô hạn.
        for end in 0..data.len() {
            assert!(raster_bytes(&data[..end]).is_none(), "{name}: {end} byte");
        }
        for i in 0..data.len() {
            let mut broken = data.to_vec();
            broken[i] ^= 0x55;
            let _ = raster_bytes(&broken);
        }
    }
}

/// Giải nén thẳng, không dựng font.
fn raster_bytes(data: &[u8]) -> Option<Vec<u8>> {
    super::inflate::gunzip(data, 1 << 20)
}

#[test]
fn a_document_that_inflates_past_the_limit_is_refused() {
    let full = raster_bytes(DYNAMIC).unwrap().len();
    assert!(super::inflate::gunzip(DYNAMIC, full).is_some());
    assert!(super::inflate::gunzip(DYNAMIC, full - 1).is_none());
}

/// Tài liệu có `count` bản của `shape`, mỗi bản tô bằng gradient `gradient`.
fn filled(gradient: &str, count: usize) -> String {
    let shapes = r#"<rect width="9" height="9"/>"#.repeat(count);
    wrapped(&format!(
        r#"{gradient}<g id="glyph1" fill="url(#g)">{shapes}</g>"#
    ))
}

/// Mỗi lần tô chép lại mọi mốc màu và giữ tới khi vẽ xong: công phải tính theo số mốc, không theo số lần tô.
#[test]
fn every_fill_pays_for_the_whole_gradient() {
    let long = "a".repeat(40_000);
    for (name, gradient) in [
        (
            "nhiều mốc màu",
            format!(
                r#"<linearGradient id="g">{}</linearGradient>"#,
                "<stop/>".repeat(2_000)
            ),
        ),
        (
            "mốc màu của gradient được dẫn tới",
            format!(
                r##"<linearGradient id="s">{}</linearGradient><radialGradient id="g" href="#s"/>"##,
                "<stop/>".repeat(2_000)
            ),
        ),
        (
            "nhiều phần tử không phải mốc",
            format!(
                r#"<linearGradient id="g">{}<stop/></linearGradient>"#,
                "<desc/>".repeat(2_000)
            ),
        ),
        (
            "thuộc tính dài",
            format!(
                r#"<linearGradient id="g" x1="{}0"><stop/></linearGradient>"#,
                " ".repeat(40_000)
            ),
        ),
    ] {
        assert!(!refused(&filled(&gradient, 20)), "{name}: 20 hình");
        assert!(refused(&filled(&gradient, 200)), "{name}: 200 hình");
    }
    // Tên gradient được thừa kế: mỗi hình lại tra nó.
    let named = |count| {
        filled(
            &format!(r#"<linearGradient id="{long}"><stop/></linearGradient>"#),
            count,
        )
        .replace("url(#g)", &format!("url(#{long})"))
    };
    assert!(!refused(&named(20)));
    assert!(refused(&named(200)));
}

/// Mỗi `use` đọc lại cả phần tử đích, kể cả phần tử ẩn: công phải tính theo độ dài của nó.
#[test]
fn every_reference_pays_for_the_whole_element() {
    let shapes = |shape: &str, count: usize| {
        let uses = r##"<use href="#a"/>"##.repeat(count);
        wrapped(&format!(r#"<defs>{shape}</defs><g id="glyph1">{uses}</g>"#))
    };
    for (name, shape) in [
        (
            "nét",
            format!(
                r#"<path id="a" visibility="hidden" d="M0 0{}"/>"#,
                "h1".repeat(20_000)
            ),
        ),
        (
            "điểm",
            format!(
                r#"<polygon id="a" visibility="hidden" points="{}"/>"#,
                "1 1 ".repeat(10_000)
            ),
        ),
        (
            "kiểu",
            format!(
                r#"<rect id="a" width="9" height="9" style="{}"/>"#,
                "fill:red;".repeat(4_500)
            ),
        ),
        (
            "phần tử không hiển thị",
            format!(
                r#"<rect id="a" display="none" {}/>"#,
                "x=\"1\" ".repeat(6_000)
            ),
        ),
        (
            "tên của trình soạn thảo",
            format!(r#"<x:{} id="a"/>"#, "a".repeat(40_000)),
        ),
    ] {
        assert!(!refused(&shapes(&shape, 20)), "{name}: 20 lần");
        assert!(refused(&shapes(&shape, 200)), "{name}: 200 lần");
    }
}

#[test]
fn every_clipped_element_pays_for_the_whole_clip_path() {
    let document = |count: usize| {
        let notes = "<desc/>".repeat(2_000);
        let shapes = r#"<rect width="9" height="9" clip-path="url(#c)"/>"#.repeat(count);
        wrapped(&format!(
            r#"<clipPath id="c">{notes}<rect width="9" height="9"/></clipPath><g id="glyph1">{shapes}</g>"#
        ))
    };
    assert!(!refused(&document(20)));
    assert!(refused(&document(200)));
}

/// `zeno` nở mỗi lệnh thành nhiều đoạn rồi mới bỏ đoạn quá ngắn: nét ra rỗng vẫn đã tốn công.
#[test]
fn stroked_commands_are_limited_even_when_they_leave_no_ink() {
    let document = |count: usize| {
        let shape = format!(
            r#"<path id="a" fill="none" stroke="red" d="M0 0{}"/>"#,
            "h0".repeat(10_000)
        );
        let uses = r##"<use href="#a"/>"##.repeat(count);
        wrapped(&format!(r#"<defs>{shape}</defs><g id="glyph1">{uses}</g>"#))
    };
    assert!(!refused(&document(3)));
    assert!(refused(&document(20)));
}

/// Một nét có thể nở thành hàng triệu lệnh trước khi băng lệnh kịp đếm.
#[test]
fn a_stroke_outline_is_not_kept_past_the_limit() {
    use swash::zeno::PathBuilder;
    let limit = crate::text::colr::MAX_COMMANDS;
    let mut outline = super::Outline::default();
    for _ in 0..limit {
        outline.line_to((1.0, 1.0));
    }
    assert!(!outline.full);
    outline.line_to((1.0, 1.0)).close();
    assert!(outline.full);
    assert_eq!(outline.commands.len(), limit);
}
