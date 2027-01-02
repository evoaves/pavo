//! Chữ dàn và tô bằng font THẬT của máy đang chạy test. CI chạy các test này trên Windows, macOS và Linux.
//!
//! Windows và macOS luôn có font cho chữ Latin, tiếng Việt, Ả Rập, Do Thái, emoji và font đơn cách, nên thiếu là lỗi. Chữ Hán,
//! Nhật, Hàn chỉ bắt buộc khi máy có tệp font của chúng ([`FILES`], không hỏi kho font của engine) hay có font nói là có chữ đó;
//! máy không có thì test in `NOT CHECKED`. Mỗi chữ in một dòng `REAL FONTS` nêu họ font đã dùng.

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::face::Face;
use super::tests::system;
use super::*;

/// Hệ điều hành có bộ font cố định.
const KNOWN: bool = cfg!(any(windows, target_os = "macos"));

/// Tệp font mà hệ điều hành có thể có cho `what`; một tệp có mặt là đủ để chữ đó phải vẽ được.
const FILES: &[(&str, &[&str])] = if cfg!(windows) {
    &[
        (
            "Han",
            &["msyh.ttc", "simsun.ttc", "msjh.ttc", "mingliub.ttc"],
        ),
        ("Japanese", &["YuGothR.ttc", "YuGothM.ttc", "msgothic.ttc"]),
        ("Korean", &["malgun.ttf"]),
    ]
} else {
    &[
        ("Han", &["Hiragino Sans GB.ttc", "STHeiti Light.ttc"]),
        ("Japanese", &["ヒラギノ角ゴシック W3.ttc"]),
        ("Korean", &["AppleSDGothicNeo.ttc"]),
    ]
};

fn has_file(what: &str) -> bool {
    let folder = if cfg!(windows) {
        PathBuf::from(std::env::var_os("SYSTEMROOT").unwrap_or("C:\\Windows".into())).join("Fonts")
    } else {
        "/System/Library/Fonts".into()
    };
    let files = FILES.iter().filter(|(name, _)| *name == what);
    KNOWN
        && files
            .flat_map(|(_, files)| *files)
            .any(|file| folder.join(file).is_file())
}

/// Có font nói là có từng ký tự của `text`, không kể dấu nối và dấu chọn kiểu của emoji.
fn is_claimed(system: &TextSystem, text: &str) -> bool {
    let mut letters = text
        .chars()
        .filter(|c| !matches!(c, '\u{200D}' | '\u{FE0F}'));
    letters.all(|c| {
        let mut faces = system.fonts.faces();
        faces.any(|face| {
            let facts = system.fonts.facts(face.id);
            facts.is_some_and(|facts| facts.has(c))
        })
    })
}

/// `text` phải vẽ được trên máy này. Không thì in lý do.
fn is_needed(system: &TextSystem, what: &str, text: &str, always: bool) -> bool {
    let needed = (KNOWN && always) || has_file(what) || is_claimed(system, text);
    if !needed {
        eprintln!("REAL FONTS: {what}: NOT CHECKED, this machine has no font for {text:?}");
    }
    needed
}

#[derive(Default)]
struct Drawn {
    faces: BTreeSet<FaceId>,
    glyphs: Vec<u16>,
    /// Tổng độ phủ của mọi ảnh.
    ink: u64,
    colour: bool,
    images: Vec<Vec<u8>>,
}

/// Dàn và tô `text`. Mọi glyph phải có thật.
fn draw(system: &mut TextSystem, text: &str, style: &TextStyle) -> Drawn {
    let placed = system.layout(text, style, 1.0);
    let mut drawn = Drawn::default();
    for glyph in placed.iter() {
        let (face, id) = (glyph.key.font_id, glyph.key.glyph_id);
        assert_ne!(id, 0, "{text:?}: .notdef");
        drawn.faces.insert(face);
        drawn.glyphs.push(id);
        let (image, step) = match system.rasterize(glyph.key) {
            Raster::Mask(image) => (image, 1),
            Raster::Color(image) => {
                drawn.colour = true;
                (image, 4)
            }
            Raster::Empty => continue,
            Raster::Unsupported => panic!("{text:?}: glyph {id} cannot be drawn"),
        };
        let coverage = image.data.iter().skip(step - 1).step_by(step);
        drawn.ink += coverage.map(|a| u64::from(*a)).sum::<u64>();
        drawn.images.push(image.data);
    }
    drawn
}

fn families(system: &TextSystem, drawn: &Drawn) -> Vec<String> {
    let faces = drawn.faces.iter();
    faces
        .map(|face| {
            let face = system.fonts.face(*face).unwrap();
            format!("{} {}", face.family().unwrap(), face.weight)
        })
        .collect()
}

/// Cả chuỗi không có `.notdef`, và từng ký tự đứng riêng có mực.
fn check(system: &mut TextSystem, what: &str, text: &str, style: &TextStyle) -> Drawn {
    let drawn = draw(system, text, style);
    for letter in text.chars() {
        let alone = draw(system, letter.encode_utf8(&mut [0; 4]), style);
        assert!(
            alone.ink > 0,
            "{what}: {letter:?} is empty, drawn with {:?}",
            families(system, &alone)
        );
    }
    eprintln!("REAL FONTS: {what}: {:?}", families(system, &drawn));
    drawn
}

const LATIN: &str = "Hamburgefonstiv0123";
const VIETNAMESE: &str = "ĂÂĐÊÔƠƯăâđêôơưằẳẵặấầẩẫậếềểễệốồổỗộớờởỡợứừửữựỳỵỷỹ";

#[test]
fn latin_and_vietnamese_are_drawn_in_every_style() {
    let Some(mut system) = system() else { return };
    let plain = TextStyle::new(32.0);
    for (what, text) in [("Latin", LATIN), ("Vietnamese", VIETNAMESE)] {
        if !is_needed(&system, what, text, true) {
            continue;
        }
        let regular = check(&mut system, what, text, &plain);
        let bold = plain.with_weight(FontWeight::BOLD);
        let bold = check(&mut system, &format!("{what}, bold"), text, &bold);
        let family = |id: FaceId| system.fonts.face(id).and_then(|face| face.family());
        let has_bold = system.fonts.faces().any(|face| {
            face.weight >= 700 && regular.faces.iter().any(|id| family(*id) == face.family())
        });
        assert!(
            bold.ink > regular.ink || !(KNOWN || has_bold),
            "{what}: bold is not darker"
        );
        let italic = plain.with_style(FontStyle::Italic);
        let italic = check(&mut system, &format!("{what}, italic"), text, &italic);
        assert!(italic.images != regular.images, "{what}: italic is upright");
    }
}

#[test]
fn every_generic_family_has_a_font() {
    let Some(mut system) = system() else { return };
    for family in [
        FontFamily::SansSerif,
        FontFamily::Serif,
        FontFamily::Monospace,
    ] {
        let style = TextStyle::new(32.0).with_family(family);
        assert!(
            !KNOWN || system.primary_font(family).is_some(),
            "{family:?}"
        );
        if is_needed(&system, "generic", LATIN, true) {
            check(&mut system, &format!("{family:?}"), LATIN, &style);
        }
    }
    let has_monospaced = system.fonts.faces().any(|face| face.monospaced);
    if !(KNOWN || has_monospaced) {
        eprintln!("REAL FONTS: monospace: NOT CHECKED, this machine has no such font");
        return;
    }
    for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
        let style = TextStyle::new(32.0)
            .with_family(FontFamily::Monospace)
            .with_weight(weight);
        let narrow = system.measure("iiii....", &style).width;
        let wide = system.measure("WWWW@@@@", &style).width;
        assert!(narrow > 0.0 && (narrow - wide).abs() < 0.01);
        let drawn = draw(&mut system, LATIN, &style);
        let faces = drawn.faces.iter().map(|id| system.fonts.face(*id).unwrap());
        assert!(faces.into_iter().all(|face| face.monospaced));
    }
}

#[test]
fn arabic_and_hebrew_are_drawn() {
    let Some(mut system) = system() else { return };
    for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
        let style = TextStyle::new(32.0).with_weight(weight);
        for (what, text) in [("Arabic", "السلامعليكم"), ("Hebrew", "שלוםעולם")] {
            if is_needed(&system, what, text, true) {
                check(&mut system, what, text, &style);
            }
        }
        // Ba chữ giống nhau, nối liền: dạng đầu, giữa và cuối khác nhau.
        let joined = "ببب";
        if is_needed(&system, "Arabic", joined, true) {
            let glyphs = draw(&mut system, joined, &style).glyphs;
            let forms: BTreeSet<_> = glyphs.iter().collect();
            assert!(forms.len() > 1, "letters are not joined: {glyphs:?}");
        }
    }
}

#[test]
fn chinese_japanese_and_korean_are_drawn() {
    let Some(mut system) = system() else { return };
    for weight in [FontWeight::NORMAL, FontWeight::BOLD] {
        let style = TextStyle::new(32.0).with_weight(weight);
        for (what, text) in [
            ("Han", "中文你好世界"),
            ("Japanese", "こんにちはカタカナ日本語"),
            ("Korean", "안녕하세요한국어"),
        ] {
            if is_needed(&system, what, text, false) {
                check(&mut system, what, text, &style);
            }
        }
    }
}

#[test]
fn emoji_are_drawn_in_colour() {
    let Some(mut system) = system() else { return };
    let noto = |face: Face<'_>| face.family() == Some("Noto Color Emoji");
    let in_colour = KNOWN || system.fonts.faces().any(noto);
    for size in [16.0, 32.0, 100.0] {
        let style = TextStyle::new(size);
        for text in ["😀", "❤\u{FE0F}", "👍🏽", "👨\u{200D}👩\u{200D}👧"] {
            if !is_needed(&system, "emoji", text, true) {
                continue;
            }
            let drawn = draw(&mut system, text, &style);
            let used = families(&system, &drawn);
            assert!(drawn.ink > 0, "{text:?} at {size} is empty: {used:?}");
            assert!(
                drawn.colour || !in_colour,
                "{text:?} has no colour: {used:?}"
            );
            eprintln!("REAL FONTS: emoji {text} at {size}: {used:?}");
        }
    }
}
