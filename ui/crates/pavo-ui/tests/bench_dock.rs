//! Bench: khung của một `Dock` có 2, 8 và 32 nhóm, mỗi nhóm 3 tab; tab đang chọn là một vùng cuộn 20 hàng (nhãn, nút).
//! Cây chia đôi cân bằng, xen kẽ ngang và dọc; cửa sổ 1600 × 1000. Chữ đo bằng phông thật (Be Vietnam Pro).
//!
//! Ba tình huống trên cùng một `UiApp`, đo xen kẽ, mỗi mẫu đúng một khung:
//! - `resize`: chuột đang giữ vạch gốc rê sang chỗ khác (layout theo tỉ lệ tạm, vẽ; không `view`, `Resize` chỉ phát khi nhả);
//! - `activate`: chọn tab kia của nhóm đầu (`Activate`, `view`, layout, vẽ);
//! - `repaint`: vẽ lại, không `view`, không layout.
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
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::widgets::dock::{Dock, DockAction, DockSpec, DockTab, DockTree, SplitAxis};

const TABS: usize = 3;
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
        let content = |key: &Key| {
            let rows = (0..ROWS).map(|i| {
                Element::row(vec![
                    Element::label(format!("{} dòng {i}", key.as_str())),
                    Element::button("Mở", Msg::Press),
                ])
            });
            Element::scroll_view(rows.collect())
        };
        Element::dock(Dock::new(&self.tree, tab, content, Msg::Dock))
    }
}

/// `groups` nhóm (luỹ thừa của 2), bắt đầu từ nhóm số `first`; gốc chia ngang.
fn spec(first: usize, groups: usize, axis: SplitAxis) -> DockSpec {
    if groups == 1 {
        let panel = |i: usize| Key::new(format!("g{first}t{i}"));
        return DockSpec::Tabs {
            panels: (0..TABS).map(panel).collect(),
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
        first: Box::new(spec(first, groups / 2, next)),
        second: Box::new(spec(first + groups / 2, groups / 2, next)),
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

/// Một app đã dựng, chuột đang giữ vạch gốc.
fn start(groups: usize) -> (Harness<Workspace>, Point) {
    let font = TextSystem::with_font_data(
        include_bytes!("../examples/gallery_render/fonts/BeVietnamPro-Regular.ttf").to_vec(),
    )
    .expect("nạp được Be Vietnam Pro");
    let tree = DockTree::from_spec(spec(0, groups, SplitAxis::Row)).expect("bố cục hợp lệ");
    let mut h = Harness::builder(Workspace { tree }, WINDOW)
        .measure(font)
        .start();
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
fn frame(
    h: &mut Harness<Workspace>,
    views: usize,
    layouts: u64,
    act: impl FnOnce(&mut Harness<Workspace>),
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

fn run(groups: usize, warmup: usize, samples: usize) -> Out {
    let (mut h, grab) = start(groups);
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

/// Cách lấy mẫu của bench, ít mẫu, không đo giờ: mỗi mẫu tự kiểm rằng nó đúng là khung nó nói.
#[test]
fn samples_time_exactly_one_frame_each() {
    let (small, large) = (run(2, 1, 4), run(8, 1, 4));
    assert!(large.nodes > small.nodes, "{} {}", large.nodes, small.nodes);
    for out in [small, large] {
        assert_eq!(
            (out.resize.len(), out.activate.len(), out.repaint.len()),
            (4, 4, 4)
        );
    }
}

#[test]
#[ignore = "bench: chạy với --release --ignored --nocapture"]
fn bench_dock() {
    for groups in [2, 8, 32] {
        let out = run(groups, WARMUP, SAMPLES);
        for (name, times) in [
            ("resize", &out.resize),
            ("activate", &out.activate),
            ("repaint", &out.repaint),
        ] {
            println!(
                "bench {name} groups={groups} ({} nodes): p50 {:?} p95 {:?} p99 {:?}",
                out.nodes,
                pct(times, 50),
                pct(times, 95),
                pct(times, 99)
            );
        }
    }
}
