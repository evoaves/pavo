//! Phần an toàn của clipboard Windows với một clipboard giả, trên mọi hệ; và vài test ghi lên clipboard thật của Windows, chỉ chạy khi
//! được gọi tên (`docs/CHECK-CLIPBOARD.md`).

use std::cell::{Cell, RefCell};

use super::*;
use crate::error::Error;
use crate::platform::dib::tests::dib;
use crate::runtime::clipboard::MAX_CLIPBOARD_TEXT_BYTES;

/// Một clipboard trong bộ nhớ.
#[derive(Default)]
struct Fake {
    data: Vec<(Data, Vec<u8>)>,
    names: Option<Vec<Vec<u16>>>,
    /// Khi ghi tên tệp thì chỉ ghi chừng này đơn vị.
    writes: Option<usize>,
    /// Cỡ các ô được đưa để ghi tên.
    rooms: RefCell<Vec<usize>>,
    broken: bool,
}

impl Fake {
    fn with(data: Data, bytes: Vec<u8>) -> Self {
        Self {
            data: vec![(data, bytes)],
            ..Self::default()
        }
    }

    fn naming(names: &[&str]) -> Self {
        let wide = |name: &&str| name.encode_utf16().collect();
        Self {
            names: Some(names.iter().map(wide).collect()),
            ..Self::default()
        }
    }
}

fn missing() -> io::Error {
    io::Error::from(io::ErrorKind::NotFound)
}

impl Open for Fake {
    fn bytes<R>(&self, data: Data, read: impl FnOnce(&[u8]) -> R) -> io::Result<R> {
        let found = self.data.iter().find(|(kind, _)| *kind == data);
        found.map(|(_, bytes)| read(bytes)).ok_or_else(missing)
    }

    fn files<R>(&self, read: impl FnOnce(Ask<'_>) -> R) -> io::Result<R> {
        let names = self.names.as_ref().ok_or_else(missing)?;
        Ok(read(&|index, out| {
            if index == ALL {
                return names.len() as u32;
            }
            let name = &names[index as usize];
            if out.is_empty() {
                return name.len() as u32;
            }
            self.rooms.borrow_mut().push(out.len());
            let len = self.writes.unwrap_or(name.len()).min(out.len() - 1);
            out[..len].copy_from_slice(&name[..len]);
            out[len] = 0;
            len as u32
        }))
    }

    fn replace(&mut self, data: Data, len: usize, fill: impl FnOnce(&mut [u8])) -> io::Result<()> {
        if self.broken {
            return Err(io::Error::other("no memory"));
        }
        // Không phải số 0: bên ghi phải tự ghi số 0 ở cuối.
        let mut bytes = vec![0xAA; len];
        fill(&mut bytes);
        self.data = vec![(data, bytes)];
        Ok(())
    }
}

fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_ne_bytes).collect()
}

fn read(bytes: Vec<u8>) -> Result<String, ClipboardError> {
    text(&Fake::with(Data::Text, bytes))
}

#[test]
fn text_ends_at_the_first_zero() {
    let mut bytes = utf16("Tiếng Việt tổ hợp 🦚\0");
    // Khối nhớ toàn cục thường dài hơn dữ liệu, và phần thừa là rác.
    bytes.extend([0x41, 0xD8, 0xFF, 0xFF, 7]);
    assert_eq!(read(bytes).unwrap(), "Tiếng Việt tổ hợp 🦚");
}

#[test]
fn text_without_a_zero_ends_with_the_memory() {
    let mut bytes = utf16("abc");
    bytes.push(1);
    assert_eq!(read(bytes).unwrap(), "abc");
    assert_eq!(read(utf16("\0abc")).unwrap(), "");
    assert_eq!(read(Vec::new()).unwrap(), "");
}

/// Như `WideCharToMultiByte` với `CP_UTF8`.
#[test]
fn half_a_surrogate_pair_becomes_the_replacement_character() {
    let units = [0xD83Eu16, 0x61, 0xDD9A, 0x62, 0xD83E];
    let bytes = units.into_iter().flat_map(u16::to_ne_bytes).collect();
    assert_eq!(read(bytes).unwrap(), "\u{FFFD}a\u{FFFD}b\u{FFFD}");
}

#[test]
fn a_clipboard_without_text_is_not_text() {
    assert_eq!(text(&Fake::default()), Err(ClipboardError::NotText));
}

#[test]
fn text_over_the_limit_is_refused_with_its_length() {
    // 3 byte UTF-8 mỗi chữ, rồi một byte cho vừa khít.
    let mut units = "ế".repeat(MAX_CLIPBOARD_TEXT_BYTES / 3);
    units.push('a');
    assert_eq!(units.len(), MAX_CLIPBOARD_TEXT_BYTES);
    let fits = utf16(&(units.clone() + "\0and what follows does not count"));
    assert!(read(fits).is_ok_and(|text| text == units));
    units.push('a');
    let len = MAX_CLIPBOARD_TEXT_BYTES + 1;
    assert_eq!(
        read(utf16(&units)).err(),
        Some(ClipboardError::TooLarge { len })
    );
}

#[test]
fn written_text_is_utf16_with_a_zero_and_replaces_everything() {
    let mut clipboard = Fake::with(Data::Png, vec![1]);
    set_text(&mut clipboard, "chữ 🦚").unwrap();
    assert_eq!(clipboard.data, [(Data::Text, utf16("chữ 🦚\0"))]);
    assert_eq!(text(&clipboard).unwrap(), "chữ 🦚");
    set_text(&mut clipboard, "").unwrap();
    assert_eq!(clipboard.data, [(Data::Text, vec![0, 0])]);
}

#[test]
fn a_refused_write_is_an_os_error() {
    let mut clipboard = Fake {
        broken: true,
        ..Fake::default()
    };
    assert_eq!(
        set_text(&mut clipboard, "a"),
        Err(ClipboardError::Os("no memory".into()))
    );
}

/// Một đường dẫn tuyệt đối trên hệ đang chạy test.
fn here(name: &str) -> String {
    let path = std::env::temp_dir().join(name);
    assert!(path.is_absolute());
    path.into_os_string().into_string().unwrap()
}

#[test]
fn files_come_in_order_whatever_the_length_of_their_names() {
    let long = here(&"d".repeat(400));
    let names = [here("ảnh đẹp 🦚.png"), long, here("b")];
    let clipboard = Fake::naming(&names.each_ref().map(String::as_str));
    assert_eq!(
        files(&clipboard).unwrap(),
        names.each_ref().map(PathBuf::from)
    );
    // Ô ghi vừa đúng tên và số 0 ở cuối.
    let rooms = names.each_ref().map(|name| name.encode_utf16().count() + 1);
    assert_eq!(*clipboard.rooms.borrow(), rooms);
}

#[test]
fn relative_names_are_left_out() {
    let name = here("a");
    assert_eq!(
        files(&Fake::naming(&["host/a", &name])).unwrap(),
        [PathBuf::from(&name)]
    );
}

#[test]
fn no_list_or_a_name_that_cannot_be_read_is_no_files() {
    assert_eq!(files(&Fake::default()), Err(ClipboardError::NoFiles));
    assert_eq!(files(&Fake::naming(&[])), Ok(Vec::new()));
    let name = here("a");
    assert_eq!(
        files(&Fake::naming(&[&name, ""])),
        Err(ClipboardError::NoFiles)
    );
    let mut clipboard = Fake::naming(&[&name]);
    clipboard.writes = Some(0);
    assert_eq!(files(&clipboard), Err(ClipboardError::NoFiles));
    // Ghi ít hơn đã hứa: chỉ phần đã ghi là tên.
    clipboard.writes = Some(name.len() - 1);
    assert_eq!(
        files(&clipboard).unwrap(),
        [PathBuf::from(&name[..name.len() - 1])]
    );
}

/// Một khối `CF_HDROP`: header 20 byte rồi `names`.
fn drop_list(offset: u32, wide: bool, names: &[u8]) -> Vec<u8> {
    let mut list = offset.to_ne_bytes().to_vec();
    list.extend([0; 12]);
    list.extend(u32::from(wide).to_ne_bytes());
    list.extend(names);
    list
}

#[test]
fn a_list_of_files_must_end_inside_its_memory() {
    for whole in [
        drop_list(20, true, &utf16("C:\\a\0C:\\b\0\0")),
        drop_list(20, true, &utf16("C:\\a\0\0rác")),
        drop_list(20, true, &utf16("\0")),
        drop_list(20, false, b"C:\\a\0C:\\b\0\0"),
        drop_list(22, true, &utf16("xC:\\a\0\0")),
    ] {
        assert!(is_whole_list(&whole), "{whole:?}");
    }
    let good = drop_list(20, true, &utf16("C:\\a\0\0"));
    for cut in 0..good.len() {
        assert!(!is_whole_list(&good[..cut]), "{cut}");
    }
    for broken in [
        drop_list(20, true, &utf16("C:\\a\0")),
        drop_list(20, false, b"C:\\a\0"),
        // Đọc như UTF-16 thì hết chỗ trước khi gặp số 0.
        drop_list(20, true, b"abc\0"),
        drop_list(4000, true, &utf16("C:\\a\0\0")),
        drop_list(u32::MAX, true, &utf16("C:\\a\0\0")),
    ] {
        assert!(!is_whole_list(&broken), "{broken:?}");
    }
}

fn png(pixel: [u8; 4]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 1, 1);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&pixel).unwrap();
    writer.finish().unwrap();
    out
}

/// Một điểm ảnh 24 bit: đỏ 1, lục 2, lam 3.
fn bitmap() -> Vec<u8> {
    dib((1, 1), 24, 0, [0; 4], &[3, 2, 1, 0])
}

fn pasted(clipboard: &impl Open, limits: DecodeLimits) -> Result<Vec<u8>, ClipboardError> {
    Ok(image(clipboard, limits)?()?.rgba().to_vec())
}

#[test]
fn a_png_comes_before_the_bitmap() {
    let mut clipboard = Fake::with(Data::DibV5, bitmap());
    let limits = DecodeLimits::default();
    assert_eq!(pasted(&clipboard, limits).unwrap(), [1, 2, 3, 255]);
    clipboard.data.push((Data::Png, png([9, 8, 7, 6])));
    assert_eq!(pasted(&clipboard, limits).unwrap(), [9, 8, 7, 6]);
    // Một khối rỗng là không có.
    clipboard.data[1].1.clear();
    assert_eq!(pasted(&clipboard, limits).unwrap(), [1, 2, 3, 255]);
}

#[test]
fn no_image_and_an_image_over_the_limit_are_different_answers() {
    let limits = DecodeLimits::new(4, 8);
    assert_eq!(
        pasted(&Fake::with(Data::Text, utf16("a\0")), limits),
        Err(ClipboardError::NoImage)
    );
    // Lớn hơn 4 byte điểm ảnh cộng phần dành cho header.
    let large = Fake::with(Data::DibV5, vec![0; 1 << 20]);
    assert!(matches!(
        pasted(&large, limits),
        Err(ClipboardError::Image(Error::Budget(_)))
    ));
}

#[test]
fn a_busy_clipboard_is_tried_again_after_a_pause() {
    let (tries, pauses) = (Cell::new(0), Cell::new(0));
    let attempt = |free_at: usize| {
        tries.set(0);
        pauses.set(0);
        let open = || {
            tries.set(tries.get() + 1);
            if tries.get() == free_at {
                Ok(free_at)
            } else {
                Err(io::Error::other(tries.get().to_string()))
            }
        };
        let opened = retry(5, open, || pauses.set(pauses.get() + 1));
        (
            opened.map_err(|error| error.to_string()),
            tries.get(),
            pauses.get(),
        )
    };
    assert_eq!(attempt(1), (Ok(1), 1, 0));
    assert_eq!(attempt(6), (Ok(6), 6, 5));
    // Năm lần thử lại sau lần đầu, và không chờ sau lần cuối.
    assert_eq!(attempt(7), (Err("6".into()), 6, 5));
}

#[test]
fn a_clipboard_held_by_another_program_is_an_os_error() {
    assert_eq!(
        occupied(io::Error::other("x")),
        ClipboardError::Os(
            "The native clipboard is not accessible due to being held by another party.".into()
        )
    );
}

/// Clipboard thật. Ghi đè clipboard của người đang dùng máy, nên chỉ chạy khi được gọi tên, với `--test-threads=1`.
#[cfg(windows)]
mod real {
    use super::super::backend::open;
    use super::*;
    use crate::runtime::clipboard::ClipboardBackend;

    fn put(data: Data, bytes: &[u8], clear: bool) {
        let fill = |out: &mut [u8]| out.copy_from_slice(bytes);
        open(100)
            .unwrap()
            .put(data, bytes.len(), clear, fill)
            .unwrap();
    }

    #[test]
    #[ignore = "replaces the content of the real clipboard"]
    fn real_clipboard_image() {
        let pasted = || {
            Ok(WindowsClipboard.get_image(DecodeLimits::default())?()?
                .rgba()
                .to_vec())
        };
        put(Data::DibV5, &bitmap(), true);
        assert_eq!(pasted(), Ok(vec![1, 2, 3, 255]));
        put(Data::Png, &png([9, 8, 7, 6]), false);
        assert_eq!(pasted(), Ok(vec![9, 8, 7, 6]));
        WindowsClipboard.set_text("chữ".into()).unwrap();
        assert_eq!(pasted(), Err(ClipboardError::NoImage));
    }

    #[test]
    #[ignore = "replaces the content of the real clipboard"]
    fn real_clipboard_text() {
        let long = "Tiếng Việt 🦚 ".repeat(100_000);
        for sample in ["Tie\u{302}\u{301}ng Việt\r\n🦚", &long, ""] {
            WindowsClipboard.set_text(sample.into()).unwrap();
            assert!(WindowsClipboard.get_text().unwrap() == sample);
        }
        let units = utf16(&("a".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1) + "\0"));
        put(Data::Text, &units, true);
        let len = MAX_CLIPBOARD_TEXT_BYTES + 1;
        assert_eq!(
            WindowsClipboard.get_text(),
            Err(ClipboardError::TooLarge { len })
        );
        put(Data::DibV5, &bitmap(), true);
        assert_eq!(WindowsClipboard.get_text(), Err(ClipboardError::NotText));
    }

    #[test]
    #[ignore = "replaces the content of the real clipboard"]
    fn real_clipboard_files() {
        let names = [here("ảnh đẹp 🦚.png"), here(&"d".repeat(400))];
        let list = utf16(&format!("{}\0{}\0\0", names[0], names[1]));
        put(Data::Files, &drop_list(20, true, &list), true);
        assert_eq!(
            WindowsClipboard.get_files(),
            Ok(names.each_ref().map(PathBuf::from).to_vec())
        );
        // Danh sách không kết thúc trong khối nhớ.
        put(Data::Files, &drop_list(20, true, &[b'a'; 64]), true);
        assert_eq!(WindowsClipboard.get_files(), Err(ClipboardError::NoFiles));
        WindowsClipboard.set_text("chữ".into()).unwrap();
        assert_eq!(WindowsClipboard.get_files(), Err(ClipboardError::NoFiles));
    }

    #[test]
    #[ignore = "opens the real clipboard"]
    fn real_clipboard_opens_once_per_thread() {
        let first = open(100).unwrap();
        assert!(open(0).is_err());
        drop(first);
        assert!(open(100).is_ok());
    }
}
