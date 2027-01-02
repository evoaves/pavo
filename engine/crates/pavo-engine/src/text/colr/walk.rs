//! Đi thử cây paint COLR v1 để đếm số bước mà `skrifa` 0.40 sẽ đi, TRƯỚC khi giao cây cho nó.
//!
//! `skrifa` chỉ chặn độ sâu (64) và không cho dừng giữa chừng, nên một font vài trăm byte có thể bắt nó đi 2^64 bước.
//! Bộ đi này giữ đúng thứ tự và cách đi của `skrifa::color::traversal` (test `graph_tests` so hai bên), và dừng ở
//! [`MAX_STEPS`]. Khi nâng `skrifa` lên bản có giới hạn nút sẵn (0.49 trở lên) thì bỏ được tệp này.
//!
//! Chỗ khác duy nhất: gradient suy biến mà `skrifa` bỏ qua vẫn được tính là một lần tô, nên số bước ở đây chỉ có thể
//! bằng hoặc lớn hơn.

use skrifa::GlyphId;
use skrifa::raw::tables::colr::{ClipBox, Colr, Paint};

/// Trần số bước: mỗi nút paint một bước, mỗi mốc màu một bước, cây con đi hai lần thì tính hai lần. Bằng `MAX_NODES`
/// của `skrifa` 0.50; lá cờ nhiều nút nhất của Noto Color Emoji có khoảng 6700 nút (ghi chú trong `skrifa` 0.50).
pub(super) const MAX_STEPS: u32 = 16384;
/// Trần công tính delta của một glyph. `skrifa` không nhớ gì giữa hai delta: mỗi delta đọc lại mọi vùng biến thiên của
/// nhóm nó, mỗi vùng mọi trục. Đơn vị là một trục của một vùng. Cây lớn nhất ([`MAX_STEPS`]) mà bước nào cũng có 6 delta
/// vẫn vừa trần khi mỗi delta đọc 170 đơn vị, ví dụ 34 vùng của font 4 trục.
const MAX_VARIATION: u64 = 1 << 24;
/// Số delta nhiều nhất của một paint, không kể mốc màu của nó.
const PAINT_DELTAS: usize = 6;
/// Số delta của một mốc màu biến thiên.
const STOP_DELTAS: usize = 2;
/// Số delta của một clip box biến thiên.
const BOX_DELTAS: usize = 4;
/// Độ sâu mà từ đó `skrifa` báo lỗi. Vòng lặp trong cây cũng dừng ở đây (hoặc ở [`MAX_STEPS`]), nên không cần dò riêng:
/// cả hai bên đều từ chối.
const MAX_DEPTH: usize = 64;

pub(super) struct Walk<'a> {
    colr: Colr<'a>,
    /// Số bước đã đi, không vượt [`MAX_STEPS`].
    pub(super) steps: u32,
    /// Công nhiều nhất của một delta, theo đơn vị của [`MAX_VARIATION`].
    delta: u64,
    /// Phần còn lại của [`MAX_VARIATION`].
    variation: u64,
    /// Các `PaintGlyph` đang được đi lần thứ nhất: `skrifa` thử gộp "cắt theo hình rồi tô" thành một lệnh. `true` khi
    /// còn gộp được; `false` thì cây con phải đi lần thứ hai.
    merging: Vec<bool>,
    /// Các glyph làm vùng cắt, có thể lặp lại.
    pub(super) clips: Vec<u16>,
    /// Lệnh mà bộ vẽ nhận được, theo thứ tự: `c` mở vùng cắt, `f` tô, `l` mở lớp.
    #[cfg(test)]
    pub(super) calls: String,
}

/// Công của delta đắt nhất trong font; 0 khi font không có delta.
fn delta_work(colr: &Colr<'_>) -> u64 {
    let Some(Ok(store)) = colr.item_variation_store() else {
        return 0;
    };
    let axes = store
        .variation_region_list()
        .map_or(0, |regions| regions.axis_count());
    let groups = store.item_variation_data();
    let regions = (0..groups.len())
        .filter_map(|i| groups.get(i)?.ok())
        .map(|group| group.region_index_count())
        .max();
    u64::from(regions.unwrap_or(0)) * (u64::from(axes) + 1)
}

impl<'a> Walk<'a> {
    pub(super) fn new(colr: Colr<'a>) -> Self {
        let delta = delta_work(&colr);
        Self {
            colr,
            steps: 0,
            delta,
            variation: MAX_VARIATION,
            merging: Vec::new(),
            clips: Vec::new(),
            #[cfg(test)]
            calls: String::new(),
        }
    }

    /// Đi cây của `glyph`. `None`: không có paint v1, `skrifa` sẽ báo lỗi, hoặc cây quá lớn.
    pub(super) fn glyph(&mut self, glyph: GlyphId) -> Option<()> {
        self.base_glyph(glyph, 0)
    }

    fn base_glyph(&mut self, glyph: GlyphId, depth: usize) -> Option<()> {
        let (paint, _) = self.colr.v1_base_glyph(glyph).ok()??;
        if let Some(clip) = self.colr.v1_clip_box(glyph).ok().flatten() {
            if matches!(clip, ClipBox::Format2(_)) {
                self.vary(BOX_DELTAS)?;
            }
            self.call('c');
        }
        self.paint(&paint, depth)
    }

    fn spend(&mut self, steps: usize) -> Option<()> {
        let steps = u32::try_from(steps).ok()?;
        self.steps = self
            .steps
            .checked_add(steps)
            .filter(|total| *total <= MAX_STEPS)?;
        Some(())
    }

    /// Trả công tính `deltas` delta.
    fn vary(&mut self, deltas: usize) -> Option<()> {
        let work = self.delta.saturating_mul(deltas as u64);
        self.variation = self.variation.checked_sub(work)?;
        Some(())
    }

    /// Mở vùng cắt hoặc lớp: không gộp được vào `PaintGlyph` trong cùng.
    fn call(&mut self, call: char) {
        match self.merging.last_mut() {
            Some(merging) => *merging = false,
            None => self.record(call),
        }
    }

    fn fill(&mut self) {
        match self.merging.pop() {
            None => self.record('f'),
            Some(merging) => {
                // Gộp được: `PaintGlyph` ngoài nó nhận một vùng cắt rồi một lần tô, và vùng cắt đã chặn nó gộp tiếp.
                if merging {
                    self.call('c');
                    if self.merging.is_empty() {
                        self.record('f');
                    }
                }
                self.merging.push(merging);
            }
        }
    }

    fn record(&mut self, call: char) {
        #[cfg(test)]
        self.calls.push(call);
        #[cfg(not(test))]
        let _ = call;
    }

    fn gradient(&mut self, stops: usize) -> Option<()> {
        self.spend(stops)?;
        if stops > 0 {
            self.fill();
        }
        Some(())
    }

    fn var_gradient(&mut self, stops: usize) -> Option<()> {
        self.vary(STOP_DELTAS * stops)?;
        self.gradient(stops)
    }

    fn paint(&mut self, paint: &Paint<'a>, depth: usize) -> Option<()> {
        self.spend(1)?;
        // Paint biến thiên có số định dạng lẻ, trừ 1 (các lớp) và 11 (glyph tham chiếu).
        let format = paint.format();
        if format % 2 == 1 && !matches!(format, 1 | 11) {
            self.vary(PAINT_DELTAS)?;
        }
        if depth >= MAX_DEPTH {
            return None;
        }
        let child = match paint {
            Paint::ColrLayers(p) => {
                let first = p.first_layer_index() as usize;
                for i in 0..usize::from(p.num_layers()) {
                    let (layer, _) = self.colr.v1_layer(first.checked_add(i)?).ok()?;
                    self.paint(&layer, depth + 1)?;
                }
                return Some(());
            }
            Paint::Solid(_) | Paint::VarSolid(_) => {
                self.fill();
                return Some(());
            }
            Paint::LinearGradient(p) => {
                return self.gradient(p.color_line().ok()?.color_stops().len());
            }
            Paint::VarLinearGradient(p) => {
                return self.var_gradient(p.color_line().ok()?.color_stops().len());
            }
            Paint::RadialGradient(p) => {
                return self.gradient(p.color_line().ok()?.color_stops().len());
            }
            Paint::VarRadialGradient(p) => {
                return self.var_gradient(p.color_line().ok()?.color_stops().len());
            }
            Paint::SweepGradient(p) => {
                return self.gradient(p.color_line().ok()?.color_stops().len());
            }
            Paint::VarSweepGradient(p) => {
                return self.var_gradient(p.color_line().ok()?.color_stops().len());
            }
            Paint::Glyph(p) => {
                self.clips.push(p.glyph_id().to_u16());
                let child = p.paint().ok()?;
                self.merging.push(true);
                self.paint(&child, depth + 1)?;
                if self.merging.pop() == Some(false) {
                    self.call('c');
                    self.paint(&child, depth + 1)?;
                }
                return Some(());
            }
            Paint::ColrGlyph(p) => return self.base_glyph(p.glyph_id().into(), depth + 1),
            Paint::Composite(p) => {
                let (source, backdrop) = (p.source_paint().ok()?, p.backdrop_paint().ok()?);
                self.call('l');
                self.paint(&backdrop, depth + 1)?;
                self.call('l');
                return self.paint(&source, depth + 1);
            }
            Paint::Transform(p) => p.transform().and_then(|_| p.paint()),
            Paint::VarTransform(p) => p.transform().and_then(|_| p.paint()),
            Paint::Translate(p) => p.paint(),
            Paint::VarTranslate(p) => p.paint(),
            Paint::Scale(p) => p.paint(),
            Paint::VarScale(p) => p.paint(),
            Paint::ScaleAroundCenter(p) => p.paint(),
            Paint::VarScaleAroundCenter(p) => p.paint(),
            Paint::ScaleUniform(p) => p.paint(),
            Paint::VarScaleUniform(p) => p.paint(),
            Paint::ScaleUniformAroundCenter(p) => p.paint(),
            Paint::VarScaleUniformAroundCenter(p) => p.paint(),
            Paint::Rotate(p) => p.paint(),
            Paint::VarRotate(p) => p.paint(),
            Paint::RotateAroundCenter(p) => p.paint(),
            Paint::VarRotateAroundCenter(p) => p.paint(),
            Paint::Skew(p) => p.paint(),
            Paint::VarSkew(p) => p.paint(),
            Paint::SkewAroundCenter(p) => p.paint(),
            Paint::VarSkewAroundCenter(p) => p.paint(),
        };
        self.paint(&child.ok()?, depth + 1)
    }
}
