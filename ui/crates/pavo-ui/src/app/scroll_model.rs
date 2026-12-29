//! Mô hình của layout từng phần khi cuộn (chỉ biên dịch khi test): hai `UiApp` nhận cùng chuỗi sự kiện ngẫu nhiên có hạt giống
//! trên cùng cây ngẫu nhiên, một luôn layout và lập chỉ mục cả cây (`with_full_relayout`, đáp án), một theo đường thường. Sau
//! mỗi sự kiện: layout, chỉ mục input (mọi trường), runtime, danh sách vẽ, cây trợ năng, thông điệp và bộ đếm phải bằng
//! nhau, trừ `UiFrameStats::nodes_laid_out`, là thứ đường từng phần làm nhỏ đi.
//!
//! Đáp án dùng chung bốn lượt layout và phép quét chỉ mục với đường kia, nên mô hình chỉ chứng minh phần **ghép** đúng; bản thân
//! layout có test riêng.

use super::*;
use crate::components::Element;
use crate::engine::display_list::DisplayList;
use crate::engine::geometry::{Point, Size};
use crate::engine::input::{
    ButtonState, Key as InputKey, Modifiers, NamedKey, PointerButton, ScrollDelta,
};
use crate::id::Key;
use crate::layouts::Length;
use crate::testing::FakeHost;
use crate::widgets::canvas::Canvas;
use crate::widgets::checkbox::Checkbox;
use crate::widgets::list::ListItem;
use crate::widgets::modal::Modal;
use crate::widgets::popup::{Anchor, Popup};
use crate::widgets::rich_text::{RichText, TextRun};
use crate::widgets::split::{Pane, SplitPane};
use crate::widgets::table::{Table, TableColumn, TableRow};
use crate::widgets::text_input::TextInput;
use crate::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

/// PRNG `SplitMix64`: xác định theo hạt, không thêm phụ thuộc.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Msg {
    Set(Box<Scene>),
    End(WidgetId),
    Show(WidgetId),
    Did(String),
}

/// Một danh sách ảo: `estimated` thì đo chiều cao hàng.
#[derive(Debug, Clone, PartialEq)]
struct Rows {
    total: usize,
    height: f32,
    estimated: bool,
    /// Nội dung của hàng `i` theo `i + salt`.
    salt: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Spec {
    Label(usize),
    Wrapped(usize),
    Button(usize),
    Check(usize),
    Field(usize),
    Rich(usize),
    Canvas(usize),
    Column(Vec<Spec>),
    Row(Vec<Spec>),
    Panel(Vec<Spec>),
    /// Vùng cuộn dọc cao cho trước; `follow`: bám cuối.
    Scroll(f32, bool, Vec<Spec>),
    ScrollRow(Vec<Spec>),
    Split(Vec<Spec>),
    List(f32, Rows),
    Table(f32, Rows),
}

#[derive(Debug, Clone, PartialEq)]
struct Scene {
    root: Vec<Spec>,
    modal: Option<Vec<Spec>>,
    popup: bool,
}

fn did(what: &str, n: usize) -> Msg {
    Msg::Did(format!("{what}{n}"))
}

fn canvas(n: usize) -> Element<Msg> {
    let canvas = Canvas::new(|_| DisplayList::new())
        .on_event(move |event| Some(Msg::Did(format!("canvas{n} {event:?}"))));
    Element::canvas(canvas)
        .width(Length::Fixed(40.0))
        .height(Length::Fixed(20.0))
}

/// Hàng `i`: chữ thường, hay một phần tử bất kỳ (nút, ô nhập, canvas, vùng cuộn con, chữ nhiều kiểu).
fn row(i: usize, salt: usize) -> VirtualRow<Msg> {
    let key = format!("r{i}");
    let content = match (i + salt) % 7 {
        0 => Element::row(vec![
            Element::label(format!("Dòng {i}")),
            Element::button("Mở", did("mở", i)).with_key("open"),
        ]),
        1 => Element::column(vec![canvas(i).with_key("canvas"), Element::label("hình")]),
        2 => Element::text_input(TextInput::new(format!("ô {i}"), |_| did("gõ", 0))).with_key("f"),
        3 => Element::scroll_view(vec![
            Element::label("trong hàng"),
            Element::button("sâu", did("sâu", i)),
            Element::label("nữa"),
        ])
        .height(Length::Fixed(24.0)),
        4 => Element::rich_text(RichText::new([
            TextRun::new("một "),
            TextRun::new("hai").bold(),
        ])),
        _ => {
            return VirtualRow::Item {
                item: ListItem::new(key, format!("Mục {i}"), did("chọn", i)),
                header: None,
            };
        }
    };
    VirtualRow::content(key, content)
}

impl Rows {
    fn random(rng: &mut Rng) -> Self {
        Self {
            total: [0, 3, 40, 1_000][rng.below(4)],
            height: 28.0 + rng.below(12) as f32 * 1.5,
            estimated: rng.chance(12),
            salt: rng.below(7),
        }
    }

    fn list(&self, cells: bool) -> VirtualList<Msg> {
        let (salt, height) = (self.salt, self.height);
        let height = if self.estimated {
            RowHeight::Estimated(height)
        } else {
            RowHeight::Fixed(height)
        };
        VirtualList::new(
            self.total,
            height,
            |i| Key::new(format!("r{i}")),
            move |i| {
                if cells {
                    let cells = [format!("a{i}"), String::new()];
                    let button = Element::button("x", did("ô", i));
                    VirtualRow::Cells(
                        TableRow::new(format!("r{i}"), cells, did("chọn", i)).widget(1, button),
                    )
                } else {
                    row(i, salt)
                }
            },
        )
        .overscan(1 + salt % 3)
    }
}

impl Spec {
    fn random(rng: &mut Rng, depth: usize) -> Self {
        let n = rng.below(1_000);
        let leaf = depth >= 4 || rng.chance(35);
        if leaf {
            return match rng.below(7) {
                0 => Self::Label(n),
                1 => Self::Wrapped(n),
                2 => Self::Button(n),
                3 => Self::Check(n),
                4 => Self::Field(n),
                5 => Self::Rich(n),
                _ => Self::Canvas(n),
            };
        }
        let height = 60.0 + rng.below(160) as f32 * 0.75;
        match rng.below(12) {
            0..=1 => Self::Column(Self::some(rng, depth)),
            2 => Self::Row(Self::some(rng, depth)),
            3 => Self::Panel(Self::some(rng, depth)),
            4..=5 => Self::Scroll(height, rng.chance(20), Self::some(rng, depth)),
            6 => Self::ScrollRow(Self::some(rng, depth)),
            7 => Self::Split(Self::some(rng, depth)),
            8 => Self::Table(height, Rows::random(rng)),
            _ => Self::List(height, Rows::random(rng)),
        }
    }

    fn some(rng: &mut Rng, depth: usize) -> Vec<Self> {
        (0..1 + rng.below(4))
            .map(|_| Self::random(rng, depth + 1))
            .collect()
    }

    fn all(specs: &[Self]) -> Vec<Element<Msg>> {
        let keyed = |(i, spec): (usize, &Self)| {
            let element = spec.element();
            if i % 2 == 0 {
                element.with_key(format!("k{i}"))
            } else {
                element
            }
        };
        specs.iter().enumerate().map(keyed).collect()
    }

    fn element(&self) -> Element<Msg> {
        match self {
            Self::Label(n) => Element::label(format!("nhãn {n}")).tooltip("chú thích"),
            Self::Wrapped(n) => {
                Element::label(format!("nhãn {n} dài phải xuống vài dòng khi cột hẹp")).wrap(true)
            }
            Self::Button(n) => Element::button(format!("nút {n}"), did("nút", *n))
                .on_context_menu(|_| did("menu", 0)),
            Self::Check(n) => Element::checkbox(Checkbox::new("chọn", n % 2 == 0, did("ô", *n))),
            Self::Field(n) => {
                Element::text_input(TextInput::new(format!("chữ {n}"), |_| did("gõ", 0)))
            }
            Self::Rich(n) => Element::rich_text(RichText::new([
                TextRun::new(format!("đoạn {n} ")),
                TextRun::new("chữ đậm đủ dài để ngắt dòng").bold(),
            ])),
            Self::Canvas(n) => canvas(*n),
            Self::Column(of) => Element::column(Self::all(of)).gap(3.0),
            Self::Row(of) => Element::row(Self::all(of)),
            Self::Panel(of) => Element::panel(Self::all(of)),
            Self::Scroll(height, follow, of) => Element::scroll_view(Self::all(of))
                .height(Length::Fixed(*height))
                .focusable(true)
                .follow_end(*follow)
                .on_end_change(|end| did("cuối", usize::from(end))),
            Self::ScrollRow(of) => Element::scroll_row(Self::all(of)).width(Length::Fixed(150.0)),
            Self::Split(of) => {
                let panes = Self::all(of).into_iter().map(|e| Pane::fill(e, 1.0));
                Element::split_pane(SplitPane::row(panes.collect(), |_| did("chia", 0)))
                    .height(Length::Fixed(140.0))
            }
            Self::List(height, rows) => Element::scroll_view(vec![
                Element::label("đầu"),
                Element::virtual_list(rows.list(false)).with_key("list"),
                Element::button("cuối", did("cuối", 9)),
            ])
            .height(Length::Fixed(*height)),
            Self::Table(height, rows) => {
                let columns = vec![
                    TableColumn::fill("Tên", 1.0),
                    TableColumn::fixed("Nút", 60.0),
                ];
                Element::table(Table::new(columns, rows.list(true), |_| did("cột", 0)))
                    .height(Length::Fixed(*height))
            }
        }
    }
}

impl Scene {
    fn random(rng: &mut Rng) -> Self {
        // Luôn có ít nhất một danh sách.
        let mut root = Spec::some(rng, 0);
        let height = 90.0 + rng.below(100) as f32;
        root.insert(
            rng.below(root.len() + 1),
            Spec::List(height, Rows::random(rng)),
        );
        Self {
            root,
            modal: rng.chance(10).then(|| Spec::some(rng, 1)),
            popup: rng.chance(8),
        }
    }

    fn element(&self) -> Element<Msg> {
        let main = Element::column(Spec::all(&self.root)).with_key("main");
        let mut layers = vec![main.fill()];
        if let Some(modal) = &self.modal {
            let content = Element::panel(Spec::all(modal));
            layers.push(Element::modal(
                Modal::new(content).on_dismiss(did("đóng", 0)),
            ));
        }
        if self.popup {
            let content = Element::panel(vec![Element::button("trong", did("trong", 0))]);
            layers.push(Element::popup(Popup::new(
                Anchor::Widget(Key::new("k0")),
                content,
            )));
        }
        Element::stack(layers)
    }
}

struct Page {
    scene: Scene,
    log: Vec<String>,
}

impl Ui for Page {
    type Msg = Msg;

    fn update(&mut self, _: Msg) {}

    fn on_message(&mut self, msg: Msg, cx: &mut UiCx<'_>) {
        match msg {
            Msg::Set(scene) => self.scene = *scene,
            Msg::End(id) => {
                cx.scroll_to_end(&id);
            }
            Msg::Show(id) => cx.scroll_into_view(&id),
            // Không xin dựng lại: khung cuộn sau đó vẫn chỉ là khung cuộn.
            Msg::Did(what) => {
                self.log.push(what);
                return;
            }
        }
        cx.request_redraw();
    }

    fn view(&self) -> Element<Msg> {
        self.scene.element()
    }
}

/// Hai app cùng kịch bản. Thứ tự: đường thường, đáp án.
struct Pair {
    apps: [UiApp<Page>; 2],
    hosts: [FakeHost; 2],
    /// Số khung mà đường thường chỉ layout một phần cây; và trong đó số khung có số hàng đổi.
    partial: usize,
    resized: usize,
    nodes: usize,
}

impl Pair {
    fn new(scene: &Scene) -> Self {
        let app = || {
            UiApp::new(Page {
                scene: scene.clone(),
                log: Vec::new(),
            })
        };
        let host = || {
            let mut host = FakeHost::new();
            host.set_accessibility_active(true);
            host
        };
        Self {
            apps: [app(), app().with_full_relayout()],
            hosts: [host(), host()],
            partial: 0,
            resized: 0,
            nodes: 0,
        }
    }

    /// Đưa `event` vào cả hai, rồi vẽ mọi khung chúng xin.
    fn send(&mut self, event: &PlatformEvent, ctx: &str) {
        for (app, host) in self.apps.iter_mut().zip(&mut self.hosts) {
            app.handle(event.clone(), host);
        }
        self.settle(ctx);
    }

    fn post(&mut self, msg: &Msg, ctx: &str) {
        for (app, host) in self.apps.iter_mut().zip(&mut self.hosts) {
            app.post(app.last_scope(), [msg.clone()], host);
        }
        self.settle(ctx);
    }

    fn settle(&mut self, ctx: &str) {
        self.compare(ctx);
        for frame in 0..8 {
            let asked = self.hosts.each_mut().map(FakeHost::take_redraw_request);
            assert_eq!(asked[0], asked[1], "{ctx}: xin khung");
            if !asked[0] {
                return;
            }
            for (app, host) in self.apps.iter_mut().zip(&mut self.hosts) {
                app.handle(PlatformEvent::RedrawRequested, host);
            }
            let ctx = format!("{ctx} khung {frame}");
            self.count();
            self.compare(&ctx);
        }
    }

    fn count(&mut self) {
        let app = &self.apps[0];
        let (stats, nodes) = (app.frame_stats(), app.layout().len());
        if stats.layout_passes == 1 && stats.nodes_laid_out < nodes as u64 {
            self.partial += 1;
            self.resized += usize::from(nodes != self.nodes);
        }
        self.nodes = nodes;
    }

    fn compare(&mut self, ctx: &str) {
        let [part, full] = &self.apps;
        assert_eq!(
            part.layout().nodes(),
            full.layout().nodes(),
            "{ctx}: nút của layout"
        );
        assert_eq!(part.layout(), full.layout(), "{ctx}: layout");
        assert_eq!(part.index.dump(), full.index.dump(), "{ctx}: chỉ mục");
        let (runtime, answer) = (part.runtime(), full.runtime());
        assert_eq!(
            runtime.fingerprint(),
            answer.fingerprint(),
            "{ctx}: runtime"
        );
        runtime
            .check_nodes()
            .unwrap_or_else(|e| panic!("{ctx}: {e}"));
        assert_eq!(part.app().log, full.app().log, "{ctx}: thông điệp");
        let stats = |app: &UiApp<Page>| UiFrameStats {
            nodes_laid_out: 0,
            ..app.frame_stats()
        };
        assert_eq!(stats(part), stats(full), "{ctx}: bộ đếm");
        let errors = [part, full].map(|app| format!("{:?}", app.last_error()));
        assert_eq!(errors[0], errors[1], "{ctx}: lỗi");
        let drawn = self.hosts.each_mut().map(FakeHost::take_draw);
        assert_eq!(drawn[0], drawn[1], "{ctx}: danh sách vẽ");
        let [tree, answer] = self.hosts.each_ref().map(FakeHost::accessibility_tree);
        assert_eq!(tree, answer, "{ctx}: cây trợ năng");
    }

    /// Điểm giữa một nút bất kỳ thấy được; không có thì một điểm bất kỳ.
    fn point(&self, rng: &mut Rng) -> Point {
        let nodes = self.apps[0].layout().nodes();
        let rect = nodes[rng.below(nodes.len())].rect;
        let at = Point::new(
            rect.origin.x + rect.size.width / 2.0,
            rect.origin.y + rect.size.height / 2.0,
        );
        if (0.0..WINDOW.width).contains(&at.x) && (0.0..WINDOW.height).contains(&at.y) {
            at
        } else {
            Point::new(rng.below(320) as f32, rng.below(480) as f32)
        }
    }

    /// Điểm trong một vùng cuộn thấy được bất kỳ.
    fn scroller(&self, rng: &mut Rng) -> Option<(WidgetId, Point, Option<Rect>)> {
        let nodes = self.apps[0].layout().nodes().iter();
        let areas: Vec<_> = nodes
            .filter(|node| node.scroll.is_some_and(|scroll| scroll.max_offset > 0.0))
            .collect();
        let node = areas.get(rng.below(areas.len()))?;
        let at = Point::new(node.rect.origin.x + 5.0, node.rect.origin.y + 5.0);
        Some((node.id.clone(), at, node.scroll?.thumb))
    }
}

const WINDOW: Size = Size::new(360.0, 520.0);

fn button(state: ButtonState, at: Point) -> PlatformEvent {
    PlatformEvent::pointer_button(PointerButton::Primary, state, at)
}

fn step(pair: &mut Pair, scene: &mut Scene, rng: &mut Rng, ctx: &str) {
    match rng.below(20) {
        0..=9 => {
            let Some((_, at, _)) = pair.scroller(rng) else {
                return;
            };
            let at = if rng.chance(25) { pair.point(rng) } else { at };
            let lines = [-0.3, -1.0, -3.0, -12.0, -400.0, 0.3, 2.0, 5.0, 400.0][rng.below(9)];
            let x = if rng.chance(25) { lines } else { 0.0 };
            pair.send(
                &PlatformEvent::scroll(ScrollDelta::Lines { x, y: lines }, at),
                ctx,
            );
        }
        10 => {
            let Some((_, _, Some(thumb))) = pair.scroller(rng) else {
                return;
            };
            let at = Point::new(thumb.origin.x + 1.0, thumb.origin.y + 1.0);
            pair.send(&PlatformEvent::pointer_moved(at), ctx);
            pair.send(&button(ButtonState::Pressed, at), ctx);
            for _ in 0..3 {
                let to = Point::new(at.x, at.y + rng.below(80) as f32 - 20.0);
                pair.send(&PlatformEvent::pointer_moved(to), ctx);
            }
            pair.send(&button(ButtonState::Released, at), ctx);
        }
        11 => {
            // Nhấn rồi kéo ở đâu đó: nút, ô nhập, vạch chia, canvas.
            let (from, to) = (pair.point(rng), pair.point(rng));
            pair.send(&PlatformEvent::pointer_moved(from), ctx);
            pair.send(&button(ButtonState::Pressed, from), ctx);
            pair.send(&PlatformEvent::pointer_moved(to), ctx);
            pair.send(&button(ButtonState::Released, to), ctx);
        }
        12..=13 => pair.send(&PlatformEvent::pointer_moved(pair.point(rng)), ctx),
        14..=15 => {
            let keys = [
                NamedKey::Tab,
                NamedKey::Tab,
                NamedKey::ArrowDown,
                NamedKey::PageDown,
                NamedKey::End,
                NamedKey::Home,
            ];
            let key = keys[rng.below(keys.len())];
            for state in [ButtonState::Pressed, ButtonState::Released] {
                let event =
                    PlatformEvent::key(InputKey::Named(key), state, false, Modifiers::default());
                pair.send(&event, ctx);
            }
        }
        16 => {
            if let Some((id, _, _)) = pair.scroller(rng) {
                pair.post(&Msg::End(id), ctx);
            }
        }
        17 => {
            let nodes = pair.apps[0].layout().nodes();
            let id = nodes[rng.below(nodes.len())].id.clone();
            pair.post(&Msg::Show(id), ctx);
        }
        18 => {
            let at = rng.below(scene.root.len());
            match rng.below(4) {
                0 => scene.root[at] = Spec::random(rng, 1),
                1 => scene.root.insert(at, Spec::random(rng, 1)),
                2 => scene.popup = !scene.popup,
                _ => scene.modal = rng.chance(50).then(|| Spec::some(rng, 1)),
            }
            pair.post(&Msg::Set(Box::new(scene.clone())), ctx);
        }
        _ => {
            let size = Size::new(
                WINDOW.width - rng.below(60) as f32,
                WINDOW.height - rng.below(90) as f32,
            );
            let scale = [1.0, 1.25, 1.5, 2.0][rng.below(4)];
            pair.send(&PlatformEvent::resized(size, scale), ctx);
        }
    }
}

/// Chạy 15 hạt từ `first`. Chia bốn test để chúng chạy song song.
fn run(first: u64) {
    let (mut partial, mut resized) = (0, 0);
    for seed in first..first + 15 {
        let mut rng = Rng(0x5C20_1100 + seed);
        let mut scene = Scene::random(&mut rng);
        let mut pair = Pair::new(&scene);
        let ctx = format!("hạt {seed} đầu");
        pair.send(&PlatformEvent::resized(WINDOW, 1.0), &ctx);
        let tree = pair.hosts[0].accessibility_tree();
        assert!(tree.is_some(), "{ctx}: có cây trợ năng");
        for at in 0..60 {
            let ctx = format!("hạt {seed} bước {at}");
            step(&mut pair, &mut scene, &mut rng, &ctx);
        }
        partial += pair.partial;
        resized += pair.resized;
    }
    println!("{partial} khung từng phần, {resized} khung trong đó đổi số nút");
    // Kịch bản có đi qua đường từng phần, kể cả khi số nút đổi.
    assert!(partial >= 30, "{partial} khung layout từng phần");
    assert!(resized >= 5, "{resized} khung đổi số nút");
}

#[test]
fn partial_scroll_frames_match_the_whole_tree_on_random_trees_a() {
    run(0);
}

#[test]
fn partial_scroll_frames_match_the_whole_tree_on_random_trees_b() {
    run(15);
}

#[test]
fn partial_scroll_frames_match_the_whole_tree_on_random_trees_c() {
    run(30);
}

#[test]
fn partial_scroll_frames_match_the_whole_tree_on_random_trees_d() {
    run(45);
}

/// Cửa sổ có `outside` nhãn ngoài danh sách.
fn log(outside: usize) -> Scene {
    let mut root = vec![Spec::Table(
        200.0,
        Rows {
            total: 1_000,
            height: 28.0,
            estimated: false,
            salt: 0,
        },
    )];
    root.extend((0..outside).map(Spec::Label));
    Scene {
        root,
        modal: None,
        popup: false,
    }
}

#[test]
fn scrolling_to_new_rows_lays_out_only_the_scroll_area() {
    let laid_out = |outside: usize| {
        let mut pair = Pair::new(&log(outside));
        pair.send(&PlatformEvent::resized(WINDOW, 1.0), "đầu");
        // Xa hơn các hàng của khung đầu, dựng cho cả chiều cao cửa sổ.
        let wheel = ScrollDelta::Lines { x: 0.0, y: -60.0 };
        pair.send(
            &PlatformEvent::scroll(wheel, Point::new(20.0, 100.0)),
            "lăn",
        );
        let stats = pair.apps[0].frame_stats();
        assert!(stats.node_allocs > 0, "có hàng mới: {stats:?}");
        assert_eq!((stats.applies, stats.layout_passes), (1, 1), "{stats:?}");
        stats.nodes_laid_out
    };
    let few = laid_out(5);
    assert!(few > 0);
    assert_eq!(laid_out(500), few, "không phụ thuộc phần ngoài danh sách");
}
