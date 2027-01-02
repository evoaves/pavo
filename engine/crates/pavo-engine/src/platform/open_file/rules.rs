//! Luật của phần Windows, không gọi Win32 nên chạy thử được trên mọi hệ: đường dẫn nào shell hiểu đúng, và mã lỗi của nó nghĩa là gì.

use super::Outcome;
use crate::runtime::open_file::OpenFileError;

/// Mở `path` bằng `shell`, hàm nhận đường dẫn và thư mục làm việc rồi trả mã lỗi của Windows. `still_there` cho biết tệp còn không.
pub(super) fn open(
    path: &[u16],
    still_there: impl FnOnce() -> bool,
    shell: impl FnOnce(&[u16], Option<&[u16]>) -> Result<(), i32>,
) -> Outcome {
    let Some(plain) = plain(path) else {
        return Err(OpenFileError::Failed(
            "Windows cannot open a file with this name".into(),
        ));
    };
    shell(&plain, folder(&plain)).map_err(|code| reason(code, still_there))
}

/// Mở `url`, đã qua `check_link`, bằng cùng `shell` với tệp: nó đổi chữ thành một mục của shell, nên không dòng lệnh nào được dựng
/// ở đây và không tệp nào được tìm.
pub(super) fn open_link(
    url: &str,
    shell: impl FnOnce(&[u16], Option<&[u16]>) -> Result<(), i32>,
) -> Outcome {
    let units: Vec<u16> = url.encode_utf16().collect();
    // Không có tệp nào để thiếu: thứ không thấy là trình duyệt đã đăng ký.
    shell(&units, None).map_err(|code| reason(code, || true))
}

const SLASH: u16 = b'\\' as u16;

/// Thư mục làm việc dài hơn thì `CreateProcess` từ chối (`MAX_PATH` trừ chỗ cho một tên 8.3).
const LONGEST_FOLDER: usize = 247;

/// `path` ở dạng mà shell đọc được: `X:\...` hay `\\máy\...`. Shell từ chối dạng `\\?\`, nên tiền tố đó được bỏ, trừ khi tên còn lại sẽ bị
/// Windows hiểu thành thứ khác (`None`).
fn plain(path: &[u16]) -> Option<Vec<u16>> {
    let starts = |text: &str| {
        let text: Vec<u16> = text.encode_utf16().collect();
        let head = path.get(..text.len())?;
        let same = head.iter().zip(&text).all(|(a, b)| lower(*a) == lower(*b));
        same.then(|| &path[text.len()..])
    };
    let (plain, verbatim) = if let Some(rest) = starts(r"\\?\UNC\") {
        ([&[SLASH, SLASH], rest].concat(), true)
    } else if let Some(rest) = starts(r"\\?\") {
        (rest.to_vec(), true)
    } else {
        (path.to_vec(), false)
    };
    let names = match *plain.as_slice() {
        [drive, colon, SLASH, ref rest @ ..]
            if lower(drive).is_ascii_lowercase() && colon == u16::from(b':') =>
        {
            rest
        }
        [SLASH, SLASH, ref rest @ ..]
            if rest
                .first()
                .is_some_and(|first| !b".?\\".map(u16::from).contains(first)) =>
        {
            rest
        }
        _ => return None,
    };
    // Dấu hai chấm chỉ còn có thể là một luồng dữ liệu phụ của tệp.
    let fine = !names.contains(&u16::from(b':'))
        && names
            .split(|unit| *unit == SLASH)
            .all(|name| keeps_its_end(name) && (!verbatim || keeps_its_meaning(name)));
    fine.then_some(plain)
}

/// Chữ thường của một đơn vị ASCII; đơn vị khác thành một ký tự không phải chữ cái ASCII.
fn lower(unit: u16) -> char {
    char::from_u32(unit.into())
        .unwrap_or(char::REPLACEMENT_CHARACTER)
        .to_ascii_lowercase()
}

/// Shell bỏ dấu chấm và dấu cách ở cuối mọi tên. Windows thì giữ dấu cách ở cuối tên thư mục, kể cả ngoài dạng `\\?\`: `C:\d \a.txt`
/// là một tệp có thật, còn shell mở `C:\d\a.txt`.
fn keeps_its_end(name: &[u16]) -> bool {
    !name
        .last()
        .is_some_and(|last| b". ".map(u16::from).contains(last))
}

/// Ngoài dạng `\\?\`, Windows đổi `/` thành `\`, bỏ tên rỗng, và hiểu vài tên là thiết bị.
fn keeps_its_meaning(name: &[u16]) -> bool {
    let name = String::from_utf16_lossy(name);
    let stem = name.split('.').next().unwrap_or_default();
    let stem = stem.trim_end_matches(' ').to_ascii_lowercase();
    let numbered = ["com", "lpt"].iter().any(|device| {
        stem.strip_prefix(device).is_some_and(|number| {
            let mut number = number.chars();
            matches!(number.next(), Some('0'..='9' | '¹' | '²' | '³')) && number.next().is_none()
        })
    });
    let device =
        numbered || ["con", "prn", "aux", "nul", "conin$", "conout$"].contains(&stem.as_str());
    !name.is_empty() && !name.contains('/') && !device
}

/// Thư mục chứa tệp; `None` nếu dài quá, và khi đó ứng dụng được mở đứng ở thư mục của tiến trình này.
fn folder(plain: &[u16]) -> Option<&[u16]> {
    let end = plain.iter().rposition(|unit| *unit == SLASH)?;
    // `C:` không có dấu chéo là "thư mục đang đứng của ổ C".
    let end = if end == 2 { 3 } else { end };
    (end <= LONGEST_FOLDER).then(|| &plain[..end])
}

/// Lý do ứng với mã lỗi của Win32, hay `HRESULT`, mà shell trả.
fn reason(code: i32, still_there: impl FnOnce() -> bool) -> OpenFileError {
    const FILE_NOT_FOUND: i32 = 2;
    const PATH_NOT_FOUND: i32 = 3;
    const NO_ASSOCIATION: i32 = 1155;
    /// `HRESULT` bọc một mã Win32 ở 16 bit thấp.
    const WIN32: u32 = 0x8007_0000;
    let parsing = code as u32 & 0xffff_0000 == WIN32;
    let code = if parsing { code & 0xffff } else { code };
    let missing = matches!(code, FILE_NOT_FOUND | PATH_NOT_FOUND);
    if missing && !still_there() {
        OpenFileError::NotFound
    } else if code == NO_ASSOCIATION || (missing && !parsing) {
        // `missing` ở đây: shell đã tìm ra tệp, nên thứ bị thiếu là chương trình đã đăng ký cho nó.
        OpenFileError::NoApplication
    } else {
        OpenFileError::Failed(std::io::Error::from_raw_os_error(code).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// Đường dẫn và thư mục mà shell nhận được; `None` là không gọi shell.
    fn asked(path: &str) -> Option<(String, Option<String>)> {
        let mut asked = None;
        let outcome = open(
            &wide(path),
            || true,
            |file, folder| {
                let text = |units: &[u16]| String::from_utf16(units).unwrap();
                asked = Some((text(file), folder.map(text)));
                Ok(())
            },
        );
        match outcome {
            Ok(()) => assert!(asked.is_some()),
            Err(OpenFileError::Failed(why)) if why.contains("name") => assert!(asked.is_none()),
            other => panic!("{path}: {other:?}"),
        }
        asked
    }

    fn failure(code: u32, still_there: bool) -> OpenFileError {
        open(&wide(r"C:\a.txt"), || still_there, |_, _| Err(code as i32)).unwrap_err()
    }

    #[test]
    fn the_shell_gets_the_path_and_its_folder() {
        for (path, folder) in [
            (r"C:\dir\phim & nhạc, 100%TEMP% (1).mp4", r"C:\dir"),
            (r"C:\a.txt", r"C:\"),
            (r"\\server\share\x\a.txt", r"\\server\share\x"),
        ] {
            assert_eq!(asked(path), Some((path.into(), Some(folder.into()))));
        }
    }

    /// Shell không đọc được dạng `\\?\`.
    #[test]
    fn a_verbatim_path_is_rewritten() {
        for (path, plain) in [
            (r"\\?\C:\dir\a.txt", r"C:\dir\a.txt"),
            (r"\\?\UNC\server\share\a.txt", r"\\server\share\a.txt"),
            (r"\\?\UNC\a\share\a.txt", r"\\a\share\a.txt"),
            (r"\\?\UNC\xcon\share\a.txt", r"\\xcon\share\a.txt"),
            (r"\\?\unc\server\share\a.txt", r"\\server\share\a.txt"),
        ] {
            assert_eq!(asked(path).unwrap().0, plain);
        }
    }

    /// Viết lại những tên này thì Windows hiểu thành một tệp khác hay một thiết bị, và có thể chạy nhầm tệp.
    #[test]
    fn a_path_that_would_change_its_meaning_is_refused() {
        for path in [
            r"\\?\C:\dir\a.exe.",
            r"\\?\C:\dir\a.exe ",
            r"\\?\C:\dir.\a.txt",
            r"\\?\C:\dir\..\a.txt",
            r"\\?\C:\dir\\a.txt",
            r"\\?\C:\dir/a.txt",
            r"\\?\C:\dir\nul",
            r"\\?\C:\dir\Com1.txt",
            r"\\?\C:\dir\aux .txt",
            r"\\?\C:\dir\LPT².txt",
            r"\\?\GLOBALROOT\Device\x\a.txt",
            r"\\?\Volume{0}\a.txt",
            r"\\.\NUL",
            r"\\.\C:\a.txt",
            // Tệp có thật, nhưng shell bỏ dấu cách ở cuối tên thư mục rồi tìm ra `C:\dir\a.txt`.
            r"C:\dir \a.txt",
            r"C:\dir \sub\a.txt",
            r"C:\...\a.txt",
            r"\\server\share\dir \a.txt",
            r"C:\dir\a.txt:hidden.exe",
            r"\\server\share\a.txt:b",
            r"C:a.txt",
            r"a.txt",
            "",
        ] {
            assert_eq!(asked(path), None, "{path}");
        }
        for path in [
            r"\\?\C:\dir\com.txt",
            r"\\?\C:\.x\console.txt",
            r"\\?\C:\COM10",
            r"C:\ dir\.x\ a.b .txt",
            // Từ Windows 11 đây là một tệp thường, và shell hiểu cũng vậy; bản trước đã đổi nó thành `\\.\nul`.
            r"C:\dir\nul.txt",
        ] {
            assert!(asked(path).is_some(), "{path}");
        }
    }

    /// Shell nhận nguyên địa chỉ, không kèm thư mục làm việc.
    #[test]
    fn a_link_reaches_the_shell_as_it_is() {
        let url = "HTTPS://ví-dụ.vn/%22a%TEMP%?b=c&d#e";
        let mut asked = None;
        let outcome = open_link(url, |text, folder| {
            asked = Some((String::from_utf16(text).unwrap(), folder.is_some()));
            Ok(())
        });
        assert_eq!(outcome, Ok(()));
        assert_eq!(asked, Some((url.to_owned(), false)));
    }

    #[test]
    fn a_link_without_a_browser_says_so() {
        let failure = |code: u32| open_link("https://a", |_, _| Err(code as i32)).unwrap_err();
        for code in [1155, 2, 3] {
            assert_eq!(failure(code), OpenFileError::NoApplication);
        }
        for code in [1223, 0x8007_0002, 0x8000_4005] {
            assert!(matches!(failure(code), OpenFileError::Failed(_)));
        }
    }

    /// `CreateProcess` không nhận thư mục làm việc dài, còn tệp thì vẫn mở được.
    #[test]
    fn a_long_folder_is_left_out() {
        let long = format!(r"C:\{}\a.txt", "x".repeat(300));
        assert_eq!(asked(&format!(r"\\?\{long}")), Some((long, None)));
    }

    #[test]
    fn the_codes_of_windows_become_reasons() {
        assert_eq!(failure(1155, true), OpenFileError::NoApplication);
        for missing in [2, 3, 0x8007_0002, 0x8007_0003] {
            assert_eq!(failure(missing, false), OpenFileError::NotFound);
        }
        // Tệp còn đó: thứ không thấy là ứng dụng đã đăng ký.
        for missing in [2, 3] {
            assert_eq!(failure(missing, true), OpenFileError::NoApplication);
        }
        // Chưa tới lúc tìm ứng dụng: shell không hiểu đường dẫn.
        assert!(matches!(
            failure(0x8007_0002, true),
            OpenFileError::Failed(_)
        ));
        assert!(matches!(failure(1223, true), OpenFileError::Failed(why) if why.contains("1223")));
        assert!(matches!(
            failure(0x8000_4005, true),
            OpenFileError::Failed(_)
        ));
    }
}
