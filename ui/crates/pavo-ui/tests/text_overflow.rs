//! `Element::text_overflow` và `TableCell::text_overflow`: cắt đuôi hay cắt đầu bằng "…" theo số đo của host, ở ranh giới
//! grapheme, chỉ đổi phần vẽ (trình đọc màn hình đọc đủ chữ), và không đo lại khi không có gì đổi.
//!
//! Thuần CPU: chữ thân cỡ 14, mỗi ký tự (code point) rộng 7 dp.

use std::cell::RefCell;
use std::rc::Rc;

use pavo_ui::components::{Element, TextOverflow};
use pavo_ui::engine::accessibility::AccessRole;
use pavo_ui::engine::display_list::{DisplayList, Primitive, TextPrimitive};
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::text::TextStyle;
use pavo_ui::id::Key;
use pavo_ui::layouts::{Align, FixedAdvanceMeasure, Length, TextMeasure};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::themes::Theme;
use pavo_ui::widgets::table::{Table, TableCell, TableColumn, TableRow};
use pavo_ui::widgets::tabs::{Tab, TabBar};
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

type El = Element<()>;
type Asked = Rc<RefCell<Vec<String>>>;

const ADVANCE: f32 = 7.0;
const PATH: &str = "/home/an/projects/report.pdf";
const ALL: [TextOverflow; 3] = [
    TextOverflow::Plain,
    TextOverflow::Ellipsis,
    TextOverflow::EllipsisStart,
];

/// Bản đo ghi lại mọi chuỗi được hỏi.
struct Recorder(Asked);

impl TextMeasure for Recorder {
    fn measure(&mut self, text: &str, style: &TextStyle) -> Size {
        self.0.borrow_mut().push(text.to_owned());
        FixedAdvanceMeasure::new(0.5).measure(text, style)
    }
}

struct App<F>(F);

impl<F: Fn() -> El> Ui for App<F> {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> El {
        (self.0)()
    }

    fn theme(&self) -> Theme {
        Theme::light()
    }
}

fn start<F: Fn() -> El>(view: F) -> (Harness<App<F>>, Asked) {
    let asked = Asked::default();
    let h = Harness::builder(App(view), Size::new(400.0, 300.0))
        .measure(Recorder(Rc::clone(&asked)))
        .accessibility(true)
        .start();
    (h, asked)
}

fn texts_into(list: &DisplayList, out: &mut Vec<TextPrimitive>) {
    for p in list.iter() {
        match p {
            Primitive::Clip(group) => texts_into(group.content(), out),
            Primitive::Text(t) => out.push(t.clone()),
            _ => {}
        }
    }
}

fn painted<F: Fn() -> El>(view: F) -> Vec<String> {
    let mut all = Vec::new();
    texts_into(start(view).0.render(), &mut all);
    all.into_iter().map(|t| t.text).collect()
}

/// Nhãn rộng đúng `cells` ký tự.
fn label(text: &str, overflow: TextOverflow, cells: f32) -> El {
    let label = El::label(text)
        .text_overflow(overflow)
        .width(Length::Fixed(cells * ADVANCE));
    El::row(vec![label])
}

#[test]
fn a_label_keeps_its_start_or_its_end() {
    let shown = |overflow| painted(|| label(PATH, overflow, 12.0));
    assert_eq!(shown(TextOverflow::Ellipsis), ["/home/an/pr…"]);
    assert_eq!(shown(TextOverflow::EllipsisStart), ["…/report.pdf"]);
}

#[test]
fn a_label_that_fits_or_is_plain_is_drawn_whole() {
    for overflow in ALL {
        assert_eq!(painted(|| label("abcd", overflow, 4.0)), ["abcd"]);
        assert_eq!(
            painted(|| El::column(vec![El::label("abc").text_overflow(overflow)])),
            ["abc"]
        );
    }
    assert_eq!(painted(|| label(PATH, TextOverflow::Plain, 5.0)), [PATH]);
}

/// Ở mọi bề rộng: phần còn lại là các cụm nguyên vẹn, và nhiều cụm nhất còn vừa.
#[test]
fn a_cut_never_splits_a_character() {
    let clusters = [
        "T",
        "i",
        "e\u{302}\u{301}",
        "n",
        "g",
        " ",
        "V",
        "i",
        "e\u{323}\u{302}",
        "t",
        "👩‍👩‍👧‍👦",
        "🇻🇳",
        "👍🏽",
        "ệ",
        "x",
    ];
    let text = clusters.concat();
    let total = text.chars().count();
    let wide = |s: &str| s.chars().count();
    for cells in 1..total {
        let cut = |overflow| {
            let shown = painted(|| label(&text, overflow, cells as f32));
            assert_eq!(shown.len(), 1, "{cells}: {shown:?}");
            shown.into_iter().next().unwrap()
        };
        let head = (0..=clusters.len())
            .map(|k| format!("{}…", clusters[..k].concat()))
            .rfind(|s| wide(s) <= cells);
        assert_eq!(Some(cut(TextOverflow::Ellipsis)), head, "{cells}");
        let tail = (0..=clusters.len())
            .map(|k| format!("…{}", clusters[k..].concat()))
            .find(|s| wide(s) <= cells);
        assert_eq!(Some(cut(TextOverflow::EllipsisStart)), tail, "{cells}");
    }
}

#[test]
fn nothing_is_drawn_where_not_even_the_mark_fits() {
    for overflow in [TextOverflow::Ellipsis, TextOverflow::EllipsisStart] {
        assert!(painted(|| label("abcd", overflow, 0.5)).is_empty());
    }
}

/// Nhãn và nút bật "…" co theo cột (không `Stretch`), không bật thì tràn như trước.
#[test]
fn a_label_and_a_button_shrink_to_their_column() {
    let long = "a".repeat(40);
    let build = |overflow| {
        El::row(vec![
            El::column(vec![
                El::label(long.as_str()).text_overflow(overflow),
                El::button(long.as_str(), ()).text_overflow(overflow),
            ])
            .align(Align::Start)
            .width(Length::Fixed(20.0 * ADVANCE)),
        ])
    };
    assert_eq!(
        painted(|| build(TextOverflow::Plain)),
        [long.as_str(), long.as_str()]
    );
    let shown = painted(|| build(TextOverflow::Ellipsis));
    assert_eq!(shown[0], format!("{}…", "a".repeat(19)));
    assert!(shown[1].ends_with('…'), "{shown:?}");
    let (h, _) = start(|| build(TextOverflow::Ellipsis));
    for node in h.layout().nodes().iter().filter(|n| n.depth == 2) {
        assert_eq!(node.rect.size.width, 20.0 * ADVANCE, "{}", node.tag);
    }
}

#[test]
fn tabs_shorten_their_labels() {
    let build = |overflow| {
        let tabs = vec![Tab::new("a", PATH, ()), Tab::new("b", "ngắn", ())];
        El::tab_bar(TabBar::new(tabs).tab_width(100.0, 100.0)).text_overflow(overflow)
    };
    assert_eq!(painted(|| build(TextOverflow::Plain)), [PATH, "ngắn"]);
    let end = painted(|| build(TextOverflow::Ellipsis));
    assert!(
        end[0].starts_with("/home") && end[0].ends_with('…'),
        "{end:?}"
    );
    assert_eq!(end[1], "ngắn");
    let start = painted(|| build(TextOverflow::EllipsisStart));
    assert!(
        start[0].starts_with('…') && start[0].ends_with("report.pdf"),
        "{start:?}"
    );
}

/// Ô bảng: chỉ ô bật mới có "…", cả ở cột căn phải; ô vừa thì giữ nguyên.
#[test]
fn table_cells_shorten_their_text() {
    let build = || {
        let rows = VirtualList::new(
            1,
            RowHeight::Fixed(36.0),
            |i| Key::new(format!("r{i}")),
            |i| {
                let cells = [
                    TableCell::new(PATH),
                    TableCell::new(PATH).text_overflow(TextOverflow::Ellipsis),
                    TableCell::new(PATH).text_overflow(TextOverflow::EllipsisStart),
                    TableCell::new("vừa").text_overflow(TextOverflow::Ellipsis),
                ];
                VirtualRow::Cells(TableRow::new(format!("r{i}"), cells, ()))
            },
        );
        let columns = vec![
            TableColumn::fixed("", 96.0),
            TableColumn::fixed("", 96.0),
            TableColumn::fixed("", 96.0).align_end(),
            TableColumn::fixed("", 96.0).align_end(),
        ];
        El::table(Table::new(columns, rows, |_| ()))
    };
    let shown = painted(build);
    let [plain, end, start, fits] = &shown[shown.len() - 4..] else {
        panic!("{shown:?}");
    };
    assert!(PATH.starts_with(plain.as_str()), "{plain}");
    let head = end.strip_suffix('…').expect("cắt đuôi");
    assert!(
        PATH.starts_with(head) && head.len() >= plain.len() - 2,
        "{end}"
    );
    let tail = start.strip_prefix('…').expect("cắt đầu");
    assert!(
        PATH.ends_with(tail) && tail.len() >= plain.len() - 2,
        "{start}"
    );
    assert_eq!(fits, "vừa");
}

#[test]
fn a_screen_reader_reads_the_whole_text() {
    let (h, _) = start(|| {
        El::column(vec![
            label(PATH, TextOverflow::EllipsisStart, 8.0),
            El::button(PATH, ())
                .text_overflow(TextOverflow::Ellipsis)
                .width(Length::Fixed(80.0)),
        ])
    });
    for role in [AccessRole::Label, AccessRole::Button] {
        assert!(h.accessible(role, PATH).is_some(), "{role:?}");
    }
}

/// Chữ xuống dòng và chữ có dấu xuống dòng vẽ như khi không bật.
#[test]
fn wrapped_labels_and_line_breaks_stay_whole() {
    let two = "một dòng dài\nhai dòng dài";
    assert_eq!(painted(|| label(two, TextOverflow::Ellipsis, 5.0)), [two]);
    let wrapped = || {
        El::row(vec![
            El::label(PATH)
                .wrap(true)
                .text_overflow(TextOverflow::Ellipsis)
                .width(Length::Fixed(50.0)),
        ])
    };
    assert_eq!(painted(wrapped), [PATH]);
}

/// Khung vẽ lại mà không có gì đổi: nhãn thường không đo gì, nhãn đã cắt dùng lại kết quả.
#[test]
fn a_repeated_frame_measures_nothing() {
    for overflow in ALL {
        let (mut h, asked) = start(|| label(PATH, overflow, 12.0));
        h.render();
        asked.borrow_mut().clear();
        h.render();
        assert!(
            asked.borrow().is_empty(),
            "{overflow:?}: {:?}",
            asked.borrow()
        );
    }
}

/// Số lần đo để cắt một chuỗi dài không theo độ dài của nó.
#[test]
fn a_long_text_takes_few_measurements() {
    let long = "a".repeat(20_000);
    let (_h, asked) = start(|| label(&long, TextOverflow::Ellipsis, 12.0));
    let cuts = asked.borrow().iter().filter(|t| t.ends_with('…')).count();
    assert!((1..=20).contains(&cuts), "{cuts}");
}
