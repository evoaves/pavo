//! Markdown as elements (experimental): a chat reply, release notes, a help page.
//!
//! The application keeps a [`Markdown`] for each text and passes it to [`Element::markdown`](crate::components::Element::markdown).
//! A value reads its text once. Cloning it copies a pointer.
//!
//! ```
//! use pavo_ui::components::Element;
//! use pavo_ui::widgets::markdown::Markdown;
//!
//! #[derive(Clone)]
//! enum Msg {
//!     Received(String),
//!     Complete,
//!     Open(String),
//! }
//!
//! struct Reply(Markdown);
//!
//! impl Reply {
//!     fn update(&mut self, msg: Msg) {
//!         match msg {
//!             // The next part of a reply that is still arriving.
//!             Msg::Received(part) => self.0.push_str(&part),
//!             // Nothing more comes, also when the reply was cut off.
//!             Msg::Complete => self.0.finish(),
//!             // The target as written, for example `src/main.rs#L10`. The application decides what to do with it.
//!             Msg::Open(target) => println!("{target}"),
//!         }
//!     }
//!
//!     fn view(&self) -> Element<Msg> {
//!         Element::markdown(&self.0, Msg::Open)
//!     }
//! }
//! ```
//!
//! # What it reads
//!
//! Headings (`#` and underlined), paragraphs, `**bold**`, `*italic*`, inline code, fenced code blocks, bulleted and numbered
//! lists with lists inside, quotes, horizontal rules, tables as on GitHub, `[links](target)`, `<https://...>` and bare `http://`
//! and `https://` addresses. A line break in a paragraph is a space; two spaces or a backslash at the end of a line break it.
//!
//! - An image shows its alternative text, or its address without one. HTML shows as it is written. The library never loads or
//!   opens anything.
//! - Not read, and shown as written: reference links (`[a][b]`), footnotes, `~~strikethrough~~`, task lists and HTML entities.
//!   Indenting does not make a code block: an indented line is read like any other.
//! - Lists and quotes nest 16 deep; what is deeper shows as text. A table with more than 64 columns or 2000 cells shows as its
//!   source, in a code block.
//!
//! # Links
//!
//! `on_link` makes the message of a link from its target: **exactly the characters between the parentheses**, without a title. It
//! is not checked, decoded or completed: a path, `#part` and `javascript:` arrive too, so look at the target before you open it.
//! For web addresses `UiCx::open_in_browser` (Cargo feature `open-file`) does that and refuses everything else.
//! `on_link` runs while `view` builds the element, once for each link, not when the link is pressed.
//!
//! Tab stops at each link and Enter or Space presses it. Screen readers announce links, and headings with their level. They read a
//! table as single texts, column by column, and Tab goes through its links in the same order.
//!
//! # Code blocks and selecting
//!
//! Long lines of a code block and wide tables scroll sideways. The button of a code block copies its text;
//! [`Markdown::with_copy_label`] gives it a name in the language of the application. The user selects text with the mouse inside one
//! block, as in a [`RichText`]; a click gives the block the focus, for Ctrl+C. Tab passes over
//! blocks of text.
//!
//! # Text that is still arriving
//!
//! After [`Markdown::push_str`] and [`Markdown::set_text`] the end of the text shows as what it will most likely become: text after
//! `**` or a backtick is bold or code, a link shows its label until its target is complete, and a last line such as `-` or `12` is
//! held back until it is clear whether it starts a list. **Call [`Markdown::finish`] when the last part has arrived.** The marks
//! that were never closed then show as they are written; without it, the end of a complete text can look wrong or lack characters.
//! [`Markdown::new`] takes a complete text and needs no `finish`. A code block whose fence is not closed is a code block in both
//! cases.
//!
//! # Cost
//!
//! - [`Markdown::push_str`] reads again only the last block at the top level (a paragraph, a list, a code block), not the whole
//!   text. [`Markdown::set_text`] does the same when the new text starts with the old one. Reading takes time in proportion to the
//!   length, whatever the text is.
//! - [`Element::markdown`](crate::components::Element::markdown) makes the elements of the whole text each time, without copying
//!   the text. The text of blocks that did not change is not measured or broken into lines again, but every element of a visible
//!   message is placed again, so a frame takes longer the longer the visible messages are: on two desktops, without the GPU, 1.3 and
//!   1.6 ms for a new part in a conversation of 2000 messages, and 12 and 20 ms while a visible message of 30 KB (about 2900
//!   elements) grows. When parts arrive faster than that, add several at once.
//! - Put a long conversation in a [`VirtualList`](crate::widgets::virtual_list::VirtualList) with
//!   [`RowHeight::Estimated`](crate::widgets::virtual_list::RowHeight::Estimated): messages outside the visible part then have no
//!   elements and no layout. In such a list Tab reaches the links of the active row only.

mod inline;
mod parse;
#[cfg(test)]
mod tests;

use std::sync::Arc;

use inline::Inline;
use parse::{Block, Column, Side};

use crate::components::kinds::icon_button::IconButton;
use crate::components::kinds::rich_text::{RichText, TextLink};
use crate::components::{AccessibleHint, BorderRole, Element, ElementKind, SurfaceRole, TextRole};
use crate::engine::geometry::Size;
use crate::engine::text::FontWeight;
use crate::layout_types::{Align, Insets, Justify, Length};
use crate::themes::ColorRole;

/// Khoảng cách giữa các khối; giữa các khối trong một mục danh sách hay trích dẫn.
const BLOCK_GAP: f32 = 12.0;
const INNER_GAP: f32 = 8.0;
/// Khoảng cách giữa các mục của danh sách không có dòng trống.
const TIGHT_GAP: f32 = 4.0;
/// Đệm ngang của khối mã và của ô bảng, đệm dọc của ô bảng.
const PAD: f32 = 12.0;
const CELL_PAD: f32 = 6.0;
/// Quanh các ô của bảng: nền của hàng đầu không che viền, thanh cuộn không che chữ của hàng cuối.
const TABLE_PAD: Insets = Insets::new(1.0, 1.0, 4.0, 1.0);
/// Vạch bên trái của trích dẫn, và chỗ trống sau nó.
const QUOTE_BAR: f32 = 1.0;
/// Chỗ của dấu đầu mục: phần cố định, và thêm cho mỗi chữ số.
const MARKER: f32 = 14.0;
const DIGIT: f32 = 9.0;

/// Experimental: A Markdown text that has been read, for [`Element::markdown`](crate::components::Element::markdown). See
/// [`crate::widgets::markdown`].
#[derive(Debug, Clone, Default)]
pub struct Markdown {
    inner: Arc<Inner>,
}

#[derive(Debug, Clone, Default)]
struct Inner {
    text: String,
    blocks: Vec<Block>,
    /// Số khối đầu, và số byte chứa chúng, mà chữ nối thêm không đổi được nữa.
    settled: (usize, usize),
    /// Chữ còn tới thêm: khối cuối hiện như nó sẽ thành.
    arriving: bool,
    /// `None`: tiếng Anh.
    copy_label: Option<String>,
}

impl Inner {
    /// Đọc lại phần sau các khối đã xong.
    fn read_rest(&mut self) {
        let (blocks, bytes) = self.settled;
        let read = parse::read(&self.text[bytes..], self.arriving);
        self.blocks.truncate(blocks);
        self.blocks.extend(read.blocks);
        self.settled = (blocks + read.settled.0, bytes + read.settled.1);
    }
}

/// Experimental: Whether both show the same: the texts, the names of the copy button, and whether more text is expected.
impl PartialEq for Markdown {
    fn eq(&self, other: &Self) -> bool {
        let (a, b) = (&self.inner, &other.inner);
        // Các khối là kết quả của `text` và `arriving`.
        Arc::ptr_eq(a, b)
            || (a.arriving == b.arriving && a.copy_label == b.copy_label && a.text == b.text)
    }
}

impl Markdown {
    /// Experimental: Reads `text`, which is complete: marks without an end show as they are written. For a text that arrives in
    /// parts start with `Markdown::default()` and [`push_str`](Self::push_str).
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        let mut inner = Inner {
            text: text.into(),
            ..Inner::default()
        };
        inner.read_rest();
        Self {
            inner: Arc::new(inner),
        }
    }

    /// Experimental: The name of the button that copies a code block, for screen readers and its tooltip (default `"Copy"`).
    #[must_use]
    pub fn with_copy_label(mut self, name: impl Into<String>) -> Self {
        Arc::make_mut(&mut self.inner).copy_label = Some(name.into());
        self
    }

    /// Experimental: Adds `more` at the end. Reads again only the last block. The end of the text then shows as what it will most
    /// likely become, until [`finish`](Self::finish).
    pub fn push_str(&mut self, more: &str) {
        if more.is_empty() {
            return;
        }
        let inner = Arc::make_mut(&mut self.inner);
        inner.text.push_str(more);
        inner.arriving = true;
        inner.read_rest();
    }

    /// Experimental: Says that the text is complete. Marks at its end that were never closed then show as they are written, for
    /// example the `**` in `2**10`, and a last line that was held back because it could become a mark shows. Call it after the
    /// last [`push_str`](Self::push_str) or [`set_text`](Self::set_text), also when the text was cut off. Adding more text later is
    /// possible.
    pub fn finish(&mut self) {
        if self.inner.arriving {
            let inner = Arc::make_mut(&mut self.inner);
            inner.arriving = false;
            inner.read_rest();
        }
    }

    /// Experimental: Replaces the text with what has arrived so far. Does nothing when it is the same, and only adds what is new,
    /// like [`push_str`](Self::push_str), when `text` starts with the old one.
    pub fn set_text(&mut self, text: &str) {
        if let Some(more) = text.strip_prefix(self.text()) {
            self.push_str(more);
            return;
        }
        let mut inner = Inner {
            text: text.to_owned(),
            arriving: true,
            copy_label: self.inner.copy_label.clone(),
            ..Inner::default()
        };
        inner.read_rest();
        self.inner = Arc::new(inner);
    }

    /// Experimental: The text as it was given.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.inner.text
    }

    fn blocks(&self) -> &[Block] {
        &self.inner.blocks
    }

    #[cfg(test)]
    fn shares_with(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.inner, &other.inner)
    }
}

impl<Msg> Element<Msg> {
    /// Experimental: The blocks of `text` below each other, as wide as the parent allows (see [`crate::widgets::markdown`]).
    /// `on_link` makes the message of a link from its target, which is passed on as written.
    #[must_use]
    pub fn markdown(text: &Markdown, on_link: impl Fn(String) -> Msg) -> Self {
        let build = Build {
            on_link: &on_link,
            copy_label: text.inner.copy_label.as_deref().unwrap_or("Copy"),
        };
        build
            .blocks(text.blocks(), BLOCK_GAP, false)
            .width(Length::Fill(1.0))
    }
}

/// Dựng phần tử của các khối. `quoted` ở các hàm: chữ nằm trong trích dẫn, màu phụ.
struct Build<'a, Msg> {
    on_link: &'a dyn Fn(String) -> Msg,
    copy_label: &'a str,
}

impl<Msg> Build<'_, Msg> {
    fn blocks(&self, blocks: &[Block], gap: f32, quoted: bool) -> Element<Msg> {
        let blocks = blocks.iter().map(|block| self.block(block, quoted));
        Element::column(blocks.collect())
            .gap(gap)
            .align(Align::Stretch)
    }

    fn block(&self, block: &Block, quoted: bool) -> Element<Msg> {
        match block {
            Block::Text { level, text } => {
                let element = self.text(text, *level, quoted);
                match level {
                    0 => element,
                    1 => element
                        .text_role(TextRole::Headline)
                        .font_weight(FontWeight::BOLD),
                    2 => element
                        .text_role(TextRole::Title)
                        .font_weight(FontWeight::BOLD),
                    3 => element.text_role(TextRole::Title),
                    _ => element.font_weight(FontWeight::BOLD),
                }
            }
            Block::Code { language, text } => self.code(language, text),
            Block::List {
                start,
                loose,
                items,
            } => self.list(*start, *loose, items, quoted),
            Block::Quote(blocks) => {
                let bar = Element::column(Vec::new())
                    .width(Length::Fixed(QUOTE_BAR))
                    .border(BorderRole::Outline);
                let inside = self.blocks(blocks, INNER_GAP, true);
                Element::row(vec![bar, inside.width(Length::Fill(1.0))])
                    .gap(PAD)
                    .align(Align::Stretch)
            }
            Block::Rule => Element::column(Vec::new())
                .height(Length::Fixed(1.0))
                .border(BorderRole::Decorative),
            Block::Table(columns) => self.table(columns, quoted),
        }
    }

    fn text(&self, text: &Inline, level: u8, quoted: bool) -> Element<Msg> {
        let rich = RichText {
            heading: (level > 0).then_some(level),
            tab_stop: false,
            ..text.rich.clone()
        };
        let mut element = Element::rich_text(rich);
        if quoted {
            element = element.color(ColorRole::TextSecondary);
        }
        for link in text.links.iter() {
            element = element.with_child(Element::new(ElementKind::TextLink(TextLink {
                range: link.range.clone(),
                name: text.rich.text()[link.range.clone()].to_owned(),
                on_press: (self.on_link)(link.href.to_string()),
            })));
        }
        element
    }

    fn code(&self, language: &str, text: &RichText) -> Element<Msg> {
        let copy = IconButton::copying(text.text.clone(), self.copy_label);
        let head = vec![
            Element::label(language)
                .text_role(TextRole::Caption)
                .color(ColorRole::TextSecondary)
                .width(Length::Fill(1.0)),
            Element::icon_button(copy).tooltip(self.copy_label),
        ];
        let head = Element::row(head)
            .align(Align::Center)
            .padding(Insets::new(0.0, 0.0, 0.0, PAD));
        let rich = RichText {
            tab_stop: false,
            ..text.clone()
        };
        let text = Element::rich_text(rich)
            .text_role(TextRole::Mono)
            .padding(Insets::new(0.0, PAD, PAD, PAD));
        Element::panel(vec![head, Element::scroll_row(vec![text])])
            .align(Align::Stretch)
            .padding(Insets::ZERO)
            .surface(SurfaceRole::SurfaceVariant)
    }

    fn list(
        &self,
        start: Option<u32>,
        loose: bool,
        items: &[Vec<Block>],
        quoted: bool,
    ) -> Element<Msg> {
        let last = start.map(|start| u64::from(start) + items.len() as u64 - 1);
        let digits = last.map_or(0, |last| last.to_string().len());
        let width = Length::Fixed(MARKER + digits as f32 * DIGIT);
        let gap = if loose { INNER_GAP } else { TIGHT_GAP };
        let rows = items.iter().enumerate().map(|(index, blocks)| {
            let mark = match start {
                Some(start) => Element::label(format!("{}.", u64::from(start) + index as u64)),
                // Trình đọc không cần nghe dấu chấm.
                None => Element::label("•").accessible_hint(AccessibleHint::Transparent),
            };
            let mark = mark.color(ColorRole::TextSecondary).width(width);
            let inside = self.blocks(blocks, gap, quoted);
            Element::row(vec![mark, inside.width(Length::Fill(1.0))])
        });
        Element::column(rows.collect())
            .gap(gap)
            .align(Align::Stretch)
    }

    /// Mỗi cột là một `column`, nên rộng bằng ô rộng nhất; ô nào cũng cao một dòng nên các hàng thẳng nhau.
    fn table(&self, columns: &[Column], quoted: bool) -> Element<Msg> {
        let pad = Insets::symmetric(PAD, CELL_PAD);
        let columns = columns.iter().map(|column| {
            let cells = column.cells.iter().enumerate().map(|(row, cell)| {
                let text = self.text(cell, 0, quoted);
                let text = if row == 0 {
                    text.font_weight(FontWeight::BOLD)
                } else {
                    text
                };
                let cell = match column.side {
                    Side::Start => text,
                    Side::Center => Element::row(vec![text]).justify(Justify::Center),
                    Side::End => Element::row(vec![text]).justify(Justify::End),
                };
                let cell = cell.padding(pad);
                if row == 0 {
                    cell.surface(SurfaceRole::SurfaceVariant)
                } else {
                    cell
                }
            });
            Element::column(cells.collect())
                .align(Align::Stretch)
                .min_size(Size::new(2.0 * PAD, 0.0))
        });
        let grid = Element::row(columns.collect());
        // Bảng hẹp giữ bề rộng của nó; bảng rộng co lại theo chỗ có (con của `column` mới co) và cuộn ngang.
        Element::column(vec![
            Element::scroll_row(vec![grid])
                .border(BorderRole::Decorative)
                .padding(TABLE_PAD),
        ])
    }
}
