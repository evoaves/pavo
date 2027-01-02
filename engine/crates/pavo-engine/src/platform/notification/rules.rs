//! Luật thuần của thông báo: chữ nào được đưa cho hệ điều hành, và icon tạm nào còn ở khay Windows.

#[cfg(any(windows, test))]
use std::collections::VecDeque;
#[cfg(any(windows, test))]
use std::sync::mpsc::Receiver;
#[cfg(any(windows, test))]
use std::time::Duration;

#[cfg(any(windows, test))]
use super::{Handler, Job, NotificationError, NotificationEvent};
#[cfg(any(windows, test))]
use crate::time::Instant;
use crate::unicode::graphemes;

/// Chữ của ứng dụng, an toàn để đưa cho hệ điều hành: bỏ ký tự điều khiển và khoảng trắng hai đầu, tối đa `limit` đơn vị UTF-16. Dài hơn thì
/// cắt giữa hai ký tự người dùng thấy và thêm `…`. `lines`: giữ xuống dòng; không thì đổi thành dấu cách.
pub(in crate::platform) fn clean(text: &str, limit: usize, lines: bool) -> String {
    let mut clean = String::new();
    let mut units = 0;
    let mut after_return = false;
    for c in text
        .trim_matches(|c: char| c.is_whitespace() || c.is_control())
        .chars()
    {
        // `\r\n` là một lần xuống dòng.
        let second_half = c == '\n' && after_return;
        after_return = c == '\r';
        let c = match c {
            _ if second_half => continue,
            '\r' | '\n' if lines => '\n',
            '\r' | '\n' | '\t' => ' ',
            c if c.is_control() => continue,
            c => c,
        };
        clean.push(c);
        units += c.len_utf16();
        // Đã biết là quá dài: phần còn lại dài bao nhiêu cũng không đọc.
        if units > limit {
            clean.truncate(fitting(&clean, limit - 1));
            clean.push('…');
            break;
        }
    }
    clean
}

/// Độ dài (byte) của các ký tự đầu mà người dùng thấy trọn, vừa trong `limit` đơn vị UTF-16.
fn fitting(text: &str, limit: usize) -> usize {
    let mut units = 0;
    let parts = graphemes(text).map(|(_, part)| part);
    let fits = parts.take_while(|part| {
        units += part.encode_utf16().count();
        units <= limit
    });
    fits.map(str::len).sum()
}

/// Máy chủ có khả năng `wanted` không.
#[cfg(any(target_os = "linux", test))]
pub(in crate::platform) fn server_can(capabilities: &[String], wanted: &str) -> bool {
    capabilities.iter().any(|name| name == wanted)
}

/// Tiêu đề và nội dung để gửi cho một máy chủ có các khả năng `capabilities`.
///
/// Đặc tả chỉ cho đánh dấu ở nội dung, và chỉ khi máy chủ nói nó đọc đánh dấu (`body-markup`). Đổi ký tự ở chỗ khác thì người dùng thấy `&lt;`.
#[cfg(any(target_os = "linux", test))]
pub(in crate::platform) fn linux_text(
    title: &str,
    body: &str,
    capabilities: &[String],
) -> (String, String) {
    // Đặc tả đòi có tiêu đề.
    if title.is_empty() || body.is_empty() {
        return (format!("{title}{}", body.replace('\n', " ")), String::new());
    }
    if !server_can(capabilities, "body") {
        let text = format!("{title}: {}", body.replace('\n', " "));
        return (text, String::new());
    }
    let body = if server_can(capabilities, "body-markup") {
        // `&` trước, để không đổi lại dấu `&` vừa thêm.
        body.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
    } else {
        body.to_owned()
    };
    (title.to_owned(), body)
}

/// Icon tạm ở lại khay lâu nhất từng này. Explorer không báo gì khi người dùng đã tắt thông báo, nên phải có hạn.
#[cfg(any(windows, test))]
const BALLOON_LIFE: Duration = Duration::from_secs(60);

/// Số icon tạm cùng lúc.
#[cfg(any(windows, test))]
const MAX_BALLOONS: usize = 4;

/// Gỡ icon không được thì từng này sau thử lại: Explorer có thể đang bận.
#[cfg(any(windows, test))]
const REMOVE_AGAIN: Duration = Duration::from_secs(5);

/// Số lần thử lại. Có hạn, vì Explorer cũng trả lời như vậy khi không có icon nào để gỡ.
#[cfg(any(windows, test))]
const REMOVE_TRIES: u32 = 6;

/// Tin của Explorer về một bong bóng.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::platform) enum Balloon {
    Clicked,
    /// Hết giờ, bị người dùng đóng hay bị gỡ.
    Gone,
}

/// Explorer, để test giả được.
#[cfg(any(windows, test))]
pub(in crate::platform) trait BalloonShell {
    /// Thêm icon số `id` kèm bong bóng. `false`: Explorer không nhận.
    fn show(&mut self, id: u32, tooltip: &str, title: &str, body: &str) -> bool;
    /// Gỡ icon số `id`. `false`: Explorer bận, hoặc không có icon đó.
    fn remove(&mut self, id: u32) -> bool;
}

/// Các icon tạm đang mang thông báo, cũ nhất trước. Mỗi thông báo một icon, nên số của icon nói cú bấm là của thông báo nào.
#[cfg(any(windows, test))]
pub(in crate::platform) struct Balloons<S: BalloonShell> {
    shell: S,
    shown: VecDeque<Shown>,
    /// Icon chưa gỡ được, lần thử sớm nhất trước. Không quá [`MAX_BALLOONS`]: Explorer vắng mặt thì mỗi thông báo để lại một cái.
    stuck: VecDeque<Stuck>,
    last: u32,
}

#[cfg(any(windows, test))]
struct Stuck {
    id: u32,
    again: Instant,
    tries: u32,
}

#[cfg(any(windows, test))]
struct Shown {
    id: u32,
    until: Instant,
    click: bool,
    on_event: Handler,
}

#[cfg(any(windows, test))]
impl<S: BalloonShell> Balloons<S> {
    pub(in crate::platform) fn new(shell: S) -> Self {
        Self {
            shell,
            shown: VecDeque::new(),
            stuck: VecDeque::new(),
            last: 0,
        }
    }

    /// Gỡ icon số `id`; không được thì hẹn [`expire`](Self::expire) thử lại, tối đa `tries` lần.
    fn remove(&mut self, id: u32, now: Instant, tries: u32) {
        if self.shell.remove(id) || tries == 0 {
            return;
        }
        if self.stuck.len() == MAX_BALLOONS {
            self.stuck.pop_front();
        }
        let again = now + REMOVE_AGAIN;
        self.stuck.push_back(Stuck { id, again, tries });
    }

    pub(in crate::platform) fn show(&mut self, mut job: Job, now: Instant) {
        if self.shown.len() == MAX_BALLOONS
            && let Some(oldest) = self.shown.pop_front()
        {
            self.remove(oldest.id, now, REMOVE_TRIES);
        }
        self.last = self.last.wrapping_add(1);
        let id = self.last;
        // Windows không hiện bong bóng có nội dung rỗng.
        let (title, body) = if job.body.is_empty() {
            ("", job.title.as_str())
        } else {
            (job.title.as_str(), job.body.as_str())
        };
        if !self.shell.show(id, &job.app_name, title, body) {
            // Explorer bận có thể đã nhận dù báo hỏng, hay còn nhận sau đó.
            self.remove(id, now, REMOVE_TRIES);
            let reason = "Windows Explorer is not running or is busy".into();
            let error = NotificationError::Unavailable(reason);
            return (job.on_event)(NotificationEvent::failed(error));
        }
        // Ghi nhận trước khi gọi ứng dụng: hàm của nó panic thì icon vẫn được gỡ.
        self.shown.push_back(Shown {
            id,
            until: now + BALLOON_LIFE,
            click: job.click,
            on_event: job.on_event,
        });
        if let Some(shown) = self.shown.back_mut() {
            (shown.on_event)(NotificationEvent::sent(shown.click));
        }
    }

    /// Tin của Explorer về icon số `id`. Icon đã gỡ thì bỏ qua.
    pub(in crate::platform) fn signal(&mut self, id: u32, balloon: Balloon, now: Instant) {
        let Some(at) = self.shown.iter().position(|shown| shown.id == id) else {
            return;
        };
        let shown = self.shown.remove(at);
        self.remove(id, now, REMOVE_TRIES);
        if balloon == Balloon::Clicked
            && let Some(mut shown) = shown.filter(|shown| shown.click)
        {
            (shown.on_event)(NotificationEvent::clicked());
        }
    }

    /// Gỡ những icon đã hết hạn, và thử lại những icon chưa gỡ được.
    pub(in crate::platform) fn expire(&mut self, now: Instant) {
        while let Some(shown) = self.shown.pop_front_if(|shown| shown.until <= now) {
            self.remove(shown.id, now, REMOVE_TRIES);
        }
        while let Some(stuck) = self.stuck.pop_front_if(|stuck| stuck.again <= now) {
            self.remove(stuck.id, now, stuck.tries - 1);
        }
    }

    /// Lúc phải gọi [`expire`](Self::expire) lần sau.
    pub(in crate::platform) fn deadline(&self) -> Option<Instant> {
        let until = self.shown.front().map(|shown| shown.until);
        let again = self.stuck.front().map(|stuck| stuck.again);
        until.into_iter().chain(again).min()
    }
}

/// Trả lời mọi việc rằng không gửi được, tới khi không còn ai gửi: luồng không có cửa sổ ẩn thì không hiện được gì, nhưng thông báo nào
/// đã nhận cũng phải có câu trả lời.
#[cfg(any(windows, test))]
pub(in crate::platform) fn refuse_all(jobs: &Receiver<Job>, reason: &str) {
    for mut job in jobs {
        let error = NotificationError::Unavailable(reason.into());
        (job.on_event)(NotificationEvent::failed(error));
    }
}

#[cfg(any(windows, test))]
impl<S: BalloonShell> Drop for Balloons<S> {
    fn drop(&mut self) {
        let shown = self.shown.iter().map(|shown| shown.id);
        for id in shown.chain(self.stuck.iter().map(|stuck| stuck.id)) {
            self.shell.remove(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::panic::{AssertUnwindSafe, catch_unwind};
    use std::sync::mpsc::channel;
    use std::sync::{Arc, Mutex};

    use super::super::{BODY_LIMIT, TITLE_LIMIT};
    use super::*;

    #[test]
    fn control_characters_are_removed_and_breaks_stay_in_the_text() {
        assert_eq!(clean("a\0b\u{1b}[1mc\u{7f}", 63, true), "ab[1mc");
        assert_eq!(
            clean(" một\r\nhai\rba\tbốn \n", 63, true),
            "một\nhai\nba bốn"
        );
        assert_eq!(clean("một\r\nhai\nba", 63, false), "một hai ba");
        assert_eq!(clean(" \u{0}\n ", 63, true), "");
    }

    #[test]
    fn long_text_is_cut_between_characters() {
        let fits = "a".repeat(TITLE_LIMIT);
        assert_eq!(clean(&fits, TITLE_LIMIT, false), fits);
        assert_eq!(
            clean(&"a".repeat(TITLE_LIMIT + 1), TITLE_LIMIT, false),
            format!("{}…", "a".repeat(TITLE_LIMIT - 1))
        );
        // Mỗi lá cờ là 4 đơn vị và một ký tự người dùng thấy; không được còn nửa lá.
        let cut = clean(&"🇻🇳".repeat(100), BODY_LIMIT, true);
        assert_eq!(cut, format!("{}…", "🇻🇳".repeat(63)));
        assert!(cut.encode_utf16().count() <= BODY_LIMIT);
        // Một ký tự dài vô hạn thì không còn chỗ cho phần nào của nó.
        let endless = format!("e{}", "\u{301}".repeat(1000));
        assert_eq!(clean(&endless, TITLE_LIMIT, false), "…");
    }

    fn caps(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn markup_reaches_a_server_that_reads_it_as_characters() {
        let body = "<b>1 & 2</b> <a href=\"x\">&amp;</a>";
        assert_eq!(
            linux_text("<i>T</i>", body, &caps(&["body", "body-markup"])),
            (
                "<i>T</i>".to_owned(),
                "&lt;b&gt;1 &amp; 2&lt;/b&gt; &lt;a href=\"x\"&gt;&amp;amp;&lt;/a&gt;".to_owned()
            )
        );
        // Không đọc đánh dấu thì hiện nguyên chữ: đổi ở đây là người dùng thấy `&lt;`.
        assert_eq!(
            linux_text("T", body, &caps(&["body"])),
            ("T".to_owned(), body.to_owned())
        );
    }

    #[test]
    fn a_server_without_a_body_gets_the_text_in_the_title() {
        let text = |title, body| linux_text(title, body, &caps(&["actions"]));
        assert_eq!(
            text("Xong", "2 tệp\nmới"),
            ("Xong: 2 tệp mới".into(), String::new())
        );
        assert_eq!(text("Xong", ""), ("Xong".into(), String::new()));
        assert_eq!(text("", "2 tệp"), ("2 tệp".into(), String::new()));
    }

    #[test]
    fn a_notification_always_has_a_title_on_linux() {
        let caps = caps(&["body", "body-markup"]);
        assert_eq!(
            linux_text("", "a < b", &caps),
            ("a < b".into(), String::new())
        );
    }

    type Calls = Arc<Mutex<Vec<String>>>;

    struct FakeShell {
        calls: Calls,
        refuses: bool,
        /// Không gỡ được gì.
        busy: bool,
    }

    impl BalloonShell for FakeShell {
        fn show(&mut self, id: u32, tooltip: &str, title: &str, body: &str) -> bool {
            let call = format!("show {id} {tooltip}|{title}|{body}");
            self.calls.lock().unwrap().push(call);
            !self.refuses
        }
        fn remove(&mut self, id: u32) -> bool {
            self.calls.lock().unwrap().push(format!("remove {id}"));
            !self.busy
        }
    }

    struct Desk {
        balloons: Balloons<FakeShell>,
        calls: Calls,
        events: Arc<Mutex<Vec<(String, NotificationEvent)>>>,
        start: Instant,
    }

    impl Desk {
        fn new(refuses: bool) -> Self {
            let calls = Calls::default();
            let shell = FakeShell {
                calls: calls.clone(),
                refuses,
                busy: false,
            };
            Self {
                balloons: Balloons::new(shell),
                calls,
                events: Arc::default(),
                start: Instant::now(),
            }
        }
        fn at(&self, seconds: u64) -> Instant {
            self.start + Duration::from_secs(seconds)
        }
        fn job(&self, title: &str, body: &str, click: bool) -> Job {
            let (events, name) = (self.events.clone(), title.to_owned());
            Job {
                title: title.into(),
                body: body.into(),
                app_name: "App".into(),
                click,
                on_event: Box::new(move |event| events.lock().unwrap().push((name.clone(), event))),
                _slot: Arc::new(()),
            }
        }
        fn show(&mut self, title: &str, body: &str, click: bool, seconds: u64) {
            let job = self.job(title, body, click);
            self.balloons.show(job, self.at(seconds));
        }
        fn calls(&self) -> Vec<String> {
            std::mem::take(&mut self.calls.lock().unwrap())
        }
        fn events(&self) -> Vec<(String, NotificationEvent)> {
            std::mem::take(&mut self.events.lock().unwrap())
        }
    }

    fn event(title: &str, event: NotificationEvent) -> (String, NotificationEvent) {
        (title.to_owned(), event)
    }

    #[test]
    fn a_click_reaches_its_own_notification_once_and_removes_the_icon() {
        let mut desk = Desk::new(false);
        desk.show("a", "1", true, 0);
        desk.show("b", "2", true, 0);
        assert_eq!(desk.calls(), ["show 1 App|a|1", "show 2 App|b|2"]);
        let sent = NotificationEvent::sent(true);
        assert_eq!(desk.events(), [event("a", sent.clone()), event("b", sent)]);
        for balloon in [Balloon::Clicked, Balloon::Clicked, Balloon::Gone] {
            desk.balloons.signal(1, balloon, desk.start);
        }
        assert_eq!(desk.calls(), ["remove 1"]);
        assert_eq!(desk.events(), [event("a", NotificationEvent::clicked())]);
    }

    #[test]
    fn a_click_nobody_asked_for_is_not_reported() {
        let mut desk = Desk::new(false);
        desk.show("a", "1", false, 0);
        desk.balloons.signal(1, Balloon::Clicked, desk.start);
        assert_eq!(desk.events(), [event("a", NotificationEvent::sent(false))]);
        assert_eq!(desk.calls(), ["show 1 App|a|1", "remove 1"]);
    }

    #[test]
    fn a_refused_balloon_fails_and_leaves_no_icon() {
        let mut desk = Desk::new(true);
        desk.show("a", "1", true, 0);
        assert!(matches!(
            desk.events()[..],
            [(
                _,
                NotificationEvent::Failed {
                    error: NotificationError::Unavailable(_)
                }
            )]
        ));
        // Explorer bận có thể đã nhận dù báo hỏng.
        assert_eq!(desk.calls(), ["show 1 App|a|1", "remove 1"]);
        assert_eq!(desk.balloons.deadline(), None);
    }

    #[test]
    fn icons_go_after_a_minute_and_never_pile_up() {
        let mut desk = Desk::new(false);
        for second in 0..5 {
            desk.show("a", "1", false, second);
        }
        let calls = desk.calls();
        assert_eq!(calls[4..], ["remove 1", "show 5 App|a|1"]);
        assert_eq!(desk.balloons.deadline(), Some(desk.at(61)));
        desk.balloons.expire(desk.at(60));
        assert!(desk.calls().is_empty());
        desk.balloons.expire(desk.at(62));
        assert_eq!(desk.calls(), ["remove 2", "remove 3"]);
        assert_eq!(desk.balloons.deadline(), Some(desk.at(63)));
        desk.balloons.expire(desk.at(70));
        assert_eq!(desk.balloons.deadline(), None);
        desk.show("a", "1", false, 70);
        desk.calls();
        let calls = desk.calls.clone();
        drop(desk);
        assert_eq!(*calls.lock().unwrap(), ["remove 6"]);
    }

    #[test]
    fn an_icon_that_a_busy_explorer_keeps_is_removed_later() {
        let mut desk = Desk::new(false);
        desk.show("a", "1", true, 0);
        desk.balloons.shell.busy = true;
        desk.balloons.signal(1, Balloon::Clicked, desk.at(1));
        assert_eq!(desk.calls(), ["show 1 App|a|1", "remove 1"]);
        assert_eq!(desk.balloons.deadline(), Some(desk.at(6)));
        desk.balloons.expire(desk.at(5));
        assert!(desk.calls().is_empty());
        desk.balloons.expire(desk.at(6));
        assert_eq!(desk.calls(), ["remove 1"]);
        desk.balloons.shell.busy = false;
        desk.balloons.expire(desk.at(11));
        assert_eq!(desk.calls(), ["remove 1"]);
        assert_eq!(desk.balloons.deadline(), None);
    }

    #[test]
    fn a_refused_balloon_that_appears_after_all_is_removed_later() {
        let mut desk = Desk::new(true);
        desk.balloons.shell.busy = true;
        desk.show("a", "1", true, 0);
        assert_eq!(desk.calls(), ["show 1 App|a|1", "remove 1"]);
        desk.balloons.shell.busy = false;
        desk.balloons.expire(desk.at(5));
        assert_eq!(desk.calls(), ["remove 1"]);
        assert_eq!(desk.balloons.deadline(), None);
    }

    /// Explorer vắng mặt cũng trả lời như đang bận: không hỏi mãi, và không nhớ quá nhiều icon.
    #[test]
    fn removing_an_icon_is_given_up_after_a_while() {
        let mut desk = Desk::new(true);
        desk.balloons.shell.busy = true;
        for _ in 0..10 {
            desk.show("a", "1", false, 0);
        }
        desk.calls();
        let mut passes = 0;
        while let Some(at) = desk.balloons.deadline() {
            desk.balloons.expire(at);
            assert!(desk.calls().len() <= MAX_BALLOONS);
            passes += 1;
            assert!(passes < 100, "hỏi mãi");
        }
        assert!(passes > 1);
    }

    #[test]
    fn a_callback_that_panics_leaves_no_icon() {
        let mut desk = Desk::new(false);
        let calls = desk.calls.clone();
        let mut job = desk.job("a", "1", true);
        job.on_event = Box::new(|_| panic!("the application"));
        let now = desk.start;
        let shown = catch_unwind(AssertUnwindSafe(move || desk.balloons.show(job, now)));
        assert!(shown.is_err());
        assert_eq!(*calls.lock().unwrap(), ["show 1 App|a|1", "remove 1"]);
    }

    #[test]
    fn without_a_window_every_notification_is_answered() {
        let desk = Desk::new(false);
        let (send, jobs) = channel();
        for title in ["a", "b"] {
            send.send(desk.job(title, "1", true)).unwrap();
        }
        drop(send);
        refuse_all(&jobs, "no window");
        let error = NotificationError::Unavailable("no window".into());
        let failed = NotificationEvent::failed(error);
        assert_eq!(
            desk.events(),
            [event("a", failed.clone()), event("b", failed)]
        );
    }

    #[test]
    fn a_balloon_without_a_text_shows_the_title_as_the_text() {
        // Windows không hiện bong bóng có nội dung rỗng.
        let mut desk = Desk::new(false);
        desk.show("a", "", false, 0);
        assert_eq!(desk.calls(), ["show 1 App||a"]);
    }
}
