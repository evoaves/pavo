use std::iter::once;
use std::time::Duration;

use super::*;
use crate::text::store::tests::Folder;

fn file(name: &str) -> (Folder, std::path::PathBuf, Vec<u8>) {
    let folder = Folder::new(name);
    let data: Vec<u8> = (0..50_001_u32)
        .map(|i| (i * 7 + i / 251) as u8 | 1)
        .collect();
    let path = folder.write("font", &data);
    (folder, path, data)
}

#[test]
fn only_the_blocks_that_are_asked_for_are_read() {
    let (_folder, path, data) = file("bytes-blocks");
    let bytes = FontBytes::open_with(&path, 50_000).unwrap();
    assert_eq!((bytes.len(), bytes.loaded()), (data.len(), 0));
    assert!(!bytes.is_whole() && bytes.bytes().iter().all(|b| *b == 0));
    assert!(bytes.load([5000..5001, 8190..8193]));
    assert_eq!(bytes.loaded(), 2 * BLOCK);
    assert_eq!(bytes.bytes()[BLOCK..3 * BLOCK], data[BLOCK..3 * BLOCK]);
    assert!(bytes.bytes()[3 * BLOCK..].iter().all(|b| *b == 0));
    // Khoảng rỗng, ngược hay ngoài tệp.
    #[expect(clippy::reversed_empty_ranges)]
    let odd = [9..9, 30..20, 60_000..70_000, usize::MAX - 1..usize::MAX];
    assert!(bytes.load(odd));
    assert_eq!(bytes.loaded(), 2 * BLOCK);
    // Khối cuối ngắn hơn các khối khác.
    assert!(bytes.load(once(50_000..usize::MAX)));
    assert_eq!(bytes.loaded(), 2 * BLOCK + data.len() % BLOCK);
    assert!(bytes.load_all());
    assert_eq!(*bytes.bytes(), data[..]);
    assert_eq!(bytes.loaded(), data.len());
}

#[test]
fn a_small_file_is_read_whole() {
    let (_folder, path, data) = file("bytes-small");
    let bytes = FontBytes::open(&path).unwrap();
    assert!(bytes.is_whole());
    assert_eq!(*bytes.bytes(), data[..]);
    assert_eq!(bytes.loaded(), data.len());
}

/// Không trộn nội dung cũ và mới: tệp đổi thì các phần sau không được đọc nữa.
#[test]
fn a_file_that_changed_is_not_read_further() {
    let (folder, path, mut data) = file("bytes-changed");
    let bytes = FontBytes::open_with(&path, 0).unwrap();
    assert!(bytes.load(once(0..10)));
    std::thread::sleep(Duration::from_millis(20));
    data[20_000] ^= 0xFF;
    folder.write("font", &data);
    // Phần đã có vẫn dùng được, tới khi cần phần khác.
    assert!(bytes.load(once(0..10)));
    assert!(!bytes.load(once(20_000..20_001)));
    assert!(bytes.is_stale() && !bytes.load(once(0..10)));

    let bytes = FontBytes::open_with(&path, 0).unwrap();
    assert!(bytes.load(once(0..10)));
    folder.write("font", &data[..100]);
    assert!(!bytes.load(once(20_000..20_001)));
}
