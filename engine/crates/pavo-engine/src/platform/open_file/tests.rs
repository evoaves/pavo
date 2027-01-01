//! Phần chung của mọi hệ: đường dẫn nào được chuyển tới hệ thống. Không test nào ở đây mở một ứng dụng thật.

use super::*;

/// Chỉ cho những đường dẫn bị từ chối trước khi tới hệ thống.
fn refused(path: &Path) -> OpenFileError {
    let (sender, answer) = std::sync::mpsc::channel();
    open(path, Box::new(move |outcome| sender.send(outcome).unwrap()));
    answer.try_recv().unwrap().unwrap_err()
}

#[test]
fn a_relative_path_or_an_address_becomes_a_path_in_the_current_directory() {
    let here = std::env::current_dir().unwrap();
    for name in ["-x.txt", "a b.txt", "ảnh.png"] {
        assert_eq!(absolute(Path::new(name)), Ok(here.join(name)));
    }
    for address in ["https://example.com", "file:///etc/hosts", "mailto:a@b.c"] {
        let path = absolute(Path::new(address)).unwrap();
        assert!(path.starts_with(&here), "{path:?}");
        assert_eq!(check(&path), Err(OpenFileError::NotFound));
    }
}

#[test]
fn a_path_without_a_file_is_not_found() {
    let here = std::env::current_dir().unwrap();
    assert_eq!(
        refused(&here.join("không có tệp này")),
        OpenFileError::NotFound
    );
    // Dưới một tệp, không phải dưới một thư mục.
    let below = here.join("Cargo.toml").join("x");
    assert_eq!(refused(&below), OpenFileError::NotFound);
    assert_eq!(absolute(Path::new("")), Err(OpenFileError::NotFound));
    assert_eq!(check(Path::new("a\0b")), Err(OpenFileError::NotFound));
}

#[test]
fn a_folder_is_refused() {
    let here = std::env::current_dir().unwrap();
    assert!(matches!(refused(&here), OpenFileError::Failed(why) if why.contains("not a file")));
    assert_eq!(check(&here.join("Cargo.toml")), Ok(()));
}
