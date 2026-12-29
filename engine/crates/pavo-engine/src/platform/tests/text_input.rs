//! IME và phím: từ sự kiện của winit tới chữ mà ứng dụng nhận.

use super::*;

fn preedit(text: &str, cursor: Option<(usize, usize)>) -> Option<PlatformEvent> {
    map_ime(Ime::Preedit(text.into(), cursor))
}

fn cursor_of(event: Option<PlatformEvent>) -> Option<(usize, usize)> {
    match event {
        Some(PlatformEvent::ImePreedit { cursor, .. }) => cursor,
        other => panic!("not a preedit: {other:?}"),
    }
}

#[test]
fn preedit_cursor_at_between_and_outside_characters() {
    // "Việ": V(1) i(1) ê(2)... dùng chuỗi có ký tự nhiều byte: "aêb" = a(0) ê(1..3) b(3..4).
    let text = "aêb";
    for (cursor, want) in [
        (Some((0, 0)), Some((0, 0))), // đầu chuỗi
        (Some((1, 1)), Some((1, 1))), // trước ê
        (Some((3, 3)), Some((3, 3))), // sau ê, giữa hai ký tự
        (Some((4, 4)), Some((4, 4))), // cuối chuỗi
        (Some((1, 3)), Some((1, 3))), // chọn đúng ê
        (None, None),                 // ẩn con trỏ
        (Some((2, 2)), None),         // giữa hai byte của ê
        (Some((1, 2)), None),         // cuối rơi vào giữa ê
        (Some((3, 1)), None),         // đầu > cuối
        (Some((0, 5)), None),         // vượt độ dài
        (Some((9, 9)), None),         // hoàn toàn ngoài
        (Some((usize::MAX, usize::MAX)), None),
    ] {
        assert_eq!(cursor_of(preedit(text, cursor)), want, "{cursor:?}");
    }
    // Chuỗi rỗng: chỉ (0, 0) hợp lệ.
    assert_eq!(cursor_of(preedit("", Some((0, 0)))), Some((0, 0)));
    assert_eq!(cursor_of(preedit("", Some((0, 1)))), None);
    // Cursor sai không làm mất văn bản đang soạn.
    assert_eq!(
        preedit("aêb", Some((2, 2))),
        Some(PlatformEvent::ImePreedit {
            text: "aêb".into(),
            cursor: None
        })
    );
}

/// Mô phỏng phiên Telex: gõ `a`, `a` (→ â), `s` (→ ấ), rồi commit.
#[test]
fn simulated_telex_session_preedit_then_commit() {
    let mut dedup = TextDedup::default();
    let mut events = Vec::new();
    for ime in [
        Ime::Enabled,
        Ime::Preedit("a".into(), Some((1, 1))),
        Ime::Preedit("â".into(), Some((2, 2))),
        Ime::Preedit("ấ".into(), Some((3, 3))),
        Ime::Preedit(String::new(), None), // hết soạn, ngay trước commit
    ] {
        events.extend(map_ime(ime));
    }
    let committed = match Ime::Commit("ấ".into()) {
        Ime::Commit(text) => ime_commit_event(&mut dedup, text),
        _ => unreachable!(),
    };
    assert_eq!(
        events,
        vec![
            PlatformEvent::ImeEnabled,
            PlatformEvent::ImePreedit {
                text: "a".into(),
                cursor: Some((1, 1))
            },
            PlatformEvent::ImePreedit {
                text: "â".into(),
                cursor: Some((2, 2))
            },
            PlatformEvent::ImePreedit {
                text: "ấ".into(),
                cursor: Some((3, 3))
            },
            PlatformEvent::ImePreedit {
                text: String::new(),
                cursor: None
            },
        ]
    );
    assert_eq!(committed, Some(PlatformEvent::TextInput("ấ".into())));
}

#[test]
fn simulated_cancel_clears_preedit_without_commit() {
    let events: Vec<_> = [
        Ime::Enabled,
        Ime::Preedit("â".into(), Some((2, 2))),
        Ime::Preedit(String::new(), None), // người dùng huỷ (Esc)
        Ime::Disabled,
    ]
    .into_iter()
    .filter_map(map_ime)
    .collect();
    assert_eq!(
        events.last(),
        Some(&PlatformEvent::ImeDisabled),
        "{events:?}"
    );
    assert!(events.contains(&PlatformEvent::ImePreedit {
        text: String::new(),
        cursor: None
    }));
    // Không có TextInput nào sinh ra từ phiên bị huỷ.
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, PlatformEvent::TextInput(_)))
    );
}

#[test]
fn ime_enabled_and_disabled_map_to_events() {
    assert_eq!(map_ime(Ime::Enabled), Some(PlatformEvent::ImeEnabled));
    assert_eq!(map_ime(Ime::Disabled), Some(PlatformEvent::ImeDisabled));
}

#[test]
fn ime_preedit_keeps_text_and_cursor() {
    // Telex: gõ "Viet" + "e" + "j" → đang soạn "Việ", con trỏ ở cuối (byte 5: "ệ" 3 byte).
    assert_eq!(
        map_ime(Ime::Preedit("Việ".into(), Some((5, 5)))),
        Some(PlatformEvent::ImePreedit {
            text: "Việ".into(),
            cursor: Some((5, 5)),
        })
    );
    assert_eq!(
        map_ime(Ime::Preedit("ê".into(), None)),
        Some(PlatformEvent::ImePreedit {
            text: "ê".into(),
            cursor: None,
        })
    );
}

#[test]
fn ime_empty_preedit_means_composition_cleared() {
    assert_eq!(
        map_ime(Ime::Preedit(String::new(), None)),
        Some(PlatformEvent::ImePreedit {
            text: String::new(),
            cursor: None,
        })
    );
}

#[test]
fn ime_commit_is_left_to_text_dedup() {
    assert_eq!(map_ime(Ime::Commit("ê".into())), None);
}

/// Ghi lại mọi sự kiện mà ứng dụng nhận được.
#[derive(Default)]
struct Recorder(Vec<PlatformEvent>);
impl App for Recorder {
    fn event(&mut self, event: PlatformEvent, _ctx: &mut Context) {
        self.0.push(event);
    }
}

/// Đưa từng sự kiện vào `app` qua `App::event`, như `Runner::dispatch` làm, không cần cửa sổ.
fn deliver(app: &mut impl App, events: impl IntoIterator<Item = PlatformEvent>) {
    let mut text = TextSystem::deterministic();
    let mut memory = MemoryLedger::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWaker);
    let clock = crate::time::ManualClock::new();
    for event in events {
        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, clock.now());
        app.event(event, &mut ctx);
    }
}

#[test]
fn keyboard_input_reaches_the_app_with_the_winit_physical_key() {
    use winit::event::ElementState;
    use winit::keyboard::{Key as WinitKey, KeyCode, PhysicalKey as WinitPhysical};

    // AZERTY: phím ở vị trí Q của US ra "a" logic. Nếu nhánh `KeyboardInput` dựng sự kiện bằng
    // `PlatformEvent::key(..)` (đoán theo bố cục US) thì `physical` sẽ là `KeyA`, không phải `KeyQ`.
    let a = WinitKey::Character("a".into());
    let mut dedup = TextDedup::default();
    let mut app = Recorder::default();
    for (state, text) in [
        (ElementState::Pressed, Some("a")),
        (ElementState::Released, None),
    ] {
        let (key, text) = real_key(
            state,
            &a,
            WinitPhysical::Code(KeyCode::KeyQ),
            text,
            false,
            Modifiers::default(),
            &mut dedup,
        );
        deliver(&mut app, std::iter::once(key).chain(text));
    }
    let key = |state, text: Option<&str>| PlatformEvent::Key {
        key: Key::Character("a".into()),
        physical: PhysicalKey::KeyQ,
        state,
        repeat: false,
        modifiers: Modifiers::default(),
        text: text.map(str::to_owned),
    };
    assert_eq!(
        app.0,
        [
            key(ButtonState::Pressed, Some("a")),
            PlatformEvent::TextInput("a".into()),
            key(ButtonState::Released, None),
        ]
    );
}

/// `input::keyboard_events` cho một phím thật khi không có phím nào giữ từ trước.
fn real_key(
    state: winit::event::ElementState,
    logical_key: &winit::keyboard::Key,
    physical_key: winit::keyboard::PhysicalKey,
    text: Option<&str>,
    repeat: bool,
    modifiers: Modifiers,
    dedup: &mut TextDedup,
) -> (PlatformEvent, Option<PlatformEvent>) {
    let input = input::KeyInput {
        state,
        logical_key,
        physical_key,
        text,
        repeat,
        is_synthetic: false,
    };
    let mut held = input::HeldKeys::for_platform();
    input::keyboard_events(input, modifiers, dedup, &mut held).expect("phím thật luôn được phát")
}

#[test]
fn composing_with_an_ime_forgets_keys_held_before_focus() {
    use winit::event::ElementState::Pressed;
    use winit::keyboard::{Key as WinitKey, KeyCode, PhysicalKey as WinitPhysical};
    for ime in [Ime::Preedit("a".into(), None), Ime::Commit("ấ".into())] {
        let mut dedup = TextDedup::default();
        // Như X11: không có cờ lặp để nhận ra lần nhấn mới.
        let mut held = input::HeldKeys::new(false);
        let a = WinitKey::Character("a".into());
        let press = |is_synthetic| input::KeyInput {
            state: Pressed,
            logical_key: &a,
            physical_key: WinitPhysical::Code(KeyCode::KeyA),
            text: Some("a"),
            repeat: false,
            is_synthetic,
        };
        let none = Modifiers::default();
        for is_synthetic in [true, false] {
            let events = input::keyboard_events(press(is_synthetic), none, &mut dedup, &mut held);
            assert!(events.is_none(), "{is_synthetic} {events:?}");
        }
        assert!(ime_event(ime, &mut dedup, &mut held).is_some());
        // Lần nhả bị nuốt trong lúc soạn; lần nhấn mới vẫn phải gõ được.
        let events = input::keyboard_events(press(false), none, &mut dedup, &mut held);
        assert!(matches!(events, Some((_, Some(_)))), "{events:?}");
    }
}

/// Một bước của đường cửa sổ: một `KeyboardInput` (trạng thái, phím logic, `KeyEvent.text`) hoặc
/// một `Ime::Commit`.
enum WinitStep {
    Key(
        winit::event::ElementState,
        winit::keyboard::Key,
        Option<&'static str>,
    ),
    Commit(&'static str),
}

/// Chạy `steps` qua ĐÚNG hai hàm mà `Runner::window_event` dùng (`input::keyboard_events`,
/// `ime_commit_event`) với một `TextDedup` chung, giao cho app; trả các sự kiện app nhận.
fn window_path(steps: Vec<WinitStep>) -> Vec<PlatformEvent> {
    use winit::keyboard::{KeyCode, PhysicalKey as WinitPhysical};
    let mut dedup = TextDedup::default();
    let mut app = Recorder::default();
    for step in steps {
        let events: Vec<PlatformEvent> = match step {
            WinitStep::Key(state, logical, text) => {
                let (key, text) = real_key(
                    state,
                    &logical,
                    WinitPhysical::Code(KeyCode::KeyE),
                    text,
                    false,
                    Modifiers::default(),
                    &mut dedup,
                );
                std::iter::once(key).chain(text).collect()
            }
            WinitStep::Commit(text) => ime_commit_event(&mut dedup, text.to_owned())
                .into_iter()
                .collect(),
        };
        deliver(&mut app, events);
    }
    app.0
}

/// Nguồn của từng `TextInput` theo quy tắc ở tài liệu `PlatformEvent::TextInput`: `true` nếu là
/// chữ của phím (ngay sau `Key` có `text` bằng nó), `false` nếu độc lập.
fn text_sources(events: &[PlatformEvent]) -> Vec<(String, bool)> {
    let mut announced: Option<String> = None;
    let mut out = Vec::new();
    for event in events {
        match event {
            PlatformEvent::Key { text, .. } => announced.clone_from(text),
            PlatformEvent::TextInput(text) => {
                let from_key = announced.take().as_ref() == Some(text);
                out.push((text.clone(), from_key));
            }
            _ => announced = None,
        }
    }
    out
}

fn winit_key_event(logical: &Key, state: ButtonState, text: Option<&str>) -> PlatformEvent {
    let event = PlatformEvent::key_with_physical(
        logical.clone(),
        PhysicalKey::KeyE,
        state,
        false,
        Modifiers::default(),
    );
    match text {
        Some(text) => event.with_text(text),
        None => event,
    }
}

#[test]
fn ime_commit_right_after_a_textless_ime_key_is_independent_text() {
    use winit::event::ElementState::{Pressed, Released};
    use winit::keyboard::{Key as WinitKey, NamedKey as WinitNamed};
    // Phím chốt chữ tới dưới dạng `VK_PROCESSKEY` (không chữ), rồi
    // `Ime::Commit("ấ")` tới NGAY SAU. Lần nhấn báo `text: None`, nên commit là văn bản độc lập.
    let process = || WinitKey::Named(WinitNamed::Process);
    let events = window_path(vec![
        WinitStep::Key(Pressed, process(), None),
        WinitStep::Commit("ấ"),
        WinitStep::Key(Released, process(), None),
    ]);
    assert_eq!(
        events,
        [
            winit_key_event(&Key::Unidentified, ButtonState::Pressed, None),
            PlatformEvent::TextInput("ấ".into()),
            winit_key_event(&Key::Unidentified, ButtonState::Released, None),
        ]
    );
    assert_eq!(text_sources(&events), [("ấ".to_owned(), false)]);
}

#[test]
fn key_text_then_the_same_ime_commit_arrives_once_from_the_key() {
    use winit::event::ElementState::{Pressed, Released};
    use winit::keyboard::Key as WinitKey;
    let e = || WinitKey::Character("ê".into());
    let ch = Key::Character("ê".into());
    // `KeyEvent.text` tới trước, commit cùng chuỗi ngay sau: commit bị bỏ (TextDedup), chữ có
    // nguồn là phím.
    let events = window_path(vec![
        WinitStep::Key(Pressed, e(), Some("ê")),
        WinitStep::Commit("ê"),
        WinitStep::Key(Released, e(), None),
    ]);
    assert_eq!(
        events,
        [
            winit_key_event(&ch, ButtonState::Pressed, Some("ê")),
            PlatformEvent::TextInput("ê".into()),
            winit_key_event(&ch, ButtonState::Released, None),
        ]
    );
    assert_eq!(text_sources(&events), [("ê".to_owned(), true)]);
}

#[test]
fn ime_commit_then_the_same_key_text_arrives_once_as_independent_text() {
    use winit::event::ElementState::{Pressed, Released};
    use winit::keyboard::Key as WinitKey;
    let e = || WinitKey::Character("ê".into());
    let ch = Key::Character("ê".into());
    // Thứ tự ngược: commit tới trước, `KeyEvent.text` cùng chuỗi ngay sau bị bỏ, và lần nhấn báo
    // `text: None` (không có `TextInput` nào của nó), nên chữ duy nhất là văn bản độc lập.
    let events = window_path(vec![
        WinitStep::Commit("ê"),
        WinitStep::Key(Pressed, e(), Some("ê")),
        WinitStep::Key(Released, e(), None),
    ]);
    assert_eq!(
        events,
        [
            PlatformEvent::TextInput("ê".into()),
            winit_key_event(&ch, ButtonState::Pressed, None),
            winit_key_event(&ch, ButtonState::Released, None),
        ]
    );
    assert_eq!(text_sources(&events), [("ê".to_owned(), false)]);
}

#[test]
fn a_different_ime_commit_right_after_key_text_is_independent_text() {
    use winit::event::ElementState::Pressed;
    use winit::keyboard::Key as WinitKey;
    // Chuỗi khác nhau thì không phải trùng: cả hai tới, chữ của phím rồi commit độc lập.
    let events = window_path(vec![
        WinitStep::Key(Pressed, WinitKey::Character("a".into()), Some("a")),
        WinitStep::Commit("ấ"),
    ]);
    assert_eq!(
        text_sources(&events),
        [("a".to_owned(), true), ("ấ".to_owned(), false)]
    );
}

#[test]
fn repeated_key_text_then_the_same_commit_keeps_both_keys_and_drops_the_commit() {
    use winit::event::ElementState::Pressed;
    use winit::keyboard::{Key as WinitKey, KeyCode, PhysicalKey as WinitPhysical};
    // Giữ phím "a" (lặp cùng nguồn: không trùng), rồi commit "a": commit bị bỏ.
    let mut dedup = TextDedup::default();
    let a = WinitKey::Character("a".into());
    let mut events = Vec::new();
    for repeat in [false, true] {
        let (key, text) = real_key(
            Pressed,
            &a,
            WinitPhysical::Code(KeyCode::KeyA),
            Some("a"),
            repeat,
            Modifiers::default(),
            &mut dedup,
        );
        events.push(key);
        events.extend(text);
    }
    events.extend(ime_commit_event(&mut dedup, "a".into()));
    assert_eq!(
        text_sources(&events),
        [("a".to_owned(), true), ("a".to_owned(), true)]
    );
    assert_eq!(events.len(), 4, "{events:?}");
}

#[test]
fn shortcut_text_never_reaches_the_app() {
    use winit::event::ElementState::Pressed;
    use winit::keyboard::{Key as WinitKey, KeyCode, PhysicalKey as WinitPhysical};
    // Ctrl, Logo và Alt (trừ macOS) là phím tắt: lần nhấn `text: None`, không `TextInput`. Ctrl+Alt là
    // AltGr: giữ chữ. Trên bố cục có AltGr, winit bỏ cả Ctrl và Alt: ca `none`.
    // Cùng bộ lọc mà `InputScript::push` dùng (`key_text_allowed`).
    let none = Modifiers::default();
    let ctrl = Modifiers { ctrl: true, ..none };
    let logo = Modifiers { logo: true, ..none };
    let altgr = Modifiers { alt: true, ..ctrl };
    let alt = Modifiers { alt: true, ..none };
    let shift_alt = Modifiers { shift: true, ..alt };
    let macos = cfg!(target_os = "macos");
    for (modifiers, text, expected) in [
        (ctrl, "c", None),
        (logo, "a", None),
        (alt, "f", macos.then_some("f")),
        (shift_alt, "F", macos.then_some("F")),
        (altgr, "€", Some("€")),
        (none, "€", Some("€")),
        (none, "a", Some("a")),
    ] {
        let mut dedup = TextDedup::default();
        let (key, input) = real_key(
            Pressed,
            &WinitKey::Character(text.into()),
            WinitPhysical::Code(KeyCode::KeyC),
            Some(text),
            false,
            modifiers,
            &mut dedup,
        );
        let PlatformEvent::Key { text: reported, .. } = &key else {
            panic!("{key:?}");
        };
        assert_eq!(reported.as_deref(), expected, "{modifiers:?}");
        assert_eq!(
            input,
            expected.map(|t| PlatformEvent::TextInput(t.into())),
            "{modifiers:?}"
        );
        assert_eq!(
            crate::runtime::input::key_text_allowed(text, modifiers),
            expected.is_some()
        );
    }
}

/// Bộ kiểm văn bản của headless (`InputScript::check_text`) nhận ĐÚNG những chuỗi mà đường cửa
/// sổ có thể phát, không hơn không kém. Vét cạn mọi chuỗi winit tới 6 bước (nhấn "a" có chữ, phím
/// IME không chữ, nhả, commit "a", commit "ấ") qua đúng hai hàm của `Runner::window_event`, rồi
/// mọi kịch bản tới 4 sự kiện cùng mốc.
///
/// Mỗi sự kiện kịch bản là MỘT sự kiện nền tảng mà app nhận; commit bị nuốt không tới app nên
/// không có trong kịch bản, và kịch bản không ngầm chứa nó. Vì vậy chỉ đối chiếu các chuỗi winit
/// không có commit bị nuốt. Không có nó, mỗi bước phát ít nhất một sự kiện, nên 4 bước là đủ cho
/// kịch bản 4 sự kiện. (Có nó thì `K(a, a)`, `TI(a)`, `C(a)` phát được khi IME commit "a" hai
/// lần, lần đầu bị nuốt; headless từ chối kịch bản đó theo quy tắc (b): người viết tưởng commit
/// đầu được phát.)
#[test]
fn headless_text_checks_accept_exactly_what_the_window_path_emits() {
    use crate::headless::InputScript;
    use std::collections::HashSet;
    use std::time::Duration;
    use winit::event::ElementState::{Pressed, Released};
    use winit::keyboard::{
        Key as WinitKey, KeyCode, NamedKey as WinitNamed, PhysicalKey as WinitPhysical,
    };

    /// Một sự kiện app nhận, kèm nguồn thật (chữ của phím hay commit).
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Tok {
        /// Nhấn có `text: Some("a")`.
        KeyA,
        /// Nhấn có `text: None`.
        KeyNone,
        Release,
        /// `TextInput("a")` là chữ của phím (trong kịch bản: thêm bằng `with`).
        TextA,
        /// `TextInput("a")` từ commit (trong kịch bản: `with_ime_commit`).
        CommitA,
        /// `TextInput("ấ")` từ commit.
        CommitB,
    }
    const ALL: [Tok; 6] = [
        Tok::KeyA,
        Tok::KeyNone,
        Tok::Release,
        Tok::TextA,
        Tok::CommitA,
        Tok::CommitB,
    ];
    const MAX_SCRIPT: usize = 4;

    let mut emitted: HashSet<Vec<Tok>> = HashSet::new();
    for len in 0..=MAX_SCRIPT as u32 {
        'sequence: for code in 0..5usize.pow(len) {
            let mut dedup = TextDedup::default();
            let mut out = Vec::new();
            let mut rest = code;
            for _ in 0..len {
                let step = rest % 5;
                rest /= 5;
                let (state, logical, text) = match step {
                    0 => (Pressed, WinitKey::Character("a".into()), Some("a")),
                    1 => (Pressed, WinitKey::Named(WinitNamed::Process), None),
                    2 => (Released, WinitKey::Character("a".into()), None),
                    _ => {
                        let commit = if step == 3 { "a" } else { "ấ" };
                        let Some(event) = ime_commit_event(&mut dedup, commit.to_owned()) else {
                            // Commit bị nuốt: không có sự kiện kịch bản nào ứng với nó.
                            continue 'sequence;
                        };
                        assert_eq!(event, PlatformEvent::TextInput(commit.into()));
                        out.push(if step == 3 {
                            Tok::CommitA
                        } else {
                            Tok::CommitB
                        });
                        continue;
                    }
                };
                let (key, text) = real_key(
                    state,
                    &logical,
                    WinitPhysical::Code(KeyCode::KeyA),
                    text,
                    false,
                    Modifiers::default(),
                    &mut dedup,
                );
                out.push(match key {
                    PlatformEvent::Key {
                        state: ButtonState::Released,
                        ..
                    } => Tok::Release,
                    PlatformEvent::Key { text: Some(t), .. } => {
                        assert_eq!(t, "a");
                        Tok::KeyA
                    }
                    PlatformEvent::Key { text: None, .. } => Tok::KeyNone,
                    other => panic!("{other:?}"),
                });
                if let Some(text) = text {
                    assert_eq!(text, PlatformEvent::TextInput("a".into()));
                    out.push(Tok::TextA);
                }
            }
            if out.len() <= MAX_SCRIPT {
                emitted.insert(out);
            }
        }
    }

    // Kịch bản cùng mốc từ một chuỗi ký hiệu. `TextInput` trần không ngay sau lần nhấn báo nó là
    // văn bản độc lập: trên đường cửa sổ chỉ có thể là commit, nên đối chiếu như `CommitA`.
    let script_of = |toks: &[Tok]| {
        let mut script = InputScript::new();
        let key = |state| {
            PlatformEvent::key(
                Key::Character("a".into()),
                state,
                false,
                Modifiers::default(),
            )
        };
        for tok in toks {
            script = match tok {
                Tok::KeyA => script.with(Duration::ZERO, key(ButtonState::Pressed).with_text("a")),
                Tok::KeyNone => script.with(Duration::ZERO, key(ButtonState::Pressed)),
                Tok::Release => script.with(Duration::ZERO, key(ButtonState::Released)),
                Tok::TextA => script.with(Duration::ZERO, PlatformEvent::TextInput("a".into())),
                Tok::CommitA => script.with_ime_commit(Duration::ZERO, "a"),
                Tok::CommitB => script.with_ime_commit(Duration::ZERO, "ấ"),
            }
            .unwrap();
        }
        script
    };
    let as_emitted = |toks: &[Tok]| {
        let mut out = Vec::new();
        let mut i = 0;
        while let Some(&tok) = toks.get(i) {
            if tok == Tok::KeyA && toks.get(i + 1) == Some(&Tok::TextA) {
                out.extend([Tok::KeyA, Tok::TextA]);
                i += 2;
                continue;
            }
            out.push(if tok == Tok::TextA { Tok::CommitA } else { tok });
            i += 1;
        }
        out
    };
    let mut checked = 0;
    let mut accepted = 0;
    let mut candidates: Vec<Vec<Tok>> = vec![Vec::new()];
    for _ in 0..MAX_SCRIPT {
        let longer: Vec<Vec<Tok>> = candidates
            .iter()
            .filter(|c| c.len() == candidates.last().map_or(0, Vec::len))
            .flat_map(|c| {
                ALL.iter().map(move |t| {
                    let mut next = c.clone();
                    next.push(*t);
                    next
                })
            })
            .collect();
        candidates.extend(longer);
    }
    for toks in &candidates {
        let ok = script_of(toks).check_text().is_ok();
        let possible = emitted.contains(&as_emitted(toks));
        assert_eq!(
            ok, possible,
            "kịch bản {toks:?}: headless nhận = {ok}, đường cửa sổ phát được = {possible}"
        );
        checked += 1;
        accepted += usize::from(ok);
    }
    // 1 + 6 + 36 + 216 + 1296 kịch bản; cả hai phía đều không tầm thường (riêng các chuỗi chỉ
    // gồm nhấn không chữ, nhả và commit "ấ" đã là 121 kịch bản hợp lệ).
    assert_eq!(checked, 1555);
    assert!(accepted > 100 && checked - accepted > 100, "{accepted}");
}

/// Như `headless_text_checks_accept_exactly_what_the_window_path_emits` nhưng với phím bổ trợ và
/// loại phím: lần nhấn `text: None` chỉ có thể đưa `TextDedup` về rỗng nếu chữ của nó qua được bộ lọc
/// chữ (đường cửa sổ gọi `accept_key` SAU bộ lọc). Ctrl+C, Logo và mũi tên giữ trạng thái; AltGr
/// (Ctrl+Alt) và phím thường có chữ bị bỏ thì làm trạng thái về rỗng; phím nhả luôn làm về rỗng.
#[test]
fn headless_text_checks_follow_the_window_path_through_shortcuts_and_non_text_keys() {
    use crate::headless::InputScript;
    use crate::runtime::input::NamedKey;
    use std::collections::HashSet;
    use std::time::Duration;
    use winit::event::ElementState::{Pressed, Released};
    use winit::keyboard::{
        Key as WinitKey, KeyCode, NamedKey as WinitNamed, PhysicalKey as WinitPhysical,
    };

    /// Một sự kiện (hay cặp `Key` có chữ + `TextInput`) mà app nhận.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    enum Tok {
        /// Nhấn "a" không phím bổ trợ, có chữ (cặp).
        KeyA,
        /// Nhấn "a" không phím bổ trợ, `text: None`.
        NoneA,
        /// Ctrl+C, `text: None`.
        CtrlC,
        /// Logo+"a", `text: None`.
        LogoA,
        /// AltGr (Ctrl+Alt) + "a", có chữ (cặp).
        AltGrA,
        /// AltGr + "a", `text: None`.
        AltGrNone,
        /// Mũi tên trái, `text: None`.
        Arrow,
        Release,
        /// `TextInput("a")` từ commit.
        CommitA,
    }
    const ALL: [Tok; 9] = [
        Tok::KeyA,
        Tok::NoneA,
        Tok::CtrlC,
        Tok::LogoA,
        Tok::AltGrA,
        Tok::AltGrNone,
        Tok::Arrow,
        Tok::Release,
        Tok::CommitA,
    ];
    const MAX: usize = 4;
    let none = Modifiers::default();
    let ctrl = Modifiers { ctrl: true, ..none };
    let logo = Modifiers { logo: true, ..none };
    let altgr = Modifiers { alt: true, ..ctrl };

    // Đường cửa sổ: chín bước winit, mỗi bước ra đúng một `Tok` (hoặc commit bị nuốt).
    let mut emitted: HashSet<Vec<Tok>> = HashSet::new();
    let steps = 9usize;
    for len in 0..=MAX as u32 {
        'sequence: for code in 0..steps.pow(len) {
            let mut dedup = TextDedup::default();
            let mut out = Vec::new();
            let mut rest = code;
            for _ in 0..len {
                let step = rest % steps;
                rest /= steps;
                let a = || WinitKey::Character("a".into());
                let (state, logical, text, modifiers) = match step {
                    0 => (Pressed, a(), Some("a"), none),
                    1 => (Pressed, a(), None, none),
                    2 => (Pressed, WinitKey::Character("c".into()), Some("c"), ctrl),
                    3 => (Pressed, a(), Some("a"), logo),
                    4 => (Pressed, a(), Some("a"), altgr),
                    5 => (Pressed, a(), None, altgr),
                    6 => (Pressed, WinitKey::Named(WinitNamed::ArrowLeft), None, none),
                    7 => (Released, a(), None, none),
                    _ => {
                        let Some(event) = ime_commit_event(&mut dedup, "a".to_owned()) else {
                            continue 'sequence;
                        };
                        assert_eq!(event, PlatformEvent::TextInput("a".into()));
                        out.push(Tok::CommitA);
                        continue;
                    }
                };
                let (key, input) = real_key(
                    state,
                    &logical,
                    WinitPhysical::Code(KeyCode::KeyA),
                    text,
                    false,
                    modifiers,
                    &mut dedup,
                );
                let PlatformEvent::Key {
                    key: logical,
                    state,
                    modifiers,
                    text,
                    ..
                } = key
                else {
                    panic!("{key:?}");
                };
                assert_eq!(
                    input,
                    text.as_ref().map(|t| PlatformEvent::TextInput(t.clone()))
                );
                out.push(match (state, logical, modifiers, text.is_some()) {
                    (ButtonState::Released, ..) => Tok::Release,
                    (_, Key::Named(NamedKey::ArrowLeft), ..) => Tok::Arrow,
                    (_, _, m, _) if m == logo => Tok::LogoA,
                    (_, _, m, _) if m == ctrl => Tok::CtrlC,
                    (_, _, m, true) if m == altgr => Tok::AltGrA,
                    (_, _, m, false) if m == altgr => Tok::AltGrNone,
                    (_, _, _, true) => Tok::KeyA,
                    (_, _, _, false) => Tok::NoneA,
                });
            }
            emitted.insert(out);
        }
    }

    let script_of = |toks: &[Tok]| {
        let mut script = InputScript::new();
        let press =
            |key: Key, modifiers| PlatformEvent::key(key, ButtonState::Pressed, false, modifiers);
        let character = |c: &str| Key::Character(c.into());
        let at = Duration::ZERO;
        for tok in toks {
            script = match tok {
                Tok::KeyA | Tok::AltGrA => {
                    let modifiers = if *tok == Tok::KeyA { none } else { altgr };
                    script
                        .with(at, press(character("a"), modifiers).with_text("a"))
                        .and_then(|s| s.with(at, PlatformEvent::TextInput("a".into())))
                }
                Tok::NoneA => script.with(at, press(character("a"), none)),
                Tok::CtrlC => script.with(at, press(character("c"), ctrl)),
                Tok::LogoA => script.with(at, press(character("a"), logo)),
                Tok::AltGrNone => script.with(at, press(character("a"), altgr)),
                Tok::Arrow => script.with(at, press(Key::Named(NamedKey::ArrowLeft), none)),
                Tok::Release => script.with(
                    at,
                    PlatformEvent::key(character("a"), ButtonState::Released, false, none),
                ),
                Tok::CommitA => script.with_ime_commit(at, "a"),
            }
            .unwrap();
        }
        script
    };

    let mut candidates: Vec<Vec<Tok>> = vec![Vec::new()];
    let mut frontier = candidates.clone();
    for _ in 0..MAX {
        frontier = frontier
            .iter()
            .flat_map(|c| {
                ALL.iter().map(move |t| {
                    let mut next = c.clone();
                    next.push(*t);
                    next
                })
            })
            .collect();
        candidates.extend(frontier.iter().cloned());
    }
    let mut accepted = 0;
    for toks in &candidates {
        let ok = script_of(toks).check_text().is_ok();
        let possible = emitted.contains(toks);
        assert_eq!(
            ok, possible,
            "kịch bản {toks:?}: headless nhận = {ok}, đường cửa sổ phát được = {possible}"
        );
        accepted += usize::from(ok);
    }
    assert_eq!(candidates.len(), 1 + 9 + 81 + 729 + 6561);
    assert!(
        accepted > 1000 && candidates.len() - accepted > 1000,
        "{accepted}"
    );

    // Ca báo cáo: commit "a", một lần nhấn `text: None`, rồi "a" có chữ.
    let after_commit = |between: Tok| {
        script_of(&[Tok::CommitA, between, Tok::KeyA])
            .check_text()
            .is_ok()
    };
    for kept in [Tok::CtrlC, Tok::LogoA, Tok::Arrow] {
        assert!(
            !after_commit(kept),
            "{kept:?} giữ trạng thái: chữ 'a' bị bỏ"
        );
    }
    for reset in [Tok::AltGrNone, Tok::NoneA, Tok::Release] {
        assert!(after_commit(reset), "{reset:?} đưa trạng thái về rỗng");
    }
}
