//! Trần của bộ đọc, chỗ tìm font của từng hệ điều hành, và dữ liệu giữ trong bộ nhớ. So với kho của cosmic-text:
//! `cosmic/store_tests.rs`.

use std::ffi::OsString;
use std::path::Path;

use super::places::{Os, downloaded, font_dirs};
use super::sfnt::{MAX_FACES, MAX_FILE_NAMES, MAX_NAME, MAX_NAMES, read_faces};
use super::*;

/// Bản ghi của bảng `name`: nền tảng, bảng mã, ngôn ngữ, mã tên, các byte của tên.
pub(in crate::text) type Record = ([u16; 4], Vec<u8>);

pub(in crate::text) fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_be_bytes).collect()
}

/// Tên tiếng Anh của Windows.
pub(in crate::text) fn windows(id: u16, text: &str) -> Record {
    ([3, 1, 0x0409, id], utf16(text))
}

pub(in crate::text) fn name_table(records: &[Record]) -> Vec<u8> {
    let (mut out, mut storage) = (Vec::new(), Vec::<u8>::new());
    for field in [0, records.len(), 6 + 12 * records.len()] {
        out.extend((field as u16).to_be_bytes());
    }
    for (ids, bytes) in records {
        for field in ids
            .iter()
            .copied()
            .chain([bytes.len() as u16, storage.len() as u16])
        {
            out.extend(field.to_be_bytes());
        }
        storage.extend(bytes);
    }
    out.extend(storage);
    out
}

/// Thư mục bảng và các bảng của một mặt font sẽ nằm ở `base` trong tệp. `tables` phải sắp theo tên.
fn sfnt_at(base: usize, tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut out = vec![0, 1, 0, 0];
    out.extend((tables.len() as u16).to_be_bytes());
    out.extend([0; 6]);
    let mut at = base + 12 + 16 * tables.len();
    for (tag, table) in tables {
        out.extend(*tag);
        for field in [0, at, table.len()] {
            out.extend((field as u32).to_be_bytes());
        }
        at += table.len();
    }
    out.extend(tables.iter().flat_map(|(_, table)| table));
    out
}

pub(in crate::text) fn sfnt(tables: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    sfnt_at(0, tables)
}

/// Font chỉ có tên họ `family`, không có glyph nào.
pub(in crate::text) fn named(family: &str) -> Vec<u8> {
    let names = name_table(&[windows(1, family), windows(6, family)]);
    sfnt(&[(b"name", names)])
}

/// Tệp nhiều font, mỗi font có tên họ riêng.
pub(in crate::text) fn collection(families: &[&str]) -> Vec<u8> {
    let header = 12 + 4 * families.len();
    let (mut offsets, mut fonts) = (Vec::new(), Vec::new());
    for family in families {
        let at = header + fonts.len();
        offsets.extend((at as u32).to_be_bytes());
        let names = name_table(&[windows(1, family), windows(6, family)]);
        fonts.extend(sfnt_at(at, &[(b"name", names)]));
    }
    let mut out = b"ttcf\0\x01\0\0".to_vec();
    out.extend((families.len() as u32).to_be_bytes());
    [out, offsets, fonts].concat()
}

/// Thư mục tạm, xoá khi xong.
pub(in crate::text) struct Folder(PathBuf);

impl Folder {
    pub(in crate::text) fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("pavo-font-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }

    pub(in crate::text) fn path(&self) -> &Path {
        &self.0
    }

    pub(in crate::text) fn write(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, data).unwrap();
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn families(store: &Store) -> Vec<&str> {
    let mut names: Vec<_> = store.faces().filter_map(|face| face.family()).collect();
    names.sort_unstable();
    names
}

fn read(data: &[u8]) -> Vec<FaceInfo> {
    read_faces(Cursor::new(data))
}

#[test]
fn a_collection_has_one_face_for_each_font() {
    let faces = read(&collection(&["One", "Two", "Three"]));
    let found: Vec<_> = faces.iter().map(|f| (f.index, &*f.families[0])).collect();
    assert_eq!(found, [(0, "One"), (1, "Two"), (2, "Three")]);
}

/// Vài font của macOS chỉ có nét `hvgl`: chọn chúng thì chữ trống, nên kho không nhận. Có thêm nét thường thì dùng được.
#[test]
fn a_font_with_outlines_of_apple_only_is_not_used() {
    let font = |more: &[&'static [u8; 4]]| {
        let names = name_table(&[windows(1, "One"), windows(6, "One")]);
        let mut tables: Vec<_> = more.iter().map(|tag| (*tag, vec![0; 4])).collect();
        tables.push((b"name", names));
        tables.sort();
        read(&sfnt(&tables)).len()
    };
    assert_eq!(font(&[b"hvgl"]), 0);
    assert_eq!(font(&[b"glyf", b"hvgl"]), 1);
    assert_eq!(font(&[b"CFF2", b"hvgl"]), 1);
    assert_eq!(font(&[]), 1);
}

/// Số mặt font, số tên và độ dài tên do tệp khai không quyết định được công việc hay bộ nhớ.
#[test]
fn hostile_counts_are_bounded() {
    // Tệp khai bốn tỉ mặt font nhưng không có chỗ cho chúng.
    let mut huge = collection(&["One"]);
    huge[8..12].fill(0xff);
    assert!(read(&huge).is_empty());

    // Nhiều mặt font cùng trỏ vào một chỗ.
    let count = MAX_FACES + 5;
    let mut shared = b"ttcf\0\x01\0\0".to_vec();
    shared.extend((count as u32).to_be_bytes());
    let at = 12 + 4 * count;
    shared.extend((at as u32).to_be_bytes().repeat(count));
    let names = name_table(&[windows(1, "Shared"), windows(6, "Shared")]);
    shared.extend(sfnt_at(at, &[(b"name", names)]));
    assert_eq!(read(&shared).len(), MAX_FACES);

    // Mỗi mặt font mang nhiều tên dài: tổng byte tên của cả tệp có trần.
    let long = "x".repeat(MAX_NAME / 2);
    let mut records = vec![windows(1, &long); MAX_NAMES + 9];
    records.push(windows(6, "Many"));
    let names = name_table(&records);
    let one = read(&sfnt(&[(b"name", names.clone())]));
    assert_eq!(one[0].families.len(), MAX_NAMES);
    shared.truncate(at);
    shared.extend(sfnt_at(at, &[(b"name", names)]));
    let faces = read(&shared);
    let kept = faces.iter().flat_map(|face| &face.families);
    let kept: usize = kept.map(String::len).sum();
    assert!(!faces.is_empty() && kept <= MAX_FILE_NAMES, "{kept}");

    // Tên dài hơn trần coi như không có.
    let longer = "x".repeat(MAX_NAME / 2 + 1);
    let names = name_table(&[windows(16, &longer), windows(1, "Short"), windows(6, "P")]);
    assert_eq!(read(&sfnt(&[(b"name", names)]))[0].families, ["Short"]);
}

#[test]
fn every_cut_of_a_font_is_refused_or_read() {
    let font = collection(&["One", "Two"]);
    for len in 0..font.len() {
        assert!(read(&font[..len]).len() <= 2, "{len}");
    }
}

fn places(os: Os, vars: &[(&str, &str)]) -> Vec<PathBuf> {
    font_dirs(os, &|name| {
        let found = vars.iter().find(|(var, _)| *var == name);
        found.map(|(_, value)| OsString::from(value))
    })
}

fn joined(parts: &[&str]) -> PathBuf {
    parts.iter().collect()
}

/// Cả font người dùng tự cài cho riêng mình.
#[test]
fn each_system_has_its_places() {
    let user = |kind| joined(&["U", "AppData", kind, "Microsoft", "Windows", "Fonts"]);
    assert_eq!(
        places(Os::Windows, &[("SYSTEMROOT", "W"), ("USERPROFILE", "U")]),
        [joined(&["W", "Fonts"]), user("Local"), user("Roaming")]
    );
    let bare = places(Os::Windows, &[]);
    assert_eq!(bare, [PathBuf::from("C:\\Windows\\Fonts\\")]);

    let mac = places(Os::Mac, &[("HOME", "H")]);
    assert_eq!(mac[0], Path::new("/Library/Fonts"));
    assert_eq!(mac[1], Path::new("/System/Library/Fonts"));
    assert_eq!(mac[mac.len() - 2], Path::new("/Network/Library/Fonts"));
    assert_eq!(mac[mac.len() - 1], joined(&["H", "Library", "Fonts"]));

    assert_eq!(places(Os::Android, &[]), [Path::new("/system/fonts")]);
    assert_eq!(places(Os::Ios, &[]), [Path::new("/System/Library/Fonts")]);
    assert!(places(Os::Web, &[("HOME", "H")]).is_empty());
}

#[test]
fn macos_has_the_fonts_it_downloaded() {
    let assets = Folder::new("assets");
    let font = "com_apple_MobileAsset_Font7/a.asset/AssetData/One.ttf";
    assets.write(font, named("One"));
    assets.write("com_apple_MobileAsset_Other/Two.ttf", named("Two"));
    let mut store = Store::empty();
    store.load_dirs(downloaded(assets.path()));
    assert_eq!(families(&store), ["One"]);
}

#[cfg(unix)]
mod unix {
    use super::*;

    /// Không có cấu hình thì tìm ở các thư mục quen thuộc.
    #[test]
    fn known_places_are_used_without_a_configuration() {
        let folder = Folder::new("no-config");
        let missing = folder.path().join("none.conf");
        let vars = [
            ("FONTCONFIG_FILE", missing.to_str().unwrap()),
            ("HOME", "/h"),
        ];
        let dirs = places(Os::Unix, &vars);
        let expected = [
            "/usr/share/fonts",
            "/usr/local/share/fonts",
            "/h/.fonts",
            "/h/.local/share/fonts",
        ];
        assert_eq!(dirs, expected.map(PathBuf::from));
    }

    #[test]
    fn directories_come_from_the_configuration() {
        let folder = Folder::new("config");
        let main = folder.write(
            "fonts.conf",
            r#"<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "urn:fontconfig:fonts.dtd">
<fontconfig>
  <!-- <dir>/commented</dir> -->
  <dir>/gone</dir>
  <include ignore_missing="yes">missing.conf</include>
  <include prefix="relative">parts</include>
  <include prefix="relative">fonts.conf</include>
  <dir>/a&amp;b &#x26; &#38;</dir>
  <dir>~/mine</dir>
  <dir prefix="xdg">fonts</dir>
  <dir prefix="relative">near</dir>
  <dir prefix="cwd">here</dir>
  <dir prefix="unknown">/stop</dir>
  <dir>/never</dir>
</fontconfig>"#,
        );
        folder.write("parts/20-b.conf", "<fontconfig><dir>/b</dir></fontconfig>");
        folder.write(
            "parts/10-a.conf",
            "<fontconfig><reset-dirs/><dir>/a</dir></fontconfig>",
        );
        folder.write("parts/30-bad.conf", "<fontconfig><dir>/bad</dir>");
        folder.write("parts/x.conf", "<fontconfig><dir>/x</dir></fontconfig>");
        folder.write("parts/40-x.txt", "<fontconfig><dir>/y</dir></fontconfig>");
        let vars = [("FONTCONFIG_FILE", main.to_str().unwrap()), ("HOME", "/h")];
        let near = folder.path().join("near");
        let expected = [
            "/a",
            "/b",
            "/a&b & &",
            "/h/mine",
            "/h/.local/share/fonts",
            near.to_str().unwrap(),
            "./here",
        ];
        assert_eq!(places(Os::Unix, &vars), expected.map(PathBuf::from));
    }

    /// Liên kết vòng không làm bộ quét chạy mãi, và mỗi tệp chỉ có một mặt font.
    #[test]
    fn linked_files_and_folders_are_read_once() {
        use std::os::unix::fs::symlink;
        let folder = Folder::new("links");
        let file = folder.write("sub/One.ttf", named("One"));
        folder.write("sub/readme.txt", named("Two"));
        symlink(&file, folder.path().join("Again.ttf")).unwrap();
        symlink(folder.path(), folder.path().join("sub/loop")).unwrap();
        symlink("/nowhere", folder.path().join("Broken.ttf")).unwrap();
        let mut store = Store::empty();
        let sub = folder.path().join("sub");
        store.load_dirs([sub.clone(), folder.path().into(), sub]);
        assert_eq!(families(&store), ["One"]);
    }
}

#[test]
fn a_file_is_read_when_it_is_used_and_only_a_few_are_kept() {
    let folder = Folder::new("kept");
    let fonts: Vec<_> = ["A", "B", "C"].map(named).into();
    for (name, font) in ["A.ttf", "B.ttf", "C.ttf"].iter().zip(&fonts) {
        folder.write(name, font);
    }
    let mut store = Store::empty();
    store.load_dirs([folder.path().into()]);
    let size = fonts[0].len();
    store.keep_bytes = 2 * size;
    assert_eq!(store.held_bytes(), 0);

    let ids = ["A", "B", "C"].map(|name| {
        let named = store.faces().find(|face| face.family() == Some(name));
        named.unwrap().id
    });
    let first = store.data(ids[0]).unwrap();
    assert_eq!(*first.bytes(), fonts[0][..]);
    assert!(Arc::ptr_eq(&first, &store.data(ids[0]).unwrap()));
    for id in ids {
        store.data(id).unwrap();
    }
    // A đã ra khỏi kho nhưng còn người dùng: vẫn được đếm, và không bị đọc lại.
    assert_eq!(store.held_bytes(), 3 * size);
    assert!(Arc::ptr_eq(&first, &store.data(ids[0]).unwrap()));
    store.data(ids[1]).unwrap();
    store.data(ids[2]).unwrap();
    drop(first);
    assert_eq!(store.held_bytes(), 2 * size);

    // Tệp lớn hơn cả trần vẫn được giữ khi là tệp dùng gần nhất.
    store.keep_bytes = 1;
    store.data(ids[0]).unwrap();
    assert_eq!(store.held_bytes(), size);

    // Tệp bị cắt ngắn hay mất trong lúc chạy không làm hỏng dữ liệu đang dùng.
    let held = store.data(ids[0]).unwrap();
    folder.write("A.ttf", "");
    fs::remove_file(folder.path().join("B.ttf")).unwrap();
    assert_eq!(*held.bytes(), fonts[0][..]);
    assert!(store.data(ids[1]).is_none());
}

#[test]
fn fonts_from_memory_are_not_copied_or_counted() {
    let mut store = Store::empty();
    store.load_data(named("One"));
    store.load_data(b"not a font".to_vec());
    let id = store.faces().next().unwrap().id;
    assert_eq!(store.faces().count(), 1);
    assert!(store.path(id).is_none());
    assert_eq!(*store.data(id).unwrap().bytes(), named("One")[..]);
    assert_eq!(store.held_bytes(), 0);
}
