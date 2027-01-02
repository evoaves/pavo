//! Bench: khung của một `Dock` có 2, 8 và 32 nhóm mỗi nhóm 3 tab, và 16 nhóm mỗi nhóm 10 tab; tab đang chọn là một vùng cuộn
//! 20 hàng (nhãn, nút). Cây chia đôi cân bằng, xen kẽ ngang và dọc; cửa sổ 1600 × 1000. Chữ đo bằng phông thật (Be Vietnam Pro).
//!
//! Ba tình huống trên cùng một `UiApp`, đo xen kẽ, mỗi mẫu đúng một khung:
//! - `resize`: chuột đang giữ vạch gốc rê sang chỗ khác (layout theo tỉ lệ tạm, vẽ; không `view`, `Resize` chỉ phát khi nhả);
//! - `activate`: chọn tab kia của nhóm đầu (`Activate`, `view`, layout, vẽ);
//! - `repaint`: vẽ lại, không `view`, không layout.
//!
//! Đối chứng (16 nhóm × 10 tab): cùng thanh tab, cùng nội dung, cùng chỗ, xếp bằng `Row`/`Column` với một ô trống dày bằng vạch
//! (ô này không vẽ gì). Đối chứng không kéo vạch được, nên thay `resize` bằng `window`: cửa sổ đổi bề rộng (`view`, layout, vẽ). Hai app
//! đo xen kẽ, đổi thứ tự ở mỗi mẫu. Ngưỡng của dock: p50 không quá đối chứng 10 %.
//!
//! Thời gian CHỈ được in, không assert. Chạy:
//! `cargo test --release -p pavo-ui --test bench_dock -- --ignored --nocapture`.

use std::time::{Duration, Instant};

use pavo_ui::components::Element;
use pavo_ui::engine::geometry::{Point, Rect, Size};
use pavo_ui::engine::input::{ButtonState, PointerButton};
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::engine::text::TextSystem;
use pavo_ui::id::Key;
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::themes::Theme;
use pavo_ui::widgets::dock::{Dock, DockAction, DockSpec, DockTab, DockTree, SplitAxis};
use pavo_ui::widgets::tabs::{Tab, TabBar};

const TABS: usize = 3;
const MANY_GROUPS: usize = 16;
const MANY_TABS: usize = 10;
const ROWS: usize = 20;
const WINDOW: Size = Size::new(1600.0, 1000.0);
const WARMUP: usize = 30;
const SAMPLES: usize = 400;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Dock(DockAction),
    Press,
}

struct Workspace {
    tree: DockTree,
}

impl Ui for Workspace {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        if let Msg::Dock(action) = msg {
            self.tree.apply(action).expect("lệnh hợp lệ");
        }
    }

    fn view(&self) -> Element<Msg> {
        let tab = |key: &Key| DockTab::new(key.as_str()).closable(true);
        Element::dock(Dock::new(&self.tree, tab, content, Msg::Dock))
    }
}

/// Nội dung của một bảng, chung cho dock và đối chứng.
fn content(key: &Key) -> Element<Msg> {
    let rows = (0..ROWS).map(|i| {
        Element::row(vec![
            Element::label(format!("{} dòng {i}", key.as_str())),
            Element::button("Mở", Msg::Press),
        ])
    });
    Element::scroll_view(rows.collect())
}

/// Đối chứng: cùng cây, xếp bằng `Row`/`Column`.
struct Flat {
    spec: DockSpec,
    splitter: f32,
}

/// Chọn `panel` trong nhóm chứa nó.
fn select(spec: &mut DockSpec, panel: &Key) {
    match spec {
        DockSpec::Tabs { panels, active } => {
            if let Some(at) = panels.iter().position(|p| p == panel) {
                *active = at;
            }
        }
        DockSpec::Split { first, second, .. } => {
            select(first, panel);
            select(second, panel);
        }
        _ => {}
    }
}

fn arrange(spec: &DockSpec, splitter: f32) -> Element<Msg> {
    match spec {
        DockSpec::Tabs { panels, active } => {
            let tabs = panels.iter().map(|key| {
                let activate = Msg::Dock(DockAction::Activate(key.clone()));
                Tab::new(key.clone(), key.as_str(), activate)
                    .closable(Msg::Dock(DockAction::Close(key.clone())))
            });
            let bar = TabBar::new(tabs.collect()).selected(panels[*active].clone());
            let key = &panels[*active];
            let body = content(key)
                .with_key(Key::new(format!("panel {}", key.as_str())))
                .fill();
            Element::column(vec![Element::tab_bar(bar).width(Length::Fill(1.0)), body])
                .gap(0.0)
                .fill()
        }
        DockSpec::Split {
            axis,
            first,
            second,
            ..
        } => {
            let row = *axis == SplitAxis::Row;
            let (width, height) = if row {
                (Length::Fixed(splitter), Length::Fill(1.0))
            } else {
                (Length::Fill(1.0), Length::Fixed(splitter))
            };
            let divider = Element::column(Vec::new()).width(width).height(height);
            let children = vec![arrange(first, splitter), divider, arrange(second, splitter)];
            let node = if row {
                Element::row(children)
            } else {
                Element::column(children)
            };
            node.gap(0.0).fill()
        }
        _ => unreachable!("bench không dựng cây rỗng"),
    }
}

impl Ui for Flat {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        if let Msg::Dock(DockAction::Activate(panel)) = msg {
            select(&mut self.spec, &panel);
        }
    }

    fn view(&self) -> Element<Msg> {
        arrange(&self.spec, self.splitter)
    }
}

/// `groups` nhóm (luỹ thừa của 2), bắt đầu từ nhóm số `first`, mỗi nhóm `tabs` tab; gốc chia ngang.
fn spec(first: usize, groups: usize, tabs: usize, axis: SplitAxis) -> DockSpec {
    if groups == 1 {
        let panel = |i: usize| Key::new(format!("g{first}t{i}"));
        return DockSpec::Tabs {
            panels: (0..tabs).map(panel).collect(),
            active: 0,
        };
    }
    let next = match axis {
        SplitAxis::Row => SplitAxis::Column,
        _ => SplitAxis::Row,
    };
    DockSpec::Split {
        axis,
        ratio: 0.5,
        first: Box::new(spec(first, groups / 2, tabs, next)),
        second: Box::new(spec(first + groups / 2, groups / 2, tabs, next)),
    }
}

/// Vạch gốc cao bằng cửa sổ; các vạch dọc khác chỉ cao một phần.
fn root_splitter(h: &Harness<Workspace>) -> Rect {
    h.layout()
        .nodes()
        .iter()
        .find(|n| n.tag == "splitter" && n.rect.size.height == WINDOW.height)
        .expect("vạch gốc")
        .rect
}

/// Một app đã dựng, đo chữ bằng phông thật.
fn build<U: Ui<Msg = Msg>>(ui: U) -> Harness<U> {
    let font = TextSystem::with_font_data(
        include_bytes!("../examples/gallery_render/fonts/BeVietnamPro-Regular.ttf").to_vec(),
    )
    .expect("nạp được Be Vietnam Pro");
    Harness::builder(ui, WINDOW).measure(font).start()
}

fn workspace(groups: usize, tabs: usize) -> Harness<Workspace> {
    let spec = spec(0, groups, tabs, SplitAxis::Row);
    let tree = DockTree::from_spec(spec).expect("bố cục hợp lệ");
    build(Workspace { tree })
}

fn flat(groups: usize, tabs: usize) -> Harness<Flat> {
    let spec = spec(0, groups, tabs, SplitAxis::Row);
    let splitter = Theme::default().controls.splitter_size;
    build(Flat { spec, splitter })
}

/// Một app đã dựng, chuột đang giữ vạch gốc.
fn start(groups: usize, tabs: usize) -> (Harness<Workspace>, Point) {
    let mut h = workspace(groups, tabs);
    let splitter = root_splitter(&h);
    let grab = Point::new(
        splitter.origin.x + splitter.size.width / 2.0,
        WINDOW.height / 2.0,
    );
    h.hover(grab);
    h.send(PlatformEvent::pointer_button(
        PointerButton::Primary,
        ButtonState::Pressed,
        grab,
    ));
    (h, grab)
}

/// Đúng một khung có `views` lần gọi `view` và `layouts` lượt layout.
fn frame<U: Ui<Msg = Msg>>(
    h: &mut Harness<U>,
    views: usize,
    layouts: u64,
    act: impl FnOnce(&mut Harness<U>),
) -> Duration {
    let (redraws, seen) = (h.redraw_count(), h.view_count());
    let t = Instant::now();
    act(h);
    let took = t.elapsed();
    assert_eq!(h.redraw_count(), redraws + 1, "một mẫu là một khung");
    assert_eq!(h.view_count(), seen + views, "số lần gọi view");
    let stats = h.ui_app().frame_stats();
    assert_eq!(stats.layout_passes, layouts, "{stats:?}");
    took
}

struct Out {
    nodes: usize,
    resize: Vec<Duration>,
    activate: Vec<Duration>,
    repaint: Vec<Duration>,
}

fn run(groups: usize, tabs: usize, warmup: usize, samples: usize) -> Out {
    let (mut h, grab) = start(groups, tabs);
    let (mut resize, mut activate, mut repaint) = (Vec::new(), Vec::new(), Vec::new());
    for i in 0..warmup + samples {
        // Hai vị trí luân phiên, nên lần kéo nào cũng đổi tỉ lệ.
        let to = Point::new(grab.x + if i % 2 == 0 { 40.0 } else { -40.0 }, grab.y);
        let before = root_splitter(&h);
        let resized = frame(&mut h, 0, 1, |h| {
            h.send_before_redraw(PlatformEvent::pointer_moved(to));
            std::hint::black_box(h.render());
        });
        assert_ne!(root_splitter(&h), before, "vạch gốc đã dời");

        let panel = Key::new(format!("g0t{}", (i + 1) % 2));
        let before = h.app().tree.to_spec();
        let activated = frame(&mut h, 1, 1, |h| {
            h.post([Msg::Dock(DockAction::Activate(panel))]);
        });
        assert_ne!(h.app().tree.to_spec(), before, "tab đang chọn đã đổi");

        let painted = frame(&mut h, 0, 0, |h| {
            std::hint::black_box(h.render());
        });
        if i >= warmup {
            resize.push(resized);
            activate.push(activated);
            repaint.push(painted);
        }
    }
    resize.sort();
    activate.sort();
    repaint.sort();
    Out {
        nodes: h.layout().nodes().len(),
        resize,
        activate,
        repaint,
    }
}

fn pct(times: &[Duration], q: usize) -> Duration {
    times[(times.len() * q / 100).min(times.len() - 1)]
}

/// Mẫu của phép so dock với đối chứng, mỗi dãy là `[dock, đối chứng]`.
#[derive(Default)]
struct Pair {
    window: [Vec<Duration>; 2],
    activate: [Vec<Duration>; 2],
    repaint: [Vec<Duration>; 2],
}

/// Ba khung so được của một app ở lượt `i`: đổi bề rộng cửa sổ, đổi tab của nhóm đầu, vẽ lại.
fn comparable<U: Ui<Msg = Msg>>(h: &mut Harness<U>, i: usize) -> [Duration; 3] {
    let width = WINDOW.width - if i % 2 == 0 { 40.0 } else { 0.0 };
    let size = Size::new(width, WINDOW.height);
    let window = frame(h, 1, 1, |h| {
        h.send(PlatformEvent::resized(size, 1.0));
    });
    let panel = Key::new(format!("g0t{}", (i + 1) % 2));
    let activate = frame(h, 1, 1, |h| {
        h.post([Msg::Dock(DockAction::Activate(panel))]);
    });
    let repaint = frame(h, 0, 0, |h| {
        std::hint::black_box(h.render());
    });
    [window, activate, repaint]
}

fn compare(groups: usize, tabs: usize, warmup: usize, samples: usize) -> Pair {
    let (mut dock, mut control) = (workspace(groups, tabs), flat(groups, tabs));
    let mut out = Pair::default();
    for i in 0..warmup + samples {
        // Đổi thứ tự ở mỗi mẫu, để không app nào luôn chạy sau.
        let (a, b) = if i % 2 == 0 {
            let a = comparable(&mut dock, i);
            (a, comparable(&mut control, i))
        } else {
            let b = comparable(&mut control, i);
            (comparable(&mut dock, i), b)
        };
        if i >= warmup {
            for (side, [window, activate, repaint]) in [a, b].into_iter().enumerate() {
                out.window[side].push(window);
                out.activate[side].push(activate);
                out.repaint[side].push(repaint);
            }
        }
    }
    for times in [&mut out.window, &mut out.activate, &mut out.repaint] {
        times.iter_mut().for_each(|side| side.sort());
    }
    out
}

/// Chỗ của mọi thanh tab và vùng cuộn, theo thứ tự cây.
fn places<U: Ui<Msg = Msg>>(h: &Harness<U>) -> Vec<(&'static str, Rect)> {
    let nodes = h.layout().nodes().iter();
    nodes
        .filter(|n| n.tag == "tab_bar" || n.tag == "scroll_view")
        .map(|n| (n.tag, n.rect))
        .collect()
}

/// Đối chứng chỉ có nghĩa khi nó đặt cùng nội dung vào cùng chỗ như dock.
#[test]
fn the_control_lays_the_same_content_in_the_same_places() {
    let dock = workspace(MANY_GROUPS, MANY_TABS);
    let control = flat(MANY_GROUPS, MANY_TABS);
    let want = places(&dock);
    assert_eq!(want.len(), 2 * MANY_GROUPS);
    assert_eq!(places(&control), want);
}

/// Cách lấy mẫu của bench, ít mẫu, không đo giờ: mỗi mẫu tự kiểm rằng nó đúng là khung nó nói.
#[test]
fn samples_time_exactly_one_frame_each() {
    let (small, large) = (run(2, TABS, 1, 4), run(8, TABS, 1, 4));
    assert!(large.nodes > small.nodes, "{} {}", large.nodes, small.nodes);
    for out in [small, large] {
        assert_eq!(
            (out.resize.len(), out.activate.len(), out.repaint.len()),
            (4, 4, 4)
        );
    }
    let pair = compare(MANY_GROUPS, MANY_TABS, 1, 4);
    for times in [pair.window, pair.activate, pair.repaint] {
        assert_eq!(times.map(|side| side.len()), [4, 4]);
    }
}

#[test]
#[ignore = "bench: chạy với --release --ignored --nocapture"]
fn bench_dock() {
    for (groups, tabs) in [(2, TABS), (8, TABS), (32, TABS), (MANY_GROUPS, MANY_TABS)] {
        let out = run(groups, tabs, WARMUP, SAMPLES);
        for (name, times) in [
            ("resize", &out.resize),
            ("activate", &out.activate),
            ("repaint", &out.repaint),
        ] {
            println!(
                "bench {name} groups={groups} tabs={tabs} ({} nodes): p50 {:?} p95 {:?} p99 {:?}",
                out.nodes,
                pct(times, 50),
                pct(times, 95),
                pct(times, 99)
            );
        }
    }
    let pair = compare(MANY_GROUPS, MANY_TABS, WARMUP, SAMPLES);
    for (name, [dock, control]) in [
        ("window", &pair.window),
        ("activate", &pair.activate),
        ("repaint", &pair.repaint),
    ] {
        let ratio = pct(dock, 50).as_secs_f64() / pct(control, 50).as_secs_f64();
        println!(
            "bench versus {name} groups={MANY_GROUPS} tabs={MANY_TABS}: dock p50 {:?} p95 {:?}, row/column p50 {:?} p95 {:?}, \
             p50 {:+.1} %",
            pct(dock, 50),
            pct(dock, 95),
            pct(control, 50),
            pct(control, 95),
            (ratio - 1.0) * 100.0
        );
    }
}
