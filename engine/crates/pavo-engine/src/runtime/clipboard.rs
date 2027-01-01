//! Clipboard: text (ADR 0016, decision 8) and reading a list of files. The error types, the byte limit, the gate
//! (user gesture and focus) and the logic that applies commands after `App::event`. These are pure functions that
//! know nothing about `winit` or the clipboard of the operating system: the OS calls are in `platform`, and headless
//! uses a clipboard in memory, so every rule can be tested on every platform.
//!
//! Contract:
//! - Writing is a deferred command (`Context::set_clipboard_text`), applied after `event`. The last call wins, and it
//!   is applied only when the window has focus. Write errors of the operating system are not reported (ADR 0016
//!   section 9.1, Q5).
//! - Reading is a request (`Context::request_clipboard_text`); the result comes as `PlatformEvent::ClipboardText`
//!   right after the current event. The request is served only when it is sent while a `Key` or `PointerButton` event
//!   (press or release) is handled AND the window has focus; otherwise the result is `Err(ClipboardError::NotAllowed)`
//!   and the clipboard is not touched.
//! - Read replies come in the order of the requests (see `platform::dispatch::dispatch_follow_ups`): after the event
//!   that asked and before the `Frame` of that frame.
//! - The list of files (`Context::request_clipboard_files`, `PlatformEvent::ClipboardFiles`) can only be read, through
//!   the same gate; if one event asks for both, the text comes first.
//! - Images (`Context::request_clipboard_image`, `PlatformEvent::ClipboardImage`) go through that gate too. A refusal
//!   comes at once, as above; an image is copied right away, decoded on another thread (`ImageJob`) and comes later.
//! - The content is not logged; the `Debug` output of errors and of pending commands does not contain the content.

use std::fmt;
use std::path::PathBuf;

use crate::error::Error;
use crate::graphics::image::{DecodeLimits, DecodedImage};
use crate::runtime::event::PlatformEvent;

/// The largest size of clipboard text in UTF-8 bytes, for both writing and reading: 16 MiB (ADR 0016, decision 8).
///
/// What it covers when reading: on Linux and Windows a longer text is refused before the engine copies it (Windows itself
/// may already have brought it into the process). On macOS it limits the data handed to the application, not how much the
/// backend of the operating system reads or allocates: the engine receives the whole string from the backend and only
/// then compares the length (`TooLarge`, the content is dropped); the cost for the backend of reading a clipboard above
/// the limit has not been measured.
pub const MAX_CLIPBOARD_TEXT_BYTES: usize = 16 * 1024 * 1024;

/// A clipboard error, received in `PlatformEvent::ClipboardText` or from `Context::set_clipboard_text`.
///
/// No variant contains the content of the clipboard (not even in `Debug`); `Os` only carries the error message of the
/// operating system.
///
/// `#[non_exhaustive]`: outside the crate, a `match` needs a `_` arm, so that adding a variant later does not break
/// code.
///
/// ```compile_fail,E0004
/// // Lists EVERY variant without a `_` arm: this must NOT compile (the enum is `#[non_exhaustive]`).
/// use pavo_engine::clipboard::ClipboardError;
///
/// fn describe(error: ClipboardError) -> &'static str {
///     match error {
///         ClipboardError::Unavailable => "unavailable",
///         ClipboardError::NotAllowed => "not allowed",
///         ClipboardError::NotText => "not text",
///         ClipboardError::NoFiles => "no files",
///         ClipboardError::NoImage => "no image",
///         ClipboardError::Image(_) => "image",
///         ClipboardError::TooLarge { .. } => "too large",
///         ClipboardError::Os(_) => "os",
///     }
/// }
/// ```
///
/// The right way: always have a `_` arm.
///
/// ```
/// use pavo_engine::clipboard::ClipboardError;
///
/// fn should_retry(error: &ClipboardError) -> bool {
///     match error {
///         ClipboardError::Os(_) | ClipboardError::Unavailable => true,
///         _ => false,
///     }
/// }
/// assert!(!should_retry(&ClipboardError::NotAllowed));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ClipboardError {
    /// The system clipboard cannot be opened (for example Linux without an X11 display, where the Wayland
    /// compositor does not let the engine reach the clipboard either).
    Unavailable,
    /// A read outside a user gesture (`Key`/`PointerButton`), or while the window does not have focus.
    NotAllowed,
    /// The clipboard has no text (empty text included).
    NotText,
    /// **Experimental.** The clipboard holds no files. Only for [`PlatformEvent::ClipboardFiles`].
    NoFiles,
    /// **Experimental.** The clipboard holds no image that the engine reads. Only for [`PlatformEvent::ClipboardImage`].
    NoImage,
    /// **Experimental.** The clipboard holds an image that cannot be used: [`Error::Budget`] if it is over the limits of the
    /// request, [`Error::Image`] if it is damaged or of an unknown kind. Only for [`PlatformEvent::ClipboardImage`].
    Image(Error),
    /// The text is longer than [`MAX_CLIPBOARD_TEXT_BYTES`]. When reading on macOS, the backend has already
    /// returned the whole content before it is dropped: the limit is on the data handed to the application, not on how
    /// much the backend reads. On Linux and Windows the engine stops before it copies more than the limit.
    TooLarge {
        /// The actual length (UTF-8 bytes). On Linux it can be less than that, but always above the limit, when the text
        /// comes through Wayland, in parts or in an old encoding: the rest was not read.
        len: usize,
    },
    /// Another error of the operating system; the string is the error message and does NOT contain the clipboard
    /// content.
    Os(String),
}

impl fmt::Display for ClipboardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("system clipboard is unavailable"),
            Self::NotAllowed => f.write_str(
                "clipboard read is only allowed while handling a key or pointer button event \
                 of a focused window",
            ),
            Self::NotText => f.write_str("clipboard has no text"),
            Self::NoFiles => f.write_str("clipboard has no files"),
            Self::NoImage => f.write_str("clipboard has no image"),
            Self::Image(error) => write!(f, "clipboard image cannot be used: {error}"),
            Self::TooLarge { len } => write!(
                f,
                "clipboard text is {len} bytes, more than the {MAX_CLIPBOARD_TEXT_BYTES}-byte limit"
            ),
            Self::Os(message) => write!(f, "clipboard error: {message}"),
        }
    }
}

impl std::error::Error for ClipboardError {}

/// `Err(TooLarge)` nếu `len` byte vượt [`MAX_CLIPBOARD_TEXT_BYTES`].
pub(crate) fn check_text_len(len: usize) -> Result<(), ClipboardError> {
    if len > MAX_CLIPBOARD_TEXT_BYTES {
        return Err(ClipboardError::TooLarge { len });
    }
    Ok(())
}

/// Giải mã ảnh đã chép từ clipboard; chạy ở luồng khác vì ảnh lớn mất nhiều thời gian.
pub(crate) type ImageJob = Box<dyn FnOnce() -> Result<DecodedImage, ClipboardError> + Send>;

/// Clipboard thật (hệ điều hành, ở `platform`) hoặc giả (bộ nhớ, ở headless và test).
pub(crate) trait ClipboardBackend {
    /// Đọc văn bản. Có thể trả chuỗi rỗng hoặc dài quá giới hạn: [`apply_clipboard`] chuẩn hoá. Trần
    /// [`MAX_CLIPBOARD_TEXT_BYTES`] được áp lại SAU khi backend trả chuỗi. Backend của Linux và Windows tự dừng ở trần; `arboard`
    /// (macOS) thì không, nên ở đó trần không chặn lượng đọc hay cấp phát (chưa đo chi phí đó).
    fn get_text(&mut self) -> Result<String, ClipboardError>;
    /// Ghi văn bản (đã kiểm độ dài).
    fn set_text(&mut self, text: String) -> Result<(), ClipboardError>;
    /// Đọc danh sách tệp; có thể rỗng. Mặc định cho clipboard chỉ có văn bản.
    fn get_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
        Err(ClipboardError::NoFiles)
    }
    /// Chép ảnh, chưa giải mã; trên Linux việc trả về chép luôn, ở luồng của nó. Mặc định cho clipboard chỉ có văn bản.
    fn get_image(&mut self, _limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
        Err(ClipboardError::NoImage)
    }
}

/// Clipboard trong bộ nhớ của headless: bắt đầu rỗng, không bao giờ chạm clipboard của hệ thống.
#[derive(Debug, Default)]
pub(crate) struct MemoryClipboard {
    text: String,
}

impl ClipboardBackend for MemoryClipboard {
    fn get_text(&mut self) -> Result<String, ClipboardError> {
        Ok(self.text.clone())
    }

    fn set_text(&mut self, text: String) -> Result<(), ClipboardError> {
        self.text = text;
        Ok(())
    }
}

/// Văn bản chờ ghi. `Debug` chỉ in độ dài, để `Debug` của `Commands` không lộ nội dung.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct PendingWrite(pub(crate) String);

impl fmt::Debug for PendingWrite {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PendingWrite")
            .field("len", &self.0.len())
            .finish()
    }
}

/// Sự kiện đang xử lý thuộc loại nào, xét theo clipboard. Tính TRƯỚC khi đưa sự kiện cho app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EventOrigin {
    /// Cử chỉ người dùng: `Key` hoặc `PointerButton`, cả nhấn lẫn nhả (menu "Dán" thường chạy khi nhả chuột).
    Gesture,
    /// Chính `PlatformEvent::ClipboardText`, `ClipboardFiles` hoặc `ClipboardImage`: yêu cầu đọc trong lúc này bị bỏ qua (không phát sự kiện),
    /// để app đọc lại ở mỗi lần nhận kết quả không thành vòng lặp vô hạn.
    Response,
    /// Mọi sự kiện khác (hẹn giờ, `TextInput`, di chuột, cuộn, ...).
    Other,
}

impl EventOrigin {
    /// Loại của `event`.
    pub(crate) fn of(event: &PlatformEvent) -> Self {
        match event {
            PlatformEvent::Key { .. } | PlatformEvent::PointerButton { .. } => Self::Gesture,
            PlatformEvent::ClipboardText(_)
            | PlatformEvent::ClipboardFiles(_)
            | PlatformEvent::ClipboardImage(_) => Self::Response,
            _ => Self::Other,
        }
    }
}

/// Áp lệnh clipboard của một sự kiện: ghi trước (nếu `focused`), rồi đọc nếu có yêu cầu. Trả sự kiện
/// `ClipboardText` phải phát ngay sau sự kiện này, hoặc `None` nếu không có yêu cầu đọc (hoặc yêu cầu
/// gửi trong chính `ClipboardText`).
///
/// Ghi rồi đọc trong cùng sự kiện thì đọc thấy văn bản vừa ghi khi `backend` ghi thành công. Lỗi ghi bị
/// bỏ qua, không báo (ADR 0016 Q5): khi đó, nếu đọc đủ điều kiện (`Gesture` và `focused`), đọc trả nội
/// dung `backend` đang giữ, có thể là nội dung cũ; engine không hứa gì hơn. Không focus thì lệnh ghi bị bỏ
/// và đọc cùng sự kiện cũng bị từ chối (`NotAllowed`, cùng cổng `Gesture && focused`), nên không thấy nội
/// dung cũ. Đọc bị từ chối thì không gọi `backend`. Kết quả đọc rỗng thành `NotText`, dài quá giới hạn
/// thành `TooLarge` (nội dung bị bỏ ngay).
pub(crate) fn apply_clipboard(
    backend: &mut impl ClipboardBackend,
    write: Option<PendingWrite>,
    read: bool,
    origin: EventOrigin,
    focused: bool,
) -> Option<PlatformEvent> {
    if let Some(PendingWrite(text)) = write
        && focused
    {
        // Không báo lỗi ghi của hệ điều hành ở clipboard (ADR 0016 mục 9.1, Q5).
        let _ = backend.set_text(text);
    }
    gated(read, origin, focused, || read_text(backend)).map(PlatformEvent::ClipboardText)
}

/// Như phần đọc của [`apply_clipboard`], cho danh sách tệp: sự kiện `ClipboardFiles` phải phát, hoặc `None`. Gọi sau
/// `apply_clipboard`, để lệnh ghi của cùng sự kiện đã áp.
pub(crate) fn read_clipboard_files(
    backend: &mut impl ClipboardBackend,
    read: bool,
    origin: EventOrigin,
    focused: bool,
) -> Option<PlatformEvent> {
    let files = || {
        let files = backend.get_files()?;
        if files.is_empty() {
            return Err(ClipboardError::NoFiles);
        }
        Ok(files)
    };
    gated(read, origin, focused, files).map(PlatformEvent::ClipboardFiles)
}

/// Như [`read_clipboard_files`], cho ảnh: việc giải mã ảnh vừa chép, hoặc vì sao không có ảnh. `None` là không có gì để trả lời.
pub(crate) fn read_clipboard_image(
    backend: &mut impl ClipboardBackend,
    request: Option<DecodeLimits>,
    origin: EventOrigin,
    focused: bool,
) -> Option<Result<ImageJob, ClipboardError>> {
    let limits = request?;
    gated(true, origin, focused, || backend.get_image(limits))
}

/// Cổng đọc: chỉ gọi `get` trong một cử chỉ của cửa sổ có focus. `None` là không có gì để trả lời.
fn gated<T>(
    read: bool,
    origin: EventOrigin,
    focused: bool,
    get: impl FnOnce() -> Result<T, ClipboardError>,
) -> Option<Result<T, ClipboardError>> {
    if !read || origin == EventOrigin::Response {
        return None;
    }
    Some(if origin == EventOrigin::Gesture && focused {
        get()
    } else {
        Err(ClipboardError::NotAllowed)
    })
}

/// Đọc và chuẩn hoá: rỗng thành `NotText`, quá giới hạn thành `TooLarge`.
fn read_text(backend: &mut impl ClipboardBackend) -> Result<String, ClipboardError> {
    let text = backend.get_text()?;
    if text.is_empty() {
        return Err(ClipboardError::NotText);
    }
    check_text_len(text.len())?;
    Ok(text)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::geometry::Point;
    use crate::memory::MemoryLedger;
    use crate::runtime::context::Context;
    use crate::runtime::input::{ButtonState, Key, Modifiers, NamedKey, PointerButton};
    use crate::runtime::scheduler::{Proxy, TimerKind, Timers, Waker};
    use crate::text::TextSystem;
    use crate::time::Instant;

    const SECRET: &str = "mật-khẩu-bí-mật-42";

    /// Clipboard giả có đếm lời gọi và kết quả đọc đặt trước.
    #[derive(Default)]
    struct Fake {
        stored: Option<String>,
        read: Option<Result<String, ClipboardError>>,
        gets: usize,
        sets: usize,
    }

    impl ClipboardBackend for Fake {
        fn get_text(&mut self) -> Result<String, ClipboardError> {
            self.gets += 1;
            match self.read.clone() {
                Some(result) => result,
                None => self.stored.clone().ok_or(ClipboardError::NotText),
            }
        }

        fn set_text(&mut self, text: String) -> Result<(), ClipboardError> {
            self.sets += 1;
            self.stored = Some(text);
            Err(ClipboardError::Os("lỗi ghi giả".into()))
        }
    }

    fn reply(event: Option<PlatformEvent>) -> Result<String, ClipboardError> {
        match event {
            Some(PlatformEvent::ClipboardText(result)) => result,
            other => panic!("không phải ClipboardText: {other:?}"),
        }
    }

    fn key(state: ButtonState) -> PlatformEvent {
        PlatformEvent::key(
            Key::Named(NamedKey::Insert),
            state,
            false,
            Modifiers::default(),
        )
    }

    fn button(state: ButtonState) -> PlatformEvent {
        PlatformEvent::PointerButton {
            button: PointerButton::Middle,
            state,
            position: Point::default(),
        }
    }

    #[test]
    fn only_key_and_pointer_button_presses_and_releases_are_gestures() {
        for event in [
            key(ButtonState::Pressed),
            key(ButtonState::Released),
            button(ButtonState::Pressed),
            button(ButtonState::Released),
        ] {
            assert_eq!(EventOrigin::of(&event), EventOrigin::Gesture, "{event:?}");
        }
        let timer = Timers::default()
            .after(Instant::now(), Duration::ZERO, TimerKind::Notify)
            .unwrap();
        for event in [
            PlatformEvent::Timer(timer),
            PlatformEvent::TextInput("v".into()),
            PlatformEvent::PointerMoved {
                position: Point::default(),
            },
            PlatformEvent::FocusChanged(true),
            PlatformEvent::Woken,
            PlatformEvent::RedrawRequested,
            PlatformEvent::ImePreedit {
                text: "â".into(),
                cursor: None,
            },
        ] {
            assert_eq!(EventOrigin::of(&event), EventOrigin::Other, "{event:?}");
        }
        assert_eq!(
            EventOrigin::of(&PlatformEvent::ClipboardText(Err(ClipboardError::NotText))),
            EventOrigin::Response
        );
    }

    #[test]
    fn read_in_a_gesture_with_focus_returns_the_text() {
        let mut fake = Fake {
            stored: Some("Tiếng Việt".into()),
            ..Fake::default()
        };
        let got = apply_clipboard(&mut fake, None, true, EventOrigin::Gesture, true);
        assert_eq!(reply(got), Ok("Tiếng Việt".to_string()));
        assert_eq!(fake.gets, 1);
    }

    #[test]
    fn read_outside_a_gesture_or_without_focus_is_not_allowed_and_never_touches_the_clipboard() {
        for (origin, focused) in [
            (EventOrigin::Other, true),
            (EventOrigin::Other, false),
            (EventOrigin::Gesture, false),
        ] {
            let mut fake = Fake {
                stored: Some(SECRET.into()),
                ..Fake::default()
            };
            let got = apply_clipboard(&mut fake, None, true, origin, focused);
            assert_eq!(
                reply(got),
                Err(ClipboardError::NotAllowed),
                "{origin:?} {focused}"
            );
            assert_eq!(
                fake.gets, 0,
                "{origin:?} {focused}: không được đọc clipboard"
            );
        }
    }

    #[test]
    fn no_request_means_no_event() {
        let mut fake = Fake::default();
        assert_eq!(
            apply_clipboard(&mut fake, None, false, EventOrigin::Gesture, true),
            None
        );
        assert_eq!(fake.gets, 0);
    }

    #[test]
    fn read_requested_while_handling_clipboard_text_is_dropped() {
        let mut fake = Fake {
            stored: Some("x".into()),
            ..Fake::default()
        };
        for focused in [true, false] {
            assert_eq!(
                apply_clipboard(&mut fake, None, true, EventOrigin::Response, focused),
                None
            );
        }
        assert_eq!(fake.gets, 0);
    }

    /// Clipboard giả chỉ có một ảnh, ghi giới hạn của từng lời gọi.
    struct Picture(Vec<DecodeLimits>);

    impl ClipboardBackend for Picture {
        fn get_text(&mut self) -> Result<String, ClipboardError> {
            Err(ClipboardError::NotText)
        }

        fn set_text(&mut self, _text: String) -> Result<(), ClipboardError> {
            Ok(())
        }

        fn get_image(&mut self, limits: DecodeLimits) -> Result<ImageJob, ClipboardError> {
            self.0.push(limits);
            Ok(Box::new(|| {
                DecodedImage::from_rgba8(1, 1, vec![7; 4]).map_err(ClipboardError::Image)
            }))
        }
    }

    #[test]
    fn an_image_is_only_read_in_a_gesture_with_focus() {
        let limits = DecodeLimits::new(1000, 20);
        let mut picture = Picture(Vec::new());
        for (origin, focused) in [(EventOrigin::Other, true), (EventOrigin::Gesture, false)] {
            let answer = read_clipboard_image(&mut picture, Some(limits), origin, focused);
            assert_eq!(
                answer.expect("phải trả lời").err(),
                Some(ClipboardError::NotAllowed)
            );
        }
        let response = PlatformEvent::ClipboardImage(Err(ClipboardError::NoImage));
        for (request, origin) in [
            (Some(limits), EventOrigin::of(&response)),
            (None, EventOrigin::Gesture),
        ] {
            assert!(read_clipboard_image(&mut picture, request, origin, true).is_none());
        }
        assert_eq!(picture.0, [], "không được đọc clipboard");

        let answer = read_clipboard_image(&mut picture, Some(limits), EventOrigin::Gesture, true);
        let job = answer.expect("phải trả lời").expect("có ảnh");
        assert_eq!(picture.0, [limits]);
        assert_eq!(job().unwrap().rgba(), [7; 4]);
    }

    /// Clipboard giả chỉ có danh sách tệp, đếm lời gọi.
    struct Files(Result<Vec<PathBuf>, ClipboardError>, usize);

    impl ClipboardBackend for Files {
        fn get_text(&mut self) -> Result<String, ClipboardError> {
            Err(ClipboardError::NotText)
        }

        fn set_text(&mut self, _text: String) -> Result<(), ClipboardError> {
            Ok(())
        }

        fn get_files(&mut self) -> Result<Vec<PathBuf>, ClipboardError> {
            self.1 += 1;
            self.0.clone()
        }
    }

    #[test]
    fn files_pass_the_same_gate_as_text() {
        let list = vec![PathBuf::from("a"), PathBuf::from("b")];
        let mut files = Files(Ok(list.clone()), 0);
        for (origin, focused) in [
            (EventOrigin::Gesture, false),
            (EventOrigin::Other, true),
            (EventOrigin::Other, false),
        ] {
            assert_eq!(
                read_clipboard_files(&mut files, true, origin, focused),
                Some(PlatformEvent::ClipboardFiles(Err(
                    ClipboardError::NotAllowed
                ))),
                "{origin:?} {focused}"
            );
        }
        for (read, origin) in [(false, EventOrigin::Gesture), (true, EventOrigin::Response)] {
            assert_eq!(read_clipboard_files(&mut files, read, origin, true), None);
        }
        assert_eq!(files.1, 0, "bị từ chối thì không chạm clipboard");
        assert_eq!(
            read_clipboard_files(&mut files, true, EventOrigin::Gesture, true),
            Some(PlatformEvent::ClipboardFiles(Ok(list)))
        );
        assert_eq!(files.1, 1);
        let answer = PlatformEvent::ClipboardFiles(Err(ClipboardError::NoFiles));
        assert_eq!(EventOrigin::of(&answer), EventOrigin::Response);
    }

    #[test]
    fn no_files_and_os_errors_reach_the_app() {
        let os = ClipboardError::Os("mã 5".into());
        for (read, told) in [
            (Ok(Vec::new()), ClipboardError::NoFiles),
            (Err(os.clone()), os),
        ] {
            let mut files = Files(read, 0);
            assert_eq!(
                read_clipboard_files(&mut files, true, EventOrigin::Gesture, true),
                Some(PlatformEvent::ClipboardFiles(Err(told)))
            );
        }
        let mut memory = MemoryClipboard::default();
        assert_eq!(memory.get_files(), Err(ClipboardError::NoFiles));
    }

    #[test]
    fn write_applies_only_with_focus_and_os_write_errors_are_not_reported() {
        let mut fake = Fake::default();
        let write = || Some(PendingWrite("chép".into()));
        // Không focus: không ghi.
        assert_eq!(
            apply_clipboard(&mut fake, write(), false, EventOrigin::Gesture, false),
            None
        );
        assert_eq!((fake.sets, fake.stored.as_deref()), (0, None));
        // Có focus: ghi (kể cả ngoài cử chỉ); `Fake` trả lỗi ghi nhưng không có sự kiện nào.
        assert_eq!(
            apply_clipboard(&mut fake, write(), false, EventOrigin::Other, true),
            None
        );
        assert_eq!((fake.sets, fake.stored.as_deref()), (1, Some("chép")));
    }

    #[test]
    fn write_then_read_in_the_same_event_reads_the_new_text() {
        let mut fake = Fake {
            stored: Some("cũ".into()),
            ..Fake::default()
        };
        let got = apply_clipboard(
            &mut fake,
            Some(PendingWrite("mới".into())),
            true,
            EventOrigin::Gesture,
            true,
        );
        assert_eq!(reply(got), Ok("mới".to_string()));
    }

    /// Clipboard từ chối ghi và giữ nguyên nội dung cũ (vd. tiến trình khác đang giữ clipboard).
    struct RejectsWrites {
        stored: String,
    }

    impl ClipboardBackend for RejectsWrites {
        fn get_text(&mut self) -> Result<String, ClipboardError> {
            Ok(self.stored.clone())
        }

        fn set_text(&mut self, _text: String) -> Result<(), ClipboardError> {
            Err(ClipboardError::Os("bận".into()))
        }
    }

    #[test]
    fn write_then_read_after_a_rejected_write_returns_the_old_text_without_reporting_the_write_error()
     {
        let mut backend = RejectsWrites {
            stored: "cũ".into(),
        };
        let got = apply_clipboard(
            &mut backend,
            Some(PendingWrite("mới".into())),
            true,
            EventOrigin::Gesture,
            true,
        );
        // Hợp đồng chỉ hứa "thấy văn bản vừa ghi" khi ghi thành công; ở đây đọc thấy nội dung cũ và
        // không có lỗi ghi nào (ADR 0016 Q5).
        assert_eq!(reply(got), Ok("cũ".to_string()));
    }

    #[test]
    fn write_then_read_without_focus_drops_the_write_and_is_not_allowed() {
        let mut fake = Fake {
            stored: Some("cũ".into()),
            ..Fake::default()
        };
        let got = apply_clipboard(
            &mut fake,
            Some(PendingWrite("mới".into())),
            true,
            EventOrigin::Gesture,
            false,
        );
        assert_eq!(reply(got), Err(ClipboardError::NotAllowed));
        assert_eq!((fake.sets, fake.gets), (0, 0));
        assert_eq!(fake.stored.as_deref(), Some("cũ"));
    }

    #[test]
    fn empty_oversized_and_os_errors_are_normalised() {
        let cases = [
            (Ok(String::new()), Err(ClipboardError::NotText)),
            (
                Ok("a".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1)),
                Err(ClipboardError::TooLarge {
                    len: MAX_CLIPBOARD_TEXT_BYTES + 1,
                }),
            ),
            (
                Err(ClipboardError::Os("bận".into())),
                Err(ClipboardError::Os("bận".into())),
            ),
            (
                Err(ClipboardError::Unavailable),
                Err(ClipboardError::Unavailable),
            ),
        ];
        for (read, want) in cases {
            let mut fake = Fake {
                read: Some(read),
                ..Fake::default()
            };
            let got = reply(apply_clipboard(
                &mut fake,
                None,
                true,
                EventOrigin::Gesture,
                true,
            ));
            assert_eq!(got, want);
        }
        // Đúng giới hạn vẫn nhận.
        let exact = "a".repeat(MAX_CLIPBOARD_TEXT_BYTES);
        let mut fake = Fake {
            read: Some(Ok(exact.clone())),
            ..Fake::default()
        };
        let got = apply_clipboard(&mut fake, None, true, EventOrigin::Gesture, true);
        assert_eq!(reply(got).map(|t| t.len()), Ok(exact.len()));
    }

    #[test]
    fn memory_clipboard_starts_empty_and_keeps_exact_bytes() {
        let mut memory = MemoryClipboard::default();
        let got = apply_clipboard(&mut memory, None, true, EventOrigin::Gesture, true);
        assert_eq!(reply(got), Err(ClipboardError::NotText), "rỗng lúc đầu");
        // NFD: "e" + dấu mũ tổ hợp + dấu nặng tổ hợp; byte phải giữ nguyên, không bị chuẩn hoá.
        let nfd = "Tie\u{302}\u{301}ng Vie\u{323}\u{302}t";
        let got = apply_clipboard(
            &mut memory,
            Some(PendingWrite(nfd.into())),
            true,
            EventOrigin::Gesture,
            true,
        );
        assert_eq!(
            reply(got).map(String::into_bytes),
            Ok(nfd.as_bytes().to_vec())
        );
    }

    #[test]
    fn debug_of_errors_and_pending_write_never_contains_the_text() {
        let oversized = format!("{SECRET}{}", "x".repeat(MAX_CLIPBOARD_TEXT_BYTES));
        let mut fake = Fake {
            read: Some(Ok(oversized)),
            ..Fake::default()
        };
        let error = reply(apply_clipboard(
            &mut fake,
            None,
            true,
            EventOrigin::Gesture,
            true,
        ))
        .unwrap_err();
        let not_allowed = reply(apply_clipboard(
            &mut Fake {
                stored: Some(SECRET.into()),
                ..Fake::default()
            },
            None,
            true,
            EventOrigin::Other,
            true,
        ))
        .unwrap_err();
        for text in [
            format!("{error:?}"),
            error.to_string(),
            format!("{not_allowed:?}"),
            not_allowed.to_string(),
            format!("{:?}", PendingWrite(SECRET.into())),
        ] {
            assert!(!text.contains(SECRET), "{text}");
            assert!(!text.contains("mật"), "{text}");
        }
        assert_eq!(
            format!("{:?}", PendingWrite(SECRET.into())),
            format!("PendingWrite {{ len: {} }}", SECRET.len())
        );
    }

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) -> bool {
            true
        }
    }

    #[test]
    fn context_last_write_wins_and_too_large_is_rejected_synchronously() {
        let mut text = TextSystem::deterministic();
        let mut memory = MemoryLedger::new();
        let mut timers = Timers::default();
        let proxy = Proxy::new(NoWake);
        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
        assert_eq!(ctx.set_clipboard_text("đầu"), Ok(()));
        assert_eq!(ctx.set_clipboard_text(String::from("cuối")), Ok(()));
        // Quá giới hạn: lỗi ngay, lệnh hợp lệ trước đó giữ nguyên.
        let len = MAX_CLIPBOARD_TEXT_BYTES + 1;
        assert_eq!(
            ctx.set_clipboard_text("a".repeat(len)),
            Err(ClipboardError::TooLarge { len })
        );
        assert_eq!(
            ctx.into_commands().clipboard_write,
            Some(PendingWrite("cuối".into()))
        );
        // Đúng giới hạn: nhận.
        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
        assert_eq!(
            ctx.set_clipboard_text("b".repeat(MAX_CLIPBOARD_TEXT_BYTES)),
            Ok(())
        );
        assert_eq!(
            ctx.into_commands().clipboard_write.map(|w| w.0.len()),
            Some(MAX_CLIPBOARD_TEXT_BYTES)
        );
    }

    #[test]
    fn context_records_last_write_and_read_request() {
        let mut text = TextSystem::deterministic();
        let mut memory = MemoryLedger::new();
        let mut timers = Timers::default();
        let proxy = Proxy::new(NoWake);
        let ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
        let commands = ctx.into_commands();
        assert_eq!(
            (commands.clipboard_write, commands.clipboard_read),
            (None, false)
        );

        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
        ctx.set_clipboard_text("một").unwrap();
        ctx.set_clipboard_text("hai").unwrap();
        ctx.request_clipboard_text();
        ctx.request_clipboard_text();
        let commands = ctx.into_commands();
        assert_eq!(commands.clipboard_write, Some(PendingWrite("hai".into())));
        assert!(commands.clipboard_read);
    }
}
