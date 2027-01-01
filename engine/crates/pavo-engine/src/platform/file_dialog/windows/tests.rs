//! Phần không chạm Windows của hộp thoại chọn tệp; chạy trên mọi hệ.

use super::*;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn text(wide: &[u16]) -> String {
    String::from_utf16(wide).unwrap()
}

fn with_everything(dialog: FileDialog) -> FileDialog {
    dialog
        .with_title("Tiêu đề")
        .with_directory("C:/Người dùng")
        .with_file_name("tên.png")
        .with_filter("Ảnh", &["png", "jpg"])
        .with_filter("Mọi tệp", &["*"])
}

#[test]
fn every_option_reaches_the_dialog() {
    let save = Plan::new(&with_everything(FileDialog::save_file()));
    let filters = vec![
        (wide("Ảnh"), wide("*.png;*.jpg")),
        (wide("Mọi tệp"), wide("*.*")),
    ];
    let expected = Plan {
        save: true,
        folders: false,
        many: false,
        title: Some(wide("Tiêu đề")),
        folder: Some(wide(r"C:\Người dùng")),
        file_name: Some(wide("tên.png")),
        filters,
        extension: Some(wide("png")),
    };
    assert_eq!(save, expected);
    let many = Plan::new(&with_everything(FileDialog::open_files()));
    let expected = Plan {
        save: false,
        many: true,
        ..expected
    };
    assert_eq!(many, expected);
    // Thư mục thì không có loại tệp, tên hay đuôi.
    let folder = Plan::new(&with_everything(FileDialog::open_folder()));
    let expected = Plan {
        many: false,
        folders: true,
        file_name: None,
        filters: Vec::new(),
        extension: None,
        ..expected
    };
    assert_eq!(folder, expected);
}

#[test]
fn a_plain_dialog_shows_all_files() {
    let plan = Plan::new(&FileDialog::open_file());
    let expected = Plan {
        filters: vec![(wide("All Files"), wide("*.*"))],
        ..Plan::default()
    };
    assert_eq!(plan, expected);
}

/// `*` không phải một đuôi để thêm vào tên.
#[test]
fn any_file_is_no_extension_to_add() {
    for any in ["*", ""] {
        let dialog = FileDialog::save_file().with_filter("Mọi tệp", &[any, "txt"]);
        let plan = Plan::new(&dialog);
        assert_eq!(plan.extension, None, "{any:?}");
        assert_eq!(text(&plan.filters[0].1), "*.*;*.txt", "{any:?}");
    }
}

#[test]
fn a_suggested_folder_gets_the_separators_of_windows() {
    for (written, expected) in [
        ("C:/Người dùng/ảnh", r"C:\Người dùng\ảnh"),
        (r"C:\a/b\c/", r"C:\a\b\c\"),
        ("//server/share", r"\\server\share"),
        (r"C:\a", r"C:\a"),
        (r"\\?\C:\a/b", r"C:\a\b"),
        (r"\\?\UNC\server\share", r"\\server\share"),
    ] {
        let plan = Plan::new(&FileDialog::open_file().with_directory(written));
        assert_eq!(plan.folder.as_deref().map(text), Some(expected.into()));
    }
    // Không có thư mục nào như vậy: để Windows chọn.
    for nowhere in ["", "a\0b"] {
        let plan = Plan::new(&FileDialog::open_file().with_directory(nowhere));
        assert_eq!(plan.folder, None, "{nowhere:?}");
    }
}

fn problem(showing: bool, code: u32) -> Problem {
    Problem {
        showing,
        code: code.cast_signed(),
        text: "lời".into(),
    }
}

/// Windows nói rõ khi người dùng huỷ; mọi mã khác, và cùng mã đó ở lời gọi khác, là lỗi.
#[test]
fn only_the_code_of_windows_for_cancelled_is_cancelled() {
    let cancelled = chosen(Err(problem(true, 0x8007_04C7)));
    assert_eq!(cancelled, Err(FileDialogError::Cancelled));
    for other in [problem(true, 0x8000_4005), problem(false, 0x8007_04C7)] {
        let code = format!("{:08X}", other.code);
        match chosen(Err(other)) {
            Err(FileDialogError::Failed(why)) => {
                assert!(why.contains("lời") && why.contains(&code), "{why}");
            }
            answer => panic!("{answer:?}"),
        }
    }
}

#[test]
fn an_item_without_a_path_gives_no_answer() {
    let (a, b) = (PathBuf::from("a"), PathBuf::from("b"));
    let both = chosen(Ok(vec![Some(a.clone()), Some(b.clone())]));
    assert_eq!(both, Ok(vec![a.clone(), b]));
    for nothing in [vec![], vec![None], vec![Some(a), None]] {
        assert_eq!(chosen(Ok(nothing)), Err(FileDialogError::Cancelled));
    }
}
