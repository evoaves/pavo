//! Đọc cây đã đổi bằng chính bộ đọc của AccessKit (`accesskit_consumer`), như trình đọc màn hình thấy.

use accesskit_consumer::{NodeRef, Tree, TreeChangeHandler, common_filter};

use super::*;
use crate::accessibility::tests::Random;
use crate::accessibility::{AccessTextRun, AccessTree};
use crate::geometry::{Point, Rect, Size};

const ROOT: AccessNodeId = AccessNodeId(1);
const CHILD: AccessNodeId = AccessNodeId(2);

struct Ignore;
impl TreeChangeHandler for Ignore {
    fn node_added(&mut self, _: &NodeRef<'_>) {}
    fn node_updated(&mut self, _: &NodeRef<'_>, _: &NodeRef<'_>) {}
    fn focus_moved(&mut self, _: Option<&NodeRef<'_>>, _: Option<&NodeRef<'_>>) {}
    fn node_removed(&mut self, _: &NodeRef<'_>) {}
}

/// Mọi node của `tree`.
fn whole(tree: &AccessTree, scale: f64) -> TreeUpdate {
    let empty = AccessTree::new(tree.root(), tree.focus());
    update(&Batch {
        tree,
        changed: tree.changed_since(&empty),
        title: "Tiêu đề",
        scale,
        new_root: true,
    })
}

/// Gốc với một con.
fn with_child(child: AccessNode) -> AccessTree {
    let mut tree = AccessTree::new(ROOT, ROOT);
    tree.push(
        ROOT,
        AccessNode::new(AccessRole::Window).with_children(vec![CHILD]),
    );
    tree.push(CHILD, child);
    tree.check().unwrap();
    tree
}

/// Đưa `child` qua AccessKit rồi đọc lại.
fn read<T>(child: AccessNode, read: impl FnOnce(NodeRef<'_>) -> T) -> T {
    let tree = Tree::new(whole(&with_child(child), 1.0), true);
    let root = tree.state().root();
    read(root.children().next().expect("gốc có một con"))
}

fn name(node: NodeRef<'_>) -> Option<String> {
    if node.label_comes_from_value() {
        node.value()
    } else {
        node.label()
    }
}

const ROLES: [(AccessRole, Role); 31] = [
    (AccessRole::Window, Role::Window),
    (AccessRole::Label, Role::Label),
    (AccessRole::Heading, Role::Heading),
    (AccessRole::Link, Role::Link),
    (AccessRole::Button, Role::Button),
    (AccessRole::CheckBox, Role::CheckBox),
    (AccessRole::Switch, Role::Switch),
    (AccessRole::RadioGroup, Role::RadioGroup),
    (AccessRole::RadioButton, Role::RadioButton),
    (AccessRole::TabList, Role::TabList),
    (AccessRole::Tab, Role::Tab),
    (AccessRole::List, Role::ListBox),
    (AccessRole::ListItem, Role::ListBoxOption),
    (AccessRole::Menu, Role::Menu),
    (AccessRole::MenuItem, Role::MenuItem),
    (AccessRole::ComboBox, Role::ComboBox),
    (AccessRole::Table, Role::Table),
    (AccessRole::Row, Role::Row),
    (AccessRole::Cell, Role::Cell),
    (AccessRole::ColumnHeader, Role::ColumnHeader),
    (AccessRole::Dialog, Role::Dialog),
    (AccessRole::TextInput, Role::TextInput),
    (AccessRole::MultilineTextInput, Role::MultilineTextInput),
    (AccessRole::ScrollView, Role::ScrollView),
    (AccessRole::Splitter, Role::Slider),
    (AccessRole::Slider, Role::Slider),
    (AccessRole::ProgressIndicator, Role::ProgressIndicator),
    (AccessRole::Image, Role::Image),
    (AccessRole::Canvas, Role::Canvas),
    (AccessRole::Group, Role::Group),
    (AccessRole::TextRun, Role::TextRun),
];

#[test]
fn every_role_arrives_with_its_name() {
    for (from, to) in ROLES {
        assert_eq!(role(from), to, "{from:?}");
        if from == AccessRole::TextRun {
            continue; // Đoạn chữ không có tên và chỉ sống trong ô nhập.
        }
        let got = read(AccessNode::new(from).with_name("Lưu"), |node| {
            (node.role(), name(node))
        });
        assert_eq!(got, (to, Some("Lưu".into())), "{from:?}");
    }
}

#[test]
fn the_root_has_the_window_title_unless_it_is_named() {
    let named = |root: AccessNode| {
        let mut tree = AccessTree::new(ROOT, ROOT);
        tree.push(ROOT, root);
        name(Tree::new(whole(&tree, 1.0), true).state().root())
    };
    let window = AccessNode::new(AccessRole::Window);
    assert_eq!(named(window.clone()), Some("Tiêu đề".into()));
    assert_eq!(named(window.with_name("Riêng")), Some("Riêng".into()));
}

#[test]
fn bounds_become_physical_pixels() {
    let bounds = Rect::new(Point::new(10.0, 20.0), Size::new(30.0, 40.0));
    let child = AccessNode::new(AccessRole::Button).with_bounds(bounds);
    let tree = Tree::new(whole(&with_child(child), 1.5), true);
    let root = tree.state().root();
    let seen = root.children().next().and_then(|node| node.bounding_box());
    let expected = accesskit::Rect {
        x0: 15.0,
        y0: 30.0,
        x1: 60.0,
        y1: 90.0,
    };
    assert_eq!(seen, Some(expected));
}

#[test]
fn a_button_can_be_pressed_and_focused_only_when_it_says_so() {
    let can = |node: AccessNode| {
        read(node, |node| {
            (
                node.is_invocable(&common_filter),
                node.is_focusable(&common_filter),
            )
        })
    };
    let button = AccessNode::new(AccessRole::Button).with_name("a");
    assert_eq!(can(button.clone()), (false, false));
    let ready = button
        .with_action(AccessActionKind::Press)
        .with_action(AccessActionKind::Focus);
    assert_eq!(can(ready), (true, true));
}

#[test]
fn a_menu_item_can_be_pressed() {
    let item = AccessNode::new(AccessRole::MenuItem)
        .with_name("Mở")
        .with_action(AccessActionKind::Press);
    assert!(read(item, |node| node.is_invocable(&common_filter)));
}

#[test]
fn a_link_inside_a_text_can_be_pressed_and_a_heading_has_a_level() {
    let link = AccessNode::new(AccessRole::Link)
        .with_name("a")
        .with_action(AccessActionKind::Press)
        .with_action(AccessActionKind::Focus);
    let mut tree = AccessTree::new(ROOT, ROOT);
    let text = AccessNode::new(AccessRole::Label).with_name("xem a");
    tree.push(ROOT, text.with_children(vec![CHILD]));
    tree.push(CHILD, link);
    let tree = Tree::new(whole(&tree, 1.0), true);
    let root = tree.state().root();
    let link = root.filtered_children(&common_filter).next().unwrap();
    assert!(link.is_invocable(&common_filter) && link.is_focusable(&common_filter));

    let heading = AccessNode::new(AccessRole::Heading).with_level(2);
    assert_eq!(read(heading, |n| n.data().level()), Some(2));
}

#[test]
fn states_arrive() {
    let node = AccessNode::new;
    let toggled = |role, state| read(node(role).with_toggled(state), |n| n.toggled());
    assert_eq!(
        toggled(AccessRole::CheckBox, AccessToggle::Mixed),
        Some(Toggled::Mixed)
    );
    assert_eq!(
        toggled(AccessRole::Switch, AccessToggle::On),
        Some(Toggled::True)
    );
    assert_eq!(
        toggled(AccessRole::Switch, AccessToggle::Off),
        Some(Toggled::False)
    );
    let radio = node(AccessRole::RadioButton).with_selected(true);
    assert_eq!(
        read(radio, |n| (n.toggled(), n.is_selected())),
        (Some(Toggled::True), None)
    );
    let tab = node(AccessRole::Tab).with_selected(false);
    assert_eq!(read(tab, |n| n.is_selected()), Some(false));
    let combo = node(AccessRole::ComboBox)
        .with_expanded(true)
        .with_value("Đỏ");
    assert_eq!(
        read(combo, |n| (n.data().is_expanded(), n.value())),
        (Some(true), Some("Đỏ".into()))
    );
    let off = node(AccessRole::Button)
        .with_disabled(true)
        .with_description("vì sao");
    assert_eq!(
        read(off, |n| (n.is_disabled(), n.description())),
        (true, Some("vì sao".into()))
    );
    assert!(read(node(AccessRole::Dialog).with_modal(true), |n| {
        n.is_dialog() && n.is_modal()
    }));
}

#[test]
fn a_list_tells_how_many_items_it_has() {
    let mut tree = AccessTree::new(ROOT, ROOT);
    let list = AccessNode::new(AccessRole::List)
        .with_set_size(200)
        .with_children(vec![CHILD]);
    tree.push(ROOT, list);
    let item = AccessNode::new(AccessRole::ListItem)
        .with_selected(true)
        .with_position_in_set(2);
    tree.push(CHILD, item);
    let tree = Tree::new(whole(&tree, 1.0), true);
    let item = tree.state().root().children().next().unwrap();
    assert_eq!(item.position_in_set(), Some(2));
    assert_eq!(item.size_of_set_from_container(&common_filter), Some(200));
    assert!(item.selection_container(&common_filter).is_some());
}

#[test]
fn a_splitter_can_be_moved_unless_it_is_read_only() {
    for role in [AccessRole::Splitter, AccessRole::Slider] {
        let bar = AccessNode::new(role)
            .with_numeric_value(30.0, 10.0, 90.0)
            .with_numeric_step(8.0)
            .with_action(AccessActionKind::SetNumericValue);
        let seen = read(bar.clone(), |n| {
            let range = (n.min_numeric_value(), n.max_numeric_value());
            (
                n.numeric_value(),
                range,
                n.numeric_value_step(),
                n.is_read_only(),
            )
        });
        let range = (Some(10.0), Some(90.0));
        assert_eq!(seen, (Some(30.0), range, Some(8.0), false), "{role:?}");
        assert!(read(bar.with_read_only(true), |n| n.is_read_only()));
    }
}

/// Ô nhập "Tiế Việt\nab" chia ba đoạn; dòng đầu gồm hai đoạn, từ thứ hai bắt đầu ở đoạn thứ hai.
fn field(selection: AccessTextSelection) -> AccessTree {
    let run = |text: &str, x: f32, y: f32| {
        let mut run = AccessTextRun::new();
        for (i, c) in text.chars().enumerate() {
            run.push(c.len_utf8() as u8, i as f32 * 8.0, 8.0);
        }
        let width = text.chars().count() as f32 * 8.0;
        let bounds = Rect::new(Point::new(x, y), Size::new(width, 20.0));
        let node = AccessNode::new(AccessRole::TextRun)
            .with_value(text)
            .with_bounds(bounds);
        (node, run.with_word_starts(vec![0]))
    };
    let ids = [3, 4, 5].map(AccessNodeId);
    let input = AccessNode::new(AccessRole::MultilineTextInput)
        .with_name("Ghi chú")
        .with_children(ids.to_vec())
        .with_text_selection(selection);
    let mut tree = with_child(AccessNode::new(AccessRole::Label));
    let mut whole = AccessTree::new(ROOT, CHILD);
    whole.push(ROOT, tree.node(ROOT).unwrap().clone());
    whole.push(CHILD, input);
    let (a, run_a) = run("Tiế ", 0.0, 0.0);
    let (b, run_b) = run("Việt\n", 32.0, 0.0);
    let (c, run_c) = run("ab", 0.0, 20.0);
    whole.push(ids[0], a.with_text_run(run_a.with_next_on_line(ids[1])));
    whole.push(ids[1], b.with_text_run(run_b));
    whole.push(ids[2], c.with_text_run(run_c));
    whole.check().unwrap();
    std::mem::swap(&mut tree, &mut whole);
    tree
}

#[test]
fn text_is_read_by_character_word_and_line() {
    let at = |run, character| AccessTextPosition::new(AccessNodeId(run), character);
    let selection = AccessTextSelection::new(at(3, 2), at(4, 1));
    let tree = Tree::new(whole(&field(selection), 1.0), true);
    let node = tree.state().focus().unwrap();
    assert!(node.supports_text_ranges());
    assert_eq!(node.document_range().text(), "Tiế Việt\nab");
    let selected = node.text_selection().unwrap();
    assert_eq!(selected.text(), "ế V");
    let caret = selected.end();
    let part = |start: accesskit_consumer::TextPosition<'_>,
                end: accesskit_consumer::TextPosition<'_>| {
        let mut range = start.to_degenerate_range();
        range.set_end(end);
        range.text()
    };
    let line = part(caret.backward_to_line_start(), caret.forward_to_line_end());
    assert_eq!(line, "Tiế Việt\n");
    let word = part(caret.backward_to_word_start(), caret.forward_to_word_end());
    assert_eq!(word, "Việt\n");
    assert_eq!(part(caret, caret.forward_to_character_end()), "i");
}

/// Ký tự đầu của đoạn phải sang trái nằm ở mép phải của khung, của các đoạn khác nằm ở mép trái.
#[test]
fn the_first_character_stands_where_the_direction_starts() {
    use crate::text::TextDirection;
    let first = |direction| {
        let mut run = AccessTextRun::new();
        for (at, width) in [(0.0, 8.0), (8.0, 10.0), (18.0, 12.0)] {
            run.push(2, at, width);
        }
        let node = AccessNode::new(AccessRole::TextRun)
            .with_value("שלו")
            .with_bounds(Rect::new(Point::new(10.0, 0.0), Size::new(30.0, 20.0)))
            .with_text_run(run.with_direction(direction));
        let mut tree = AccessTree::new(ROOT, CHILD);
        let window = AccessNode::new(AccessRole::Window).with_children(vec![CHILD]);
        tree.push(ROOT, window);
        let input = AccessNode::new(AccessRole::TextInput).with_children(vec![AccessNodeId(3)]);
        tree.push(CHILD, input);
        tree.push(AccessNodeId(3), node);
        tree.check().unwrap();
        let tree = Tree::new(whole(&tree, 1.0), true);
        let start = tree.state().focus().unwrap().document_start();
        let mut range = start.to_degenerate_range();
        range.set_end(start.forward_to_character_end());
        let boxes = range.bounding_boxes();
        boxes.iter().map(|b| (b.x0, b.x1)).collect::<Vec<_>>()
    };
    assert_eq!(first(TextDirection::Auto), [(10.0, 18.0)]);
    assert_eq!(first(TextDirection::Ltr), [(10.0, 18.0)]);
    assert_eq!(first(TextDirection::Rtl), [(32.0, 40.0)]);
}

#[test]
fn requests_become_engine_actions() {
    let request = |action, data| ActionRequest {
        action,
        target_tree: TreeId::ROOT,
        target_node: NodeId(7),
        data,
    };
    let selection = TextSelection {
        anchor: TextPosition {
            node: NodeId(3),
            character_index: 1,
        },
        focus: TextPosition {
            node: NodeId(4),
            character_index: 0,
        },
    };
    let ours = AccessTextSelection::new(
        AccessTextPosition::new(AccessNodeId(3), 1),
        AccessTextPosition::new(AccessNodeId(4), 0),
    );
    for (kind, data, expected) in [
        (Action::Click, None, AccessAction::Press),
        (Action::Focus, None, AccessAction::Focus),
        (Action::ScrollIntoView, None, AccessAction::ScrollIntoView),
        (Action::Expand, None, AccessAction::Expand),
        (Action::Collapse, None, AccessAction::Collapse),
        (
            Action::SetValue,
            Some(ActionData::Value("ấ".into())),
            AccessAction::SetValue("ấ".into()),
        ),
        (
            Action::SetValue,
            Some(ActionData::NumericValue(2.5)),
            AccessAction::SetNumericValue(2.5),
        ),
        (
            Action::SetTextSelection,
            Some(ActionData::SetTextSelection(selection)),
            AccessAction::SetSelection(ours),
        ),
    ] {
        let got = action(request(kind, data));
        // `Debug` giấu dữ liệu, nên so bằng `==`.
        assert!(got == Some((AccessNodeId(7), expected)), "{kind:?}");
    }
    for unknown in [Action::Increment, Action::SetValue, Action::Blur] {
        assert!(action(request(unknown, None)).is_none(), "{unknown:?}");
    }
}

/// Ứng dụng đổi id của gốc giữa hai cây, qua đúng đường mà vòng lặp đi.
#[test]
fn a_new_root_does_not_stop_accesskit() {
    use crate::memory::MemoryLedger;
    use crate::platform::accessibility::Accessibility;
    use crate::runtime::scheduler::{Proxy, Waker};

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) -> bool {
            true
        }
    }
    let tree = |root: u64, name: &str| {
        let (root, child) = (AccessNodeId(root), AccessNodeId(root + 1));
        let mut tree = AccessTree::new(root, child);
        let window = AccessNode::new(AccessRole::Window).with_children(vec![child]);
        tree.push(root, window);
        tree.push(child, AccessNode::new(AccessRole::Button).with_name(name));
        tree
    };
    let ledger = MemoryLedger::new();
    let mut held = Accessibility::new(Proxy::new(NoWake));
    held.set(tree(1, "a"), &ledger);
    let mut reader = Tree::new(update(&held.next_batch("t", 1.0).unwrap()), true);
    // Gốc mới hẳn; rồi con của gốc cũ thành gốc; rồi trở lại.
    for (root, title) in [(50, "t"), (51, "t"), (50, "t"), (1, "u")] {
        held.set(tree(root, "b"), &ledger);
        let batch = held.next_batch(title, 1.5).unwrap();
        reader.update_and_process_changes(update(&batch), &mut Ignore);
        let seen = reader.state().root();
        assert_eq!(seen.locate().0, NodeId(root));
        assert_eq!(name(seen), Some(title.into()));
        let below: Vec<_> = seen.children().filter_map(name).collect();
        assert_eq!(below, ["b"]);
    }
}

/// Dòng cuối trống là một đoạn có đúng một `\n`: chương trình ngoài xin dời bao nhiêu bước cũng dừng ở cuối tài liệu, và điểm
/// cuối vẫn dùng được sau mỗi bước.
#[test]
fn a_walk_over_a_text_with_an_empty_last_line_ends() {
    let bounds = Rect::new(Point::new(0.0, 0.0), Size::new(80.0, 20.0));
    let mut whole_tree = AccessTree::new(ROOT, CHILD);
    let ids = [3, 4].map(AccessNodeId);
    let window = AccessNode::new(AccessRole::Window).with_children(vec![CHILD]);
    whole_tree.push(ROOT, window);
    let input = AccessNode::new(AccessRole::MultilineTextInput).with_children(ids.to_vec());
    whole_tree.push(CHILD, input);
    for (id, text, words) in [(ids[0], "ab cd\n", vec![0, 3]), (ids[1], "\n", vec![])] {
        let mut run = AccessTextRun::new();
        for at in 0..text.len() {
            run.push(1, at as f32 * 8.0, 8.0);
        }
        let node = AccessNode::new(AccessRole::TextRun)
            .with_value(text)
            .with_bounds(bounds)
            .with_text_run(run.with_word_starts(words));
        whole_tree.push(id, node);
    }
    whole_tree.check().unwrap();
    let tree = Tree::new(whole(&whole_tree, 1.0), true);
    let field = tree.state().focus().unwrap();
    type Step =
        for<'a> fn(&accesskit_consumer::TextPosition<'a>) -> accesskit_consumer::TextPosition<'a>;
    let steps: [(&str, Step); 3] = [
        ("ký tự", |at| at.forward_to_character_end()),
        ("từ", |at| at.forward_to_word_end()),
        ("định dạng", |at| at.forward_to_format_end()),
    ];
    for (unit, step) in steps {
        let mut at = field.document_start();
        let mut count = 0;
        while !at.is_document_end() {
            at = step(&at);
            count += 1;
            assert!(count < 20, "{unit}: không dừng");
            let range = at.to_degenerate_range().downgrade();
            assert!(
                range.upgrade(tree.state()).is_some(),
                "{unit}, bước {count}"
            );
        }
    }
}

/// F1, F10: cây đã qua kiểm hợp lệ, giao theo phần đã đổi, không bao giờ làm AccessKit panic và cho cùng kết quả với giao trọn.
#[test]
fn partial_updates_read_the_same_as_whole_ones() {
    fn dump(tree: &Tree) -> String {
        fn walk(node: NodeRef<'_>, out: &mut String) {
            use std::fmt::Write;
            let data = node.data();
            let _ = write!(out, "({:?} {:?}", node.locate(), data);
            if node.supports_text_ranges() {
                let _ = write!(out, " {:?}", node.document_range().text());
            }
            for child in node.children() {
                walk(child, out);
            }
            out.push(')');
        }
        let mut out = String::new();
        walk(tree.state().root(), &mut out);
        out + &format!("{:?}", tree.state().focus().map(|n| n.locate()))
    }
    for seed in 0..200 {
        let mut random = Random(seed);
        let mut old = random.tree();
        let mut reader = Tree::new(whole(&old, 1.0), true);
        for step in 0..12 {
            let new = random.tree();
            let partial = update(&Batch {
                changed: new.changed_since(&old),
                tree: &new,
                title: "Tiêu đề",
                scale: 1.0,
                new_root: false,
            });
            reader.update_and_process_changes(partial, &mut Ignore);
            let fresh = Tree::new(whole(&new, 1.0), true);
            assert_eq!(dump(&reader), dump(&fresh), "seed {seed} bước {step}");
            old = new;
        }
    }
}
