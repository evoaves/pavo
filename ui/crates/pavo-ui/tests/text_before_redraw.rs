//! Chữ tới ô nhập **trước khung kế** khi app vừa đổi giá trị của ô (`Harness::send_before_redraw`): ví dụ Enter gửi tin rồi
//! làm rỗng ô, và phím kế tới trước lần vẽ. Chữ mới phải vào giá trị hiện tại của app, không vào chuỗi cũ mà ô còn giữ.
//! Mọi đường vào (gõ, dán, IME, cắt, phím sửa), cả ô một dòng lẫn nhiều dòng. Thuần CPU, IME giả lập.

use std::sync::Arc;

use pavo_ui::app::UiCx;
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::{Point, Size};
use pavo_ui::engine::input::{ButtonState, Key as InputKey, Modifiers, NamedKey, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::id::Key;
use pavo_ui::layouts::Length;
use pavo_ui::runtime::{EventFlow, KeyPress, Ui};
use pavo_ui::testing::Harness;
use pavo_ui::widgets::text_area::TextArea;
use pavo_ui::widgets::text_input::TextInput;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

const VIEWPORT: Size = Size::new(400.0, 300.0);

/// Việc app làm khi nhận `Submit`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum OnSubmit {
    /// Đặt giá trị mới.
    Set(&'static str),
    /// Làm rỗng và bỏ ô khỏi cây.
    Close,
}

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Change(String),
    Submit,
}

struct Chat {
    value: String,
    changes: Vec<String>,
    on_submit: OnSubmit,
    area: bool,
    /// Ô nằm trong một hàng của danh sách ảo.
    in_row: bool,
    /// Enter là phím tắt của app (`on_key`), không phải `on_submit` của ô.
    shortcut: bool,
    closed: bool,
}

impl Chat {
    fn submit(&mut self) {
        match self.on_submit {
            OnSubmit::Set(value) => value.clone_into(&mut self.value),
            OnSubmit::Close => {
                self.value.clear();
                self.closed = true;
            }
        }
    }
}

impl Ui for Chat {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Change(value) => {
                self.changes.push(value.clone());
                self.value = value;
            }
            Msg::Submit => self.submit(),
        }
    }

    fn on_key(&mut self, press: &KeyPress, _cx: &mut UiCx<'_>) -> EventFlow {
        if self.shortcut && press.key == InputKey::Named(NamedKey::Enter) {
            self.submit();
            return EventFlow::Handled;
        }
        EventFlow::Continue
    }

    fn view(&self) -> Element<Msg> {
        if self.closed {
            return Element::column(vec![]);
        }
        let (value, area) = (Arc::new(self.value.clone()), self.area);
        let field = move || {
            let value = value.as_str();
            let field = if area {
                let area = TextArea::new(value, Msg::Change).rows(3, 3);
                Element::text_area(area.on_submit(Msg::Submit))
            } else {
                Element::text_input(TextInput::new(value, Msg::Change).on_submit(Msg::Submit))
            };
            field.with_key("field").width(Length::Fixed(200.0))
        };
        if !self.in_row {
            return Element::column(vec![field()]);
        }
        let row = move |_| VirtualRow::content(Key::new("row"), field());
        let list = VirtualList::new(1, RowHeight::Fixed(80.0), |_| Key::new("row"), row);
        Element::scroll_view(vec![Element::virtual_list(list).with_key("list")]).fill()
    }
}

fn chat(value: &str, area: bool) -> Chat {
    Chat {
        value: value.to_owned(),
        changes: Vec::new(),
        on_submit: OnSubmit::Set(""),
        area,
        in_row: false,
        shortcut: false,
        closed: false,
    }
}

/// Ô được focus, con trỏ ở cuối.
fn start(app: Chat) -> Harness<Chat> {
    let mut h = Harness::new(app, VIEWPORT);
    for _ in 0..4 {
        let field = |h: &Harness<Chat>| {
            let id = h.focused()?;
            let state = h.ui_app().runtime().state(&id)?;
            state.edit.as_ref().map(|_| ())
        };
        if field(&h).is_some() {
            return h;
        }
        h.key(NamedKey::Tab);
    }
    panic!("ô không nhận focus");
}

fn now(h: &mut Harness<Chat>, event: PlatformEvent) {
    h.send_before_redraw(event);
}

fn key_now(h: &mut Harness<Chat>, key: InputKey, modifiers: Modifiers) {
    for state in [ButtonState::Pressed, ButtonState::Released] {
        now(h, PlatformEvent::key(key.clone(), state, false, modifiers));
    }
}

fn named_now(h: &mut Harness<Chat>, key: NamedKey) {
    key_now(h, InputKey::Named(key), Modifiers::default());
}

/// Gửi: Enter, hay Shift+Enter ở ô nhiều dòng. Chưa vẽ lại.
fn submit_now(h: &mut Harness<Chat>) {
    let shift = h.app().area && !h.app().shortcut;
    let modifiers = Modifiers::new().with_shift(shift);
    key_now(h, InputKey::Named(NamedKey::Enter), modifiers);
}

fn text_now(h: &mut Harness<Chat>, text: &str) {
    now(h, PlatformEvent::TextInput(text.to_owned()));
}

fn ctrl_now(h: &mut Harness<Chat>, letter: &str) {
    let key = InputKey::Character(letter.to_owned());
    key_now(h, key, Modifiers::new().with_ctrl(true));
}

/// Dán `text`: `Harness` trả lời lần đọc clipboard ngay sau phím.
fn paste_now(h: &mut Harness<Chat>, text: &str) {
    h.put_clipboard(text);
    ctrl_now(h, "v");
}

/// (chuỗi, con trỏ) của ô.
fn edit(h: &Harness<Chat>) -> (String, usize) {
    let id = h.focused().expect("focus");
    let state = h.ui_app().runtime().state(&id).expect("state");
    let edit = state.edit.as_ref().expect("ô nhập");
    (edit.text().to_owned(), edit.caret())
}

#[test]
fn text_that_arrives_before_the_frame_goes_into_the_value_the_app_just_set() {
    type Enter = (&'static str, fn(&mut Harness<Chat>));
    let ways: [Enter; 4] = [
        ("gõ", |h| text_now(h, "x")),
        ("dán", |h| paste_now(h, "x")),
        ("IME chốt", |h| {
            now(h, PlatformEvent::ime_preedit("x".to_owned(), None));
            now(h, PlatformEvent::ime_preedit(String::new(), None));
            text_now(h, "x");
        }),
        ("gõ hai chữ rồi xoá một", |h| {
            text_now(h, "x");
            text_now(h, "y");
            named_now(h, NamedKey::Backspace);
        }),
    ];
    for area in [false, true] {
        for in_row in [false, true] {
            for shortcut in [false, true] {
                for (way, enter) in &ways {
                    let what = format!("{way}, nhiều dòng {area}, trong hàng {in_row}, {shortcut}");
                    let mut h = start(Chat {
                        in_row,
                        shortcut,
                        ..chat("hi", area)
                    });
                    submit_now(&mut h);
                    assert_eq!(h.app().value, "", "{what}");
                    enter(&mut h);
                    assert_eq!(h.app().value, "x", "{what}: {:?}", h.app().changes);
                    let sent = &h.app().changes;
                    assert!(sent.iter().all(|c| !c.contains("hi")), "{what}: {sent:?}");
                    h.render();
                    assert_eq!(h.app().value, "x", "{what}: sau khung");
                    assert_eq!(edit(&h), ("x".to_owned(), 1), "{what}");
                }
            }
        }
    }
}

/// Đối chứng: có một khung ở giữa thì vốn đã đúng; hai đường phải cho cùng kết quả, kể cả khi giá trị mới không rỗng.
#[test]
fn a_frame_in_between_changes_nothing() {
    for area in [false, true] {
        for value in ["", "h", "nháp mới"] {
            let run = |frame: bool| {
                let mut h = start(Chat {
                    on_submit: OnSubmit::Set(value),
                    ..chat("hi", area)
                });
                submit_now(&mut h);
                if frame {
                    h.render();
                }
                text_now(&mut h, "x");
                named_now(&mut h, NamedKey::ArrowLeft);
                text_now(&mut h, "y");
                h.render();
                (h.app().value.clone(), edit(&h))
            };
            assert_eq!(run(false), run(true), "{value:?}, nhiều dòng {area}");
        }
    }
}

/// Phím sửa và cắt cũng thấy giá trị mới, không phải chuỗi cũ.
#[test]
fn an_editing_key_before_the_frame_does_not_bring_the_old_text_back() {
    for area in [false, true] {
        let mut h = start(chat("hi", area));
        ctrl_now(&mut h, "a");
        submit_now(&mut h);
        ctrl_now(&mut h, "x");
        named_now(&mut h, NamedKey::Backspace);
        assert_eq!(h.app().value, "", "nhiều dòng {area}");
        assert!(h.app().changes.is_empty(), "{:?}", h.app().changes);
    }
}

#[test]
fn text_for_a_field_the_app_just_removed_is_dropped() {
    for area in [false, true] {
        let mut h = start(Chat {
            on_submit: OnSubmit::Close,
            ..chat("hi", area)
        });
        submit_now(&mut h);
        text_now(&mut h, "x");
        assert!(h.app().changes.is_empty(), "{:?}", h.app().changes);
        h.render();
        assert_eq!(h.app().value, "");
    }
}

/// Giá trị mà app đổi qua `app_mut`, ngoài mọi sự kiện.
#[test]
fn a_value_set_from_outside_counts_too() {
    let mut h = start(chat("hi", false));
    h.app_mut().value.clear();
    text_now(&mut h, "x");
    assert_eq!(h.app().value, "x");
}

/// Một phím gõ bình thường không gọi `view` thêm lần nào ngoài khung của nó.
#[test]
fn plain_typing_builds_one_view_per_frame() {
    let mut h = start(chat("hi", false));
    let views = h.view_count();
    let a = InputKey::Character("a".to_owned());
    now(
        &mut h,
        PlatformEvent::key(a.clone(), ButtonState::Pressed, false, Modifiers::default()),
    );
    text_now(&mut h, "a");
    now(
        &mut h,
        PlatformEvent::key(a, ButtonState::Released, false, Modifiers::default()),
    );
    h.render();
    assert_eq!(h.app().value, "hia");
    assert_eq!(h.view_count(), views + 1);
}

/// Nhấn chuột sau khi chuỗi bị thay thì con trỏ vẫn nằm trong chuỗi mới.
#[test]
fn a_press_after_the_replaced_value_lands_inside_the_new_text() {
    for area in [false, true] {
        let mut h = start(chat("hello", area));
        submit_now(&mut h);
        text_now(&mut h, "x");
        let id = h.focused().expect("focus");
        let rect = h.rect_of(&id).expect("ô");
        let at = Point::new(rect.origin.x + 40.0, rect.origin.y + 10.0);
        now(&mut h, PlatformEvent::pointer_moved(at));
        for state in [ButtonState::Pressed, ButtonState::Released] {
            now(
                &mut h,
                PlatformEvent::pointer_button(PointerButton::Primary, state, at),
            );
        }
        assert!(edit(&h).1 <= 1, "nhiều dòng {area}: {:?}", edit(&h));
        h.render();
        assert_eq!(h.app().value, "x");
    }
}

/// Một chữ gõ như hệ điều hành gửi: nhấn phím, chữ, nhả phím.
fn letter_now<A: Ui<Msg: Clone>>(h: &mut Harness<A>, letter: &str) {
    let key = |state| {
        let key = InputKey::Character(letter.to_owned());
        PlatformEvent::key(key, state, false, Modifiers::default())
    };
    h.send_before_redraw(key(ButtonState::Pressed));
    h.send_before_redraw(PlatformEvent::TextInput(letter.to_owned()));
    h.send_before_redraw(key(ButtonState::Released));
}

/// `view` chỉ được đọc lại một lần cho mỗi lần app đổi: phím rồi chữ của cùng một lần gõ, hay Ctrl+V rồi câu trả lời của
/// clipboard, là một lần đọc.
#[test]
fn one_change_of_the_app_is_read_once() {
    for area in [false, true] {
        for in_row in [false, true] {
            let what = format!("nhiều dòng {area}, trong hàng {in_row}");
            let mut h = start(Chat {
                in_row,
                ..chat("hi", area)
            });
            submit_now(&mut h);
            let views = h.view_count();
            for letter in ["a", "b", "c"] {
                letter_now(&mut h, letter);
            }
            // App đổi ba lần trước ba chữ: gửi, "a", "b".
            assert_eq!(h.view_count(), views + 3, "gõ, {what}");
            named_now(&mut h, NamedKey::ArrowLeft);
            named_now(&mut h, NamedKey::ArrowRight);
            assert_eq!(h.view_count(), views + 4, "phím không sửa gì, {what}");
            assert_eq!(h.app().value, "abc", "{what}");
            submit_now(&mut h);
            let views = h.view_count();
            paste_now(&mut h, "x");
            assert_eq!(h.view_count(), views + 1, "dán, {what}");
            assert_eq!(h.app().value, "x", "{what}");
        }
    }
}

const LIMIT: usize = 3;

/// Hai ô; app bỏ chữ số, viết hoa, và từ chối chuỗi dài hơn [`LIMIT`]. Enter xoá cả hai ô.
#[derive(Default)]
struct Strict {
    values: [String; 2],
    changes: Vec<(usize, String)>,
    locks: bool,
    locked: bool,
}

#[derive(Debug, Clone, PartialEq)]
enum Edit {
    Change(usize, String),
    Submit,
}

impl Ui for Strict {
    type Msg = Edit;

    fn update(&mut self, msg: Edit) {
        match msg {
            Edit::Change(at, value) => {
                self.changes.push((at, value.clone()));
                let kept = value.chars().filter(|c| !c.is_ascii_digit());
                let kept = kept.collect::<String>().to_uppercase();
                if kept.chars().count() <= LIMIT {
                    self.values[at] = kept;
                }
            }
            Edit::Submit => {
                self.values = Default::default();
                self.locked = self.locks;
            }
        }
    }

    fn view(&self) -> Element<Edit> {
        let field = |at: usize| {
            let input = TextInput::new(&self.values[at], move |value| Edit::Change(at, value));
            Element::text_input(input.on_submit(Edit::Submit))
                .with_key(["first", "second"][at])
                .width(Length::Fixed(200.0))
                .disabled(self.locked)
        };
        Element::column(vec![field(0), field(1)])
    }
}

fn strict(app: Strict) -> Harness<Strict> {
    let mut h = Harness::new(app, VIEWPORT);
    h.key(NamedKey::Tab);
    assert!(h.focused().is_some());
    h
}

fn strict_key(h: &mut Harness<Strict>, key: NamedKey) {
    for state in [ButtonState::Pressed, ButtonState::Released] {
        let event = PlatformEvent::key(InputKey::Named(key), state, false, Modifiers::default());
        h.send_before_redraw(event);
    }
}

/// App từ chối hay sửa giá trị: gõ dồn và gõ chậm cho cùng kết quả.
#[test]
fn an_app_that_refuses_or_changes_the_value_sees_the_same_with_and_without_frames() {
    let run = |frames: bool| {
        let mut h = strict(Strict::default());
        for letter in ["a", "1", "b", "c", "d", "e"] {
            letter_now(&mut h, letter);
            if frames {
                h.render();
            }
        }
        strict_key(&mut h, NamedKey::Backspace);
        h.render();
        let id = h.focused().expect("focus");
        let edit = h.ui_app().runtime().state(&id).and_then(|s| s.edit.clone());
        let edit = edit.expect("ô nhập");
        let shown = (edit.text().to_owned(), edit.caret());
        (h.app().values.clone(), h.app().changes.clone(), shown)
    };
    let fast = run(false);
    assert_eq!(fast, run(true));
    assert_eq!(fast.0[0], "AB");
}

/// Đọc lại ô này không tính là đã đọc lại ô kia.
#[test]
fn each_field_reads_its_own_value() {
    let mut h = strict(Strict {
        values: ["ab".to_owned(), "cd".to_owned()],
        ..Strict::default()
    });
    strict_key(&mut h, NamedKey::Enter);
    strict_key(&mut h, NamedKey::ArrowLeft);
    strict_key(&mut h, NamedKey::Tab);
    letter_now(&mut h, "x");
    assert_eq!(h.app().values, ["".to_owned(), "X".to_owned()]);
    assert_eq!(h.app().changes, [(1, "x".to_owned())]);
}

#[test]
fn text_for_a_field_the_app_just_disabled_is_dropped() {
    let mut h = strict(Strict {
        values: ["ab".to_owned(), String::new()],
        locks: true,
        ..Strict::default()
    });
    strict_key(&mut h, NamedKey::Enter);
    letter_now(&mut h, "x");
    letter_now(&mut h, "y");
    h.render();
    assert!(h.app().changes.is_empty(), "{:?}", h.app().changes);
}

/// Phím mà ô không dùng tới (Ctrl với chữ không gán, phím chức năng, phím của một chữ) không đọc lại giá trị, dù app vừa đổi:
/// chỉ chữ tới sau nó mới đọc.
#[test]
fn a_key_the_field_does_not_use_does_not_call_view() {
    let ctrl = Modifiers::new().with_ctrl(true);
    let alt = Modifiers::new().with_alt(true);
    let plain = Modifiers::default();
    for area in [false, true] {
        let mut h = start(chat("hi", area));
        submit_now(&mut h);
        let views = h.view_count();
        for (key, modifiers) in [
            (InputKey::Character("b".to_owned()), ctrl),
            (InputKey::Character("ж".to_owned()), ctrl),
            (InputKey::Character("b".to_owned()), plain),
            (InputKey::Named(NamedKey::F5), plain),
            (InputKey::Named(NamedKey::Enter), alt),
            (InputKey::Named(NamedKey::ArrowUp), ctrl),
        ] {
            let what = format!("{key:?} {modifiers:?}, nhiều dòng {area}");
            for state in [ButtonState::Pressed, ButtonState::Released] {
                let event = PlatformEvent::key(key.clone(), state, false, modifiers);
                h.send_before_redraw(event);
            }
            assert_eq!(h.view_count(), views, "{what}");
        }
        letter_now(&mut h, "x");
        assert_eq!(h.view_count(), views + 1, "nhiều dòng {area}");
        assert_eq!(h.app().value, "x", "nhiều dòng {area}");
    }
}
