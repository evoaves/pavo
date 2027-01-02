//! Test của bộ đọc: kết quả viết thành chữ bằng [`dump`].

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use super::Markdown;
use super::inline::Inline;
use super::parse::{Block, MAX_CELLS, MAX_DEPTH};

/// `<b>`, `<i>`, `<c>`, `<a>` bao các đoạn đậm, nghiêng, mã, liên kết; href theo sau mỗi liên kết trong `{}`.
fn inline(text: &Inline) -> String {
    let mut out = String::new();
    for run in text.rich.runs.iter() {
        let look = run.look;
        let marks = [
            (look.link, "a"),
            (look.weight.is_some(), "b"),
            (look.italic, "i"),
            (look.code, "c"),
        ];
        let on: Vec<&str> = marks.iter().filter(|m| m.0).map(|m| m.1).collect();
        for mark in &on {
            write!(out, "<{mark}>").unwrap();
        }
        out.push_str(&text.rich.text()[run.range.clone()]);
        for mark in on.iter().rev() {
            write!(out, "</{mark}>").unwrap();
        }
        for link in text.links.iter() {
            if link.range.end == run.range.end {
                write!(out, "{{{}}}", link.href).unwrap();
            }
        }
    }
    out.replace('\n', "⏎")
}

fn block(block: &Block) -> String {
    match block {
        Block::Text { level: 0, text } => format!("p({})", inline(text)),
        Block::Text { level, text } => format!("h{level}({})", inline(text)),
        Block::Code { language, text } => {
            format!("code[{language}]({})", text.text().replace('\n', "⏎"))
        }
        Block::List {
            start,
            loose,
            items,
        } => {
            let name = start.map_or("ul".to_owned(), |n| format!("ol{n}"));
            let items: Vec<String> = items.iter().map(all).collect();
            let loose = if *loose { "~" } else { "" };
            format!("{name}{loose}[{}]", items.join(" | "))
        }
        Block::Quote(inside) => format!("quote[{}]", all(inside.iter())),
        Block::Rule => "hr".to_owned(),
        Block::Table(columns) => {
            let columns: Vec<String> = columns
                .iter()
                .map(|column| {
                    let cells: Vec<String> = column.cells.iter().map(inline).collect();
                    format!("{:?}:{}", column.side, cells.join(","))
                })
                .collect();
            format!("table[{}]", columns.join(" | "))
        }
    }
}

fn all<'a>(blocks: impl IntoIterator<Item = &'a Block>) -> String {
    let blocks: Vec<String> = blocks.into_iter().map(block).collect();
    blocks.join(" ")
}

/// `source` là phần đầu của một văn bản còn đang tới.
fn arriving(source: &str) -> Markdown {
    let mut markdown = Markdown::default();
    markdown.push_str(source);
    markdown
}

fn dump(source: &str) -> String {
    all(arriving(source).blocks())
}

/// Chữ theo sau bằng một dòng trống: mọi khối đã đóng.
fn closed(source: &str) -> String {
    dump(&format!("{source}\n\n"))
}

#[test]
fn blocks_of_every_kind() {
    for (source, expected) in [
        ("", ""),
        ("một\nhai", "p(một hai)"),
        ("một\n\nhai", "p(một) p(hai)"),
        ("một  \nhai\\\nba", "p(một⏎hai⏎ba)"),
        ("một\r\n\r\nhai\r\n", "p(một) p(hai)"),
        ("# Một\n###### Sáu ##\n#bảy", "h1(Một) h6(Sáu) p(#bảy)"),
        ("####### bảy", "p(####### bảy)"),
        ("Một\n===\nHai\n---", "h1(Một) h2(Hai)"),
        ("a\n\n---\n\n***\n\n_ _ _\n", "p(a) hr hr hr"),
        ("> a\n> b\nc\n\nd", "quote[p(a b c)] p(d)"),
        ("> a\n>> b", "quote[p(a) quote[p(b)]]"),
        (
            "```rust\nlet a = 1;\n\n\tb\n```\nsau",
            "code[rust](let a = 1;⏎⏎\tb) p(sau)",
        ),
        ("~~~\n```\n~~~", "code[](```)"),
        ("  ```\n  a\n    b\n  ```", "code[](a⏎  b)"),
        ("một ```a``` hai", "p(một <c>a</c> hai)"),
        ("```a``` hai", "p(<c>a</c> hai)"),
    ] {
        assert_eq!(closed(source), expected, "{source:?}");
    }
}

#[test]
fn lists() {
    for (source, expected) in [
        ("- a\n- b", "ul[p(a) | p(b)]"),
        ("* a\n+ b", "ul[p(a)] ul[p(b)]"),
        ("3. a\n4. b", "ol3[p(a) | p(b)]"),
        ("1) a\n2. b", "ol1[p(a)] ol2[p(b)]"),
        ("- a\n\n- b", "ul~[p(a) | p(b)]"),
        (
            "- a\n  - b\n    - c\n- d",
            "ul[p(a) ul[p(b) ul[p(c)]] | p(d)]",
        ),
        ("1. a\n   - b\n2. c", "ol1[p(a) ul[p(b)] | p(c)]"),
        // Hai dấu cách dưới mục số: CommonMark coi là danh sách khác, người viết muốn lồng.
        ("1. a\n  - b\n2. c", "ol1[p(a) ul[p(b)] | p(c)]"),
        ("- a\nb", "ul[p(a b)]"),
        ("- a\n\nb", "ul[p(a)] p(b)"),
        (
            "- a\n\n  ```\n  x\n\n  y\n  ```\n- b",
            "ul~[p(a) code[](x⏎⏎y) | p(b)]",
        ),
        ("a\n- b", "p(a) ul[p(b)]"),
        ("năm\n2026. là năm", "p(năm 2026. là năm)"),
        ("-a", "p(-a)"),
        ("- # a\nb", "ul[h1(a)] p(b)"),
        ("- > a\n  > b", "ul[quote[p(a b)]]"),
        ("- a\n---\nb", "ul[p(a)] hr p(b)"),
        ("\t- a\n\t- b", "ul[p(a) | p(b)]"),
    ] {
        assert_eq!(closed(source), expected, "{source:?}");
    }
}

#[test]
fn tables() {
    for (source, expected) in [
        (
            "| a | b |\n|---|:-:|\n| 1 | **2** |\n| 3 |\n\nx",
            "table[Start:a,1,3 | Center:b,<b>2</b>,] p(x)",
        ),
        ("a | b\n--|--:\n1|2|3", "table[Start:a,1 | End:b,2]"),
        (
            "| a\\|b | `c\\|d` |\n|-|-|",
            "table[Start:a|b | Start:<c>c|d</c>]",
        ),
        ("trước\n| a |\n|---|\n| 1 |", "p(trước) table[Start:a,1]"),
        ("| a | b |\n|---|", "p(| a | b | |---|)"),
        ("| a |\n|---|\n# b", "table[Start:a] h1(b)"),
    ] {
        assert_eq!(closed(source), expected, "{source:?}");
    }
}

#[test]
fn emphasis_and_code() {
    for (source, expected) in [
        ("**a** *b* __c__ _d_", "<b>a</b> <i>b</i> <b>c</b> <i>d</i>"),
        ("***a***", "<b><i>a</i></b>"),
        ("**a *b* c**", "<b>a </b><b><i>b</i></b><b> c</b>"),
        ("*a **b***", "<i>a </i><b><i>b</i></b>"),
        ("a * b * c", "a * b * c"),
        ("ten_bien_dai", "ten_bien_dai"),
        ("2*3*4", "2<i>3</i>4"),
        ("**a", "**a"),
        ("a**", "a**"),
        ("\\*a\\* \\x", "*a* \\x"),
        ("`` a`b `` `*c*`", "<c>a`b</c> <c>*c*</c>"),
        ("`a", "`a"),
        ("**đậm**: tiếp", "<b>đậm</b>: tiếp"),
        // Dấu tách rời (NFD) là một phần của chữ.
        ("**đa\u{323}**m", "<b>đa\u{323}</b>m"),
        ("<br> &amp;", "<br> &amp;"),
    ] {
        assert_eq!(closed(source), format!("p({expected})"), "{source:?}");
    }
}

/// App nhận đúng chuỗi viết trong văn bản.
#[test]
fn links_keep_the_target_as_written() {
    for (source, expected) in [
        ("[a](b)", "<a>a</a>{b}"),
        ("x [**a** b](u) y", "x <a><b>a</b></a><a> b</a>{u} y"),
        (
            "[a](src/lớp%20một.rs#L10)",
            "<a>a</a>{src/lớp%20một.rs#L10}",
        ),
        ("[a](../x_(1).md)", "<a>a</a>{../x_(1).md}"),
        ("[a](<b c> \"tên\")", "<a>a</a>{b c}"),
        ("[a](b\\_c 'tên')", "<a>a</a>{b\\_c}"),
        ("[a](javascript:x)", "<a>a</a>{javascript:x}"),
        ("[](u)", "<a>u</a>{u}"),
        ("[a]() b", "<a>a</a>{} b"),
        ("[a] (b)", "[a] (b)"),
        ("[a](b c)", "[a](b c)"),
        ("[[a]](u)", "<a>[a]</a>{u}"),
        ("[a [b](c)](d)", "[a <a>b</a>{c}](d)"),
        ("![ảnh](x.png)", "ảnh"),
        ("![](x.png)", "x.png"),
        ("[![ảnh](x.png)](u)", "<a>ảnh</a>{u}"),
        (
            "<https://a.vn/x?y=1>",
            "<a>https://a.vn/x?y=1</a>{https://a.vn/x?y=1}",
        ),
        (
            "(https://a.vn/b_(c)).",
            "(<a>https://a.vn/b_(c)</a>{https://a.vn/b_(c)}).",
        ),
        (
            "**https://a.vn**",
            "<a><b>https://a.vn</b></a>{https://a.vn}",
        ),
        (
            "[https://a.vn](https://b.vn)",
            "<a>https://a.vn</a>{https://b.vn}",
        ),
        ("xhttps://a.vn https://", "xhttps://a.vn https://"),
        ("`[a](b)`", "<c>[a](b)</c>"),
    ] {
        assert_eq!(closed(source), format!("p({expected})"), "{source:?}");
    }
}

#[test]
fn unfinished_input_looks_like_what_it_will_be() {
    for (source, expected) in [
        ("**đậm", "p(<b>đậm</b>)"),
        ("**đậm*", "p(<b>đậm</b>)"),
        ("chữ **", "p(chữ )"),
        ("dùng `mã", "p(dùng <c>mã</c>)"),
        ("xem [tệp](src/a", "p(xem tệp)"),
        ("![ảnh](x", "p(ảnh)"),
        ("a * b", "p(a * b)"),
        ("**a**\n\n**b", "p(<b>a</b>) p(<b>b</b>)"),
        ("**a\n\nb", "p(**a) p(b)"),
        ("- **a", "ul[p(<b>a</b>)]"),
        ("```ru", "code[ru]()"),
        ("```rust\nfn", "code[rust](fn)"),
        ("```rust\nfn\n``", "code[rust](fn)"),
        ("chữ\n-", "p(chữ)"),
        ("| a | b |\n|--", "table[Start:a | Start:b]"),
        ("| a | b |\n|--|--|\n| 1", "table[Start:a,1 | Start:b,]"),
    ] {
        assert_eq!(dump(source), expected, "{source:?}");
    }
}

/// Chữ đã đủ thì không đoán gì: dấu không có dấu đóng hiện như đã viết, kể cả ở khối cuối.
#[test]
fn a_complete_text_shows_every_character() {
    for (source, expected) in [
        ("2**10 = 1024", "p(2**10 = 1024)"),
        ("nhận **kwargs", "p(nhận **kwargs)"),
        ("dấu ` là", "p(dấu ` là)"),
        ("mảng[i](x", "p(mảng[i](x)"),
        ("Tổng:\n42", "p(Tổng: 42)"),
        ("Tổng:\n42.", "p(Tổng: 42.)"),
        ("a\n-", "h2(a)"),
        ("a\n\n***", "p(a) hr"),
        ("| a | b |\n|--", "p(| a | b | |--)"),
        ("```\na\n``", "code[](a⏎``)"),
        ("```\na", "code[](a)"),
    ] {
        assert_eq!(all(Markdown::new(source).blocks()), expected, "{source:?}");
    }
}

/// Các ca thường gặp trong câu trả lời, đối chiếu với CommonMark 0.31 và GFM.
#[test]
fn common_cases_read_as_in_commonmark() {
    for (source, expected) in [
        ("_a_b_ __init__.py", "p(<i>a_b</i> <b>init</b>.py)"),
        ("3 * 4 * 5, 3*4", "p(3 * 4 * 5, 3*4)"),
        (
            r"C:\Users\an\tệp.md D:\a\*.rs",
            r"p(C:\Users\an\tệp.md D:\a*.rs)",
        ),
        (r"[a](C:\Users\an\b.md)", r"p(<a>a</a>{C:\Users\an\b.md})"),
        (
            "[a](https://vi.du/b_(c)_(d)) [b](x(y(z)))",
            "p(<a>a</a>{https://vi.du/b_(c)_(d)} <a>b</a>{x(y(z))})",
        ),
        ("a  \nb\\\nc \nd", "p(a⏎b⏎c d)"),
        ("`a  \nb`", "p(<c>a b</c>)"),
        (
            "1. a\n\n    ```sh\n    b\n      c\n    ```\n\n2. d",
            "ol1~[p(a) code[sh](b⏎  c) | p(d)]",
        ),
        (
            "- a\n  ```\n  - b\n\n  c\n  ```\n  d",
            "ul[p(a) code[](- b⏎⏎c) p(d)]",
        ),
        // Tab tới cột chia hết cho bốn, không phải luôn bốn cột.
        ("-\ta\n\n\tb\n-\tc", "ul~[p(a) p(b) | p(c)]"),
        ("1.\ta\n\n\t```\n\tb\n\t```", "ol1~[p(a) code[](b)]"),
        ("10.\ta\n\n    b", "ol10~[p(a) p(b)]"),
        ("- a\n\t- b\n\t\t- c", "ul[p(a) ul[p(b) ul[p(c)]]]"),
    ] {
        assert_eq!(closed(source), expected, "{source:?}");
    }
}

/// Mọi loại khối, chỗ chuyển giữa chúng, và các dấu dễ bị đọc nhầm khi chữ mới tới một nửa.
const SAMPLE: &str = "# Tiêu đề **lớn**\nĐoạn `mã` và *nghiêng*, [tệp](src/a.rs#L1).\nDòng hai  \nhết\n\n\
    1. một\n   - con **đậm**\n\n   ```rust\n   fn a() {}\n   ```\n2. hai\nlười\n\n\n> trích\n> - x\nlười\n\n---\n\
    Setext\n------\na\n| a | b |\n|:--|--:|\n| 1 | `2` |\n| 3 | 4 |\nsau\n\n- x\n\n- y\n\ny\n* z\n\
    ~~~\n``` chưa\n\n~~~\nhttps://a.vn/b. ***cả hai*** hết\r\n\r\n```\nkhông đóng\n\n# a\n";

/// Đẩy dần từng ký tự bằng đọc lại từ đầu, ở mọi tiền tố.
#[test]
fn every_prefix_pushed_is_every_prefix_read() {
    let mut pushed = Markdown::default();
    for (at, c) in SAMPLE.char_indices() {
        pushed.push_str(c.encode_utf8(&mut [0; 4]));
        let prefix = &SAMPLE[..at + c.len_utf8()];
        let read = arriving(prefix);
        assert_eq!(all(pushed.blocks()), all(read.blocks()), "{prefix:?}");
        assert_eq!(pushed, read);
        assert_eq!(pushed.text(), prefix);
    }
}

/// Từ khi dòng rào mở xong tới khi có dòng rào đóng, khối là khối mã với đúng chữ đã tới.
#[test]
fn a_code_block_stays_a_code_block_at_every_prefix() {
    for (intro, body) in [
        (
            "x\n\n```rust\n",
            "# a\n- b\n\n> c | d\n--|--\n`` ` ``\n***\n",
        ),
        ("~~~\n", "```\n[a](b\n**c\n\n"),
        ("````md\n", "```\na\n```\n"),
    ] {
        let mut markdown = Markdown::new(intro);
        let mut shown = 0;
        for c in body.chars() {
            markdown.push_str(c.encode_utf8(&mut [0; 4]));
            let Some(Block::Code { text, .. }) = markdown.blocks().last() else {
                panic!("không còn là khối mã: {:?}", markdown.text());
            };
            let so_far = markdown.text()[intro.len()..].trim_end_matches('\n');
            let missing = so_far.len() - text.text().trim_end_matches('\n').len();
            // Chỉ dòng có thể là rào đóng đang gõ dở mới được giấu.
            assert!(missing <= 4, "{:?}", markdown.text());
            shown = shown.max(text.text().len());
        }
        assert!(shown + 1 >= body.trim_end().len());
        let open = markdown.blocks().len();
        markdown.push_str(if intro.contains("~~~") {
            "~~~\n\nsau"
        } else {
            "````\n\nsau"
        });
        assert_eq!(markdown.blocks().len(), open + 1, "{:?}", markdown.text());
    }
}

/// Số giả ngẫu nhiên, mỗi lần chạy một dãy như nhau.
struct Random(u64);

impl Random {
    fn below(&mut self, end: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % end
    }

    /// Nối tối đa `most` mảnh, lấy từ các mảnh cách nhau bằng `·` trong `parts`.
    fn join(&mut self, parts: &str, most: usize) -> String {
        let parts: Vec<&str> = parts.split('·').collect();
        let count = self.below(most) + 1;
        (0..count).map(|_| parts[self.below(parts.len())]).collect()
    }
}

/// Mọi chữ của các khối, theo thứ tự; kiểm luôn rằng các đoạn phủ kín chữ và liên kết nằm trong chữ.
fn shown(blocks: &[Block], out: &mut String) {
    fn text(text: &Inline, out: &mut String) {
        let whole = text.rich.text();
        let mut end = 0;
        for run in text.rich.runs.iter() {
            assert!(run.range.start == end && run.range.end > end, "{whole:?}");
            end = run.range.end;
            out.push_str(&whole[run.range.clone()]);
        }
        assert_eq!(end, whole.len(), "{whole:?}");
        let mut end = 0;
        for link in text.links.iter() {
            assert!(link.range.start >= end, "{whole:?}");
            assert!(!whole[link.range.clone()].is_empty(), "{whole:?}");
            end = link.range.end;
        }
    }
    for block in blocks {
        match block {
            Block::Text { text: inline, .. } => text(inline, out),
            Block::Code { text, .. } => out.push_str(text.text()),
            Block::List { items, .. } => items.iter().for_each(|item| shown(item, out)),
            Block::Quote(blocks) => shown(blocks, out),
            Block::Rule => {}
            Block::Table(columns) => {
                for cell in columns.iter().flat_map(|column| &column.cells) {
                    text(cell, out);
                }
            }
        }
    }
}

/// Đầu vào ngẫu nhiên, cắt ở chỗ ngẫu nhiên: đẩy từng phần bằng đọc cả một lần, trước và sau khi chữ đã đủ.
#[test]
fn random_text_in_random_parts_is_the_text_read_at_once() {
    const PARTS: &str = "**·*·_·`·```·~~~·\\·[·]·](·(·)·![·<·>·> ·- ·* ·1. ·2) ·\n·\n·\n\n·  \n·\r\n·  ·    ·\t·#·# ·\
        ===·---·|·| a | b |\n·|---|:-:|\n·a·đa\u{323}·b c·https://a.vn/·\"·'·.·42·👍🏽·\u{2028}·\u{0}";
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    for _ in 0..6_000 {
        let source = random.join(PARTS, 40);
        let mut pushed = Markdown::default();
        let mut rest = source.as_str();
        while !rest.is_empty() {
            let cut = random.below(12) + 1;
            let cut = rest.char_indices().nth(cut);
            let cut = cut.map_or(rest.len(), |(at, _)| at);
            pushed.push_str(&rest[..cut]);
            rest = &rest[cut..];
            if random.below(8) == 0 {
                pushed.finish();
            }
        }
        // Đẩy thêm sau khi đã đủ thì lại là chữ đang tới.
        pushed.finish();
        pushed.push_str(".");
        let mut whole = Markdown::default();
        whole.push_str(&source);
        whole.push_str(".");
        assert_eq!(all(pushed.blocks()), all(whole.blocks()), "{source:?}");
        shown(pushed.blocks(), &mut String::new());

        pushed.finish();
        let read = Markdown::new(format!("{source}."));
        assert_eq!(all(pushed.blocks()), all(read.blocks()), "{source:?}");
        shown(pushed.blocks(), &mut String::new());
    }
}

/// Chữ đã đủ: không chữ cái nào của văn bản biến mất, dù các dấu quanh nó thế nào.
#[test]
fn no_letter_of_a_complete_text_is_lost() {
    const PARTS: &str = "**·*·_·`·\\·[·]·![·<·>·> ·- ·* ·\n·\n\n·  \n·    ·\t·#·# ·==·--·a·đ·b c·http·https://a.vn·x·7";
    let letters = |text: &str| -> String { text.chars().filter(|c| c.is_alphanumeric()).collect() };
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    for _ in 0..6_000 {
        // Chữ sau một rào mở là tên ngôn ngữ, không phải nội dung.
        let source = random.join(PARTS, 30).replace("```", "`");
        let mut out = String::new();
        shown(Markdown::new(source.as_str()).blocks(), &mut out);
        assert_eq!(letters(&out), letters(&source), "{source:?}");
    }
}

#[test]
fn set_text_reads_only_what_was_added() {
    let mut markdown = Markdown::new("a\n\nb");
    let before = markdown.clone();
    markdown.set_text("a\n\nb");
    assert!(
        markdown.shares_with(&before),
        "chữ không đổi thì không đọc lại"
    );
    markdown.set_text("a\n\nbc\n\nd");
    assert_eq!(all(markdown.blocks()), "p(a) p(bc) p(d)");
    markdown.set_text("khác **");
    assert_eq!(markdown, arriving("khác **"));
    assert_eq!(all(markdown.blocks()), "p(khác )");
    markdown.finish();
    assert_eq!(markdown, Markdown::new("khác **"));
    assert_eq!(all(markdown.blocks()), "p(khác **)");
    let finished = markdown.clone();
    markdown.finish();
    markdown.set_text("khác **");
    assert!(markdown.shares_with(&finished), "không có gì để đọc lại");
    assert_eq!(all(before.blocks()), "p(a) p(b)", "bản chép không đổi theo");
}

#[test]
fn deep_nesting_ends_in_plain_text() {
    for unit in [">", "> ", "- ", "1. ", "- > "] {
        let markdown = Markdown::new(unit.repeat(20_000) + "a");
        let mut depth = 0;
        let mut inside: Vec<&Block> = markdown.blocks().iter().collect();
        while let Some(found) = inside.pop() {
            match found {
                Block::Quote(blocks) => inside = blocks.iter().collect(),
                Block::List { items, .. } => inside = items[0].iter().collect(),
                _ => break,
            }
            depth += 1;
        }
        assert_eq!(depth, MAX_DEPTH, "{unit:?}");
    }
}

#[test]
fn a_huge_table_is_shown_as_its_source() {
    let row = "| a | b |\n";
    let rows = |n: usize| format!("{row}|---|---|\n{}", row.repeat(n));
    let most = MAX_CELLS / 2 - 1;
    assert!(dump(&rows(most)).starts_with("table["));
    let markdown = Markdown::new(rows(most + 1));
    let [Block::Code { text, .. }] = markdown.blocks() else {
        panic!("phải là một khối mã");
    };
    assert_eq!(text.text(), rows(most + 1).trim_end());
    let wide = |n: usize| "|a".repeat(n) + "\n" + &"|-".repeat(n);
    assert!(closed(&wide(64)).starts_with("table["));
    assert!(closed(&wide(65)).starts_with("code[]("));
}

/// Những mẫu dễ làm bộ đọc chậm theo bình phương: với cách đó mỗi mẫu cần hàng chục giây, nên hạn rộng vẫn bắt được. 1 MB đo ở
/// `tests/bench_markdown.rs`.
#[test]
fn bad_input_is_read_in_linear_time() {
    for unit in [
        "a",
        "*",
        "_",
        "`",
        "[",
        "]",
        "![",
        "](",
        "[a](",
        "[a](b",
        "[a](b \"",
        "[a](<b",
        "<a:",
        "<",
        "\\",
        "**a ",
        "*a_ ",
        "a**b",
        "`a``",
        "https://",
        "https://a) ",
        "|",
        "a|",
        "|a\n|-\n",
        "- ",
        "-\n",
        "- a\n",
        "1. a\n\n",
        "> ",
        ">\n",
        "> a\n",
        "#",
        "# a\n",
        "```\n",
        "```a\n",
        "~~~\na\n",
        "a\n\n",
        "a\n",
        "\n",
        " ",
        "\t",
        "\r",
        "- a\n  ",
        "=\n",
        "--\n",
        "đ*",
        "\u{0}",
        "- ```\n",
        "> - a\n",
    ] {
        let source = unit.repeat(200_000 / unit.len());
        let start = Instant::now();
        let markdown = Markdown::new(&source);
        std::hint::black_box(markdown.blocks().len());
        let took = start.elapsed();
        assert!(took < Duration::from_secs(5), "{unit:?}: {took:?}");
    }
}
