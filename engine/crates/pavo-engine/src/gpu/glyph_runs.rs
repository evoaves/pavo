//! Quad chữ đã ghi, giữ qua khung: đoạn chữ không đổi thì chép byte của khung trước thay vì tra atlas và ghi từng glyph.
//!
//! Bộ vẽ vẫn tra bố cục của đoạn chữ ở mọi khung, nên chữ, kiểu, span, tỉ lệ, font và cấu hình chữ không cần so ở đây: cùng
//! vùng nhớ bố cục (`Arc`) là cùng glyph, cùng vị trí bút. Mỗi đoạn giữ `Arc` đó, nên địa chỉ không bị cấp lại cho bố cục
//! khác. Phần còn lại mà byte phụ thuộc nằm ở [`RunKey`], chỗ đặt ở [`GlyphRuns::reuse`], và chỗ trong atlas: bộ vẽ bỏ các
//! đoạn khi chỗ đó có thể đổi chủ ([`GlyphRuns::clear`], [`GlyphRuns::forget_since`]).
//!
//! Chỉ giữ đoạn vẽ ở khung gần nhất, không quá [`MAX_BYTES`], và nghỉ giữ khi chữ nào cũng đổi ở mọi khung. Đây là cách ghi
//! lại nhanh hơn, không phải phép bỏ vẽ: số quad, biên và bộ đếm như khi ghi từng glyph, nên damage và việc chỉ vẽ lại vùng
//! đổi (`damage.rs`, `partial.rs`) không thấy khác biệt.

use std::collections::HashMap;
use std::sync::Arc;

use super::text_render::{GlyphPlace, Queued};
use crate::damage::PixelBox;
use crate::geometry::Color;
use crate::resource::BYTES_PER_QUAD;
use crate::text::PlacedGlyph;

/// Trần byte của mọi đoạn đang giữ, tính cả bố cục của chúng: khoảng 35.000 glyph. Chữ vượt trần được ghi lại mỗi khung.
const MAX_BYTES: usize = 4 << 20;

/// Sau chừng ấy khung liền mà giữ quad tốn công hơn là lợi ([`GlyphRuns::end_frame`]) thì nghỉ giữ.
const WASTED_FRAMES: u32 = 3;

/// Số khung nghỉ. Sau đó giữ thử một khung, và khung kế tiếp cho biết chữ đã đứng yên chưa.
const REST_FRAMES: u32 = 14;

/// Mọi thứ ngoài chỗ đặt và atlas mà byte của một đoạn chữ phụ thuộc. Số thực so theo bit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct RunKey {
    /// Địa chỉ của bố cục.
    layout: usize,
    color: [u32; 4],
    target: (i32, i32),
    alpha: u32,
    viewport: (u32, u32),
    /// Tăng tương phản của chữ tối đang bật.
    enhanced: bool,
    /// Có tính biên không: biên của đoạn ghi khi không tính thì không biết.
    record_ink: bool,
}

impl RunKey {
    pub(super) fn new(
        placed: &Arc<[PlacedGlyph]>,
        color: Color,
        place: GlyphPlace,
        viewport: (u32, u32),
        enhanced: bool,
        record_ink: bool,
    ) -> Self {
        Self {
            layout: placed.as_ptr().addr(),
            color: [color.r, color.g, color.b, color.a].map(f32::to_bits),
            target: place.origin,
            alpha: place.alpha.to_bits(),
            viewport,
            enhanced,
            record_ink,
        }
    }
}

/// Chỗ đặt của một đoạn chữ: gốc (pixel, toạ độ khung) và vùng cắt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Spot {
    pub(super) origin: (i32, i32),
    pub(super) clip: PixelBox,
}

/// Byte vừa ghi của một đoạn chữ.
pub(super) struct Written<'a> {
    pub(super) mask: &'a [u8],
    pub(super) color: &'a [u8],
    pub(super) ink: Option<PixelBox>,
    /// Không glyph nào bị bỏ vì vị trí của nó.
    pub(super) whole: bool,
}

struct Run {
    layout: Arc<[PlacedGlyph]>,
    spot: Spot,
    /// Quad mặt nạ rồi quad màu.
    quads: Vec<u8>,
    mask: usize,
    ink: Option<PixelBox>,
    whole: bool,
    /// Hộp chứa mọi quad đã ghi (toạ độ khung, không nới). `None`: không quad nào.
    bounds: Option<PixelBox>,
    used: u64,
    order: u64,
}

impl Run {
    fn cost(&self) -> usize {
        // Bảng băm lớn lên bằng cách gấp đôi, nên có tới hơn hai ô cho mỗi đoạn.
        self.quads.capacity() + size_of_val(&*self.layout) + 16 * size_of::<(RunKey, Self)>() / 7
    }

    /// Ghi từng glyph ở `spot` cho đúng các quad này, chỉ dời đi. Đúng khi cùng chỗ; hoặc khi lúc ghi không glyph nào bị bỏ và
    /// mọi quad nằm gọn trong vùng cắt mới, nên lần này cũng không glyph nào bị bỏ.
    fn fits(&self, spot: Spot) -> bool {
        self.spot == spot
            || self.whole
                && self.bounds.is_none_or(|b| {
                    let b = shifted(b, self.shift(spot));
                    b.intersect(spot.clip) == Some(b)
                })
    }

    fn shift(&self, spot: Spot) -> (i64, i64) {
        let (to, from) = (spot.origin, self.spot.origin);
        (
            i64::from(to.0) - i64::from(from.0),
            i64::from(to.1) - i64::from(from.1),
        )
    }
}

fn shifted(b: PixelBox, (dx, dy): (i64, i64)) -> PixelBox {
    PixelBox {
        x0: b.x0 + dx,
        y0: b.y0 + dy,
        x1: b.x1 + dx,
        y1: b.y1 + dy,
    }
}

/// Hộp chứa mọi quad của `quads`, trước khi trừ gốc `target` của lớp.
fn bounds(quads: &[u8], target: (i32, i32)) -> Option<PixelBox> {
    let quads = quads.as_chunks::<BYTES_PER_QUAD>().0;
    if quads.is_empty() {
        return None;
    }
    let (mut low, mut high) = ([f32::INFINITY; 2], [f32::NEG_INFINITY; 2]);
    for quad in quads {
        let values = quad.as_chunks::<4>().0;
        for axis in 0..2 {
            let from = f32::from_le_bytes(values[axis]);
            let to = from + f32::from_le_bytes(values[axis + 2]);
            low[axis] = low[axis].min(from);
            high[axis] = high[axis].max(to);
        }
    }
    let (x, y) = (i64::from(target.0), i64::from(target.1));
    Some(PixelBox {
        x0: low[0].floor() as i64 + x,
        y0: low[1].floor() as i64 + y,
        x1: high[0].ceil() as i64 + x,
        y1: high[1].ceil() as i64 + y,
    })
}

/// Chép `quads`, dời góc mỗi quad. Góc và khoảng dời là số nguyên trong tầm khung, nên phép cộng chính xác.
fn append(quads: &[u8], (dx, dy): (i64, i64), out: &mut Vec<u8>) {
    let start = out.len();
    out.extend_from_slice(quads);
    if (dx, dy) == (0, 0) {
        return;
    }
    for quad in out[start..].as_chunks_mut::<BYTES_PER_QUAD>().0 {
        let values = quad.as_chunks_mut::<4>().0;
        for (value, by) in values.iter_mut().zip([dx, dy]) {
            *value = (f32::from_le_bytes(*value) + by as f32).to_le_bytes();
        }
    }
}

/// Các đoạn chữ vẽ ở khung trước và khung này.
#[derive(Default)]
pub(super) struct GlyphRuns {
    runs: HashMap<RunKey, Run>,
    bytes: usize,
    frame: u64,
    /// Số đoạn đã ghi từ khi tạo: thứ tự của đoạn kế tiếp.
    next: u64,
    /// Khung này bắt đầu khi đang giữ đoạn nào đó.
    had: bool,
    /// Byte quad đã chép từ đoạn giữ, và đã ghi mới để giữ, trong khung này.
    copied: usize,
    written: usize,
    /// Số khung liền mà giữ không đáng công, và số khung còn nghỉ.
    wasted: u32,
    rest: u32,
    #[cfg(test)]
    pub(super) reused: u64,
}

impl GlyphRuns {
    /// Byte đang giữ, đếm lại từ đầu: cả ô trống của bảng băm (bảng đầy tới 7/8).
    #[cfg(test)]
    pub(super) fn bytes(&self) -> usize {
        let held = |run: &Run| run.quads.capacity() + size_of_val(&*run.layout);
        self.runs.capacity() * 8 / 7 * size_of::<(RunKey, Run)>()
            + self.runs.values().map(held).sum::<usize>()
    }

    pub(super) fn begin_frame(&mut self) {
        self.frame += 1;
        self.had = !self.runs.is_empty();
        (self.copied, self.written) = (0, 0);
    }

    /// Bỏ đoạn mà khung vừa dựng không vẽ. Khi gần như mọi chữ đổi ở mọi khung (đổi màu dần) thì không ai dùng lại thứ đã
    /// giữ: nghỉ giữ vài khung. Việc này chỉ đổi thời gian, không đổi byte nào được vẽ.
    pub(super) fn end_frame(&mut self) {
        let frame = self.frame;
        self.retain(|run| run.used == frame);
        // Bảng chỉ tự lớn lên: trả bớt khi số đoạn đã giảm nhiều.
        self.runs.shrink_to(2 * self.runs.len());
        if self.rest > 0 {
            self.rest -= 1;
        } else if self.had {
            // Giữ một quad tốn khoảng một phần tư công mà chép nó bớt được.
            if self.written > 4 * self.copied {
                self.wasted += 1;
            } else {
                self.wasted = 0;
            }
            if self.wasted >= WASTED_FRAMES {
                // Lần thử sau vẫn phí thì nghỉ tiếp ngay.
                self.wasted = WASTED_FRAMES - 1;
                self.rest = REST_FRAMES;
                self.clear();
            }
        }
    }

    pub(super) fn clear(&mut self) {
        self.runs = HashMap::new();
        self.bytes = 0;
    }

    /// Mốc cho [`Self::forget_since`].
    pub(super) fn mark(&self) -> u64 {
        self.next
    }

    /// Bỏ các đoạn ghi sau `mark`.
    pub(super) fn forget_since(&mut self, mark: u64) {
        self.retain(|run| run.order < mark);
    }

    fn retain(&mut self, keep: impl Fn(&Run) -> bool) {
        let bytes = &mut self.bytes;
        self.runs.retain(|_, run| {
            let kept = keep(run);
            if !kept {
                *bytes -= run.cost();
            }
            kept
        });
    }

    /// Ghi đoạn `key` ở `spot` từ bản đã giữ. `None`: không có bản nào dùng được, và không ghi gì. `room`: chừng ấy byte
    /// instance còn chỗ mà không phải thả gì.
    pub(super) fn reuse(
        &mut self,
        key: &RunKey,
        spot: Spot,
        room: impl FnOnce(u64) -> bool,
        out: &mut Vec<u8>,
        color_out: &mut Vec<u8>,
    ) -> Option<Queued> {
        #[cfg(test)]
        if hooks::rewrites() {
            return None;
        }
        let run = self.runs.get_mut(key).filter(|run| run.fits(spot))?;
        // Ghi từng glyph xin thêm một quad cho glyph không có ảnh ở cuối đoạn.
        if !room((run.quads.len() + BYTES_PER_QUAD) as u64) {
            return None;
        }
        run.used = self.frame;
        self.copied += run.quads.len();
        let shift = run.shift(spot);
        let (mask, color) = run.quads.split_at(run.mask);
        append(mask, shift, out);
        append(color, shift, color_out);
        #[cfg(test)]
        {
            self.reused += (run.quads.len() / BYTES_PER_QUAD) as u64;
        }
        Some(Queued {
            glyphs: (mask.len() / BYTES_PER_QUAD) as u32,
            color_glyphs: (color.len() / BYTES_PER_QUAD) as u32,
            over_budget: 0,
            ink: run.ink.map(|ink| shifted(ink, shift)),
        })
    }

    /// Giữ đoạn vừa ghi cho khung sau, nếu còn chỗ. Người gọi chỉ đưa đoạn mà mọi glyph đã được vẽ, hay bỏ chỉ vì vị trí.
    pub(super) fn keep(
        &mut self,
        key: RunKey,
        layout: &Arc<[PlacedGlyph]>,
        spot: Spot,
        written: &Written<'_>,
    ) {
        #[cfg(test)]
        if hooks::rewrites() {
            return;
        }
        if self.rest > 0 {
            return;
        }
        self.written += written.mask.len() + written.color.len();
        let old = self.runs.remove(&key);
        if let Some(old) = old.as_ref() {
            self.bytes -= old.cost();
        }
        // Chữ giống nhau ở nhiều chỗ dùng chung một đoạn: bản bị cắt ở mép không thay bản trọn vẹn đang dùng.
        let old = match old {
            Some(old) if old.whole && old.used == self.frame && !written.whole => {
                self.bytes += old.cost();
                self.runs.insert(key, old);
                return;
            }
            old => old,
        };
        let mut quads = old.map_or_else(Vec::new, |old| old.quads);
        quads.clear();
        quads.reserve_exact(written.mask.len() + written.color.len());
        quads.extend_from_slice(written.mask);
        quads.extend_from_slice(written.color);
        let run = Run {
            layout: Arc::clone(layout),
            spot,
            mask: written.mask.len(),
            ink: written.ink,
            whole: written.whole,
            bounds: bounds(&quads, key.target),
            quads,
            used: self.frame,
            order: self.next,
        };
        if self.bytes + run.cost() > MAX_BYTES {
            return;
        }
        self.next += 1;
        self.bytes += run.cost();
        self.runs.insert(key, run);
    }
}

/// Móc test: ghi lại mọi glyph ở mọi khung, như khi chưa có module này.
#[cfg(test)]
pub(crate) mod hooks {
    use std::cell::Cell;

    thread_local! {
        static REWRITE: Cell<bool> = const { Cell::new(false) };
    }

    pub(super) fn rewrites() -> bool {
        REWRITE.with(Cell::get)
    }

    /// Chạy `f` mà không đoạn chữ nào được giữ hay dùng lại.
    pub(crate) fn rewriting<T>(f: impl FnOnce() -> T) -> T {
        REWRITE.with(|on| on.set(true));
        let result = f();
        REWRITE.with(|on| on.set(false));
        result
    }
}
