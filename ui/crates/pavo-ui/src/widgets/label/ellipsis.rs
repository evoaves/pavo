//! Cắt chữ một dòng bằng "…" lúc vẽ ([`TextOverflow`]), theo số đo của host. Chỉ phần vẽ ngắn đi: cây phần tử và cây trợ năng
//! giữ đủ chữ.

use std::borrow::Cow;

use crate::components::TextOverflow;
use crate::components::kinds::canvas::TextMeter;
use crate::engine::text::TextStyle;
use crate::layouts::caret::grapheme_boundaries;
use crate::painter::NodeCtx;
use crate::widget_state::ellipsis::{Cut, Cuts};

const MARK: &str = "…";

/// Bản đo và bộ nhớ đệm của một lượt vẽ.
#[derive(Clone, Copy)]
pub(crate) struct Ellipsis<'a> {
    meter: TextMeter<'a>,
    cuts: &'a Cuts,
}

impl<'a> Ellipsis<'a> {
    /// Gọi một lần ở đầu mỗi lượt vẽ. `generation`: thế hệ chữ của lượt vẽ.
    pub(crate) fn begin(meter: TextMeter<'a>, cuts: &'a Cuts, generation: u64) -> Self {
        cuts.begin((generation, meter.nominal));
        Self { meter, cuts }
    }

    /// Chữ vẽ cho `text` của một nhãn hay nút. Số đo tự nhiên đã có từ layout, nên chữ vừa chỗ không tốn gì. Vùng nội dung đã
    /// snap: hẹp hơn chữ chưa tới một pixel vật lý vẫn là vừa.
    pub(crate) fn node_text<'t>(
        &self,
        ctx: &NodeCtx<'_>,
        text: &'t str,
        style: &TextStyle,
        scale: f32,
    ) -> Cow<'t, str> {
        let overflow = ctx.style.text_overflow;
        let avail = ctx.node.content.size.width;
        if overflow == TextOverflow::Plain
            || ctx.node.measured.width - ctx.padding.horizontal() <= avail + 1.0 / scale
        {
            return Cow::Borrowed(text);
        }
        self.shorten(text, style, avail, overflow)
    }

    /// Bề rộng (dp) của `shown`, kết quả của [`Self::node_text`]: chữ nguyên đã có số đo từ layout, chữ đã cắt thì đo.
    #[expect(clippy::ptr_arg, reason = "`Cow` cho biết chữ có bị cắt hay không")]
    pub(crate) fn shown_width(
        &self,
        ctx: &NodeCtx<'_>,
        shown: &Cow<'_, str>,
        style: &TextStyle,
    ) -> f32 {
        match shown {
            Cow::Borrowed(_) => (ctx.node.measured.width - ctx.padding.horizontal()).max(0.0),
            Cow::Owned(cut) => self.width(cut, style),
        }
    }

    /// Chữ vẽ cho `text` trong `avail` dp: chính nó khi vừa, khi không bật hay khi có dấu xuống dòng; rỗng khi cả "…" cũng
    /// không vừa.
    pub(crate) fn shorten<'t>(
        &self,
        text: &'t str,
        style: &TextStyle,
        avail: f32,
        overflow: TextOverflow,
    ) -> Cow<'t, str> {
        if overflow == TextOverflow::Plain || text.contains(is_line_break) {
            return Cow::Borrowed(text);
        }
        let cut = Cut {
            text,
            style,
            avail,
            overflow,
        };
        let shown = self
            .cuts
            .get(cut, || shorten(&|t| self.width(t, style), &cut));
        shown.map_or(Cow::Borrowed(text), Cow::Owned)
    }

    fn width(&self, text: &str, style: &TextStyle) -> f32 {
        (self.meter.measure)(text, style).width
    }
}

fn is_line_break(c: char) -> bool {
    matches!(
        c,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// `None` khi `cut.text` vừa. Không thì chữ dài nhất còn vừa, gồm "…" và các grapheme nguyên vẹn ở đầu (hay ở cuối) của nó; mỗi
/// ứng viên được đo nguyên chuỗi, đúng như sẽ vẽ.
///
/// Ứng viên đầu tiên lấy theo tỉ lệ bề rộng, rồi bước xa gấp đôi tới khi chặn được hai đầu, rồi chia đôi: số lần đo cỡ
/// logarit của sai số ước lượng, và không đo những tiền tố dài hơn nhiều so với chỗ.
fn shorten(width: &dyn Fn(&str) -> f32, cut: &Cut<'_>) -> Option<String> {
    let (text, avail) = (cut.text, cut.avail);
    let whole = width(text);
    // Số đo sai (NaN, vô cực) thì vẽ nguyên, như khi không bật.
    if !whole.is_finite() || whole <= avail {
        return None;
    }
    let bounds = grapheme_boundaries(text);
    let count = bounds.len() - 1;
    let shown = |kept: usize| match cut.overflow {
        TextOverflow::EllipsisStart => format!("{MARK}{}", &text[bounds[count - kept]..]),
        TextOverflow::Ellipsis | TextOverflow::Plain => {
            format!("{}{MARK}", &text[..bounds[kept]])
        }
    };
    // `best`: ứng viên dài nhất đã đo là vừa, giữ `low` grapheme. Giữ `high` grapheme thì không vừa.
    let (mut low, mut high) = (0, count);
    let mut best = None;
    let mut probe = (count as f32 * (avail / whole).max(0.0)) as usize;
    let mut step = 1;
    let mut over = false;
    while high - low > 1 {
        let kept = probe.clamp(low + 1, high - 1);
        let candidate = shown(kept);
        if width(&candidate) <= avail {
            (low, best) = (kept, Some(candidate));
        } else {
            (high, over) = (kept, true);
        }
        probe = match (best.is_some(), over) {
            (true, true) => low + (high - low) / 2,
            (true, false) => low + step,
            (false, _) => high.saturating_sub(step),
        };
        step = step.saturating_mul(2);
    }
    let best = best.or_else(|| Some(MARK.to_owned()).filter(|mark| width(mark) <= avail));
    Some(best.unwrap_or_default())
}
