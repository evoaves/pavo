//! Opening a file in the application that the operating system uses for it, and a link in the browser: why it did not happen. Ask with
//! [`Context::open_with_default_app`](crate::platform::Context::open_with_default_app) and
//! [`Context::open_in_browser`](crate::platform::Context::open_in_browser). Needs the Cargo feature `open-file`. **Experimental.**

use std::fmt;

/// **Experimental.** Why a file was not opened in another application, from
/// [`Context::open_with_default_app`](crate::platform::Context::open_with_default_app) or in
/// [`PlatformEvent::FileOpened`](crate::platform::PlatformEvent::FileOpened).
///
/// More reasons may be added, so a `match` outside the crate needs a `_` arm:
///
/// ```compile_fail,E0004
/// use pavo_engine::open_file::OpenFileError;
///
/// fn text(error: OpenFileError) -> String {
///     match error {
///         OpenFileError::NotFound => "no such file".into(),
///         OpenFileError::NoApplication => "no application".into(),
///         OpenFileError::Unsupported => "not here".into(),
///         OpenFileError::Busy => "later".into(),
///         OpenFileError::Failed(why) => why,
///     }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpenFileError {
    /// There is no file with this path.
    NotFound,
    /// The system has no application for this kind of file, or the one that it names is gone. Windows can let the
    /// user choose an application instead, and that counts as opened.
    NoApplication,
    /// This system cannot do it: headless, the web, Android, iOS, or a Linux system without the program `xdg-open`.
    Unsupported,
    /// Eight files and links are being opened already. Try again after an answer.
    Busy,
    /// Something else, for example a folder in place of a file, no right to read it, or a user who refused the question of the system.
    /// The text says what, for a log. It can be in the language of the system.
    Failed(String),
}

impl fmt::Display for OpenFileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound => f.write_str("the file does not exist"),
            Self::NoApplication => f.write_str("no application opens this kind of file"),
            Self::Unsupported => {
                f.write_str("this system cannot open a file in another application")
            }
            Self::Busy => f.write_str("too many files are being opened"),
            Self::Failed(why) => write!(f, "the file could not be opened: {why}"),
        }
    }
}

impl std::error::Error for OpenFileError {}

/// **Experimental.** Why a link was not opened in the browser, from
/// [`Context::open_in_browser`](crate::platform::Context::open_in_browser) or in
/// [`PlatformEvent::LinkOpened`](crate::platform::PlatformEvent::LinkOpened).
///
/// More reasons may be added, so a `match` outside the crate needs a `_` arm:
///
/// ```compile_fail,E0004
/// use pavo_engine::open_file::OpenLinkError;
///
/// fn text(error: OpenLinkError) -> String {
///     match error {
///         OpenLinkError::NotWeb => "not a web address".into(),
///         OpenLinkError::NoHost => "no host".into(),
///         OpenLinkError::UserName => "a user name".into(),
///         OpenLinkError::Character(c) => format!("{c:?}"),
///         OpenLinkError::TooLong => "too long".into(),
///         OpenLinkError::NoApplication => "no browser".into(),
///         OpenLinkError::Unsupported => "not here".into(),
///         OpenLinkError::Busy => "later".into(),
///         OpenLinkError::Failed(why) => why,
///     }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum OpenLinkError {
    /// The link does not start with `http://` or `https://`. Nothing else is ever opened: no `file:`, no `javascript:`, no address
    /// of another application, no path.
    NotWeb,
    /// There is no name or number of a computer after `http://` or `https://`, or what follows it is no port.
    NoHost,
    /// There is an `@` before the path, as in `https://bank.example@other.example/`. That link leads to `other.example`; what stands
    /// before the `@` is the name of a user, and is mostly there to deceive.
    UserName,
    /// The link contains this character, which is refused at that place: see [`check_link`].
    Character(char),
    /// The link is longer than 2048 bytes.
    TooLong,
    /// The system has no browser.
    NoApplication,
    /// This system cannot do it: headless, the web, Android, iOS, or a Linux system without the program `xdg-open`.
    Unsupported,
    /// Eight links and files are being opened already. Try again after an answer.
    Busy,
    /// Something else. The text says what, for a log. It can be in the language of the system.
    Failed(String),
}

impl fmt::Display for OpenLinkError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotWeb => f.write_str("the link does not start with http:// or https://"),
            Self::NoHost => f.write_str("the link has no valid name of a computer"),
            Self::UserName => {
                f.write_str("the link has a user name before the name of the computer")
            }
            // Mã số chứ không phải chính ký tự: nó có thể xuống dòng hay đảo chiều chữ của thông báo.
            Self::Character(c) => {
                write!(f, "the link contains the character U+{:04X}", u32::from(*c))
            }
            Self::TooLong => write!(f, "the link is longer than {LONGEST_LINK} bytes"),
            Self::NoApplication => f.write_str("the system has no browser"),
            Self::Unsupported => f.write_str("this system cannot open a link in a browser"),
            Self::Busy => f.write_str("too many links and files are being opened"),
            Self::Failed(why) => write!(f, "the link could not be opened: {why}"),
        }
    }
}

impl std::error::Error for OpenLinkError {}

/// Lỗi của phần mở tệp, vì liên kết đi cùng đường đó.
impl OpenLinkError {
    pub(crate) fn from_opening(error: OpenFileError) -> Self {
        match error {
            OpenFileError::NotFound => Self::Failed("the system did not find it".into()),
            OpenFileError::NoApplication => Self::NoApplication,
            OpenFileError::Unsupported => Self::Unsupported,
            OpenFileError::Busy => Self::Busy,
            OpenFileError::Failed(why) => Self::Failed(why),
        }
    }
}

/// Windows không nhận địa chỉ dài hơn 2083 đơn vị (`INTERNET_MAX_URL_LENGTH`, tính cả số 0 ở cuối).
const LONGEST_LINK: usize = 2048;

/// **Experimental.** Whether [`Context::open_in_browser`](crate::platform::Context::open_in_browser) accepts `url`. It checks by itself,
/// so this function is only for a host of your own and for a link that should look disabled.
///
/// A link must start with `http://` or `https://`, in capital or small letters, and name a computer. It is refused, never repaired,
/// when it is longer than 2048 bytes or contains one of these characters:
///
/// - white space and control characters, those of Unicode included;
/// - characters that change the direction of text, and characters that do not show, such as U+200B (zero width space) and U+00AD
///   (soft hyphen);
/// - `"`, `<`, `>`, `\`, `^`, `` ` ``, `{`, `|` and `}`. In an address they are written as `%22` and so on.
///
/// The part before the path is checked more strictly, so that it shows which computer is asked:
///
/// - a user name, as in `https://bank.example@other.example/`, is refused. An `@` after the name of the computer is a character like
///   any other;
/// - a name has letters and digits of any alphabet, `-`, `.` and `_`. A `%`, and a symbol or full-width character that a browser reads
///   as another one or that looks like a `/`, is refused;
/// - a number of IPv6 stands in `[` and `]`, and a port is a number up to 65535.
///
/// **An accepted link is not a trustworthy one.** Letters of other alphabets can look like Latin ones, and a name can say anything, as
/// in `https://bank.example.other.example/`. Show the whole target when the text comes from a stranger.
///
/// ```
/// use pavo_engine::open_file::{OpenLinkError, check_link};
///
/// assert_eq!(check_link("https://example.com/a?b=c#d"), Ok(()));
/// assert_eq!(check_link("file:///etc/passwd"), Err(OpenLinkError::NotWeb));
/// assert_eq!(check_link("https://example.com/a b"), Err(OpenLinkError::Character(' ')));
/// assert_eq!(check_link("https://bank.example@other.example"), Err(OpenLinkError::UserName));
/// ```
///
/// # Errors
///
/// [`OpenLinkError::TooLong`], [`NotWeb`](OpenLinkError::NotWeb), [`Character`](OpenLinkError::Character),
/// [`UserName`](OpenLinkError::UserName) or [`NoHost`](OpenLinkError::NoHost). A link with several faults gets one of them.
pub fn check_link(url: &str) -> Result<(), OpenLinkError> {
    if url.len() > LONGEST_LINK {
        return Err(OpenLinkError::TooLong);
    }
    let after = |scheme: &str| {
        let (head, rest) = url.split_at_checked(scheme.len())?;
        head.eq_ignore_ascii_case(scheme).then_some(rest)
    };
    let rest = after("https://")
        .or_else(|| after("http://"))
        .ok_or(OpenLinkError::NotWeb)?;
    if let Some(refused) = rest.chars().find(|c| !may_stand_in_a_link(*c)) {
        return Err(OpenLinkError::Character(refused));
    }
    check_place(rest.split(['/', '?', '#']).next().unwrap_or_default())
}

/// `place` là phần giữa `//` và đường dẫn: tên máy và cổng. Chỉ nhận chữ mà mọi chương trình đọc thành cùng một máy.
fn check_place(place: &str) -> Result<(), OpenLinkError> {
    if place.contains('@') {
        return Err(OpenLinkError::UserName);
    }
    let (named, port) = if let Some(rest) = place.strip_prefix('[') {
        let (address, port) = rest.split_once(']').ok_or(OpenLinkError::NoHost)?;
        (address.parse::<std::net::Ipv6Addr>().is_ok(), port)
    } else {
        let (name, port) = place.split_at(place.find(':').unwrap_or(place.len()));
        if let Some(refused) = name.chars().find(|c| !may_stand_in_a_name(*c)) {
            return Err(OpenLinkError::Character(refused));
        }
        (name.contains(char::is_alphanumeric), port)
    };
    // `parse` nhận cả `+80`.
    let is_port = |digits: &str| {
        digits.is_empty()
            || digits.bytes().all(|b| b.is_ascii_digit()) && digits.parse::<u16>().is_ok()
    };
    if named && (port.is_empty() || port.strip_prefix(':').is_some_and(is_port)) {
        Ok(())
    } else {
        Err(OpenLinkError::NoHost)
    }
}

fn may_stand_in_a_link(c: char) -> bool {
    !(c.is_whitespace() || c.is_control() || is_unseen(c) || "\"<>\\^`{|}".contains(c))
}

/// Ký tự không hiện gì, hay đổi chiều hoặc dáng của chữ quanh nó: địa chỉ hiện ra khác địa chỉ được mở.
fn is_unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffc}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

/// Trong tên máy, trình duyệt giải mã `%` và đổi chữ toàn hình hay ký hiệu ghép thành chữ ASCII (`／` thành `/`, `℀` thành `a/c`), còn vài
/// ký hiệu chỉ trông giống `/` hay `.`. Tên máy không cần chữ nào của các khối đó, nên bị từ chối cả khối.
fn may_stand_in_a_name(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_alphanumeric() || "-._".contains(c);
    }
    !matches!(
        c,
        '\u{80}'..='\u{b6}'
            | '\u{b8}'..='\u{bf}'
            | '\u{2000}'..='\u{2bff}'
            | '\u{2e00}'..='\u{2e7f}'
            | '\u{3000}'..='\u{3004}'
            | '\u{3008}'..='\u{3020}'
            | '\u{3030}'..='\u{303f}'
            | '\u{3200}'..='\u{33ff}'
            | '\u{fe10}'..='\u{fe1f}'
            | '\u{fe30}'..='\u{fe6f}'
            | '\u{ff00}'..='\u{ff65}'
            | '\u{ffe0}'..='\u{ffff}'
            | '\u{1f000}'..='\u{1faff}'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_addresses_are_accepted_as_they_are() {
        for url in [
            "http://a",
            "https://example.com",
            "HTTPS://Example.COM/A",
            "hTtP://example.com:8080/a/b.html?x=1&y=%22#part",
            "https://[2001:db8::1]:8443/",
            "https://[::ffff:127.0.0.1]",
            "https://127.0.0.1?x",
            "https://example.com:/",
            "https://example.com.:65535#a",
            "https://a_b.xn--v-dna.example/",
            "https://ví-dụ.vn/đường/dẫn",
            // Dấu đứng riêng (chữ Việt tách dấu, chữ Hindi), chữ Hán, chữ Ả Rập.
            "https://vi\u{301}-du\u{323}.vn/",
            "https://हिन्दी.भारत/",
            "https://例え.テスト/",
            "https://مثال.إختبار/",
            "https://example.com/$(x)';&*~!,[1]%",
            "https://example.com/／。℀",
        ] {
            assert_eq!(check_link(url), Ok(()), "{url}");
        }
    }

    /// `https://bank.example@other.example` dẫn tới `other.example`. Sau tên máy thì `@` là một ký tự thường.
    #[test]
    fn a_user_name_before_the_computer_is_refused() {
        for url in [
            "https://user@example.com",
            "https://user:secret@example.com/",
            "HTTP://bank.example@other.example:80/a",
            "https://bank.example:443@other.example?a",
            "https://a@b@other.example#a",
            "https://@other.example/",
            "https://user@/",
            "https://user:secret@:80/a",
            "https://bank.example%2flogin@other.example/",
            "https://user@[::1]/",
        ] {
            assert_eq!(check_link(url), Err(OpenLinkError::UserName), "{url:?}");
        }
        for url in [
            "https://example.com/@user",
            "https://example.com?mail=a@b.example",
            "https://example.com#@",
            "https://example.com/https://a@b.example/",
        ] {
            assert_eq!(check_link(url), Ok(()), "{url:?}");
        }
    }

    /// Những chữ mà hai chương trình có thể đọc thành hai máy khác nhau.
    #[test]
    fn a_port_or_a_bracket_that_is_none_is_refused() {
        for url in [
            "https://example.com:a/",
            "https://example.com:80a/",
            "https://example.com:+80/",
            "https://example.com:65536/",
            "https://example.com:80:90/",
            "https://example.com:٨٠/",
            "https://2001:db8::1/",
            "https://[::1/",
            "https://[::1]other.example/",
            "https://[::1].other.example/",
            "https://[::1]:x/",
            "https://[::1]]/",
            "https://[fe80::1%25eth0]/",
            "https://[example.com]/",
            "https://[v1.a]/",
        ] {
            assert_eq!(check_link(url), Err(OpenLinkError::NoHost), "{url:?}");
        }
    }

    /// Trình duyệt giải mã `%` và đổi chữ toàn hình trong tên máy, nên tên hiện ra không phải tên được mở.
    #[test]
    fn a_name_of_a_computer_has_no_disguise() {
        for c in "%!$&'()*+,;=~[]¡¨¼½‐․⁄℀℅⑴⒈∕⧸⸺。〳㏂︓﹫＃％．／：？＠｡😀".chars()
        {
            for url in [
                format!("https://{c}example.com/"),
                format!("https://bank.example{c}other.example/"),
                format!("https://example.com{c}"),
                format!("https://example.com{c}:80"),
            ] {
                // `[` ở đầu mở một địa chỉ IPv6.
                let wanted = if url.starts_with("https://[") {
                    OpenLinkError::NoHost
                } else {
                    OpenLinkError::Character(c)
                };
                assert_eq!(check_link(&url), Err(wanted), "{url:?}");
            }
        }
    }

    #[test]
    fn everything_but_a_web_address_is_refused() {
        for url in [
            "",
            "http",
            "http:/",
            "http:example.com",
            "https:\\\\example.com",
            "httpss://example.com",
            "example.com",
            "//example.com",
            "/usr/bin/true",
            "C:\\Windows\\System32\\calc.exe",
            "\\\\server\\share\\a.exe",
            "-x",
            "--version",
            "file:///etc/passwd",
            "javascript:alert(1)//http://example.com",
            "data:text/html,x",
            "ftp://example.com",
            "ms-settings:about",
            "mailto:a@example.com",
            "view-source:https://example.com",
            " https://example.com",
            "\u{202e}https://example.com",
            "\u{feff}https://example.com",
            "ｈttps://example.com",
            "ếttp://example.com",
        ] {
            assert_eq!(check_link(url), Err(OpenLinkError::NotWeb), "{url:?}");
        }
    }

    #[test]
    fn a_link_without_a_computer_is_refused() {
        for url in [
            "http://",
            "https:///example.com",
            "https://?example.com",
            "https://#example.com",
            "https://:80/",
            "https://[]/",
            "https://./",
            "https://..:80/",
            "https://-/a",
        ] {
            assert_eq!(check_link(url), Err(OpenLinkError::NoHost), "{url:?}");
        }
    }

    /// Ở mọi chỗ của địa chỉ, kể cả chỗ cuối cùng.
    #[test]
    fn a_character_that_no_address_contains_is_refused_everywhere() {
        let controls = (0..=0x20).chain(0x7f..=0xa0);
        let directions = [0x61c, 0x200e, 0x200f]
            .into_iter()
            .chain(0x202a..=0x202e)
            .chain(0x2066..=0x2069);
        let spaces = [0x1680, 0x2003, 0x2028, 0x2029, 0x202f, 0x3000];
        // Không hiện gì trên màn hình, kể cả các thẻ U+E0000 giấu được cả một câu.
        let invisible = [
            0xad, 0x34f, 0x115f, 0x1160, 0x17b4, 0x17b5, 0x2800, 0x3164, 0xfeff, 0xffa0, 0xfffc,
        ]
        .into_iter()
        .chain(0x180b..=0x180f)
        .chain(0x200b..=0x200d)
        .chain(0x2060..=0x206f)
        .chain(0xfe00..=0xfe0f)
        .chain(0x1_d173..=0x1_d17a)
        .chain([0xe_0001, 0xe_0041, 0xe_007f, 0xe_0100, 0xe_01ef]);
        let codes = controls.chain(directions).chain(spaces).chain(invisible);
        let refused = codes
            .map(|code| char::from_u32(code).unwrap())
            .chain("\"<>\\^`{|}".chars());
        for c in refused {
            for url in [
                format!("https://{c}example.com"),
                format!("https://exam{c}ple.com/"),
                format!("https://example.com/a{c}b"),
                format!("https://example.com/?a={c}"),
                format!("https://example.com{c}"),
            ] {
                assert_eq!(
                    check_link(&url),
                    Err(OpenLinkError::Character(c)),
                    "{url:?}"
                );
            }
        }
    }

    #[test]
    fn the_length_is_limited_in_bytes() {
        let long = |bytes: usize| format!("https://a/{}", "x".repeat(bytes - 10));
        assert_eq!(check_link(&long(2048)), Ok(()));
        assert_eq!(check_link(&long(2049)), Err(OpenLinkError::TooLong));
        let wide = format!("https://a/{}", "ế".repeat(700));
        assert_eq!(check_link(&wide), Err(OpenLinkError::TooLong));
    }

    /// Thông báo không được mang ký tự bị từ chối: nó xuống dòng trong nhật ký, hay đảo chiều chữ trên màn hình.
    #[test]
    fn the_message_names_a_character_by_its_number() {
        for (c, number) in [('\n', "U+000A"), ('\u{202e}', "U+202E"), ('"', "U+0022")] {
            let text = OpenLinkError::Character(c).to_string();
            assert!(text.contains(number) && !text.contains(c), "{text:?}");
        }
    }
}
