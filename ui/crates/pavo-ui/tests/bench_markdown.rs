//! Bench của Markdown: đọc 1 MB, và thời gian của một mẩu chữ mới trong cuộc trò chuyện 2000 tin (vài tin 30 KB) với hệ chữ thật.
//!
//! Một mẫu của cuộc trò chuyện là cả đường đi: `push_str`, `view`, dàn chữ, vẽ ra danh sách lệnh. Không có GPU.
//!
//! Thời gian chỉ được in, không assert. Chạy:
//! `cargo test --release -p pavo-ui --test bench_markdown -- --ignored --nocapture`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use pavo_ui::components::Element;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::text::TextSystem;
use pavo_ui::layouts::Length;
use pavo_ui::runtime::Ui;
use pavo_ui::testing::Harness;
use pavo_ui::widgets::markdown::Markdown;
use pavo_ui::widgets::virtual_list::{RowHeight, VirtualList, VirtualRow};

const FONT: &[u8] = include_bytes!("../examples/gallery_render/fonts/BeVietnamPro-Regular.ttf");

/// Một câu trả lời khoảng 600 byte, có đủ loại khối.
const REPLY: &str = "## Cách chạy\n\nMở **cửa sổ lệnh** rồi chạy `cargo test`. Xem thêm [hướng dẫn](docs/GUIDE.md#chay) và \
    *ghi chú* ở cuối trang, vì có vài bước khác nhau giữa các hệ điều hành.\n\n- Cài bộ công cụ\n- Tải mã nguồn\n  1. nhánh chính\n  \
    2. nhánh thử\n\n```rust\nfn main() {\n    println!(\"Xin chào\");\n}\n```\n\n| Hệ | Lệnh |\n|---|---|\n| Linux | `make` |\n| \
    Windows | `nmake` |\n\n> Lần đầu chạy có thể mất vài phút.\n\n";

fn long_reply() -> String {
    REPLY.repeat(30 * 1024 / REPLY.len())
}

#[derive(Clone)]
enum Msg {
    Part(&'static str),
    Link,
}

struct Chat {
    messages: Arc<Vec<Markdown>>,
}

impl Ui for Chat {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        if let Msg::Part(part) = msg {
            let messages = Arc::make_mut(&mut self.messages);
            messages.last_mut().expect("có tin").push_str(part);
        }
    }

    fn view(&self) -> Element<Msg> {
        let messages = Arc::clone(&self.messages);
        let list = VirtualList::new(
            messages.len(),
            RowHeight::Estimated(300.0),
            |i| format!("m{i}").into(),
            move |i| {
                let text = Element::markdown(&messages[i], |_| Msg::Link);
                VirtualRow::content(format!("m{i}"), text)
            },
        );
        Element::scroll_view(vec![Element::virtual_list(list).with_key("list")])
            .with_key("area")
            .follow_end(true)
            .height(Length::Fill(1.0))
    }
}

/// `count` tin, cứ 400 tin có một tin 30 KB; tin cuối là `last`.
fn messages(count: usize, last: &str) -> Vec<Markdown> {
    let long = long_reply();
    let mut all: Vec<Markdown> = (1..count)
        .map(|i| Markdown::new(if i % 400 == 7 { long.as_str() } else { REPLY }))
        .collect();
    all.push(Markdown::new(last));
    all
}

/// Thời gian của từng mẩu chữ, đã sắp xếp.
fn parts(count: usize, last: &str, samples: usize) -> Vec<Duration> {
    let app = Chat {
        messages: Arc::new(messages(count, last)),
    };
    let text = TextSystem::with_font_data(FONT.to_vec()).expect("phông");
    let mut h = Harness::builder(app, Size::new(600.0, 800.0))
        .measure(text)
        .start();
    let mut times = Vec::with_capacity(samples);
    for i in 0..samples + 20 {
        let views = h.view_count();
        let t = Instant::now();
        h.post([Msg::Part(if i % 12 == 11 {
            " xong.\n\n"
        } else {
            " chữ"
        })]);
        let time = t.elapsed();
        assert_eq!(h.view_count() - views, 1, "một mẩu là một view");
        assert_eq!(h.ui_app().last_error(), None);
        if i >= 20 {
            times.push(time);
        }
    }
    times.sort();
    times
}

fn print(name: &str, times: &[Duration]) {
    let at = |q: usize| times[(times.len() * q / 100).min(times.len() - 1)];
    println!("markdown {name}: p50 {:?} p95 {:?}", at(50), at(95));
}

/// Cách lấy mẫu của bench trên ít mẫu.
#[test]
fn samples_are_one_view_each() {
    assert_eq!(parts(20, REPLY, 3).len(), 3);
}

#[test]
#[ignore = "bench: chạy với --release --ignored --nocapture"]
fn bench_markdown() {
    const MB: usize = 1024 * 1024;
    let inputs = [
        ("trả lời", REPLY),
        ("dấu mở ngoặc", "["),
        ("ngoặc và dấu nhấn", "*a_ [**b](`"),
        ("trích dẫn lồng", "> "),
        ("danh sách", "- a\n"),
        ("bảng", "| a | b |\n|---|---|\n"),
    ];
    for (name, part) in inputs {
        for size in [MB / 4, MB] {
            let text = part.repeat(size / part.len());
            let t = Instant::now();
            let read = Markdown::new(text);
            println!("markdown đọc {} KB {name}: {:?}", size / 1024, t.elapsed());
            drop(read);
        }
    }

    let t = Instant::now();
    let all = messages(2000, REPLY);
    println!("markdown đọc 2000 tin: {:?}", t.elapsed());
    let t = Instant::now();
    let copy = all.clone();
    println!("markdown chép 2000 tin: {:?}", t.elapsed());
    drop((all, copy));
}

/// Mẫu ngẫu nhiên lặp lại: in các mẫu mà văn bản dài gấp 8 lâu hơn nhiều nhất. Gần 8 là tuyến tính, gần 64 là bình phương.
#[test]
#[ignore = "bench: chạy với --release --ignored --nocapture"]
fn bench_markdown_random_units() {
    const PARTS: &str = "**·*·_·`·``·```·\\·[·]·](·(·)·![·<·>·> ·- ·1. ·\n·\n\n·  \n·  ·    ·\t·#·=·-·|·|-·a·đ·http://·<a:·\"·:";
    let parts: Vec<&str> = PARTS.split('·').collect();
    let mut seed = 1_u32;
    let mut below = |end: usize| {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
        (seed >> 16) as usize % end
    };
    let mut slowest: Vec<(f64, Duration, String)> = (0..400)
        .map(|_| {
            let count = below(5) + 1;
            let unit: String = (0..count).map(|_| parts[below(parts.len())]).collect();
            let time = |size: usize| {
                let text = unit.repeat(size / unit.len());
                let t = Instant::now();
                std::hint::black_box(Markdown::new(text));
                t.elapsed()
            };
            let (short, long) = (time(32 * 1024), time(256 * 1024));
            (long.as_secs_f64() / short.as_secs_f64(), long, unit)
        })
        .collect();
    slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (ratio, long, unit) in &slowest[..8] {
        println!("markdown mẫu {unit:?}: gấp {ratio:.1}, 256 KB {long:?}");
    }
    let longest = slowest.iter().max_by_key(|(_, long, _)| *long);
    println!("markdown mẫu lâu nhất: {longest:?}");
}

/// Một mẩu chữ mới: phần của bộ đọc, và cả khung.
#[test]
#[ignore = "bench: chạy với --release --ignored --nocapture"]
fn bench_markdown_parts() {
    let long = long_reply();
    for (name, text) in [
        ("nối vào tin 30 KB", long.clone()),
        (
            "nối vào khối mã 30 KB",
            format!("```\n{long}").replace("```r", "r"),
        ),
    ] {
        let mut value = Markdown::new(text);
        let mut times: Vec<Duration> = (0..400)
            .map(|_| {
                let t = Instant::now();
                value.push_str(" chữ");
                t.elapsed()
            })
            .collect();
        times.sort();
        print(name, &times);
    }

    for count in [100, 2000] {
        print(
            &format!("khung, {count} tin, tin cuối 0,6 KB"),
            &parts(count, REPLY, 200),
        );
        print(
            &format!("khung, {count} tin, tin cuối 30 KB"),
            &parts(count, &long, 200),
        );
    }
}
