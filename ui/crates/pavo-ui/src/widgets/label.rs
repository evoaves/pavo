//! Paints `Label`: one text run placed at the corner of the content area.

pub(crate) mod ellipsis;

use std::borrow::Cow;

use crate::engine::display_list::TextPrimitive;
use crate::painter::{NodeCtx, Painter, has_area};
use crate::widgets::label::ellipsis::Ellipsis;

/// Vẽ chữ `text` của nhãn: kiểu chữ theo `StyleProps::text_style`, màu theo `Painter::text_color`, xuống dòng khi `style.wrap`
/// theo bề rộng vùng nội dung mà layout đã dùng (trước khi snap pixel). Chữ rỗng hoặc vùng nội dung rỗng thì không phát gì.
/// Không xuống dòng thì chữ quá rộng theo `style.text_overflow` ([`Ellipsis`]).
pub(crate) fn paint(
    painter: &mut Painter<'_>,
    ctx: &NodeCtx<'_>,
    text: &str,
    ellipsis: Ellipsis<'_>,
) {
    let content = ctx.node.content;
    if text.is_empty() || !has_area(content) {
        return;
    }
    let mut style = ctx.style.text_style(&painter.theme.typography);
    let text = if ctx.style.wrap {
        style = style.with_max_width(ctx.node.wrap_width.unwrap_or(content.size.width));
        Cow::Borrowed(text)
    } else {
        ellipsis.node_text(ctx, text, &style, painter.scale)
    };
    if text.is_empty() {
        return;
    }
    let color = painter.text_color(ctx);
    painter.text(TextPrimitive::new(content.origin, text, color, style));
}
