//! Trợ năng ở headless (ADR 0021 QĐ-12): khi nào ứng dụng được hỏi, cây nào được giữ, hành động nào vào được kịch bản.

use super::*;
use crate::accessibility::{AccessNode, AccessNodeId, AccessRole};

const ROOT: AccessNodeId = AccessNodeId(1);
const MS: Duration = Duration::from_millis(1);

fn named(name: &str) -> AccessTree {
    let mut tree = AccessTree::new(ROOT, ROOT);
    tree.push(ROOT, AccessNode::new(AccessRole::Window).with_name(name));
    tree
}

/// Cây sai: gốc không có trong cây.
fn broken() -> AccessTree {
    AccessTree::new(ROOT, ROOT)
}

fn config(accessibility: bool) -> HeadlessConfig {
    HeadlessConfig::new(Size::new(64.0, 48.0))
        .with_time(TimeMode::Virtual)
        .with_duration(Some(10 * MS))
        .with_accessibility(accessibility)
}

/// Chạy `on_event` như một ứng dụng; trả kết quả, tên của các cây được áp và tên các sự kiện.
fn play(
    config: HeadlessConfig,
    script: InputScript,
    on_event: impl FnMut(&PlatformEvent, &mut Context),
) -> (Result<(), Error>, Vec<String>, Vec<String>) {
    struct Play<'a, F>(F, &'a mut Vec<String>);
    impl<F: FnMut(&PlatformEvent, &mut Context)> App for Play<'_, F> {
        fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
            let shown = format!("{event:?}");
            self.1
                .push(shown.split([' ', '(']).next().unwrap_or("").into());
            (self.0)(&event, ctx);
        }
    }
    let (mut trees, mut events) = (Vec::new(), Vec::new());
    let on_tree = |tree: &AccessTree| {
        trees.push(tree.node(ROOT).and_then(AccessNode::name).unwrap().into());
    };
    let result = drive_to(
        config,
        script,
        Play(on_event, &mut events),
        (|_: &Image| {}, on_tree),
        &VirtualPacer(ManualClock::new()),
        || Ok(TextSystem::deterministic()),
        MemoryClipboard::default(),
    );
    (result, trees, events)
}

#[test]
fn the_application_is_asked_once_after_the_first_size() {
    let mut active = Vec::new();
    let (result, _, events) = play(config(true), InputScript::new(), |_, ctx| {
        active.push(ctx.accessibility_active());
    });
    assert_eq!(result, Ok(()));
    assert_eq!(events, ["Resized", "AccessibilityRequested"]);
    assert_eq!(active, [true, true]);
}

#[test]
fn without_a_reader_nothing_is_asked_and_trees_are_ignored() {
    let (result, trees, events) = play(config(false), InputScript::new(), |_, ctx| {
        assert!(!ctx.accessibility_active());
        assert_eq!(ctx.set_accessibility_tree(named("a")), Ok(()));
        assert_eq!(ctx.set_accessibility_tree(broken()), Ok(()));
    });
    assert_eq!(result, Ok(()));
    assert_eq!(events, ["Resized"]);
    assert!(trees.is_empty());
}

#[test]
fn the_last_valid_tree_of_an_event_wins() {
    let (result, trees, _) = play(config(true), InputScript::new(), |event, ctx| {
        if *event == PlatformEvent::AccessibilityRequested {
            ctx.set_accessibility_tree(named("a")).unwrap();
            ctx.set_accessibility_tree(named("b")).unwrap();
            let refused = ctx.set_accessibility_tree(broken());
            assert!(matches!(refused, Err(Error::InvalidAccessibilityTree(_))));
        }
    });
    assert_eq!(result, Ok(()));
    assert_eq!(trees, ["b"]);
}

#[test]
fn a_scripted_action_reaches_the_application() {
    let press = PlatformEvent::accessibility_action(ROOT, AccessAction::Press);
    let script = InputScript::new().with(5 * MS, press.clone()).unwrap();
    let mut pressed = 0;
    let (result, trees, _) = play(config(true), script, |event, ctx| {
        pressed += u32::from(*event == press);
        ctx.set_accessibility_tree(named(&pressed.to_string()))
            .unwrap();
    });
    assert_eq!(result, Ok(()));
    assert_eq!(trees, ["0", "0", "1"]);
}

#[test]
fn an_action_without_a_reader_ends_the_run_before_any_event() {
    let press = PlatformEvent::accessibility_action(ROOT, AccessAction::Press);
    let script = InputScript::new().with(5 * MS, press).unwrap();
    let (result, _, events) = play(config(false), script, |_, _| {});
    assert!(matches!(result, Err(Error::InvalidEvent(_))), "{result:?}");
    assert!(events.is_empty());
}

#[test]
fn scripts_refuse_the_request_and_numbers_that_are_not_finite() {
    let push = |event| InputScript::new().push(MS, event);
    let refused = push(PlatformEvent::AccessibilityRequested);
    assert!(matches!(refused, Err(Error::InvalidEvent(_))));
    let number =
        |value| PlatformEvent::accessibility_action(ROOT, AccessAction::SetNumericValue(value));
    for value in [f64::NAN, f64::NEG_INFINITY] {
        assert!(matches!(push(number(value)), Err(Error::InvalidEvent(_))));
    }
    assert_eq!(push(number(1e300)), Ok(()));
}

#[test]
fn an_action_does_not_allow_reading_the_clipboard() {
    let press = PlatformEvent::accessibility_action(ROOT, AccessAction::Press);
    let script = InputScript::new().with(5 * MS, press.clone()).unwrap();
    let mut reply = None;
    let (result, ..) = play(config(true), script, |event, ctx| {
        if *event == press {
            ctx.request_clipboard_text();
        }
        if let PlatformEvent::ClipboardText(text) = event {
            reply = Some(text.clone());
        }
    });
    assert_eq!(result, Ok(()));
    assert_eq!(
        reply,
        Some(Err(crate::clipboard::ClipboardError::NotAllowed))
    );
}
