//! So kho font của engine (`text/store.rs`) với kho của cosmic-text: cùng mặt font, cùng thông tin, cùng mặt font được chọn.
//!
//! Chỗ khác có chủ ý, test bên dưới bỏ qua: kho của engine nạp mỗi tệp một lần, kho kia có thể nạp một tệp hai lần khi có
//! liên kết hay thư mục lồng nhau.

use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use super::*;
use crate::text::font::FaceAttrs;
use crate::text::store::FaceInfo;
use crate::text::store::tests::*;
use crate::text::test_faces::{Random, test_fonts};

fn info(face: &fontdb::FaceInfo) -> FaceInfo {
    FaceInfo {
        index: face.index,
        families: face.families.iter().map(|(name, _)| name.clone()).collect(),
        post_script_name: face.post_script_name.clone(),
        weight: face.weight.0,
        style: match face.style {
            fontdb::Style::Normal => FontStyle::Normal,
            fontdb::Style::Italic => FontStyle::Italic,
            fontdb::Style::Oblique => FontStyle::Oblique,
        },
        width: face.stretch.to_number(),
        monospaced: face.monospaced,
        colour: false,
    }
}

/// Thông tin của mọi mặt font trong `store`, trừ việc nó có màu hay không: `fontdb` không nói điều đó.
fn infos(store: &Store) -> Vec<FaceInfo> {
    let ids = store.faces().map(|face| face.id);
    ids.map(|id| FaceInfo {
        colour: false,
        ..store.info(id).unwrap().clone()
    })
    .collect()
}

/// Hai kho đọc cùng thông tin từ `data`; trả số mặt font.
fn compare_data(data: &[u8], what: &str) -> usize {
    let mut db = fontdb::Database::new();
    db.load_font_data(data.to_vec());
    let mut store = Store::empty();
    store.load_data(data.to_vec());
    let theirs: Vec<_> = db.faces().map(info).collect();
    let ours = infos(&store);
    assert_eq!(ours, theirs, "{what}");
    ours.len()
}

#[test]
fn test_fonts_are_described_as_by_cosmic_text() {
    for (i, font) in test_fonts().iter().enumerate() {
        assert_eq!(compare_data(font, &format!("font {i}")), 1);
    }
    assert_eq!(compare_data(&collection(&["A", "B", "C"]), "ttc"), 3);
}

/// Đủ 256 byte của MacRoman, và mọi cách mà tên tiếng Anh, tên MacRoman và tên PostScript chen nhau.
#[test]
fn names_are_read_as_by_cosmic_text() {
    for byte in 0..=255_u8 {
        let names = [([1, 0, 0, 1], vec![b'M', byte]), ([1, 0, 0, 6], vec![byte])];
        let font = sfnt(&[(b"name", name_table(&names))]);
        assert_eq!(compare_data(&font, &format!("MacRoman {byte}")), 1);
    }
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut usable = 0;
    for case in 0..20_000 {
        let records: Vec<Record> = (0..random.below(9))
            .map(|i| {
                let ids = [
                    random.pick(&[0, 1, 1, 2, 3, 3, 3, 3, 4, 5]),
                    random.pick(&[0, 0, 1, 1, 1, 2, 10]),
                    random.pick(&[0, 0x0409, 0x0409, 0x042a, 0x0809]),
                    random.pick(&[1, 1, 6, 6, 16, 2]),
                ];
                let bytes = match random.below(8) {
                    0 => Vec::new(),
                    1 => vec![0xd8, 0x00],
                    2 => vec![0, b'o', b'd'],
                    _ => utf16(&format!("Chữ {i}")),
                };
                (ids, bytes)
            })
            .collect();
        let mut names = name_table(&records);
        // Đôi khi khai phiên bản 1, hay làm hỏng một byte bất kỳ.
        if random.below(4) == 0 {
            names[1] = 1;
        }
        if random.below(3) == 0 {
            let at = random.below(names.len());
            names[at] = random.below(256) as u8;
        }
        let font = sfnt(&[(b"name", names)]);
        usable += compare_data(&font, &format!("case {case}"));
    }
    assert!((2_000..18_000).contains(&usable), "{usable}");
}

/// Độ đậm, kiểu, độ giãn, đơn cách với mọi phiên bản của bảng và bảng bị cắt ngắn.
#[test]
fn styles_are_read_as_by_cosmic_text() {
    let names = || name_table(&[windows(1, "Style"), windows(6, "Style")]);
    for version in 0..=6_u16 {
        for len in [0, 2, 70, 77, 78, 85, 86, 95, 96, 99, 100, 120] {
            for (weight, width, selection) in [
                (400, 5, 0),
                (0, 0, 1),
                (1000, 9, 1 << 9),
                (450, 10, (1 << 9) | 1),
                (700, 1, 1 << 5),
            ] {
                let mut os2 = vec![0; 120];
                for (at, value) in [(0, version), (4, weight), (6, width), (62, selection)] {
                    os2[at..at + 2].copy_from_slice(&u16::to_be_bytes(value));
                }
                os2.truncate(len);
                let font = sfnt(&[(b"OS/2", os2), (b"name", names())]);
                compare_data(&font, &format!("{version} {len} {weight}"));
            }
        }
    }
    for len in 0..=32 {
        for (at, value) in [(0, 0), (5, 1), (15, 1), (11, 1)] {
            let mut post = vec![0; 32];
            post[at] = value;
            post.truncate(len);
            let font = sfnt(&[(b"name", names()), (b"post", post)]);
            compare_data(&font, &format!("post {len} {at}"));
        }
    }
}

/// Font thật bị đổi vài byte hay bị cắt ngắn: không panic, và hai kho cùng nhận hay cùng từ chối.
#[test]
fn damaged_fonts_are_described_as_by_cosmic_text() {
    let mut fonts = test_fonts();
    fonts.retain(|font| font.len() < 40_000);
    fonts.push(collection(&["A", "B", "C"]));
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    let (mut kept, mut lost) = (0, 0);
    for case in 0..20_000 {
        let mut font = fonts[random.below(fonts.len())].clone();
        let is_collection = font.starts_with(b"ttcf");
        for _ in 0..1 + random.below(4) {
            // Phần lớn đổi vào thư mục bảng, vì sai lệch ở đó mới đổi chỗ của bảng.
            let most = if random.below(4) == 0 {
                font.len()
            } else {
                400
            };
            let at = random.below(most.min(font.len()));
            // Kho kia lặp theo số mặt font mà tệp khai, tới bốn tỉ lần: không đổi số đó.
            if !(is_collection && at < 12) {
                font[at] = random.below(256) as u8;
            }
        }
        if random.below(4) == 0 {
            font.truncate(random.below(font.len()).max(12));
        }
        match compare_data(&font, &format!("case {case}")) {
            0 => lost += 1,
            _ => kept += 1,
        }
    }
    assert!(kept > 1_000 && lost > 1_000, "{kept} {lost}");
}

/// Các mặt font của `fonts` kèm đường dẫn thật, mỗi cặp tệp và số thứ tự một lần.
fn listed(db: &fontdb::Database) -> Vec<(PathBuf, &fontdb::FaceInfo)> {
    let mut seen = HashSet::new();
    let faces = db.faces().map(|face| match &face.source {
        fontdb::Source::File(path) => (fs::canonicalize(path).unwrap(), face),
        _ => panic!("font from memory"),
    });
    faces
        .filter(|(path, face)| seen.insert((path.clone(), face.index)))
        .collect()
}

type Listed = Vec<(PathBuf, FaceInfo)>;

/// Danh sách mặt font của kho cũ (không kể lần nạp lặp) và của `store`.
fn lists(db: &fontdb::Database, store: &Store) -> [Listed; 2] {
    let theirs = listed(db).into_iter();
    let theirs = theirs.map(|(path, face)| (path, info(face))).collect();
    let ids = store.faces().map(|face| face.id);
    let paths = ids.map(|id| store.path(id).unwrap().to_owned());
    [theirs, paths.zip(infos(store)).collect()]
}

/// Danh sách font của chính máy này: cùng tệp, cùng thứ tự, cùng thông tin. Android và iOS: kho cũ không tự tìm.
#[test]
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn system_faces_are_those_of_cosmic_text() {
    let (fonts, store) = (FontSystem::new(), Store::of_system());
    let [theirs, ours] = lists(fonts.db(), &store);
    assert_eq!(ours, theirs);
    println!("faces: {}", ours.len());
}

#[test]
fn folders_are_searched_as_by_cosmic_text() {
    let folder = Folder::new("tree");
    for (i, name) in ["a.ttf", "b.TTF", "c.otf", "d.OTC", "e.Ttf", "f.woff", "g"]
        .iter()
        .enumerate()
    {
        folder.write(name, named(&format!("Root {i}")));
        folder.write(&format!("x/y.ttf/{name}"), named(&format!("Deep {i}")));
    }
    folder.write("x/many.ttc", collection(&["A", "B"]));
    folder.write("x/broken.ttf", "nothing");
    #[cfg(unix)]
    for (from, to) in [("x/many.ttc", "z.ttc"), ("x", "w"), (".", "x/up")] {
        std::os::unix::fs::symlink(folder.path().join(from), folder.path().join(to)).unwrap();
    }
    let (mut db, mut store) = (fontdb::Database::new(), Store::empty());
    db.load_fonts_dir(folder.path());
    store.load_dirs([folder.path().into()]);
    // Liên kết `x/up` trỏ về gốc: kho cũ đi lại từ gốc ngay tại đó, nên chỉ tập mặt font là so được, không phải thứ tự.
    let [theirs, ours] = lists(&db, &store).map(|mut list| {
        list.sort_by(|(a, x), (b, y)| (a, x.index).cmp(&(b, y.index)));
        list
    });
    assert_eq!(ours, theirs);
    assert_eq!(ours.len(), 10);
}

/// Chạy lại [`system_faces_are_those_of_cosmic_text`] trong tiến trình con với cấu hình fontconfig và biến môi trường khác.
#[test]
#[cfg(target_os = "linux")]
fn configurations_are_read_as_by_cosmic_text() {
    let folder = Folder::new("fontconfig");
    for name in ["one", "home/mine", "data/fonts", "near", "late", "gone"] {
        folder.write(&format!("{name}/F.ttf"), named(name));
    }
    let root = folder.path().to_str().unwrap();
    let wrap = |body: &str| format!("<?xml version=\"1.0\"?>\n<fontconfig>{body}</fontconfig>");
    let parts = format!("<reset-dirs/><dir>{root}/one</dir>");
    folder.write("parts/10-first.conf", wrap(&parts));
    folder.write(
        "parts/20-late.conf",
        wrap(&format!("<dir>{root}/late</dir>")),
    );
    folder.write("parts/late.conf", wrap(&format!("<dir>{root}/gone</dir>")));
    let all = format!(
        "<dir>{root}/gone</dir><include>{root}/parts</include><dir>~/mine</dir>\
         <dir prefix=\"xdg\">fonts</dir><dir prefix=\"relative\">near</dir><dir>{root}/one</dir>"
    );
    let all = folder.write("all.conf", wrap(&all));
    let all = all.to_str().unwrap();
    let stop = format!("<dir>{root}/one</dir><dir prefix=\"odd\">x</dir><dir>{root}/late</dir>");
    let stop = folder.write("stop.conf", wrap(&stop));
    let broken = folder.write("broken.conf", format!("<fontconfig><dir>{root}/one</dir>"));
    folder.write(
        "config/fontconfig/fonts.conf",
        wrap(&format!("<dir>{root}/late</dir>")),
    );
    let (home, data) = (format!("{root}/home"), format!("{root}/data"));
    let config = format!("{root}/config");
    let run = |vars: &[(&str, &str)]| {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap());
        for name in ["FILE", "PATH"] {
            child.env_remove(format!("FONTCONFIG_{name}"));
        }
        child
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_DATA_HOME");
        let test = "text::cosmic::store_tests::system_faces_are_those_of_cosmic_text";
        child.args(["--exact", test, "--nocapture"]);
        let output = child.envs(vars.iter().copied()).output().unwrap();
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(output.status.success(), "{vars:?}\n{text}");
        let (_, count) = text.split_once("faces: ").expect("the test ran");
        let count = count.split_whitespace().next().unwrap();
        count.parse::<usize>().unwrap()
    };
    let home = ("HOME", &*home);
    let file = |path| ("FONTCONFIG_FILE", path);
    assert_eq!(run(&[home, ("XDG_DATA_HOME", &data), file(all)]), 5);
    assert_eq!(run(&[home, file(stop.to_str().unwrap())]), 1);
    run(&[home]);
    assert!(run(&[home, ("XDG_CONFIG_HOME", &config)]) > 0);
    // Hỏng hay không có: các thư mục quen thuộc.
    run(&[home, file(broken.to_str().unwrap())]);
    run(&[home, file("/nowhere/fonts.conf")]);
}

pub(super) const STYLES: [FontStyle; 3] =
    [FontStyle::Normal, FontStyle::Italic, FontStyle::Oblique];

/// Mặt font được chọn khi họ có các bản đậm, nghiêng và giãn bất kỳ.
#[test]
fn faces_are_chosen_as_by_cosmic_text() {
    let mut random = Random(0xd1b5_4a32_d192_ed03);
    let weights = [
        0, 1, 100, 300, 350, 399, 400, 401, 449, 450, 451, 499, 500, 501, 600, 700, 900, 1000,
    ];
    for case in 0..3_000 {
        let mut store = Store::empty();
        for _ in 0..random.below(7) {
            let family = random.pick(&["One", "Two", "Arial"]);
            let face = FaceInfo {
                index: 0,
                families: vec![random.pick(&["Main", "One"]).into(), family.into()],
                post_script_name: family.into(),
                weight: random.pick(&weights),
                style: random.pick(&STYLES),
                width: random.pick(&[1, 3, 5, 5, 5, 6, 9]),
                monospaced: false,
                colour: false,
            };
            store.push(face, None);
        }
        store.set_generic(Family::SansSerif, "Open Sans".into());
        for (generic, name) in [(Family::Serif, "One"), (Family::Monospace, "Two")] {
            store.set_generic(generic, name.into());
        }
        let (db, ids) = database(&store);
        for _ in 0..40 {
            let family = match random.below(6) {
                0 => Family::SansSerif,
                1 => Family::Serif,
                2 => Family::Monospace,
                _ => Family::Name(random.pick(&["Main", "One", "Two", "None"])),
            };
            let wanted = FaceAttrs {
                weight: random.pick(&weights),
                style: random.pick(&STYLES),
                width: FaceWidth(1 + random.below(9) as u16),
                face: None,
            };
            let theirs = db.query(&fontdb::Query {
                families: &[inner_family(family)],
                weight: fontdb::Weight(wanted.weight),
                stretch: inner_width(wanted.width),
                style: inner_style(wanted.style),
            });
            let ours = store.query(family, &wanted);
            assert_eq!(
                ours,
                theirs.map(|id| ids[&id]),
                "{case} {family:?} {wanted:?}"
            );
        }
    }
}

/// Kho của engine trả đúng các byte của tệp, cho mọi mặt font có trên máy này mà không lớn quá.
#[test]
fn system_files_are_read_whole() {
    let mut store = Store::of_system();
    let faces = store.faces().step_by(7).take(40);
    let ids: Vec<FaceId> = faces.map(|face| face.id).collect();
    for id in ids {
        let path = store.path(id).unwrap().to_owned();
        assert!(
            {
                let data = store.data(id).unwrap();
                data.load_all() && *data.bytes() == fs::read(&path).unwrap()[..]
            },
            "{path:?}"
        );
    }
}
