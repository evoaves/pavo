//! Luật thuần của khay: chữ, cú bấm, mục menu, điểm ảnh, icon có hay chưa, dấu đánh thức. Không gọi hệ điều hành, nên test được ở mọi máy.

#[cfg(any(target_os = "linux", test))]
use std::collections::VecDeque;
#[cfg(any(windows, target_os = "linux", test))]
use std::time::Duration;

#[cfg(any(windows, target_os = "linux", test))]
use super::{Item, TrayMenu};
#[cfg(any(target_os = "linux", test))]
use crate::time::Instant;
#[cfg(any(windows, test))]
use crate::unicode::graphemes;

/// `text` không có ký tự NUL: Windows dừng đọc ở đó, D-Bus từ chối cả chuỗi.
pub(super) fn without_nul(text: String) -> String {
    if text.contains('\0') {
        text.replace('\0', "")
    } else {
        text
    }
}

/// Nhãn menu để hệ thống hiện đúng chữ thuần. `mnemonic` là ký hiệu phím tắt (`&` trên Windows, `_` trên Linux): nhân đôi. Ký tự
/// điều khiển thành dấu cách: Windows coi phần sau dấu tab là phím tắt.
#[cfg(any(windows, target_os = "linux", test))]
pub(super) fn menu_label(label: &str, mnemonic: char) -> String {
    let mut shown = String::with_capacity(label.len());
    for c in label.chars() {
        shown.push(if c.is_control() { ' ' } else { c });
        if c == mnemonic {
            shown.push(c);
        }
    }
    shown
}

/// Phần đầu của `text` vừa ô tooltip của Windows: 127 đơn vị UTF-16 (ô 128 kể cả ký tự kết thúc), không cắt giữa một grapheme.
#[cfg(any(windows, test))]
pub(super) fn windows_tooltip(text: &str) -> &str {
    const MAX_UNITS: usize = 127;
    let mut units = 0;
    let fits = |grapheme: &&str| {
        units += grapheme.encode_utf16().count();
        units <= MAX_UNITS
    };
    let parts = graphemes(text).map(|(_, part)| part);
    let end = parts.take_while(fits).map(str::len).sum();
    &text[..end]
}

/// Sự kiện chuột trên icon mà engine quan tâm.
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Press {
    LeftUp,
    LeftDouble,
    RightUp,
}

/// Việc phải làm sau một [`Press`].
#[cfg(any(windows, test))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Click {
    Activate,
    ShowMenu,
}

/// Đổi chuỗi sự kiện chuột thành cú bấm. Windows gửi nhấp đúp là: nhả, nhấp đúp, nhả; cả chuỗi chỉ là một lần mở.
#[cfg(any(windows, test))]
#[derive(Debug, Default)]
pub(super) struct Clicks {
    skip_left_up: bool,
}

#[cfg(any(windows, test))]
impl Clicks {
    pub(super) fn on(&mut self, press: Press) -> Option<Click> {
        match press {
            Press::LeftUp if std::mem::take(&mut self.skip_left_up) => None,
            Press::LeftUp => Some(Click::Activate),
            Press::LeftDouble => {
                self.skip_left_up = true;
                None
            }
            Press::RightUp => Some(Click::ShowMenu),
        }
    }
}

/// Mục mà số lệnh `command` của menu Windows chỉ tới. Mục thứ `i` có số `i + 1`; 0 là không chọn gì.
#[cfg(any(windows, test))]
pub(super) fn chosen(menu: &TrayMenu, command: u32) -> Option<&str> {
    let index = usize::try_from(command).ok()?.checked_sub(1)?;
    match menu.items.get(index)? {
        Item::Action { id, .. } | Item::Check { id, .. } => Some(id),
        Item::Disabled { .. } | Item::Separator => None,
    }
}

/// Chỗ Windows giữ icon của khay (Explorer).
#[cfg(any(windows, test))]
pub(super) trait Shell {
    /// Những gì icon hiện.
    type Look;
    /// `false` là không thêm được: Explorer chưa chạy, đang bận, hoặc đã có icon.
    fn add(&mut self, look: &Self::Look) -> bool;
    fn modify(&mut self, look: &Self::Look) -> bool;
    /// Gỡ icon. Không có icon thì không sao.
    fn delete(&mut self);
}

/// Lần thử lại đầu tiên chờ chừng này; mỗi lần hỏng nữa thì chờ gấp đôi, tới [`RETRY_MAX`].
#[cfg(any(windows, test))]
const RETRY_FIRST: Duration = Duration::from_secs(1);

#[cfg(any(windows, test))]
const RETRY_MAX: Duration = Duration::from_secs(30);

/// Icon đã hiện mà lần thử lại kế tiếp phải chờ chừng này thì Explorer đã không nhận nó khoảng 3 giây (1 + 2): coi như icon mất.
#[cfg(any(windows, test))]
const GONE_AFTER: Duration = Duration::from_secs(4);

/// Icon ở khay Windows. Explorer không nhận thì không phải lỗi: thử lại sau [`Presence::delay`] (ADR 0024 QĐ-1). Thả ra là gỡ.
#[cfg(any(windows, test))]
pub(super) struct Presence<S: Shell> {
    shell: S,
    /// Explorer đã nhận icon, dù có thể chưa nhận lần đổi mới nhất.
    shown: bool,
    /// Chờ chừng này rồi thử lại. `None` là Explorer đã nhận trạng thái mới nhất.
    delay: Option<Duration>,
    /// Xem [`Presence::is_visible`].
    visible: bool,
}

#[cfg(any(windows, test))]
impl<S: Shell> Presence<S> {
    pub(super) fn new(mut shell: S, look: &S::Look) -> Self {
        let shown = shell.add(look);
        Self {
            shell,
            shown,
            delay: (!shown).then_some(RETRY_FIRST),
            visible: shown,
        }
    }

    /// Hiện `look` mới. Đang chờ thử lại mà vẫn hỏng thì không chờ lâu thêm.
    pub(super) fn update(&mut self, look: &S::Look) {
        let delay = self.delay.unwrap_or(RETRY_FIRST);
        self.place(look, delay);
    }

    /// Thử ngay nếu Explorer chưa nhận trạng thái mới nhất.
    pub(super) fn ensure(&mut self, look: &S::Look) {
        if self.delay.is_some() {
            self.update(look);
        }
    }

    /// Đã chờ hết [`Self::delay`]: thử lại, hỏng nữa thì lần sau chờ gấp đôi.
    pub(super) fn retry(&mut self, look: &S::Look) {
        if let Some(delay) = self.delay {
            self.place(look, (delay * 2).min(RETRY_MAX));
        }
    }

    /// Explorer vừa khởi động. Icon cũ có thể vẫn còn, nên gỡ rồi mới thêm.
    pub(super) fn restart(&mut self, look: &S::Look) {
        self.shown = false;
        self.place(look, RETRY_FIRST);
    }

    pub(super) fn delay(&self) -> Option<Duration> {
        self.delay
    }

    /// Người dùng thấy icon. Explorer bận một lúc thì vẫn coi là thấy (xem [`GONE_AFTER`]).
    pub(super) fn is_visible(&self) -> bool {
        self.visible
    }

    /// Đưa `look` tới Explorer; hỏng thì `delay` là khoảng chờ trước lần sau.
    fn place(&mut self, look: &S::Look, delay: Duration) {
        let placed = if self.shown {
            // Không gỡ: Explorer đang bận thì lần thêm lại cũng hỏng, và icon đang hiện sẽ mất. Icon còn đó thì Windows từ chối lần thêm,
            // nên không bao giờ thành hai icon.
            self.shell.modify(look) || self.shell.add(look)
        } else {
            // Explorer chậm trả lời thì lần thêm trước báo hỏng mà icon vẫn hiện.
            self.shell.delete();
            self.shell.add(look)
        };
        self.shown |= placed;
        self.delay = (!placed).then_some(delay);
        self.visible = placed || (self.visible && delay < GONE_AFTER);
    }
}

#[cfg(any(windows, test))]
impl<S: Shell> Drop for Presence<S> {
    /// Gỡ cả khi tưởng là chưa có: Explorer chậm trả lời thì lần thêm báo hỏng mà icon vẫn hiện.
    fn drop(&mut self) {
        self.shell.delete();
    }
}

/// Hai dấu của `Waker` trên Windows: `run` là phải chạy `future`, `sent` là thông điệp đánh thức đang nằm trong hàng.
#[cfg(any(windows, test))]
#[derive(Debug, Default)]
pub(super) struct WakeFlags {
    run: bool,
    sent: bool,
}

#[cfg(any(windows, test))]
impl WakeFlags {
    /// Đánh thức. `post` gửi thông điệp và trả `false` nếu không gửi được; nhiều lần đánh thức chỉ gửi một thông điệp.
    pub(super) fn wake(&mut self, post: impl FnOnce() -> bool) {
        self.run = true;
        // Không gửi được thì `sent` vẫn tắt: lần sau phải gửi lại, không chờ một thông điệp không có.
        self.sent = self.sent || post();
    }

    /// Có phải chạy `future` không. Xoá cả hai dấu, nên lần đánh thức trong lúc chạy lại gửi thông điệp mới.
    pub(super) fn take(&mut self) -> bool {
        std::mem::take(self).run
    }
}

/// Điểm ảnh RGBA thành hai mảng mà `CreateIcon` đòi: màu BGRA, và mặt nạ 1 bit mỗi điểm (1 là trong suốt), mỗi hàng tròn 16 bit.
#[cfg(any(windows, test))]
pub(super) fn icon_bits(rgba: &[u8], width: usize) -> (Vec<u8>, Vec<u8>) {
    let (pixels, _) = rgba.as_chunks::<4>();
    let color = pixels.iter().flat_map(|[r, g, b, a]| [*b, *g, *r, *a]);
    let stride = width.div_ceil(16) * 2;
    let mut mask = vec![0; pixels.len().div_ceil(width.max(1)) * stride];
    for (i, [.., alpha]) in pixels.iter().enumerate() {
        if *alpha == 0 {
            let (x, y) = (i % width, i / width);
            mask[y * stride + x / 8] |= 0x80 >> (x % 8);
        }
    }
    (color.collect(), mask)
}

/// Điểm ảnh RGBA thành ARGB theo thứ tự byte của mạng, như giao thức StatusNotifierItem đòi.
#[cfg(any(target_os = "linux", test))]
pub(super) fn argb(rgba: &[u8]) -> Vec<u8> {
    let (pixels, _) = rgba.as_chunks::<4>();
    pixels
        .iter()
        .flat_map(|[r, g, b, a]| [*a, *r, *g, *b])
        .collect()
}

/// Nội dung `/proc/<pid>/cgroup` cho biết tiến trình chạy trong Snap.
#[cfg(any(target_os = "linux", test))]
pub(super) fn cgroup_is_snap(cgroup: &str) -> bool {
    // Mỗi dòng: `số:bộ điều khiển:đường dẫn`.
    cgroup.lines().any(|line| {
        let mut parts = line.splitn(3, ':');
        let numbered = parts.next().is_some_and(|n| n.parse::<u32>().is_ok());
        let known = matches!(parts.next(), Some("" | "freezer" | "name=systemd"));
        let unit = parts.next().and_then(|path| path.rsplit('/').next());
        numbered && known && unit.is_some_and(|unit| unit.starts_with("snap."))
    })
}

/// Cú bấm chưa có token Wayland thì chờ nó tối đa chừng này.
#[cfg(any(target_os = "linux", test))]
pub(super) const TOKEN_WAIT: Duration = Duration::from_millis(20);

/// Token chờ lâu hơn chừng này là của một cú bấm không bao giờ tới.
#[cfg(any(target_os = "linux", test))]
const TOKEN_MAX_AGE: Duration = Duration::from_secs(1);

/// Số token được giữ. Desktop gửi token mà không gửi cú bấm thì hàng cũng không lớn mãi.
#[cfg(any(target_os = "linux", test))]
const MAX_TOKENS: usize = 32;

/// Số cú bấm chờ luồng khay. Tiến trình khác bấm dồn dập thì những cú sau bị bỏ, hàng không lớn mãi.
#[cfg(any(target_os = "linux", test))]
const MAX_CLICKS: usize = 64;

/// Ghép cú bấm với token Wayland, theo thứ tự tới. Desktop gửi token riêng, ngay trước cú bấm của nó.
#[cfg(any(target_os = "linux", test))]
pub(super) struct ClickQueue<T> {
    tokens: VecDeque<(Instant, String)>,
    clicks: VecDeque<(Instant, T, Option<String>)>,
}

/// Cú bấm kế tiếp của [`ClickQueue`].
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, PartialEq)]
pub(super) enum NextClick<T> {
    Ready(T, Option<String>),
    /// Còn chờ token chừng này nữa.
    Wait(Duration),
    Empty,
}

#[cfg(any(target_os = "linux", test))]
impl<T> Default for ClickQueue<T> {
    fn default() -> Self {
        Self {
            tokens: VecDeque::new(),
            clicks: VecDeque::new(),
        }
    }
}

#[cfg(any(target_os = "linux", test))]
impl<T> ClickQueue<T> {
    pub(super) fn token(&mut self, token: String, now: Instant) {
        let waiting = |(at, _, own): &&mut (Instant, T, Option<String>)| {
            own.is_none() && now.saturating_duration_since(*at) < TOKEN_WAIT
        };
        if let Some((_, _, own)) = self.clicks.iter_mut().find(waiting) {
            *own = Some(token);
            return;
        }
        if self.tokens.len() == MAX_TOKENS {
            self.tokens.pop_front();
        }
        self.tokens.push_back((now, token));
    }

    pub(super) fn click(&mut self, click: T, now: Instant) {
        self.tokens
            .retain(|(at, _)| now.saturating_duration_since(*at) <= TOKEN_MAX_AGE);
        let token = self.tokens.pop_front().map(|(_, token)| token);
        if self.clicks.len() < MAX_CLICKS {
            self.clicks.push_back((now, click, token));
        }
    }

    pub(super) fn next(&mut self, now: Instant) -> NextClick<T> {
        let Some((at, click, token)) = self.clicks.pop_front() else {
            return NextClick::Empty;
        };
        let left = TOKEN_WAIT.saturating_sub(now.saturating_duration_since(at));
        if token.is_none() && !left.is_zero() {
            self.clicks.push_front((at, click, token));
            return NextClick::Wait(left);
        }
        NextClick::Ready(click, token)
    }
}

/// Menu mà mỗi mục có một mã số cho D-Bus. Desktop có thể gửi cú bấm của menu cũ, nên mã số không bao giờ được trao cho mục khác.
#[cfg(any(target_os = "linux", test))]
pub(super) struct NumberedMenu {
    rows: Vec<(i32, Item)>,
    /// Mã số chưa dùng lần nào. Số 0 là gốc của menu.
    next: i32,
    revision: u32,
}

/// Điều phải báo cho desktop sau khi menu đổi.
#[cfg(any(target_os = "linux", test))]
#[derive(Debug, PartialEq, Eq)]
pub(super) enum MenuChange {
    /// Vẫn các mục cũ; những mục này có chữ hay dấu phải gửi lại.
    Items(Vec<i32>),
    /// Các mục đã khác: mọi mã số đều mới.
    Layout,
}

#[cfg(any(target_os = "linux", test))]
impl NumberedMenu {
    pub(super) fn new(menu: &TrayMenu) -> Self {
        let mut numbered = Self {
            rows: Vec::new(),
            next: 1,
            revision: 0,
        };
        numbered.number(menu);
        numbered
    }

    fn number(&mut self, menu: &TrayMenu) {
        self.rows.clear();
        for item in &menu.items {
            self.rows.push((self.next, item.clone()));
            self.next = self.next.checked_add(1).unwrap_or(1);
        }
    }

    pub(super) fn replace(&mut self, menu: &TrayMenu) -> MenuChange {
        let same = |((_, old), new): (&(i32, Item), &Item)| match (old, new) {
            (Item::Action { id: old, .. }, Item::Action { id: new, .. })
            | (Item::Check { id: old, .. }, Item::Check { id: new, .. }) => old == new,
            (Item::Disabled { .. }, Item::Disabled { .. }) | (Item::Separator, Item::Separator) => {
                true
            }
            _ => false,
        };
        if self.rows.len() != menu.items.len() || !self.rows.iter().zip(&menu.items).all(same) {
            self.number(menu);
            self.revision = self.revision.wrapping_add(1);
            return MenuChange::Layout;
        }
        let mut changed = Vec::new();
        for ((number, old), new) in self.rows.iter_mut().zip(&menu.items) {
            // Desktop có thể đã tự đảo dấu khi bấm, nên dấu luôn được gửi lại.
            if old != new || matches!(new, Item::Check { .. }) {
                *old = new.clone();
                changed.push(*number);
            }
        }
        MenuChange::Items(changed)
    }

    pub(super) fn item(&self, number: i32) -> Option<&Item> {
        let mut rows = self.rows.iter();
        rows.find(|(own, _)| *own == number).map(|(_, item)| item)
    }

    pub(super) fn numbers(&self) -> impl Iterator<Item = i32> {
        self.rows.iter().map(|(number, _)| *number)
    }

    pub(super) fn revision(&self) -> u32 {
        self.revision
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hàng cú bấm và một đồng hồ tính bằng mili giây.
    struct Clock(ClickQueue<u8>, Instant);

    impl Clock {
        fn new() -> Self {
            Self(ClickQueue::default(), Instant::now())
        }
        fn at(&self, ms: u64) -> Instant {
            self.1 + Duration::from_millis(ms)
        }
        fn token(&mut self, ms: u64, token: &str) {
            self.0.token(token.into(), self.at(ms));
        }
        fn click(&mut self, ms: u64, click: u8) {
            self.0.click(click, self.at(ms));
        }
        fn next(&mut self, ms: u64) -> NextClick<u8> {
            self.0.next(self.at(ms))
        }
    }

    fn ready(click: u8, token: Option<&str>) -> NextClick<u8> {
        NextClick::Ready(click, token.map(Into::into))
    }

    #[test]
    fn a_token_goes_to_the_click_that_follows_it() {
        let mut clock = Clock::new();
        for (ms, token) in [(0, "a"), (1, "b")] {
            clock.token(ms, token);
        }
        clock.click(2, 1);
        clock.click(3, 2);
        clock.click(4, 3);
        assert_eq!(clock.next(4), ready(1, Some("a")));
        assert_eq!(clock.next(4), ready(2, Some("b")));
        assert_eq!(clock.next(4), NextClick::Wait(Duration::from_millis(20)));
        assert_eq!(clock.next(24), ready(3, None));
        assert_eq!(clock.next(24), NextClick::Empty);
    }

    #[test]
    fn a_click_waits_a_moment_for_its_token() {
        let mut clock = Clock::new();
        clock.click(0, 1);
        assert_eq!(clock.next(15), NextClick::Wait(Duration::from_millis(5)));
        clock.token(19, "late");
        // Luồng khay bận lâu cũng không làm mất token đã ghép.
        assert_eq!(clock.next(5000), ready(1, Some("late")));

        // Quá 20 ms: token là của cú bấm sau, kể cả khi cú trước còn trong hàng.
        clock.click(6000, 2);
        clock.token(6020, "next");
        clock.click(6021, 3);
        assert_eq!(clock.next(6021), ready(2, None));
        assert_eq!(clock.next(6021), ready(3, Some("next")));
    }

    #[test]
    fn an_old_token_is_dropped() {
        let mut clock = Clock::new();
        clock.token(0, "old");
        clock.token(500, "fresh");
        clock.click(1001, 1);
        assert_eq!(clock.next(1001), ready(1, Some("fresh")));
        clock.token(2000, "edge");
        clock.click(3000, 2);
        assert_eq!(clock.next(3000), ready(2, Some("edge")));
    }

    #[test]
    fn tokens_without_clicks_do_not_pile_up() {
        let mut clock = Clock::new();
        for i in 0..100 {
            clock.token(0, &i.to_string());
        }
        assert_eq!(clock.0.tokens.len(), MAX_TOKENS);
        clock.click(1, 1);
        assert_eq!(clock.next(1), ready(1, Some("68")));
    }

    /// Tiến trình khác bấm dồn dập trong lúc hàm của ứng dụng còn bận.
    #[test]
    fn clicks_that_nobody_takes_do_not_pile_up() {
        let mut clock = Clock::new();
        for _ in 0..10_000 {
            clock.click(0, 1);
        }
        assert_eq!(clock.0.clicks.len(), MAX_CLICKS);
        assert_eq!(clock.next(20), ready(1, None));
    }

    #[test]
    fn a_menu_number_never_names_another_item() {
        let first = TrayMenu::new().item("open", "Open").separator();
        let mut menu = NumberedMenu::new(&first);
        assert_eq!(menu.numbers().collect::<Vec<_>>(), [1, 2]);
        assert_eq!((menu.item(0), menu.item(3)), (None, None));
        for (step, next) in [
            TrayMenu::new().item("quit", "Open").separator(),
            TrayMenu::new()
                .check_item("quit", "Open", false)
                .separator(),
            TrayMenu::new()
                .check_item("quit", "Open", false)
                .disabled_item("x"),
            TrayMenu::new().check_item("quit", "Open", false),
            TrayMenu::new(),
            first,
        ]
        .into_iter()
        .enumerate()
        {
            let old: Vec<_> = menu.numbers().collect();
            assert_eq!(menu.replace(&next), MenuChange::Layout, "{next:?}");
            assert_eq!(menu.revision() as usize, step + 1);
            assert!(old.iter().all(|number| menu.item(*number).is_none()));
            let items: Vec<_> = menu.numbers().filter_map(|n| menu.item(n)).collect();
            assert_eq!(items, next.items.iter().collect::<Vec<_>>());
        }
    }

    #[test]
    fn new_text_keeps_the_numbers_and_marks_are_always_sent() {
        let build = |open: &str, mark| {
            TrayMenu::new()
                .item("open", open)
                .check_item("mute", "Mute", mark)
                .separator()
                .disabled_item("Running")
        };
        let mut menu = NumberedMenu::new(&build("Open", false));
        assert_eq!(
            menu.replace(&build("Open", false)),
            MenuChange::Items(vec![2])
        );
        assert_eq!(
            menu.replace(&build("Show", true)),
            MenuChange::Items(vec![1, 2])
        );
        assert_eq!(menu.revision(), 0);
        let items: Vec<_> = menu
            .numbers()
            .filter_map(|n| menu.item(n))
            .cloned()
            .collect();
        assert_eq!(items, build("Show", true).items);
    }

    #[test]
    fn nul_is_removed() {
        assert_eq!(without_nul("a\0b\0".into()), "ab");
        assert_eq!(without_nul("dòng 1\ndòng 2".into()), "dòng 1\ndòng 2");
    }

    #[test]
    fn a_label_is_shown_as_plain_text() {
        for (label, windows, linux) in [
            ("Lưu & thoát", "Lưu && thoát", "Lưu & thoát"),
            ("a_b", "a_b", "a__b"),
            ("&&", "&&&&", "&&"),
            ("Mở\tCtrl+O", "Mở Ctrl+O", "Mở Ctrl+O"),
            ("a\0b\nc", "a b c", "a b c"),
        ] {
            assert_eq!(menu_label(label, '&'), windows, "{label:?}");
            assert_eq!(menu_label(label, '_'), linux, "{label:?}");
        }
    }

    #[test]
    fn a_tooltip_is_cut_at_127_utf16_units() {
        let fits = "a".repeat(127);
        assert_eq!(windows_tooltip(&fits), fits);
        assert_eq!(windows_tooltip(&"a".repeat(128)), fits);
        assert_eq!(windows_tooltip(""), "");
    }

    #[test]
    fn a_tooltip_is_not_cut_inside_a_character() {
        let head = "a".repeat(126);
        for tail in [
            "\u{1F600}",                                   // cặp thay thế
            "e\u{0302}\u{0301}",                           // "ế" tổ hợp
            "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", // emoji ghép
        ] {
            assert_eq!(windows_tooltip(&format!("{head}{tail}")), head, "{tail:?}");
        }
        // Vừa khít thì giữ: 125 + 2 đơn vị.
        let whole = format!("{}\u{1F600}", "a".repeat(125));
        assert_eq!(windows_tooltip(&whole), whole);
    }

    fn clicks(presses: &[Press]) -> Vec<Click> {
        let mut clicks = Clicks::default();
        presses.iter().filter_map(|p| clicks.on(*p)).collect()
    }

    #[test]
    fn left_opens_and_right_shows_the_menu() {
        assert_eq!(clicks(&[Press::LeftUp]), [Click::Activate]);
        assert_eq!(clicks(&[Press::RightUp]), [Click::ShowMenu]);
        assert_eq!(
            clicks(&[Press::LeftUp, Press::LeftUp]),
            [Click::Activate, Click::Activate]
        );
    }

    #[test]
    fn a_double_click_opens_once() {
        use Press::{LeftDouble, LeftUp};
        assert_eq!(clicks(&[LeftUp, LeftDouble, LeftUp]), [Click::Activate]);
        // Cú bấm sau đó lại tính.
        assert_eq!(
            clicks(&[LeftUp, LeftDouble, LeftUp, LeftUp]),
            [Click::Activate, Click::Activate]
        );
    }

    #[test]
    fn a_menu_command_names_its_item() {
        let menu = TrayMenu::new()
            .disabled_item("Running")
            .item("open", "Open")
            .separator()
            .check_item("mute", "Mute", true);
        let ids: Vec<_> = (0..=5).map(|command| chosen(&menu, command)).collect();
        assert_eq!(ids, [None, None, Some("open"), None, Some("mute"), None]);
        assert_eq!(chosen(&menu, u32::MAX), None);
    }

    /// Explorer giả: ghi lời gọi, từ chối theo ý test.
    #[derive(Default)]
    struct FakeShell {
        calls: Vec<String>,
        /// Vắng mặt hay bận: không nhận icon nào, nhưng việc gỡ vẫn tới.
        absent: bool,
        refuse_modify: bool,
        /// Có icon ở khay. Có rồi thì Windows không nhận thêm lần nữa.
        present: bool,
    }

    impl Shell for &mut FakeShell {
        type Look = &'static str;
        fn add(&mut self, look: &&'static str) -> bool {
            self.calls.push(format!("add {look}"));
            let added = !self.absent && !self.present;
            self.present |= added;
            added
        }
        fn modify(&mut self, look: &&'static str) -> bool {
            self.calls.push(format!("modify {look}"));
            !self.absent && !self.refuse_modify && self.present
        }
        fn delete(&mut self) {
            self.calls.push("delete".into());
            self.present = false;
        }
    }

    #[test]
    fn an_icon_is_added_modified_and_deleted() {
        let mut shell = FakeShell::default();
        let mut icon = Presence::new(&mut shell, &"a");
        icon.update(&"b");
        icon.update(&"c");
        drop(icon);
        assert_eq!(shell.calls, ["add a", "modify b", "modify c", "delete"]);
    }

    #[test]
    fn an_icon_without_explorer_waits_for_it() {
        let mut shell = FakeShell {
            absent: true,
            ..FakeShell::default()
        };
        let mut icon = Presence::new(&mut shell, &"a");
        // Mỗi lần đổi chỉ thử thêm một lần, không sửa icon chưa có.
        icon.update(&"b");
        icon.shell.absent = false;
        icon.restart(&"b");
        icon.update(&"c");
        drop(icon);
        let added = ["add a", "delete", "add b", "delete", "add b"];
        assert_eq!(shell.calls[..5], added);
        assert_eq!(shell.calls[5..], ["modify c", "delete"]);
    }

    #[test]
    fn a_refused_change_keeps_the_icon_and_is_sent_again() {
        let mut shell = FakeShell::default();
        let mut icon = Presence::new(&mut shell, &"a");
        assert_eq!(icon.delay(), None);
        icon.shell.absent = true;
        icon.update(&"b");
        assert!(icon.shell.present, "{:?}", icon.shell.calls);
        assert_eq!(icon.delay(), Some(Duration::from_secs(1)));
        icon.shell.absent = false;
        icon.retry(&"b");
        assert_eq!(icon.delay(), None);
        std::mem::forget(icon);
        assert_eq!(shell.calls, ["add a", "modify b", "add b", "modify b"]);
    }

    /// Icon đã mất mà chưa ai báo: không sửa được thì thêm lại ngay.
    #[test]
    fn a_change_to_a_lost_icon_adds_it_again() {
        let mut shell = FakeShell::default();
        let mut icon = Presence::new(&mut shell, &"a");
        icon.shell.present = false;
        icon.update(&"b");
        assert_eq!(icon.delay(), None);
        std::mem::forget(icon);
        assert_eq!(shell.calls, ["add a", "modify b", "add b"]);
    }

    #[test]
    fn an_icon_counts_as_gone_only_after_three_seconds() {
        let mut shell = FakeShell::default();
        let mut icon = Presence::new(&mut shell, &"a");
        assert!(icon.is_visible());
        for restart in [false, true] {
            icon.shell.absent = true;
            icon.shell.present = false;
            if restart {
                icon.restart(&"a");
            } else {
                icon.update(&"b");
            }
            assert!(icon.is_visible(), "Explorer có thể chỉ đang bận");
            icon.retry(&"b");
            assert!(icon.is_visible());
            icon.retry(&"b");
            assert!(!icon.is_visible());
            icon.shell.absent = false;
            icon.retry(&"b");
            assert!(icon.is_visible());
        }
        drop(icon);

        let mut shell = FakeShell {
            absent: true,
            ..FakeShell::default()
        };
        let mut icon = Presence::new(&mut shell, &"a");
        assert!(!icon.is_visible(), "chưa bao giờ hiện");
        icon.shell.absent = false;
        icon.retry(&"a");
        assert!(icon.is_visible());
    }

    #[test]
    fn a_missing_icon_is_tried_again_less_and_less_often() {
        let mut shell = FakeShell {
            absent: true,
            ..FakeShell::default()
        };
        let mut icon = Presence::new(&mut shell, &"a");
        let mut delays = Vec::new();
        for _ in 0..8 {
            delays.push(icon.delay().map_or(0, |delay| delay.as_secs()));
            icon.retry(&"a");
        }
        assert_eq!(delays, [1, 2, 4, 8, 16, 30, 30, 30]);
        icon.shell.absent = false;
        icon.retry(&"a");
        assert!(icon.shell.present);
        assert_eq!(icon.delay(), None);
        // Lần hỏng sau lại bắt đầu từ 1 giây.
        icon.shell.absent = true;
        icon.update(&"b");
        assert_eq!(icon.delay(), Some(Duration::from_secs(1)));
    }

    #[test]
    fn a_change_does_not_move_the_next_try_but_a_new_explorer_does() {
        let mut shell = FakeShell {
            absent: true,
            ..FakeShell::default()
        };
        let mut icon = Presence::new(&mut shell, &"a");
        icon.retry(&"a");
        icon.retry(&"a");
        icon.update(&"b");
        icon.ensure(&"b");
        assert_eq!(icon.delay(), Some(Duration::from_secs(4)));
        icon.restart(&"b");
        assert_eq!(icon.delay(), Some(Duration::from_secs(1)));
    }

    /// Menu mới không đi qua Explorer, nhưng là dịp để thử đặt icon còn thiếu.
    #[test]
    fn a_new_menu_tries_a_missing_icon_and_leaves_a_shown_one_alone() {
        let mut shell = FakeShell {
            absent: true,
            ..FakeShell::default()
        };
        let mut icon = Presence::new(&mut shell, &"a");
        icon.shell.absent = false;
        icon.ensure(&"a");
        assert!(icon.shell.present);
        icon.ensure(&"a");
        std::mem::forget(icon);
        assert_eq!(shell.calls, ["add a", "delete", "add a"]);
    }

    #[test]
    fn many_wakes_send_one_message_until_the_future_runs() {
        let mut flags = WakeFlags::default();
        assert!(!flags.take());
        let mut posts = 0;
        for _ in 0..3 {
            flags.wake(|| {
                posts += 1;
                true
            });
        }
        assert_eq!(posts, 1);
        assert!(flags.take());
        assert!(!flags.take());
        flags.wake(|| {
            posts += 1;
            true
        });
        assert_eq!(posts, 2);
    }

    #[test]
    fn a_wake_that_could_not_be_sent_is_not_forgotten() {
        let mut flags = WakeFlags::default();
        flags.wake(|| false);
        let mut posted = false;
        flags.wake(|| {
            posted = true;
            true
        });
        assert!(posted, "lần sau phải gửi lại");
        assert!(flags.take());

        flags.wake(|| false);
        assert!(flags.take(), "không gửi được thì vẫn phải chạy");
    }

    #[test]
    fn icon_pixels_become_bgra_and_a_mask_of_whole_words() {
        // 17 điểm một hàng: mặt nạ 4 byte mỗi hàng. Điểm cuối hàng đầu và điểm đầu hàng sau trong suốt.
        let mut rgba = [1, 2, 3, 255].repeat(17 * 2);
        rgba[16 * 4 + 3] = 0;
        rgba[17 * 4 + 3] = 0;
        rgba[4 + 3] = 1; // gần trong suốt vẫn là có màu
        let (color, mask) = icon_bits(&rgba, 17);
        assert_eq!(color.len(), rgba.len());
        assert_eq!(color[..8], [3, 2, 1, 255, 3, 2, 1, 1]);
        assert_eq!(mask, [0, 0, 0x80, 0, 0x80, 0, 0, 0]);
    }

    #[test]
    fn pixels_are_reordered_to_argb() {
        assert_eq!(argb(&[1, 2, 3, 4, 5, 6, 7, 8]), [4, 1, 2, 3, 8, 5, 6, 7]);
    }

    #[test]
    fn a_snap_is_recognised_by_its_cgroup() {
        for snap in [
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/snap.viewer.viewer-1.scope\n",
            "12:cpu:/\n1:name=systemd:/user.slice/snap.viewer.viewer.scope\n",
            "3:freezer:/snap.viewer\n",
        ] {
            assert!(cgroup_is_snap(snap), "{snap}");
        }
        for other in [
            "",
            "0::/user.slice/app.slice/app-org.example.App-1.scope\n",
            "0::/snap.viewer/app.scope\n",
            "x::/snap.viewer\n",
            "5:memory:/snap.viewer\n",
        ] {
            assert!(!cgroup_is_snap(other), "{other}");
        }
    }
}
