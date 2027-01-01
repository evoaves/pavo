//! Test danh sách họ font (`font_families`) và chọn theo tên (`find_font`): nguồn hệ thống và nguồn app, TTC, họ ẩn, tên
//! trùng, và mọi họ của máy đang chạy.

use std::time::Instant;

use super::*;
use crate::text::tests::system_fonts::{
    BEVIETNAM, BEVIETNAM_FAMILY, MONO, fake_system, with_weight,
};
use crate::text::{FontFamily, LoadedFont, MAX_FONTS};

const PRIMARY: &[u8] = include_bytes!("../../../tests/fonts/PavoTestPrimary.ttf");

const REGULAR: FontFace = FontFace::new(FontWeight::NORMAL, FontStyle::Normal);

fn names(system: &TextSystem) -> Vec<String> {
    let families = system.font_families().into_iter();
    families.map(|family| family.name).collect()
}

/// Face mà `name` chọn.
fn face_of(system: &mut TextSystem, name: &str) -> fontdb::FaceInfo {
    let id = system
        .find_font(name)
        .unwrap_or_else(|| panic!("không chọn được {name}"));
    let face = system.font(id).unwrap().id;
    system.fonts.db().face(face).unwrap().clone()
}

/// Thêm một face hệ thống với thông tin đã sửa, dữ liệu là của Be Vietnam Pro.
fn push_face(system: &mut TextSystem, change: impl FnOnce(&mut fontdb::FaceInfo)) {
    let mut info = system.fonts.db().faces().next().unwrap().clone();
    change(&mut info);
    system.fonts.db_mut().push_face_info(info);
}

fn named(names: &[&str]) -> Vec<(String, fontdb::Language)> {
    let language = fontdb::Language::English_UnitedStates;
    names
        .iter()
        .map(|name| ((*name).to_owned(), language))
        .collect()
}

/// Gộp các tệp TTF thành một TTC.
fn collection(fonts: &[&[u8]]) -> Vec<u8> {
    let mut data = b"ttcf\0\x01\0\0".to_vec();
    data.extend((fonts.len() as u32).to_be_bytes());
    let mut at = 12 + 4 * fonts.len();
    for font in fonts {
        data.extend((at as u32).to_be_bytes());
        at += font.len().next_multiple_of(4);
    }
    for font in fonts {
        let base = data.len();
        data.extend(*font);
        data.resize(data.len().next_multiple_of(4), 0);
        // Vị trí các bảng tính từ đầu tệp TTC.
        for table in 0..usize::from(u16::from_be_bytes([font[4], font[5]])) {
            let at = base + 12 + table * 16 + 8;
            let offset = u32::from_be_bytes(data[at..at + 4].try_into().unwrap());
            data[at..at + 4].copy_from_slice(&(offset + base as u32).to_be_bytes());
        }
    }
    data
}

#[test]
fn system_and_loaded_families_are_listed_by_name() {
    let mut system = fake_system(&[MONO, BEVIETNAM]);
    system.load_font(PRIMARY.to_vec()).unwrap();
    assert_eq!(
        system.font_families()[0],
        FontFamilyInfo::new(BEVIETNAM_FAMILY, false, vec![REGULAR])
    );
    let listed: Vec<_> = system
        .font_families()
        .into_iter()
        .map(|family| (family.name, family.monospace))
        .collect();
    assert_eq!(
        listed,
        [
            (BEVIETNAM_FAMILY.to_owned(), false),
            ("Pavo Test Primary".to_owned(), false),
            ("PavoTestMono".to_owned(), true),
        ]
    );
}

/// Web và `deterministic`: chỉ có font app nạp.
#[test]
fn without_system_fonts_only_loaded_families_are_listed() {
    let mut system = TextSystem::deterministic();
    assert_eq!(system.font_families(), []);
    assert_eq!(system.find_font("PavoTestMono"), None);
    let id = system.load_font(MONO.to_vec()).unwrap();
    assert_eq!(names(&system), ["PavoTestMono"]);
    assert_eq!(system.find_font("PavoTestMono"), Some(id));
}

#[test]
fn a_listed_name_chooses_its_font() {
    let mut system = fake_system(&[MONO, BEVIETNAM]);
    let app = system.load_font(PRIMARY.to_vec()).unwrap();
    for family in system.font_families() {
        let id = system.find_font(&family.name).expect("có trong danh sách");
        assert_eq!(
            face_of(&mut system, &family.name).families[0].0,
            family.name
        );
        assert_eq!(system.is_monospace(id), Some(family.monospace));
        assert_eq!(system.find_font(&family.name), Some(id), "id ổn định");
        let used = system.primary_font(FontFamily::Font(id));
        assert_eq!(
            used,
            Some(system.font(id).unwrap().id),
            "dàn bằng face khác"
        );
    }
    assert_eq!(system.find_font("Pavo Test Primary"), Some(app));
    assert_eq!(system.find_font("pavotestmono"), None);
    assert_eq!(system.find_font(""), None);
}

/// Họ thứ hai của một TTC không có `FontId` từ `load_font`, nhưng có trong danh sách nên phải chọn được.
#[test]
fn every_family_of_a_loaded_collection_can_be_chosen() {
    let mut system = TextSystem::deterministic();
    let first = system.load_font(collection(&[BEVIETNAM, MONO])).unwrap();
    assert_eq!(names(&system), [BEVIETNAM_FAMILY, "PavoTestMono"]);
    assert_eq!(system.find_font(BEVIETNAM_FAMILY), Some(first));
    let second = system.find_font("PavoTestMono").unwrap();
    assert_ne!(first, second);
    assert_eq!(system.is_monospace(second), Some(true));
    assert_eq!(system.font_by_name("PavoTestMono"), Some(second));
}

#[test]
fn faces_are_sorted_without_duplicates() {
    let bold = with_weight(BEVIETNAM, 700);
    let mut system = fake_system(&[&bold, BEVIETNAM, BEVIETNAM]);
    push_face(&mut system, |face| {
        face.weight = fontdb::Weight(300);
        face.style = fontdb::Style::Italic;
    });
    // Bản hẹp không chọn được bằng độ đậm, nên không kể.
    push_face(&mut system, |face| {
        face.weight = fontdb::Weight(900);
        face.stretch = fontdb::Stretch::Condensed;
    });
    let families = system.font_families();
    assert_eq!(families.len(), 1);
    assert_eq!(
        families[0].faces,
        [
            REGULAR,
            FontFace::new(FontWeight::BOLD, FontStyle::Normal),
            FontFace::new(FontWeight::new(300), FontStyle::Italic),
        ]
    );
    assert_eq!(face_of(&mut system, BEVIETNAM_FAMILY).weight.0, 400);
}

/// Một face có tên bằng nhiều thứ tiếng chỉ hiện một lần, và họ ẩn của Apple không hiện.
#[test]
fn other_names_and_hidden_families_are_not_listed() {
    let mut system = fake_system(&[BEVIETNAM]);
    push_face(&mut system, |face| {
        face.families = named(&["Pavo Alias One", "Pavo Alias Two"]);
    });
    push_face(&mut system, |face| face.families = named(&[".Hidden"]));
    assert_eq!(names(&system), [BEVIETNAM_FAMILY, "Pavo Alias One"]);
    let first = system.find_font("Pavo Alias One");
    assert!(first.is_some());
    assert_eq!(system.find_font("Pavo Alias Two"), first);
}

/// Tên phụ của một họ trùng tên chính của họ khác: tên trong danh sách chọn họ mang nó làm tên chính.
#[test]
fn the_main_name_wins_over_another_name() {
    let mut system = fake_system(&[BEVIETNAM]);
    push_face(&mut system, |face| {
        face.families = named(&["Other", "Shared"]);
    });
    push_face(&mut system, |face| {
        face.families = named(&["Shared"]);
        face.weight = fontdb::Weight(500);
    });
    assert_eq!(face_of(&mut system, "Shared").families[0].0, "Shared");
}

#[test]
fn a_loaded_font_wins_over_a_system_font_of_the_same_name() {
    let mut system = fake_system(&[BEVIETNAM]);
    let app = system.load_font(BEVIETNAM.to_vec()).unwrap();
    assert_eq!(names(&system), [BEVIETNAM_FAMILY]);
    assert_eq!(system.find_font(BEVIETNAM_FAMILY), Some(app));
}

/// App chỉ nạp bản đậm của một họ mà máy có bản thường: tên vẫn chọn bản thường, và vẽ được mọi face trong danh sách.
#[test]
fn a_loaded_bold_font_does_not_hide_the_regular_system_font() {
    let mut system = fake_system(&[BEVIETNAM]);
    system.load_font(with_weight(BEVIETNAM, 700)).unwrap();
    let family = system.font_families().remove(0);
    let bold = FontFace::new(FontWeight::BOLD, FontStyle::Normal);
    assert_eq!(family.faces, [REGULAR, bold]);
    let id = system.find_font(&family.name).unwrap();
    for face in family.faces {
        let drawn = system.requested_face(FontFamily::Font(id), face.weight, face.style);
        let drawn = system.fonts.db().face(drawn.face.unwrap()).unwrap();
        assert_eq!(public_face(drawn), face);
    }
}

/// Liệt kê và chọn không đổi kết quả dàn chữ, không tính vào ngân sách byte.
#[test]
fn listing_and_choosing_keep_the_layout() {
    let mut system = fake_system(&[BEVIETNAM, MONO]);
    let before = system.generation();
    system.font_families();
    assert!(system.loaded.is_empty(), "liệt kê không cấp id");
    assert!(system.find_font("PavoTestMono").is_some());
    assert_eq!(system.generation(), before);
    assert_eq!(system.stats().font_bytes, 0);
}

#[test]
fn at_max_fonts_only_known_fonts_are_found() {
    let mut system = fake_system(&[BEVIETNAM, MONO]);
    let known = system.find_font(BEVIETNAM_FAMILY).expect("còn chỗ");
    let face = system.loaded[0].id;
    while system.loaded.len() < MAX_FONTS {
        system.loaded.push(LoadedFont {
            id: face,
            family: BEVIETNAM_FAMILY.into(),
            aliases: Vec::new(),
        });
    }
    assert_eq!(system.find_font("PavoTestMono"), None);
    assert_eq!(system.find_font(BEVIETNAM_FAMILY), Some(known));
}

/// Máy nhiều font: 1000 họ, mỗi họ bốn face. In thời gian như test dưới.
#[test]
fn a_thousand_families_are_listed() {
    let mut system = fake_system(&[BEVIETNAM]);
    let template = system.fonts.db().faces().next().unwrap().clone();
    for family in 0..1000 {
        for (weight, style) in [
            (400, fontdb::Style::Normal),
            (700, fontdb::Style::Normal),
            (400, fontdb::Style::Italic),
            (700, fontdb::Style::Italic),
        ] {
            let mut face = template.clone();
            face.families = named(&[&format!("Family {family:04}")]);
            face.weight = fontdb::Weight(weight);
            face.style = style;
            system.fonts.db_mut().push_face_info(face);
        }
    }
    let start = Instant::now();
    let families = system.font_families();
    eprintln!("FONT FAMILIES: 1000 made up, {:?}", start.elapsed());
    assert_eq!(families.len(), 1001);
    assert!(families[1..].iter().all(|family| family.faces.len() == 4));
    assert_eq!(face_of(&mut system, "Family 0999").weight.0, 400);
}

/// Mọi họ của máy đang chạy. In thời gian lấy danh sách (`--nocapture`, bản release) để đo.
#[test]
fn every_family_of_this_machine_chooses_its_font() {
    let start = Instant::now();
    let Some(mut system) = crate::text::tests::system() else {
        return;
    };
    let opened = start.elapsed();
    let start = Instant::now();
    let families = system.font_families();
    let first = start.elapsed();
    let start = Instant::now();
    for _ in 0..100 {
        std::hint::black_box(system.font_families());
    }
    let mono: Vec<&str> = families
        .iter()
        .filter(|family| family.monospace)
        .map(|family| family.name.as_str())
        .collect();
    eprintln!(
        "FONT FAMILIES: {} families, {} faces; TextSystem::new {opened:?}, first list {first:?}, mean of 100 {:?}; \
         monospace: {mono:?}",
        families.len(),
        system.fonts.db().len(),
        start.elapsed() / 100,
    );
    assert!(!families.is_empty());
    // `new` có thể đã cấp vài id cho họ generic.
    for family in families.iter().take(MAX_FONTS - 8) {
        let id = system.find_font(&family.name).expect("có trong danh sách");
        assert_eq!(
            face_of(&mut system, &family.name).families[0].0,
            family.name
        );
        assert_eq!(system.is_monospace(id), Some(family.monospace));
        let used = system.primary_font(FontFamily::Font(id)).unwrap();
        let used = system.fonts.db().face(used).unwrap();
        assert_eq!(used.families[0].0, family.name, "dàn bằng họ khác");
    }
}
