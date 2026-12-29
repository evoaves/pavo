//! Bench: khung cuộn tới hàng mới của một `VirtualList` 100.000 hàng khi cửa sổ còn có 0 tới 5.000 phần tử **ngoài** danh
//! sách. Cho biết phần chi phí của khung cuộn đi theo cỡ cửa sổ, không theo số hàng mới.
//!
//! Cây: một hàng ngang gồm `ScrollView` chứa danh sách (trái) và cột các bảng (phải). Mỗi bảng 10 phần tử: bảng, tiêu đề,
//! nhãn dài xuống dòng, hàng ngang (nhãn, nút, ô đánh dấu), hàng ngang (ba nhãn). Chữ đo bằng phông thật (Be Vietnam Pro).
//!
//! Hai tình huống trên cùng cây, đo xen kẽ, mỗi mẫu đúng một khung và không gọi `view`:
//! - `new_rows`: con lăn đưa hàng chưa dựng vào dải dựng (một lần áp, một lượt layout);
//! - `repaint`: vẽ lại, không layout. `new_rows - repaint` là giá của áp hàng, layout và chỉ mục input.
//!
//! Thời gian CHỈ được in, không assert. Chạy:
//! `cargo test --release -p pavo-ui --test bench_scroll_outside -- --ignored --nocapture`.

use std::time::{Duration, Instant};

use pavo_ui::components::Element;
use pavo_ui::engine::geometry::{Point, Size};
use pavo_ui::engine::input::ScrollDelta;
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::engine::text::TextSystem;
use pavo_ui::id::{Key, WidgetId};
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::widgets::checkbox::Checkbox;
use pavo_ui::widgets::list::ListItem;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

const ROWS: usize = 100_000;
const ROW: f32 = 28.0;
/// Số phần tử của một bảng.
const PANEL: usize = 10;
const WARMUP: usize = 30;
const SAMPLES: usize = 400;

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Row(usize),
    Press,
}

struct Log {
    panels: usize,
}

fn panel(i: usize) -> Element<Msg> {
    Element::panel(vec![
        Element::label(format!("Bảng {i}")),
        Element::label(format!(
            "Mô tả của bảng {i}, đủ dài để phải xuống dòng trong bề rộng của cột"
        ))
        .wrap(true),
        Element::row(vec![
            Element::label("Trạng thái"),
            Element::button("Mở", Msg::Press),
            Element::checkbox(Checkbox::new("Theo dõi", i.is_multiple_of(2), Msg::Press)),
        ]),
        Element::row(vec![
            Element::label(format!("{i} mục")),
            Element::label("lỗi"),
        ]),
    ])
    .with_key(format!("p{i}"))
}

impl Ui for Log {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn view(&self) -> Element<Msg> {
        let list = VirtualList::new(
            ROWS,
            RowHeight::Fixed(ROW),
            |i| Key::new(format!("r{i}")),
            |i| VirtualRow::Item {
                item: ListItem::new(format!("r{i}"), format!("Dòng nhật ký {i}"), Msg::Row(i)),
                header: None,
            },
        );
        Element::row(vec![
            Element::scroll_view(vec![Element::virtual_list(list).with_key("list")])
                .with_key("sv")
                .width(Length::Fixed(500.0))
                .height(Length::Fixed(800.0)),
            Element::column((0..self.panels).map(panel).collect())
                .with_key("panels")
                .width(Length::Fixed(300.0)),
        ])
        .with_key("main")
    }
}

fn start(outside: usize) -> Harness<Log> {
    let font = TextSystem::with_font_data(
        include_bytes!("../examples/gallery_render/fonts/BeVietnamPro-Regular.ttf").to_vec(),
    )
    .expect("nạp được Be Vietnam Pro");
    let app = Log {
        panels: outside / PANEL,
    };
    Harness::builder(app, Size::new(1200.0, 800.0))
        .measure(font)
        .start()
}

fn offset(h: &Harness<Log>) -> f32 {
    let node = h.layout().get(&WidgetId::from_keys(["sv"]));
    node.and_then(|node| node.scroll)
        .expect("sv cuộn được")
        .offset
}

/// Đúng một khung, không gọi `view`.
fn frame(h: &mut Harness<Log>, event: Option<PlatformEvent>) -> Duration {
    let (redraws, views) = (h.redraw_count(), h.view_count());
    let t = Instant::now();
    if let Some(event) = event {
        h.send_before_redraw(event);
    }
    std::hint::black_box(h.render());
    let took = t.elapsed();
    assert_eq!(h.redraw_count(), redraws + 1, "một mẫu là một khung");
    assert_eq!(h.view_count(), views, "không gọi view");
    took
}

struct Out {
    nodes: usize,
    new_rows: Vec<Duration>,
    repaint: Vec<Duration>,
}

fn run(outside: usize, warmup: usize, samples: usize) -> Out {
    let mut h = start(outside);
    let (mut new_rows, mut repaint) = (Vec::new(), Vec::new());
    // Mười hàng một nấc: quá dải dựng sẵn, nên khung nào cũng có hàng mới.
    let step = 10.0 * ROW / h.app().theme().typography.scroll_line_height;
    for i in 0..warmup + samples {
        let from = offset(&h);
        let wheel = PlatformEvent::scroll(
            ScrollDelta::Lines { x: 0.0, y: -step },
            Point::new(100.0, 60.0),
        );
        let scrolled = frame(&mut h, Some(wheel));
        assert!(offset(&h) > from, "khung cuộn đổi độ lệch");
        let stats = h.ui_app().frame_stats();
        assert_eq!((stats.applies, stats.layout_passes), (1, 1), "{stats:?}");
        assert!(stats.node_allocs > 0, "có hàng mới: {stats:?}");
        let painted = frame(&mut h, None);
        assert_eq!(h.ui_app().frame_stats().layout_passes, 0, "chỉ vẽ lại");
        if i >= warmup {
            new_rows.push(scrolled);
            repaint.push(painted);
        }
    }
    new_rows.sort();
    repaint.sort();
    Out {
        nodes: h.layout().nodes().len(),
        new_rows,
        repaint,
    }
}

fn pct(times: &[Duration], q: usize) -> Duration {
    times[(times.len() * q / 100).min(times.len() - 1)]
}

/// Cách lấy mẫu của bench, ít mẫu, không đo giờ: mỗi mẫu tự kiểm rằng nó đúng là khung nó nói.
#[test]
fn samples_time_exactly_one_frame_each() {
    let (bare, full) = (run(0, 1, 4), run(200, 1, 4));
    assert_eq!(full.nodes - bare.nodes, 200, "phần tử ngoài danh sách");
    assert_eq!((full.new_rows.len(), full.repaint.len()), (4, 4));
}

#[test]
#[ignore = "bench: chạy với --release --ignored --nocapture"]
fn bench_scroll_outside() {
    for outside in [0, 1_000, 2_000, 5_000] {
        let out = run(outside, WARMUP, SAMPLES);
        for (name, times) in [("new_rows", &out.new_rows), ("repaint", &out.repaint)] {
            println!(
                "bench {name} outside={outside} ({} nodes): p50 {:?} p95 {:?} p99 {:?}",
                out.nodes,
                pct(times, 50),
                pct(times, 95),
                pct(times, 99)
            );
        }
    }
}
