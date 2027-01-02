//! Test của cây trợ năng: luật kiểm hợp lệ, so khác, và riêng tư của `Debug`.

use std::collections::HashMap;

use super::*;
use crate::error::Error;
use crate::geometry::{Point, Rect, Size};

const ROOT: AccessNodeId = AccessNodeId(1);

fn id(n: u64) -> AccessNodeId {
    AccessNodeId(n)
}

fn rect() -> Rect {
    Rect::new(Point::new(1.0, 2.0), Size::new(30.0, 10.0))
}

fn node(role: AccessRole) -> AccessNode {
    AccessNode::new(role)
}

fn window(children: &[u64]) -> AccessNode {
    node(AccessRole::Window).with_children(children.iter().copied().map(id).collect())
}

/// Cây có gốc `ROOT` giữ focus và các node cho trước.
fn tree(nodes: impl IntoIterator<Item = (u64, AccessNode)>) -> AccessTree {
    let mut tree = AccessTree::new(ROOT, ROOT);
    for (n, node) in nodes {
        tree.push(id(n), node);
    }
    tree
}

/// Đoạn chữ ASCII, mỗi ký tự một byte và rộng 8 dp.
fn run(text: &str) -> AccessNode {
    let mut run = AccessTextRun::new();
    for i in 0..text.len() {
        run.push(1, i as f32 * 8.0, 8.0);
    }
    node(AccessRole::TextRun)
        .with_value(text)
        .with_bounds(rect())
        .with_text_run(run)
}

/// Ô nhập (node 2) dưới gốc, có các đoạn từ node 3 trở đi.
fn field(runs: Vec<AccessNode>) -> AccessTree {
    let ids: Vec<_> = (3..3 + runs.len() as u64).collect();
    let input =
        node(AccessRole::MultilineTextInput).with_children(ids.iter().copied().map(id).collect());
    tree(
        [(1, window(&[2])), (2, input)]
            .into_iter()
            .chain(ids.into_iter().zip(runs)),
    )
}

#[track_caller]
fn refused(tree: &AccessTree, expected: &str) {
    match tree.check() {
        Err(Error::InvalidAccessibilityTree(why)) => {
            assert!(why.contains(expected), "lý do: {why}, chờ: {expected}");
        }
        other => panic!("phải bị từ chối vì {expected:?}, được {other:?}"),
    }
}

#[test]
fn a_tree_with_every_kind_of_node_is_accepted() {
    let nodes = [
        (1, window(&[2, 3, 4])),
        (
            2,
            node(AccessRole::Slider)
                .with_numeric_value(3.0, 0.0, 10.0)
                .with_numeric_step(1.0),
        ),
        (
            3,
            node(AccessRole::List)
                .with_set_size(200)
                .with_children(vec![id(5)]),
        ),
        (4, node(AccessRole::TextInput).with_children(vec![id(6)])),
        (
            5,
            node(AccessRole::ListItem)
                .with_selected(true)
                .with_position_in_set(7),
        ),
        (6, run("abc")),
    ];
    assert_eq!(tree(nodes).check(), Ok(()));
}

#[test]
fn a_role_of_an_earlier_version_keeps_its_number() {
    // Mã của ứng dụng đọc được số này bằng `as`: vai mới nằm ở cuối.
    assert_eq!(AccessRole::Button as u8, 2);
    assert_eq!(AccessRole::ComboBox as u8, 13);
    assert_eq!(AccessRole::Group as u8, 28);
}

#[test]
fn the_root_must_exist() {
    refused(&tree([(2, window(&[]))]), "root 1");
}

#[test]
fn the_focus_must_be_in_the_tree() {
    let mut tree = AccessTree::new(ROOT, id(9));
    tree.push(ROOT, window(&[]));
    refused(&tree, "focus 9");
}

#[test]
fn an_id_pushed_twice_is_refused() {
    refused(
        &tree([(1, window(&[2])), (2, window(&[])), (2, window(&[]))]),
        "node 2 was pushed twice",
    );
}

#[test]
fn a_child_must_exist() {
    refused(&tree([(1, window(&[2]))]), "child 2");
}

#[test]
fn a_node_has_one_parent() {
    let two = [
        (1, window(&[2, 3])),
        (2, window(&[4])),
        (3, window(&[4])),
        (4, window(&[])),
    ];
    refused(&tree(two), "node 4 has two parents");
    refused(
        &tree([(1, window(&[2, 2])), (2, window(&[]))]),
        "node 2 has two parents",
    );
}

#[test]
fn cycles_are_refused() {
    refused(&tree([(1, window(&[1]))]), "root 1 is a child");
    refused(
        &tree([(1, window(&[2])), (2, window(&[1]))]),
        "root 1 is a child",
    );
    // Vòng tách rời gốc: mỗi node vẫn có đúng một cha.
    refused(
        &tree([(1, window(&[])), (2, window(&[3])), (3, window(&[2]))]),
        "cannot be reached",
    );
}

#[test]
fn orphans_are_refused() {
    refused(
        &tree([(1, window(&[])), (2, window(&[]))]),
        "node 2 cannot be reached",
    );
}

#[test]
fn numbers_must_be_finite_and_ordered() {
    let one = |node| tree([(1, window(&[2])), (2, node)]);
    let slider = || node(AccessRole::Slider);
    for bad in [f64::NAN, f64::INFINITY] {
        refused(
            &one(slider().with_numeric_value(bad, 0.0, 1.0)),
            "node 2: numeric value",
        );
        refused(
            &one(slider().with_numeric_value(0.0, bad, 1.0)),
            "node 2: numeric value",
        );
        refused(
            &one(slider().with_numeric_value(0.0, 0.0, bad)),
            "node 2: numeric value",
        );
        refused(
            &one(slider().with_numeric_step(bad)),
            "node 2: numeric step",
        );
    }
    refused(
        &one(slider().with_numeric_value(0.0, 2.0, 1.0)),
        "node 2: numeric value",
    );
    refused(
        &one(slider().with_numeric_step(0.0)),
        "node 2: numeric step",
    );
    let at = |x, y, w, h| Rect::new(Point::new(x, y), Size::new(w, h));
    for bad in [
        at(f32::NAN, 0.0, 1.0, 1.0),
        at(0.0, f32::INFINITY, 1.0, 1.0),
        at(0.0, 0.0, -1.0, 1.0),
        at(0.0, 0.0, 1.0, f32::NAN),
    ] {
        refused(&one(slider().with_bounds(bad)), "node 2: bounds");
    }
}

#[test]
fn a_menu_item_cannot_have_a_selected_state() {
    let item = node(AccessRole::MenuItem).with_selected(false);
    refused(&tree([(1, window(&[2])), (2, item)]), "node 2: a menu item");
}

#[test]
fn the_number_of_nodes_is_limited() {
    let wide = |count: u64| {
        let children: Vec<u64> = (2..=count).collect();
        let leaves = children.clone();
        tree(
            std::iter::once((1, window(&children)))
                .chain(leaves.into_iter().map(|n| (n, window(&[])))),
        )
    };
    assert_eq!(wide(MAX_ACCESS_NODES as u64).check(), Ok(()));
    refused(&wide(MAX_ACCESS_NODES as u64 + 1), "10001 nodes");
}

#[test]
fn the_total_text_is_limited() {
    let half = "x".repeat(MAX_ACCESS_TEXT_BYTES / 2);
    let name = |extra: &str| node(AccessRole::Label).with_name(format!("{half}{extra}"));
    let two = |extra| tree([(1, window(&[2, 3])), (2, name("")), (3, name(extra))]);
    assert_eq!(two("").check(), Ok(()));
    refused(&two("x"), "bytes of text");
}

#[test]
fn the_depth_is_limited() {
    let deep = |count: u64| {
        tree((1..=count).map(|n| {
            (
                n,
                if n == count {
                    window(&[])
                } else {
                    window(&[n + 1])
                },
            )
        }))
    };
    assert_eq!(deep(MAX_ACCESS_DEPTH as u64).check(), Ok(()));
    refused(&deep(MAX_ACCESS_DEPTH as u64 + 1), "deeper than 256");
}

#[test]
fn a_text_run_needs_its_text_place_and_characters() {
    let one = |node| field(vec![node]);
    let mut characters = AccessTextRun::new();
    characters.push(1, 0.0, 8.0);
    let bare = || node(AccessRole::TextRun);
    refused(
        &one(bare().with_bounds(rect()).with_text_run(characters.clone())),
        "node 3: a text run needs",
    );
    refused(
        &one(bare().with_value("a").with_text_run(characters.clone())),
        "node 3: a text run needs",
    );
    refused(
        &one(bare().with_value("a").with_bounds(rect())),
        "node 3: a text run needs",
    );
    // Dữ liệu ký tự ở node không phải `TextRun`.
    refused(
        &tree([
            (1, window(&[2])),
            (2, node(AccessRole::Label).with_text_run(characters)),
        ]),
        "node 2: only a text run",
    );
    assert_eq!(one(run("")).check(), Ok(()));
}

#[test]
fn the_characters_of_a_run_must_match_its_text() {
    let with = |text: &str, lengths: &[u8]| {
        let mut run = AccessTextRun::new();
        for &length in lengths {
            run.push(length, 0.0, 8.0);
        }
        field(vec![
            node(AccessRole::TextRun)
                .with_value(text)
                .with_bounds(rect())
                .with_text_run(run),
        ])
    };
    assert_eq!(with("aế", &[1, 3]).check(), Ok(()));
    refused(&with("aế", &[1, 2]), "node 3: character lengths");
    refused(&with("aế", &[2, 2]), "node 3: character lengths");
    refused(&with("aế", &[1, 3, 1]), "node 3: character lengths");
    refused(&with("a", &[1, 0]), "node 3: character lengths");
    assert_eq!(field(vec![run(&"a".repeat(255))]).check(), Ok(()));
    refused(
        &field(vec![run(&"a".repeat(256))]),
        "node 3: 256 characters",
    );
    for (position, width) in [(f32::NAN, 1.0), (0.0, f32::INFINITY), (0.0, -1.0)] {
        let mut run = AccessTextRun::new();
        run.push(1, position, width);
        let bad = node(AccessRole::TextRun)
            .with_value("a")
            .with_bounds(rect())
            .with_text_run(run);
        refused(&field(vec![bad]), "node 3: character positions");
    }
}

/// AccessKit đi mãi hoặc panic khi một đoạn rỗng đứng cạnh đoạn khác.
#[test]
fn an_empty_run_must_be_the_only_one() {
    assert_eq!(field(vec![run("")]).check(), Ok(()));
    for (texts, empty) in [
        (&["", "abc"][..], 3),
        (&["ab\n", "", "cd"], 4),
        (&["ab\n", ""], 4),
        (&["", ""], 3),
    ] {
        refused(
            &field(texts.iter().map(|text| run(text)).collect()),
            &format!("node {empty}: an empty text run"),
        );
    }
    assert_eq!(field(vec![run("ab\n"), run("\n")]).check(), Ok(()));
}

#[test]
fn word_starts_must_increase_and_stay_in_the_run() {
    let with = |starts: &[u8]| {
        let mut node = run("ab cd");
        node.text_run = node.text_run.map(|r| r.with_word_starts(starts.to_vec()));
        field(vec![node])
    };
    assert_eq!(with(&[0, 3]).check(), Ok(()));
    for bad in [&[3, 0][..], &[0, 0], &[0, 5]] {
        refused(&with(bad), "node 3: word starts");
    }
}

/// Đoạn `text` nối tiếp trên cùng dòng ở node `next`.
fn joined(text: &str, next: u64) -> AccessNode {
    let mut node = run(text);
    node.text_run = node.text_run.map(|r| r.with_next_on_line(id(next)));
    node
}

#[test]
fn a_line_goes_on_only_in_the_next_run() {
    assert_eq!(
        field(vec![joined("a", 4), run("b"), run("c")]).check(),
        Ok(())
    );
    for next in [2, 3, 5, 99] {
        refused(
            &field(vec![joined("a", next), run("b"), run("c")]),
            "node 3: the line goes on",
        );
    }
    refused(
        &field(vec![run("a"), joined("b", 3)]),
        "node 4: the line goes on",
    );
}

#[test]
fn text_runs_live_directly_in_a_text_field_and_have_no_children() {
    refused(
        &tree([(1, window(&[2])), (2, run("a"))]),
        "node 2: a text run outside",
    );
    let parent = run("a").with_children(vec![id(4)]);
    let nodes = [
        (1, window(&[2])),
        (2, node(AccessRole::TextInput).with_children(vec![id(3)])),
        (3, parent),
        (4, window(&[])),
    ];
    refused(&tree(nodes), "node 3: a text run has no children");
    // Ô nhập chỉ chứa đoạn chữ.
    let nodes = [
        (1, window(&[2])),
        (2, node(AccessRole::TextInput).with_children(vec![id(3)])),
        (3, window(&[])),
    ];
    refused(&tree(nodes), "node 2: a text field holds only text runs");
}

#[test]
fn a_selection_must_lie_in_the_runs_of_its_field() {
    let select = |run_id, character| {
        let mut tree = field(vec![run("ab"), run("c")]);
        let at = AccessTextPosition::new(id(run_id), character);
        let start = AccessTextPosition::new(id(3), 0);
        let input = tree.nodes.get_mut(&id(2)).unwrap();
        *input = input
            .clone()
            .with_text_selection(AccessTextSelection::new(start, at));
        tree
    };
    assert_eq!(select(3, 2).check(), Ok(()));
    assert_eq!(select(4, 1).check(), Ok(()));
    for (run_id, character) in [(3, 3), (2, 0), (99, 0)] {
        refused(&select(run_id, character), "node 2: text selection");
    }
    let caret = AccessTextSelection::caret(AccessTextPosition::new(ROOT, 0));
    refused(
        &tree([(1, window(&[]).with_text_selection(caret))]),
        "node 1: text selection",
    );
}

#[test]
fn errors_and_debug_output_do_not_carry_content() {
    let secret = "mật khẩu";
    let mut nodes = field(vec![run("abc").with_value(secret)]);
    let error = nodes.check().unwrap_err();
    nodes.push(
        id(9),
        node(AccessRole::Slider)
            .with_name(secret)
            .with_description(secret)
            .with_placeholder(secret)
            .with_numeric_value(4242.5, 0.0, 9999.0),
    );
    let actions = [
        AccessAction::SetValue(secret.into()),
        AccessAction::SetNumericValue(4242.5),
    ];
    let mut shown = format!("{error:?} {error} {nodes:?} {actions:?}");
    for node in nodes.nodes.values() {
        shown += &format!("{node:?} {:?}", node.text_run());
    }
    assert!(
        !shown.contains(secret) && !shown.contains("4242"),
        "{shown}"
    );
    assert!(shown.contains("[SetValue, SetNumericValue]"), "{shown}");
}

#[test]
fn a_node_supports_only_what_it_declares() {
    let all = [
        AccessAction::Press,
        AccessAction::Focus,
        AccessAction::ScrollIntoView,
        AccessAction::Expand,
        AccessAction::Collapse,
        AccessAction::SetValue(String::new()),
        AccessAction::SetNumericValue(0.0),
        AccessAction::SetSelection(AccessTextSelection::caret(AccessTextPosition::new(ROOT, 0))),
    ];
    for declared in &all {
        let node = node(AccessRole::Button).with_action(declared.kind());
        for asked in &all {
            assert_eq!(
                node.supports(asked.kind()),
                declared == asked,
                "{declared:?} {asked:?}"
            );
        }
    }
}

/// Bộ sinh số giả ngẫu nhiên có seed (splitmix64).
pub(crate) struct Random(pub(crate) u64);

impl Random {
    fn below(&mut self, limit: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) % limit
    }

    /// Cây hợp lệ ngẫu nhiên: id lấy trong 1..=40 nên hai cây liên tiếp trùng nhiều id.
    pub(crate) fn tree(&mut self) -> AccessTree {
        let mut free: Vec<u64> = (2..=40).collect();
        let mut children: HashMap<u64, Vec<AccessNodeId>> = HashMap::new();
        let mut parents = vec![1];
        let mut nodes = Vec::new();
        for _ in 0..self.below(25) {
            if free.is_empty() {
                break;
            }
            let n = free.swap_remove(self.below(free.len() as u64) as usize);
            let parent = parents[self.below(parents.len() as u64) as usize];
            children.entry(parent).or_default().push(id(n));
            if self.below(4) == 0 && free.len() > 3 {
                let runs: Vec<u64> = (0..=self.below(2)).map(|_| free.pop().unwrap()).collect();
                for (i, &r) in runs.iter().enumerate() {
                    // Đoạn rỗng chỉ hợp lệ khi đứng một mình.
                    let first = usize::from(runs.len() > 1);
                    let text = ["", "a", "bc"][first.max(self.below(3) as usize)];
                    let next = runs.get(i + 1).filter(|_| self.below(2) == 0);
                    nodes.push((
                        r,
                        next.map_or_else(|| run(text), |&next| joined(text, next)),
                    ));
                }
                children.insert(n, runs.into_iter().map(id).collect());
                nodes.push((n, node(AccessRole::TextInput)));
            } else {
                let name = ["x", "y", "z"][self.below(3) as usize];
                nodes.push((n, node(AccessRole::Group).with_name(name)));
                parents.push(n);
            }
        }
        nodes.push((1, node(AccessRole::Window)));
        let ids: Vec<u64> = nodes.iter().map(|(n, _)| *n).collect();
        let mut tree = AccessTree::new(ROOT, id(ids[self.below(ids.len() as u64) as usize]));
        for (n, node) in nodes {
            tree.push(
                id(n),
                node.with_children(children.remove(&n).unwrap_or_default()),
            );
        }
        tree
    }
}

/// Bản sao bên nhận: node theo id, kèm đoạn đứng trước trên cùng dòng, như bộ nối gửi cho hệ điều hành.
type Copy = HashMap<AccessNodeId, (AccessNode, Option<AccessNodeId>)>;

fn full(tree: &AccessTree) -> Copy {
    let previous = tree.previous_on_line();
    tree.nodes
        .iter()
        .map(|(id, node)| (*id, (node.clone(), previous.get(id).copied())))
        .collect()
}

#[test]
fn applying_only_the_changes_gives_the_whole_new_tree() {
    for seed in 0..400 {
        let mut random = Random(seed);
        let mut old = random.tree();
        let mut copy = full(&old);
        for step in 0..12 {
            let new = random.tree();
            assert_eq!(new.check(), Ok(()), "seed {seed} bước {step}");
            let previous = new.previous_on_line();
            for id in new.changed_since(&old) {
                let node = new.nodes[&id].clone();
                copy.insert(id, (node, previous.get(&id).copied()));
            }
            copy.retain(|id, _| new.nodes.contains_key(id));
            assert!(copy == full(&new), "seed {seed} bước {step}");
            old = new;
        }
    }
}

#[test]
fn a_run_knows_the_run_before_it_on_the_line() {
    let tree = field(vec![joined("a", 4), run("b"), run("c")]);
    assert_eq!(tree.previous_on_line(), HashMap::from([(id(4), id(3))]));
}

#[test]
fn an_equal_tree_has_no_changes_and_one_changed_name_is_one_change() {
    let make = |name| {
        tree([
            (1, window(&[2, 3])),
            (2, node(AccessRole::Label).with_name(name)),
            (3, window(&[])),
        ])
    };
    assert_eq!(make("a").changed_since(&make("a")), []);
    assert_eq!(make("b").changed_since(&make("a")), [id(2)]);
}

#[test]
fn damaged_trees_are_checked_without_a_panic() {
    let mut refused = 0;
    for seed in 0..2000 {
        let mut random = Random(seed);
        let mut tree = random.tree();
        let ids: Vec<_> = tree.nodes.keys().copied().collect();
        let mut sorted = ids;
        sorted.sort();
        let victim = sorted[random.below(sorted.len() as u64) as usize];
        match random.below(4) {
            0 => drop(tree.nodes.remove(&victim)),
            1 => {
                let child = id(1 + random.below(45));
                tree.nodes.get_mut(&victim).unwrap().children.push(child);
            }
            2 => tree.nodes.get_mut(&victim).unwrap().children.clear(),
            _ => tree.focus = id(1 + random.below(45)),
        }
        refused += u32::from(tree.check().is_err());
    }
    assert!(refused > 500, "chỉ {refused} cây bị từ chối");
}
