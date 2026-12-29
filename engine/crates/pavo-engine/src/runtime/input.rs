//! Raw input in Pavo's own types (`winit` is not exposed). Positions and scroll deltas are in dp.

/// The state of a button or a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonState {
    /// Just pressed.
    Pressed,
    /// Just released.
    Released,
}

/// A mouse button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton {
    /// The primary button (the left one by default).
    Primary,
    /// The secondary button (the right one by default).
    Secondary,
    /// The middle button.
    Middle,
    /// The back button.
    Back,
    /// The forward button.
    Forward,
    /// Another button.
    Other(u16),
}

/// The scroll amount of one event. Positive `y` = the wheel is pushed away from the user (the content scrolls up).
///
/// More units may be added, so a `match` outside the crate needs a `_` arm:
///
/// ```compile_fail,E0004
/// use pavo_engine::input::ScrollDelta;
///
/// fn vertical(delta: ScrollDelta) -> f32 {
///     match delta {
///         ScrollDelta::Lines { y, .. } => y * 40.0,
///         ScrollDelta::Points { y, .. } => y,
///     }
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub enum ScrollDelta {
    /// By lines (mouse wheel).
    Lines {
        /// Horizontal.
        x: f32,
        /// Vertical.
        y: f32,
    },
    /// In dp (touchpad).
    Points {
        /// Horizontal (dp).
        x: f32,
        /// Vertical (dp).
        y: f32,
    },
}

impl ScrollDelta {
    /// Lines of a mouse wheel.
    ///
    /// ```
    /// use pavo_engine::input::ScrollDelta;
    ///
    /// assert_eq!(ScrollDelta::lines(0.0, 1.0), ScrollDelta::Lines { x: 0.0, y: 1.0 });
    /// ```
    #[must_use]
    pub const fn lines(x: f32, y: f32) -> Self {
        Self::Lines { x, y }
    }

    /// Distance of a touchpad, in dp.
    ///
    /// ```
    /// use pavo_engine::input::ScrollDelta;
    ///
    /// assert_eq!(ScrollDelta::points(0.0, 12.5), ScrollDelta::Points { x: 0.0, y: 12.5 });
    /// ```
    #[must_use]
    pub const fn points(x: f32, y: f32) -> Self {
        Self::Points { x, y }
    }
}

/// **Experimental.** Stage of a pinch, see [`PlatformEvent::Pinch`](crate::platform::PlatformEvent::Pinch).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PinchPhase {
    /// Two fingers are down. The scale is 1.
    Started,
    /// The center or the scale changed.
    Moved,
    /// A finger lifted, or the system took the gesture away. Nothing moves.
    Ended,
}

/// The modifier keys that are held.
///
/// More keys may be added, so code outside the crate starts from [`Modifiers::new`] instead of a literal:
///
/// ```compile_fail,E0639
/// use pavo_engine::input::Modifiers;
///
/// let _ = Modifiers { shift: true, ctrl: false, alt: false, logo: false };
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Modifiers {
    /// Shift.
    pub shift: bool,
    /// Ctrl.
    pub ctrl: bool,
    /// Alt.
    pub alt: bool,
    /// The logo key (Windows/Command).
    pub logo: bool,
}

impl Modifiers {
    /// No key held, like `Modifiers::default()`, also in a constant.
    ///
    /// ```
    /// use pavo_engine::input::Modifiers;
    ///
    /// const CTRL_SHIFT: Modifiers = Modifiers::new().with_ctrl(true).with_shift(true);
    /// assert!(CTRL_SHIFT.ctrl && CTRL_SHIFT.shift && !CTRL_SHIFT.alt && !CTRL_SHIFT.logo);
    /// assert_eq!(Modifiers::new(), Modifiers::default());
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self {
            shift: false,
            ctrl: false,
            alt: false,
            logo: false,
        }
    }

    /// The same keys, with Shift held or not.
    #[must_use]
    pub const fn with_shift(mut self, held: bool) -> Self {
        self.shift = held;
        self
    }

    /// The same keys, with Ctrl held or not.
    #[must_use]
    pub const fn with_ctrl(mut self, held: bool) -> Self {
        self.ctrl = held;
        self
    }

    /// The same keys, with Alt held or not.
    #[must_use]
    pub const fn with_alt(mut self, held: bool) -> Self {
        self.alt = held;
        self
    }

    /// The same keys, with the logo key (Windows, Command) held or not.
    #[must_use]
    pub const fn with_logo(mut self, held: bool) -> Self {
        self.logo = held;
        self
    }
}

/// Named keys. Other keys are `Key::Unidentified` for now; more are added when needed.
///
/// `#[non_exhaustive]`: more keys will be added, so outside the crate a `match` needs a `_` arm; adding a key is not
/// a breaking change.
///
/// ```compile_fail,E0004
/// // Lists EVERY key that exists now without a `_` arm: this must NOT compile (the enum is
/// // `#[non_exhaustive]`), otherwise adding a key would break the code of users of the crate.
/// use pavo_engine::input::NamedKey;
///
/// fn name(key: NamedKey) -> &'static str {
///     match key {
///         NamedKey::Enter => "enter",
///         NamedKey::Escape => "escape",
///         NamedKey::Tab => "tab",
///         NamedKey::Backspace => "backspace",
///         NamedKey::Delete => "delete",
///         NamedKey::Space => "space",
///         NamedKey::ArrowUp => "up",
///         NamedKey::ArrowDown => "down",
///         NamedKey::ArrowLeft => "left",
///         NamedKey::ArrowRight => "right",
///         NamedKey::Home => "home",
///         NamedKey::End => "end",
///         NamedKey::PageUp => "page-up",
///         NamedKey::PageDown => "page-down",
///         NamedKey::Insert => "insert",
///         NamedKey::ContextMenu => "context-menu",
///         NamedKey::Pause => "pause",
///         NamedKey::PrintScreen => "print-screen",
///         NamedKey::ScrollLock => "scroll-lock",
///         NamedKey::CapsLock => "caps-lock",
///         NamedKey::NumLock => "num-lock",
///         NamedKey::F1 => "f1",
///         NamedKey::F2 => "f2",
///         NamedKey::F3 => "f3",
///         NamedKey::F4 => "f4",
///         NamedKey::F5 => "f5",
///         NamedKey::F6 => "f6",
///         NamedKey::F7 => "f7",
///         NamedKey::F8 => "f8",
///         NamedKey::F9 => "f9",
///         NamedKey::F10 => "f10",
///         NamedKey::F11 => "f11",
///         NamedKey::F12 => "f12",
///         NamedKey::F13 => "f13",
///         NamedKey::F14 => "f14",
///         NamedKey::F15 => "f15",
///         NamedKey::F16 => "f16",
///         NamedKey::F17 => "f17",
///         NamedKey::F18 => "f18",
///         NamedKey::F19 => "f19",
///         NamedKey::F20 => "f20",
///         NamedKey::F21 => "f21",
///         NamedKey::F22 => "f22",
///         NamedKey::F23 => "f23",
///         NamedKey::F24 => "f24",
///     }
/// }
/// ```
///
/// The right way: always have a `_` arm.
///
/// ```
/// use pavo_engine::input::NamedKey;
///
/// fn is_enter(key: NamedKey) -> bool {
///     match key {
///         NamedKey::Enter => true,
///         _ => false,
///     }
/// }
/// assert!(is_enter(NamedKey::Enter));
/// assert!(!is_enter(NamedKey::Insert));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
#[allow(missing_docs)] // Tên phím tự giải thích.
pub enum NamedKey {
    Enter,
    Escape,
    Tab,
    Backspace,
    Delete,
    Space,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    ContextMenu,
    Pause,
    PrintScreen,
    ScrollLock,
    CapsLock,
    NumLock,
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
}

/// A key by its logical meaning (the keyboard layout is taken into account).
///
/// `#[non_exhaustive]`: more variants will be added (for example dead keys), so outside the crate a `match` needs a
/// `_` arm.
///
/// ```compile_fail,E0004
/// // Lists EVERY variant that exists now without a `_` arm: this must NOT compile.
/// use pavo_engine::input::Key;
///
/// fn is_named(key: &Key) -> bool {
///     match key {
///         Key::Named(_) => true,
///         Key::Character(_) => false,
///         Key::Unidentified => false,
///     }
/// }
/// ```
///
/// The right way: always have a `_` arm.
///
/// ```
/// use pavo_engine::input::{Key, NamedKey};
///
/// fn is_named(key: &Key) -> bool {
///     match key {
///         Key::Named(_) => true,
///         _ => false,
///     }
/// }
/// assert!(is_named(&Key::Named(NamedKey::Enter)));
/// assert!(!is_named(&Key::Character("a".into())));
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Key {
    /// A named key.
    Named(NamedKey),
    /// A key that produces characters.
    Character(String),
    /// A key that is not supported yet.
    Unidentified,
}

/// A physical key: the POSITION of the key on the keyboard. It does not change with Shift, Caps Lock, the layout or the
/// IME.
///
/// The names follow the positions on a US keyboard (the W3C `KeyboardEvent.code` standard): pressing the key at the
/// <kbd>Q</kbd> position of a US keyboard always gives [`PhysicalKey::KeyQ`], even when the layout is AZERTY (logical
/// key `"a"`). Use it to MATCH the press with the release of the same key, and for shortcuts by position (for example
/// WASD). For text and for shortcuts by letter, use the logical key [`Key`] and `TextInput`.
///
/// Why it is needed: the logical key of the release can differ from the one of the press. Pressing
/// <kbd>Shift</kbd>+<kbd>1</kbd> gives `Key::Character("!")`; if Shift is let go first and then <kbd>1</kbd> is
/// released, the release is `Key::Character("1")`; matching by logical key would not find the press and the key would
/// be "stuck". Both events have `physical: PhysicalKey::Digit1`.
///
/// `Copy`, comparable and hashable (usable as a key of `HashMap`/`HashSet`):
///
/// ```
/// use pavo_engine::input::{ButtonState, Key, Modifiers, PhysicalKey};
/// use pavo_engine::platform::PlatformEvent;
///
/// #[derive(Default)]
/// struct HeldKeys {
///     /// The held keys: (position, logical key at the PRESS).
///     held: Vec<(PhysicalKey, Key)>,
/// }
///
/// impl HeldKeys {
///     /// The entry of this key. `Unidentified(0)` does not tell keys apart (see [`PhysicalKey::Unidentified`]),
///     /// so the logical key is compared too; other positions are compared by position only.
///     fn find(&self, physical: PhysicalKey, key: &Key) -> Option<usize> {
///         let unknown = PhysicalKey::Unidentified(0);
///         self.held.iter().position(|(p, k)| *p == physical && (physical != unknown || k == key))
///     }
///
///     /// Returns the logical key of the press when the release was matched.
///     fn on_event(&mut self, event: &PlatformEvent) -> Option<Key> {
///         match event {
///             // Focus lost: the operating system may not send the release, so drop all held keys.
///             PlatformEvent::FocusChanged(false) => {
///                 self.held.clear();
///                 None
///             }
///             PlatformEvent::Key { key, physical, state, .. } => match state {
///                 ButtonState::Pressed => {
///                     // Keep the logical key of the FIRST press: a repeat event (`repeat`) can carry a different
///                     // logical key (Shift was let go) and must not overwrite it.
///                     if self.find(*physical, key).is_none() {
///                         self.held.push((*physical, key.clone()));
///                     }
///                     None
///                 }
///                 ButtonState::Released => {
///                     let index = self.find(*physical, key)?;
///                     Some(self.held.remove(index).1)
///                 }
///             },
///             _ => None,
///         }
///     }
/// }
///
/// let shift = Modifiers::new().with_shift(true);
/// let none = Modifiers::default();
/// let mut keys = HeldKeys::default();
/// let bang = Key::Character("!".into());
/// let one = Key::Character("1".into());
/// let digit1 = PhysicalKey::Digit1;
/// keys.on_event(&PlatformEvent::key_with_physical(bang.clone(), digit1, ButtonState::Pressed, false, shift));
/// // Shift was let go first: the repeated key (`repeat = true`) gives "1", but the "!" of the first press is kept.
/// keys.on_event(&PlatformEvent::key_with_physical(one.clone(), digit1, ButtonState::Pressed, true, none));
/// // The release also gives "1", and still matches the "!" press.
/// let released = keys.on_event(&PlatformEvent::key_with_physical(one, digit1, ButtonState::Released, false, none));
/// assert_eq!(released, Some(bang));
/// assert!(keys.held.is_empty());
///
/// // Two different logical keys with the same `Unidentified(0)` do not share an entry: releasing "x" keeps "y".
/// let unknown = PhysicalKey::Unidentified(0);
/// let x = Key::Character("x".into());
/// let y = Key::Character("y".into());
/// keys.on_event(&PlatformEvent::key_with_physical(x.clone(), unknown, ButtonState::Pressed, false, none));
/// keys.on_event(&PlatformEvent::key_with_physical(y.clone(), unknown, ButtonState::Pressed, false, none));
/// let released = keys.on_event(&PlatformEvent::key_with_physical(x.clone(), unknown, ButtonState::Released, false, none));
/// assert_eq!(released, Some(x));
/// assert_eq!(keys.held.len(), 1);
///
/// // Focus lost: drop everything, including key "y", which was not released.
/// keys.on_event(&PlatformEvent::FocusChanged(false));
/// assert!(keys.held.is_empty());
/// ```
///
/// `#[non_exhaustive]`: more named keys will be added, so outside the crate a `match` needs a `_` arm. A key that is
/// `Unnamed(order)` or `Unidentified(code)` now may get its own name in a later version; matching press and release
/// with `==` within one run is not affected.
///
/// The example below only shows the error when `_` is missing (it would also fail just because other variants are
/// missing). The proof that the enum really is `#[non_exhaustive]` is in `tests/api_hygiene.rs`
/// (`physical_key_is_non_exhaustive_for_other_crates`): that test lists EVERY variant and does not compile without the
/// attribute.
///
/// ```compile_fail,E0004
/// // Without a `_` arm: this must NOT compile (the enum is `#[non_exhaustive]`).
/// use pavo_engine::input::PhysicalKey;
///
/// fn is_digit_one(key: PhysicalKey) -> bool {
///     match key {
///         PhysicalKey::Digit1 => true,
///         PhysicalKey::Unidentified(_) => false,
///     }
/// }
/// ```
///
/// The right way: always have a `_` arm.
///
/// ```
/// use pavo_engine::input::PhysicalKey;
///
/// fn is_wasd(key: PhysicalKey) -> bool {
///     match key {
///         PhysicalKey::KeyW | PhysicalKey::KeyA | PhysicalKey::KeyS | PhysicalKey::KeyD => true,
///         _ => false,
///     }
/// }
/// assert!(is_wasd(PhysicalKey::KeyA));
/// assert!(!is_wasd(PhysicalKey::Unidentified(0)));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[allow(missing_docs)] // Tên phím theo `KeyboardEvent.code` của W3C, tự giải thích; mục lạ có tài liệu riêng.
pub enum PhysicalKey {
    // Chữ và số hàng trên.
    KeyA,
    KeyB,
    KeyC,
    KeyD,
    KeyE,
    KeyF,
    KeyG,
    KeyH,
    KeyI,
    KeyJ,
    KeyK,
    KeyL,
    KeyM,
    KeyN,
    KeyO,
    KeyP,
    KeyQ,
    KeyR,
    KeyS,
    KeyT,
    KeyU,
    KeyV,
    KeyW,
    KeyX,
    KeyY,
    KeyZ,
    Digit0,
    Digit1,
    Digit2,
    Digit3,
    Digit4,
    Digit5,
    Digit6,
    Digit7,
    Digit8,
    Digit9,
    // Dấu câu (tên theo ký tự in trên bàn phím US).
    /// <kbd>`</kbd> on a US keyboard (the 半角/全角 key on a Japanese keyboard).
    Backquote,
    Minus,
    Equal,
    BracketLeft,
    BracketRight,
    /// <kbd>\\</kbd> on a US keyboard (101 keys); <kbd>#</kbd> on a UK keyboard.
    Backslash,
    Semicolon,
    Quote,
    Comma,
    Period,
    Slash,
    /// The extra key next to the left Shift on a 102-key (ISO) keyboard, for example <kbd>\\</kbd> on a UK keyboard.
    IntlBackslash,
    /// The <kbd>ろ</kbd> key on a Japanese keyboard (next to the right Shift).
    IntlRo,
    /// The <kbd>¥</kbd> key on a Japanese keyboard.
    IntlYen,
    // Phím chức năng chung.
    Space,
    Enter,
    Tab,
    Backspace,
    Escape,
    CapsLock,
    ContextMenu,
    // Phím bổ trợ, phân biệt trái/phải.
    ShiftLeft,
    ShiftRight,
    ControlLeft,
    ControlRight,
    AltLeft,
    AltRight,
    /// The left logo key (Windows, Command).
    SuperLeft,
    /// The right logo key (Windows, Command).
    SuperRight,
    // Điều hướng.
    Insert,
    Delete,
    Home,
    End,
    PageUp,
    PageDown,
    ArrowUp,
    ArrowDown,
    ArrowLeft,
    ArrowRight,
    // Khối hệ thống.
    PrintScreen,
    ScrollLock,
    Pause,
    // Bàn số.
    NumLock,
    Numpad0,
    Numpad1,
    Numpad2,
    Numpad3,
    Numpad4,
    Numpad5,
    Numpad6,
    Numpad7,
    Numpad8,
    Numpad9,
    NumpadAdd,
    NumpadSubtract,
    NumpadMultiply,
    NumpadDivide,
    NumpadDecimal,
    NumpadComma,
    NumpadEnter,
    NumpadEqual,
    // Phím F.
    F1,
    F2,
    F3,
    F4,
    F5,
    F6,
    F7,
    F8,
    F9,
    F10,
    F11,
    F12,
    F13,
    F14,
    F15,
    F16,
    F17,
    F18,
    F19,
    F20,
    F21,
    F22,
    F23,
    F24,
    /// A key that the platform recognizes and names but that the engine has not named here yet (for example media keys,
    /// `F25`+, `Lang1`), with an order number given by the engine, different from `0`.
    ///
    /// Two events of the SAME key have the same number, two different keys have different numbers, so press and release
    /// can be matched with `==`. The number is only for comparison and is NOT a contract: it can change between
    /// versions when the engine names more keys (the key then moves to a named variant).
    Unnamed(u32),
    /// A key that the platform does not name, with the raw scan code of the operating system (Windows scancode,
    /// XKB/macOS/Android keycode), with the value the operating system reports. It never equals
    /// [`PhysicalKey::Unnamed`] because they are different variants.
    ///
    /// Two events of the SAME key have the same code, so press and release can be matched with `==`; two different keys
    /// are told apart when both have a useful code (different from `0`) from the same source (the same operating
    /// system). `0` is the code for "no code OR the source's code 0": the operating system reports no code
    /// (`NativeKeyCode::Unidentified`), the raw code is exactly `0` (for example `Xkb(0)`), or a headless script types
    /// a character outside the US layout all give `Unidentified(0)` and CANNOT be told apart. All such keys are equal
    /// to each other, so matching press and release with it is not reliable; then use the logical key as well. The code
    /// only has a meaning on the machine that reports it (it differs between operating systems) and is not a contract.
    Unidentified(u32),
}

impl PhysicalKey {
    /// Phím vật lý ở bố cục US gõ ra ký tự `ch` (có hoặc không Shift), hoặc `Unidentified(0)` nếu
    /// không có. Chữ hoa và thường cùng phím; `'!'` là [`PhysicalKey::Digit1`]; `'\n'`/`'\r'` là
    /// `Enter`, `'\t'` là `Tab`. Dùng để đoán phím vật lý cho sự kiện tổng hợp (headless, test).
    pub(crate) const fn us_layout_for_char(ch: char) -> Self {
        use PhysicalKey as P;
        match ch.to_ascii_lowercase() {
            'a' => P::KeyA,
            'b' => P::KeyB,
            'c' => P::KeyC,
            'd' => P::KeyD,
            'e' => P::KeyE,
            'f' => P::KeyF,
            'g' => P::KeyG,
            'h' => P::KeyH,
            'i' => P::KeyI,
            'j' => P::KeyJ,
            'k' => P::KeyK,
            'l' => P::KeyL,
            'm' => P::KeyM,
            'n' => P::KeyN,
            'o' => P::KeyO,
            'p' => P::KeyP,
            'q' => P::KeyQ,
            'r' => P::KeyR,
            's' => P::KeyS,
            't' => P::KeyT,
            'u' => P::KeyU,
            'v' => P::KeyV,
            'w' => P::KeyW,
            'x' => P::KeyX,
            'y' => P::KeyY,
            'z' => P::KeyZ,
            '0' | ')' => P::Digit0,
            '1' | '!' => P::Digit1,
            '2' | '@' => P::Digit2,
            '3' | '#' => P::Digit3,
            '4' | '$' => P::Digit4,
            '5' | '%' => P::Digit5,
            '6' | '^' => P::Digit6,
            '7' | '&' => P::Digit7,
            '8' | '*' => P::Digit8,
            '9' | '(' => P::Digit9,
            '`' | '~' => P::Backquote,
            '-' | '_' => P::Minus,
            '=' | '+' => P::Equal,
            '[' | '{' => P::BracketLeft,
            ']' | '}' => P::BracketRight,
            '\\' | '|' => P::Backslash,
            ';' | ':' => P::Semicolon,
            '\'' | '"' => P::Quote,
            ',' | '<' => P::Comma,
            '.' | '>' => P::Period,
            '/' | '?' => P::Slash,
            ' ' => P::Space,
            '\n' | '\r' => P::Enter,
            '\t' => P::Tab,
            '\u{8}' => P::Backspace,
            '\u{1b}' => P::Escape,
            '\u{7f}' => P::Delete,
            _ => P::Unidentified(0),
        }
    }

    /// Phím vật lý thường sinh ra phím có tên `key` (vd. `NamedKey::Enter` là [`PhysicalKey::Enter`]).
    pub(crate) const fn for_named(key: NamedKey) -> Self {
        use PhysicalKey as P;
        // Cố ý không có nhánh `_`: thêm `NamedKey` mới buộc chọn phím vật lý cho nó.
        match key {
            NamedKey::Enter => P::Enter,
            NamedKey::Escape => P::Escape,
            NamedKey::Tab => P::Tab,
            NamedKey::Backspace => P::Backspace,
            NamedKey::Delete => P::Delete,
            NamedKey::Space => P::Space,
            NamedKey::ArrowUp => P::ArrowUp,
            NamedKey::ArrowDown => P::ArrowDown,
            NamedKey::ArrowLeft => P::ArrowLeft,
            NamedKey::ArrowRight => P::ArrowRight,
            NamedKey::Home => P::Home,
            NamedKey::End => P::End,
            NamedKey::PageUp => P::PageUp,
            NamedKey::PageDown => P::PageDown,
            NamedKey::Insert => P::Insert,
            NamedKey::ContextMenu => P::ContextMenu,
            NamedKey::Pause => P::Pause,
            NamedKey::PrintScreen => P::PrintScreen,
            NamedKey::ScrollLock => P::ScrollLock,
            NamedKey::CapsLock => P::CapsLock,
            NamedKey::NumLock => P::NumLock,
            NamedKey::F1 => P::F1,
            NamedKey::F2 => P::F2,
            NamedKey::F3 => P::F3,
            NamedKey::F4 => P::F4,
            NamedKey::F5 => P::F5,
            NamedKey::F6 => P::F6,
            NamedKey::F7 => P::F7,
            NamedKey::F8 => P::F8,
            NamedKey::F9 => P::F9,
            NamedKey::F10 => P::F10,
            NamedKey::F11 => P::F11,
            NamedKey::F12 => P::F12,
            NamedKey::F13 => P::F13,
            NamedKey::F14 => P::F14,
            NamedKey::F15 => P::F15,
            NamedKey::F16 => P::F16,
            NamedKey::F17 => P::F17,
            NamedKey::F18 => P::F18,
            NamedKey::F19 => P::F19,
            NamedKey::F20 => P::F20,
            NamedKey::F21 => P::F21,
            NamedKey::F22 => P::F22,
            NamedKey::F23 => P::F23,
            NamedKey::F24 => P::F24,
        }
    }

    /// Đoán phím vật lý của phím logic `key` theo bố cục US: phím có tên theo [`for_named`](Self::for_named),
    /// ký tự ASCII một byte theo [`us_layout_for_char`](Self::us_layout_for_char), còn lại
    /// `Unidentified(0)`. Không cấp phát.
    pub(crate) const fn guess_from_logical(key: &Key) -> Self {
        match key {
            Key::Named(named) => Self::for_named(*named),
            Key::Character(text) => match text.as_bytes() {
                [byte] if byte.is_ascii() => Self::us_layout_for_char(*byte as char),
                _ => Self::Unidentified(0),
            },
            Key::Unidentified => Self::Unidentified(0),
        }
    }
}

/// The shape of the mouse pointer.
///
/// `#[non_exhaustive]`: more shapes will be added (for example grab, not allowed), so outside the crate a `match`
/// needs a `_` arm.
///
/// ```compile_fail,E0004
/// // Lists EVERY shape that exists now without a `_` arm: this must NOT compile.
/// use pavo_engine::input::CursorIcon;
///
/// fn name(icon: CursorIcon) -> &'static str {
///     match icon {
///         CursorIcon::Default => "default",
///         CursorIcon::Pointer => "pointer",
///         CursorIcon::Text => "text",
///         CursorIcon::ColResize => "col-resize",
///         CursorIcon::RowResize => "row-resize",
///     }
/// }
/// ```
///
/// The right way: always have a `_` arm.
///
/// ```
/// use pavo_engine::input::CursorIcon;
///
/// fn is_text(icon: CursorIcon) -> bool {
///     match icon {
///         CursorIcon::Text => true,
///         _ => false,
///     }
/// }
/// assert!(is_text(CursorIcon::Text));
/// assert!(!is_text(CursorIcon::default()));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum CursorIcon {
    /// Arrow.
    #[default]
    Default,
    /// Hand (links, buttons).
    Pointer,
    /// I-beam (text).
    Text,
    /// Experimental: resizes the width of a column, that is, a vertical divider is dragged left or right. On Windows it
    /// is the horizontal double-headed arrow.
    ColResize,
    /// Experimental: resizes the height of a row, that is, a horizontal divider is dragged up or down. On Windows it is
    /// the vertical double-headed arrow.
    RowResize,
}

/// Văn bản nhập từ một lần nhấn phím, hoặc `None` nếu đó là phím điều khiển/tổ hợp phím tắt (bộ
/// lọc [`key_text_allowed`]).
pub(crate) fn key_text(text: Option<&str>, modifiers: Modifiers) -> Option<String> {
    let text = text?;
    key_text_allowed(text, modifiers).then(|| text.to_owned())
}

/// Bộ lọc chữ của một lần nhấn, dùng CHUNG cho đường cửa sổ ([`key_text`]) và kịch bản headless
/// (`InputScript::push` từ chối `Key::text` không qua bộ lọc này): `false` với chuỗi rỗng, có ký tự
/// điều khiển, hay phím tắt. Ctrl một mình, Alt một mình (trừ macOS, xem [`ALT_TYPES_TEXT`]) và logo là
/// phím tắt, có hay không kèm Shift; Ctrl+Alt giữ lại vì AltGr được báo như vậy.
pub(crate) fn key_text_allowed(text: &str, modifiers: Modifiers) -> bool {
    key_text_allowed_when(text, modifiers, ALT_TYPES_TEXT)
}

/// Alt một mình có gõ ra chữ không: chỉ trên macOS, nơi Option+phím là cách gõ ký tự (vd. Option+S ra "ß").
/// Ở nơi khác Alt+chữ là phím tắt hay mnemonic, ô nhập chuẩn không chèn chữ.
const ALT_TYPES_TEXT: bool = cfg!(target_os = "macos");

/// [`key_text_allowed`] với `alt_types_text` cho trước, để test cả hai nhánh trên mọi máy.
fn key_text_allowed_when(text: &str, modifiers: Modifiers, alt_types_text: bool) -> bool {
    let is_shortcut = match (modifiers.ctrl, modifiers.alt) {
        _ if modifiers.logo => true,
        (true, false) => true,
        (false, true) => !alt_types_text,
        // Không giữ phím nào, hoặc Ctrl+Alt (AltGr).
        _ => false,
    };
    !is_shortcut && !text.is_empty() && !text.chars().any(char::is_control)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TextSource {
    Key,
    Ime,
}

/// Chặn `TextInput` trùng khi cùng một lần gõ tới cả từ `KeyEvent.text` lẫn `Ime::Commit`.
/// Chỉ chặn khi hai nguồn *khác nhau* báo cùng chuỗi liên tiếp, nên gõ "aa" bằng phím vẫn ra hai.
/// Thứ tự thật giữa hai nguồn trên Windows CHƯA kiểm; bộ lọc xử lý cả hai thứ tự. Kết quả của
/// `accept_key` chính là `PlatformEvent::Key::text` (nguồn của `TextInput` mà app đọc), nên chữ của
/// phím bị bỏ vì trùng commit làm lần nhấn có `text: None`. Headless chạy lại đúng bộ lọc này để
/// KIỂM kịch bản (`InputScript::check_text`), không để sửa nó.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct TextDedup {
    last: Option<(TextSource, String)>,
}

impl TextDedup {
    pub(crate) fn accept_key(&mut self, text: String) -> Option<String> {
        self.accept(TextSource::Key, text)
    }

    pub(crate) fn accept_ime(&mut self, text: String) -> Option<String> {
        self.accept(TextSource::Ime, text)
    }

    /// Một lần nhấn phím kết thúc: lần sau là lần gõ mới.
    pub(crate) fn key_released(&mut self) {
        self.last = None;
    }

    /// `true` nếu chữ của một lần nhấn có thể bị bỏ ngay lúc này (`accept_key` trả `None` với chuỗi
    /// nào đó): chữ cuối cùng đến từ commit IME. Headless dùng để biết lần nhấn `text: None` có thể
    /// là phím có chữ đã bị khử trùng hay chỉ là phím không chữ.
    pub(crate) fn may_drop_key_text(&self) -> bool {
        matches!(self.last, Some((TextSource::Ime, _)))
    }

    fn accept(&mut self, source: TextSource, text: String) -> Option<String> {
        if let Some((last_source, last_text)) = &self.last
            && *last_source != source
            && *last_text == text
        {
            self.last = None;
            return None;
        }
        self.last = Some((source, text.clone()));
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn us_layout_char_maps_both_shift_levels_to_one_key() {
        for (chars, expected) in [
            ("aA", PhysicalKey::KeyA),
            ("zZ", PhysicalKey::KeyZ),
            ("1!", PhysicalKey::Digit1),
            ("2@", PhysicalKey::Digit2),
            ("0)", PhysicalKey::Digit0),
            ("`~", PhysicalKey::Backquote),
            ("-_", PhysicalKey::Minus),
            ("=+", PhysicalKey::Equal),
            ("[{", PhysicalKey::BracketLeft),
            ("]}", PhysicalKey::BracketRight),
            ("\\|", PhysicalKey::Backslash),
            (";:", PhysicalKey::Semicolon),
            ("'\"", PhysicalKey::Quote),
            (",<", PhysicalKey::Comma),
            (".>", PhysicalKey::Period),
            ("/?", PhysicalKey::Slash),
            (" ", PhysicalKey::Space),
            ("\n\r", PhysicalKey::Enter),
            ("\t", PhysicalKey::Tab),
            ("\u{8}", PhysicalKey::Backspace),
            ("\u{1b}", PhysicalKey::Escape),
            ("\u{7f}", PhysicalKey::Delete),
        ] {
            for ch in chars.chars() {
                assert_eq!(PhysicalKey::us_layout_for_char(ch), expected, "{ch:?}");
            }
        }
        for ch in ['ấ', 'Đ', '€', '😀', '\u{7}'] {
            assert_eq!(
                PhysicalKey::us_layout_for_char(ch),
                PhysicalKey::Unidentified(0),
                "{ch:?}"
            );
        }
    }

    #[test]
    fn guess_from_logical_uses_named_keys_and_single_ascii_chars() {
        let guess = |key: Key| PhysicalKey::guess_from_logical(&key);
        assert_eq!(guess(Key::Named(NamedKey::Enter)), PhysicalKey::Enter);
        assert_eq!(
            guess(Key::Named(NamedKey::ArrowLeft)),
            PhysicalKey::ArrowLeft
        );
        assert_eq!(guess(Key::Named(NamedKey::F24)), PhysicalKey::F24);
        assert_eq!(guess(Key::Named(NamedKey::NumLock)), PhysicalKey::NumLock);
        assert_eq!(guess(Key::Character("!".into())), PhysicalKey::Digit1);
        assert_eq!(guess(Key::Character("Q".into())), PhysicalKey::KeyQ);
        // Nhiều ký tự hoặc ngoài ASCII: không đoán.
        assert_eq!(
            guess(Key::Character("ab".into())),
            PhysicalKey::Unidentified(0)
        );
        assert_eq!(
            guess(Key::Character("ấ".into())),
            PhysicalKey::Unidentified(0)
        );
        assert_eq!(
            guess(Key::Character(String::new())),
            PhysicalKey::Unidentified(0)
        );
        assert_eq!(guess(Key::Unidentified), PhysicalKey::Unidentified(0));
    }

    #[test]
    fn named_keys_have_distinct_physical_keys() {
        use std::collections::HashSet;
        let named = [
            NamedKey::Enter,
            NamedKey::Escape,
            NamedKey::Tab,
            NamedKey::Backspace,
            NamedKey::Delete,
            NamedKey::Space,
            NamedKey::ArrowUp,
            NamedKey::ArrowDown,
            NamedKey::ArrowLeft,
            NamedKey::ArrowRight,
            NamedKey::Home,
            NamedKey::End,
            NamedKey::PageUp,
            NamedKey::PageDown,
            NamedKey::Insert,
            NamedKey::ContextMenu,
            NamedKey::Pause,
            NamedKey::PrintScreen,
            NamedKey::ScrollLock,
            NamedKey::CapsLock,
            NamedKey::NumLock,
            NamedKey::F1,
            NamedKey::F2,
            NamedKey::F3,
            NamedKey::F4,
            NamedKey::F5,
            NamedKey::F6,
            NamedKey::F7,
            NamedKey::F8,
            NamedKey::F9,
            NamedKey::F10,
            NamedKey::F11,
            NamedKey::F12,
            NamedKey::F13,
            NamedKey::F14,
            NamedKey::F15,
            NamedKey::F16,
            NamedKey::F17,
            NamedKey::F18,
            NamedKey::F19,
            NamedKey::F20,
            NamedKey::F21,
            NamedKey::F22,
            NamedKey::F23,
            NamedKey::F24,
        ];
        let physical: HashSet<PhysicalKey> = named
            .iter()
            .map(|&key| PhysicalKey::for_named(key))
            .collect();
        assert_eq!(physical.len(), named.len());
        assert!(
            !physical
                .iter()
                .any(|key| matches!(key, PhysicalKey::Unidentified(_)))
        );
    }

    #[test]
    fn key_text_filters_controls_and_shortcuts() {
        let none = Modifiers::default();
        assert_eq!(key_text(Some("ữ"), none), Some("ữ".into()));
        assert_eq!(key_text(Some("\r"), none), None); // Enter
        assert_eq!(key_text(Some("\u{8}"), none), None); // Backspace
        assert_eq!(key_text(None, none), None);
        let ctrl = Modifiers { ctrl: true, ..none };
        assert_eq!(key_text(Some("c"), ctrl), None);
        let altgr = Modifiers {
            ctrl: true,
            alt: true,
            ..none
        };
        assert_eq!(key_text(Some("€"), altgr), Some("€".into()));
        let logo = Modifiers { logo: true, ..none };
        assert_eq!(key_text(Some("a"), logo), None);
        // Logo thắng cả Ctrl+Alt: vẫn là phím tắt.
        let altgr_logo = Modifiers {
            logo: true,
            ..altgr
        };
        assert_eq!(key_text(Some("€"), altgr_logo), None);
        // Shift một mình không phải phím tắt.
        let shift = Modifiers {
            shift: true,
            ..none
        };
        assert_eq!(key_text(Some("A"), shift), Some("A".into()));
        // Alt một mình (có hay không Shift): chỉ macOS gõ ra chữ.
        let alt = Modifiers { alt: true, ..none };
        let shift_alt = Modifiers { alt: true, ..shift };
        let expected = cfg!(target_os = "macos").then(|| "f".to_owned());
        assert_eq!(key_text(Some("f"), alt), expected);
        assert_eq!(key_text(Some("f"), shift_alt), expected);
    }

    #[test]
    fn only_alt_alone_depends_on_whether_alt_types_text() {
        // Mọi tổ hợp phím bổ trợ, cả hai loại nền tảng.
        for bits in 0..16u8 {
            let modifiers = Modifiers {
                shift: bits & 1 != 0,
                ctrl: bits & 2 != 0,
                alt: bits & 4 != 0,
                logo: bits & 8 != 0,
            };
            for alt_types_text in [false, true] {
                let expected = match (modifiers.logo, modifiers.ctrl, modifiers.alt) {
                    (true, ..) => false,
                    (false, ctrl, false) => !ctrl,
                    (false, true, true) => true,
                    (false, false, true) => alt_types_text,
                };
                assert_eq!(
                    key_text_allowed_when("f", modifiers, alt_types_text),
                    expected,
                    "{modifiers:?}, alt_types_text = {alt_types_text}"
                );
                assert!(!key_text_allowed_when("\r", modifiers, alt_types_text));
            }
        }
    }

    #[test]
    fn dedup_drops_same_text_from_second_source_in_either_order() {
        let mut dedup = TextDedup::default();
        assert_eq!(dedup.accept_key("ê".into()), Some("ê".into()));
        assert_eq!(dedup.accept_ime("ê".into()), None);

        let mut dedup = TextDedup::default();
        assert_eq!(dedup.accept_ime("ê".into()), Some("ê".into()));
        assert_eq!(dedup.accept_key("ê".into()), None);
    }

    #[test]
    fn dedup_keeps_repeated_text_from_same_source_and_resets_on_release() {
        let mut dedup = TextDedup::default();
        assert_eq!(dedup.accept_key("a".into()), Some("a".into()));
        assert_eq!(dedup.accept_key("a".into()), Some("a".into())); // gõ "aa"
        dedup.key_released();
        assert_eq!(dedup.accept_ime("a".into()), Some("a".into())); // lần gõ mới
    }
}
