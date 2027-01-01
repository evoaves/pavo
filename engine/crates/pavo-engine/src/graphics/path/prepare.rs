//! Bước trước lyon: đổi sang pixel vật lý, hàn đỉnh, đếm cặp đoạn và hoạt động quét để chặn chi phí.

use std::collections::HashMap;

use lyon_tessellation as lyon;
use lyon_tessellation::Orientation;
use lyon_tessellation::math::point;
use lyon_tessellation::path::PathEvent;
use lyon_tessellation::path::iterator::PathIterator;

use crate::error::Error;
use crate::geometry::Point;

use super::builder::{Path, Segment};
use super::mesh::{MeshLimits, check_resolution};
use super::split::{Parts, Rings, Tees, convex_turn, nodes_of};
use super::work::{
    MAX_FLATTEN_STEPS, MAX_OVERLAP_TESTS, MAX_PIXEL_COORD, MAX_SEPARATION_EDGES, MAX_WELD,
    PairCount, SMALL_PART_EDGES, Stop, WELD_RELATIVE, WorkMeter, fill_lyon_units, weights,
};

impl Path {
    /// Dựng path của lyon ở pixel vật lý (đổi dp → pixel đúng một lần ở đây). Mọi toạ độ SAU khi nhân
    /// `scale` phải hữu hạn và không vượt `MAX_PIXEL_COORD`, nếu không là `Err` (kiểm ở dp không đủ:
    /// `scale` lớn có thể làm tràn): [`Path::check_pixel_range`] trước, rồi từng điểm lúc đổi. Đồng thời đo
    /// kích thước và ước lượng số bước làm phẳng ở
    /// `tolerance` để [`Prepared::check_work`] chặn chi phí tính toán.
    pub(super) fn prepare(&self, scale: f32, tolerance: f32) -> Result<Prepared, Error> {
        self.prepare_with_ends(scale, tolerance, None)
    }

    /// Như [`Path::prepare`], cho phép tô: đỉnh gần trùng của các đường con đã hàn ([`Path::weld`]). Kiểm miền toạ độ
    /// TRƯỚC khi hàn: ngoài miền đó khoá ô của phép hàn bão hoà, mọi đỉnh dồn vào một ô và số bước thành `n²`.
    ///
    /// Công hàn chỉ tính vào khung ([`WorkMeter::charge_frame`]), không vào trần [`U_PATH`]: thêm phép hàn không được làm
    /// mất path sát trần mà trước đây tô được.
    pub(super) fn prepare_fill(
        &self,
        scale: f32,
        tolerance: f32,
        meter: &mut WorkMeter,
    ) -> Result<Prepared, Stop> {
        self.check_pixel_range(scale)?;
        let mut ends = None;
        if self.has_many_contours() {
            meter.charge_frame(weights::WELD.saturating_mul(self.segment_count() as u64))?;
            let mut visited = 0;
            ends = self.weld(scale, &mut visited);
            meter.charge_frame(weights::TEST.saturating_mul(visited))?;
        }
        Ok(self.prepare_with_ends(scale, tolerance, ends)?)
    }

    /// Có từ hai đường con trở lên.
    fn has_many_contours(&self) -> bool {
        let starts = |s: &&Segment| matches!(s, Segment::MoveTo(_));
        self.data.segments.iter().filter(starts).nth(1).is_some()
    }

    /// Đầu mút của mọi đoạn (kể cả `MoveTo`, theo thứ tự trong path) ở pixel vật lý, trong đó đầu mút cách một đầu mút
    /// đứng trước không quá sai số làm tròn `f32` thì lấy đúng toạ độ của đầu mút đó. `None` khi không có gì để hàn.
    ///
    /// Đỉnh chung mà mỗi hình tính riêng lệch nhau ở bit cuối, tạo ra cạnh gần trùng khít và khe mảnh cỡ
    /// `1e-5` px. Lượt quét của lyon coi đỉnh cách cạnh dưới nửa tolerance là nằm trên cạnh, xếp sai thứ tự các cạnh đó
    /// và bỏ sót tam giác, có khi cả một hình. Đỉnh trùng đúng từng bit thì không có lỗi này.
    ///
    /// Khoảng hàn là [`WELD_RELATIVE`] lần toạ độ lớn nhất, không quá [`MAX_WELD`]: chỉ nhiễu làm tròn, dưới một nút snap.
    /// Path một đường con không hàn. Cộng số đỉnh gốc đã xét vào `visited`: các đỉnh gốc cách nhau quá `reach` nên mỗi ô có
    /// nhiều nhất 64 đỉnh, miễn là toạ độ đã qua [`Path::check_pixel_range`].
    pub(super) fn weld(&self, scale: f32, visited: &mut u64) -> Option<Vec<lyon::math::Point>> {
        if !self.has_many_contours() {
            return None;
        }
        let largest = self
            .data
            .bounds
            .iter()
            .fold(0.0, |m: f32, v| m.max(v.abs()));
        let reach = (f64::from(largest) * f64::from(scale) * WELD_RELATIVE).min(MAX_WELD);
        if !(reach.is_finite() && reach > 0.0) {
            return None;
        }
        // Ô rộng 8 lần khoảng hàn: đa số đỉnh chỉ phải tra một ô, và mỗi ô có ít đỉnh gốc (chúng cách nhau quá `reach`).
        let cell = |v: f64| (v / (8.0 * reach)).floor() as i64;
        let mut ends: Vec<lyon::math::Point> = Vec::with_capacity(self.data.segments.len());
        // Mỗi ô là một danh sách móc nối các đỉnh gốc: `newest[ô]` là đỉnh mới nhất, `older[k]` là đỉnh đứng trước `k`.
        let mut newest: HashMap<[i64; 2], usize> = HashMap::with_capacity(self.data.segments.len());
        let mut older: Vec<Option<usize>> = Vec::with_capacity(self.data.segments.len());
        let mut moved = false;
        for segment in self.data.segments.iter() {
            let (Segment::MoveTo(a)
            | Segment::LineTo(a)
            | Segment::QuadTo(_, a)
            | Segment::CubicTo(_, _, a)) = *segment
            else {
                continue;
            };
            let at = point(a.x * scale, a.y * scale);
            let (x, y) = (f64::from(at.x), f64::from(at.y));
            let mut root = None;
            for cx in cell(x - reach)..=cell(x + reach) {
                for cy in cell(y - reach)..=cell(y + reach) {
                    let mut next = newest.get(&[cx, cy]).copied();
                    while let Some(k) = next {
                        *visited += 1;
                        let q = ends[k];
                        if (f64::from(q.x) - x).abs() <= reach
                            && (f64::from(q.y) - y).abs() <= reach
                        {
                            // Đỉnh gốc đứng trước nhất, không phụ thuộc thứ tự tra ô.
                            root = Some(root.map_or(k, |r: usize| r.min(k)));
                        }
                        next = older[k];
                    }
                }
            }
            let k = ends.len();
            if let Some(root) = root {
                moved |= ends[root] != at;
                ends.push(ends[root]);
                older.push(None);
            } else {
                ends.push(at);
                older.push(newest.insert([cell(x), cell(y)], k));
            }
        }
        moved.then_some(ends)
    }

    /// [`Path::prepare`] với đầu mút của các đoạn thay bằng `ends` (pixel vật lý, một điểm mỗi đoạn trừ `Close`).
    fn prepare_with_ends(
        &self,
        scale: f32,
        tolerance: f32,
        ends: Option<Vec<lyon::math::Point>>,
    ) -> Result<Prepared, Error> {
        self.check_pixel_range(scale)?;
        let mut ends = ends.into_iter().flatten();
        let tolerance = f64::from(tolerance);
        let mut bounds = Bounds::default();
        let mut p = |q: Point| -> Result<lyon::math::Point, Error> {
            let (x, y) = (q.x * scale, q.y * scale);
            if !(x.is_finite() && y.is_finite())
                || x.abs() > MAX_PIXEL_COORD
                || y.abs() > MAX_PIXEL_COORD
            {
                return Err(Error::InvalidPath(format!(
                    "point {q:?} at scale {scale} is not a finite pixel coordinate within \
                     +/-{MAX_PIXEL_COORD}"
                )));
            }
            bounds.add(x, y);
            Ok(point(x, y))
        };
        let mut builder = lyon::path::Path::builder();
        let mut open = false;
        let mut steps = 0u64;
        let mut subpaths = 0u64;
        let mut pieces = Vec::new();
        let mut last = point(0.0, 0.0);
        let mut subpath_start = last;
        let mut drawn = 0u64;
        let mut turns = 0u64;
        // Chỉ số đoạn đầu của mỗi đường con.
        let mut rings = Vec::new();
        for segment in self.data.segments.iter() {
            match *segment {
                Segment::MoveTo(a) => {
                    if open {
                        // Tô đóng ngầm đường con đang mở: cạnh đóng cũng có thể cắt đoạn khác.
                        add_closing_piece(&mut pieces, &mut steps, last, subpath_start);
                        builder.end(false);
                    }
                    rings.push(pieces.len());
                    let at = p(a)?;
                    last = ends.next().unwrap_or(at);
                    subpath_start = last;
                    builder.begin(last);
                    subpaths += 1;
                    open = true;
                }
                Segment::LineTo(a) => {
                    let at = p(a)?;
                    let to = ends.next().unwrap_or(at);
                    builder.line_to(to);
                    steps += 1;
                    drawn += 1;
                    pieces.push(Piece::line(last, to));
                    last = to;
                }
                Segment::QuadTo(c, a) => {
                    let (control, at) = (p(c)?, p(a)?);
                    let to = ends.next().unwrap_or(at);
                    builder.quadratic_bezier_to(control, to);
                    steps += flatten_steps(polygon_length(&[last, control, to]), tolerance);
                    drawn += 1;
                    turns += 1;
                    pieces.push(Piece::curve(&[last, control, to]));
                    last = to;
                }
                Segment::CubicTo(c1, c2, a) => {
                    let (control1, control2, at) = (p(c1)?, p(c2)?, p(a)?);
                    let to = ends.next().unwrap_or(at);
                    builder.cubic_bezier_to(control1, control2, to);
                    steps +=
                        flatten_steps(polygon_length(&[last, control1, control2, to]), tolerance);
                    drawn += 1;
                    turns += 3;
                    pieces.push(Piece::curve(&[last, control1, control2, to]));
                    last = to;
                }
                Segment::Close => {
                    drawn += u64::from(last != subpath_start);
                    add_closing_piece(&mut pieces, &mut steps, last, subpath_start);
                    last = subpath_start;
                    builder.end(true);
                    open = false;
                }
            }
        }
        if open {
            add_closing_piece(&mut pieces, &mut steps, last, subpath_start);
            builder.end(false);
        }
        // Mọi đoạn vẽ đứng sau một `MoveTo` (`PathBuilder` chèn `move_to` ngầm), nên các đoạn của một đường con là đoạn
        // `[rings[k], rings[k + 1])` của `pieces`.
        rings.push(pieces.len());
        for window in rings.windows(2) {
            if window[1] > window[0] {
                let ring = [window[0], window[1] - 1];
                for piece in &mut pieces[window[0]..window[1]] {
                    piece.ring = ring;
                }
            }
        }
        Ok(Prepared {
            path: builder.build(),
            extent: bounds.extent(),
            steps,
            subpaths,
            drawn,
            turns,
            pieces,
        })
    }
}

/// Một đoạn của path sau khi đổi sang pixel vật lý, dùng để đếm giao điểm tiềm năng khi tô. Gồm cả
/// cạnh ĐÓNG của mỗi đường con (tường minh hay ngầm định): tô luôn đóng đường con.
#[derive(Debug, Clone, Copy)]
pub(super) struct Piece {
    /// Hộp bao `[min_x, min_y, max_x, max_y]` (điểm điều khiển bao cả đường cong Bézier).
    pub(super) bbox: [f32; 4],
    pub(super) start: lyon::math::Point,
    pub(super) end: lyon::math::Point,
    /// Đoạn thẳng (không phải Bézier).
    pub(super) line: bool,
    /// Chỉ số (trong `Prepared::pieces`) của đoạn đầu và đoạn cuối của đường con chứa đoạn này; các đoạn của một đường
    /// con nằm liền nhau theo thứ tự vẽ, cạnh đóng (nếu có) ở cuối.
    pub(super) ring: [usize; 2],
}

impl Piece {
    pub(super) fn line(start: lyon::math::Point, end: lyon::math::Point) -> Self {
        Self {
            bbox: bounding_box(&[start, end]),
            start,
            end,
            line: true,
            ring: [0; 2],
        }
    }

    /// Bézier với `points` là điểm đầu, các điểm điều khiển, điểm cuối.
    fn curve(points: &[lyon::math::Point]) -> Self {
        Self {
            bbox: bounding_box(points),
            start: points[0],
            end: points[points.len() - 1],
            line: false,
            ring: [0; 2],
        }
    }

    /// Hai đoạn chung cả hai đầu mút (so đúng toạ độ pixel `f32`).
    fn shares_both_endpoints(&self, other: &Self) -> bool {
        (self.start == other.start && self.end == other.end)
            || (self.start == other.end && self.end == other.start)
    }

    /// `self` (chỉ số `i`) và `other` (chỉ số `j`) là hai đoạn liền nhau của cùng một đường con, kể cả đoạn cuối với
    /// đoạn đầu (khi tô, đường con luôn khép kín): chúng gặp nhau ở chỗ nối giữa hai đoạn.
    fn adjacent(&self, i: usize, other: &Self, j: usize) -> bool {
        let (lo, hi) = (i.min(j), i.max(j));
        self.ring == other.ring && (hi - lo == 1 || [lo, hi] == self.ring)
    }

    /// Cặp đã đếm (hộp bao chồng nhau, không [`Piece::only_touches`]) được miễn khỏi cặp xa: hai đoạn liền nhau của
    /// một đường con, mà hoặc cả hai là đoạn thẳng, hoặc chỉ chung đúng một đầu mút (chỗ nối của chúng). Mỗi chỗ nối miễn
    /// nhiều nhất một cặp, nên số cặp được miễn không quá số đoạn. Đường cong với dây cung của nó (đường con hai đoạn,
    /// chung cả hai đầu mút, có thể cắt nhau ở lòng) và mọi cặp chung đầu mút mà không liền nhau (quạt đường cong từ
    /// một đỉnh, cạnh thẳng chồng khít ở hai đường con) đều là cặp xa.
    fn at_junction(&self, i: usize, other: &Self, j: usize) -> bool {
        self.adjacent(i, other, j)
            && ((self.line && other.line) || !self.shares_both_endpoints(other))
    }

    /// Hai đoạn THẲNG chung một đầu mút và chỉ gặp nhau tại đó (không thẳng hàng chồng lên nhau):
    /// không thể sinh giao điểm mới nên không tính. Mọi trường hợp khác (Bézier kề nhau, đoạn của
    /// hai đường con khác nhau, đoạn thẳng gập ngược chồng lên nhau) đều tính, kể cả khi kề nhau
    /// trong path: hai Bézier chung đầu mút vẫn có thể cắt nhau chỗ khác.
    fn only_touches(&self, other: &Self) -> bool {
        if !(self.line && other.line) {
            return false;
        }
        // Mỗi đoạn có hai đầu mút; với mỗi đầu mút, `far` là đầu còn lại.
        let ends = |piece: &Self| [(piece.start, piece.end), (piece.end, piece.start)];
        for (shared, far_a) in ends(self) {
            for (other_end, far_b) in ends(other) {
                if shared != other_end {
                    continue;
                }
                let (dx1, dy1) = (
                    f64::from(far_a.x) - f64::from(shared.x),
                    f64::from(far_a.y) - f64::from(shared.y),
                );
                let (dx2, dy2) = (
                    f64::from(far_b.x) - f64::from(shared.x),
                    f64::from(far_b.y) - f64::from(shared.y),
                );
                // Không thẳng hàng, hoặc thẳng hàng nhưng đi ngược chiều từ đầu mút chung.
                return dx1 * dy2 - dy1 * dx2 != 0.0 || dx1 * dx2 + dy1 * dy2 <= 0.0;
            }
        }
        false
    }

    /// Hai đoạn THẲNG chắc chắn không chạm nhau: một đoạn nằm hẳn về một phía của đường thẳng chứa đoạn kia.
    fn apart(&self, other: &Self) -> bool {
        let one_side = |of: &Self, piece: &Self| {
            let [a, b, p, q] = [of.start, of.end, piece.start, piece.end]
                .map(|v| [f64::from(v.x), f64::from(v.y)]);
            let side = |p: [f64; 2]| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
            side(p) * side(q) > 0.0
        };
        self.line && other.line && (one_side(self, other) || one_side(other, self))
    }
}

/// Thêm cạnh đóng `last -> start` (nếu có độ dài) vào danh sách đoạn và số bước làm phẳng.
fn add_closing_piece(
    pieces: &mut Vec<Piece>,
    steps: &mut u64,
    last: lyon::math::Point,
    start: lyon::math::Point,
) {
    if last != start {
        pieces.push(Piece::line(last, start));
        *steps += 1;
    }
}

/// Hộp bao `[min_x, min_y, max_x, max_y]` của các điểm.
fn bounding_box(points: &[lyon::math::Point]) -> [f32; 4] {
    let mut b = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    for p in points {
        b = [b[0].min(p.x), b[1].min(p.y), b[2].max(p.x), b[3].max(p.y)];
    }
    b
}

/// Hộp bao (pixel vật lý) của mọi điểm, kể cả điểm điều khiển.
#[derive(Debug, Clone, Copy)]
pub(super) struct Bounds {
    min: (f32, f32),
    max: (f32, f32),
}

impl Default for Bounds {
    fn default() -> Self {
        Self {
            min: (f32::INFINITY, f32::INFINITY),
            max: (f32::NEG_INFINITY, f32::NEG_INFINITY),
        }
    }
}

impl Bounds {
    pub(super) fn add(&mut self, x: f32, y: f32) {
        self.min = (self.min.0.min(x), self.min.1.min(y));
        self.max = (self.max.0.max(x), self.max.1.max(y));
    }

    /// Cạnh lớn hơn của hộp bao (0 nếu chưa có điểm).
    pub(super) fn extent(&self) -> f64 {
        let width = f64::from(self.max.0) - f64::from(self.min.0);
        let height = f64::from(self.max.1) - f64::from(self.min.1);
        width.max(height).max(0.0)
    }
}

/// Chiều dài đa giác điều khiển (pixel).
pub(super) fn polygon_length(points: &[lyon::math::Point]) -> f64 {
    points
        .windows(2)
        .map(|pair| {
            let dx = f64::from(pair[1].x) - f64::from(pair[0].x);
            let dy = f64::from(pair[1].y) - f64::from(pair[0].y);
            dx.hypot(dy)
        })
        .sum()
}

/// Ước lượng số đoạn thẳng khi làm phẳng một đường cong có đa giác điều khiển dài `length` pixel ở
/// `tolerance`: `ceil(sqrt(length / tolerance))`, tối thiểu 1. Số đoạn của lyon tỉ lệ với căn bậc hai
/// của (độ cong / tolerance); chiều dài đa giác điều khiển chặn trên độ cong.
pub(super) fn flatten_steps(length: f64, tolerance: f64) -> u64 {
    // `as u64` từ f64 bão hoà (không tràn), NaN thành 0: cả hai đều an toàn cho phép cộng bão hoà.
    ((length / tolerance).sqrt().ceil() as u64).max(1)
}

/// Path của lyon cùng số đo cần để chặn chi phí tính toán.
pub(super) struct Prepared {
    pub(super) path: lyon::path::Path,
    /// Cạnh lớn hơn của hộp bao (pixel vật lý).
    pub(super) extent: f64,
    /// Ước lượng số bước làm phẳng (xem [`flatten_steps`]).
    pub(super) steps: u64,
    /// Số đường con (mỗi `begin`).
    pub(super) subpaths: u64,
    /// Số đoạn được vẽ khi nét (thẳng, Bézier, `close` có độ dài): mỗi đoạn một chỗ nối.
    pub(super) drawn: u64,
    /// Chỗ quay gắt có thể có trong các đường cong (bậc 2: 1, bậc 3: 3): ở đó lyon dùng kiểu nối thật thay vì
    /// miter của bước làm phẳng (góc giữa hai dây cung liên tiếp từ 90°).
    pub(super) turns: u64,
    /// Các đoạn vẽ (kể cả cạnh đóng của mọi đường con) theo thứ tự trong path.
    pub(super) pieces: Vec<Piece>,
}

impl Prepared {
    /// Chặn chi phí tính toán TRƯỚC khi gọi lyon. `extra_steps` là chi phí thêm của nét (nối/đầu
    /// tròn). Lỗi: tolerance nhỏ hơn độ phân giải theo kích thước path (`InvalidPath`), hoặc tổng
    /// bước vượt `MAX_FLATTEN_STEPS` (`Budget`).
    pub(super) fn check_work(&self, tolerance: f32, extra_steps: u64) -> Result<(), Error> {
        check_resolution(self.extent, tolerance)?;
        let total = self.steps.saturating_add(extra_steps);
        if total > MAX_FLATTEN_STEPS {
            return Err(Error::Budget(format!(
                "path needs an estimated {total} flattening steps at tolerance {tolerance} px, above \
                 the limit of {MAX_FLATTEN_STEPS}"
            )));
        }
        Ok(())
    }

    /// Mọi kiểm trước khi tô bằng lượt quét hướng `sweep`: trần bước, đếm cặp và hoạt động quét (công tiêu vào `meter` khi
    /// nó xảy ra). Trả công phần lyon, chưa tiêu.
    pub(super) fn check_fill(
        &self,
        tolerance: f32,
        sweep: Orientation,
        limits: MeshLimits,
        meter: &mut WorkMeter,
    ) -> Result<u64, Stop> {
        let far = self.check_pairs(tolerance, limits, meter)?;
        self.sweep_units(tolerance, sweep, far, meter)
    }

    /// Phần của [`Self::check_fill`] không phụ thuộc hướng quét: trần bước và đếm cặp. Trả số cặp xa.
    pub(super) fn check_pairs(
        &self,
        tolerance: f32,
        limits: MeshLimits,
        meter: &mut WorkMeter,
    ) -> Result<u64, Stop> {
        self.check_work(tolerance, 0)?;
        let pairs = self.pair_count::<false>(limits.max_crossing_pairs, meter)?;
        Ok(pairs.far)
    }

    /// Đếm hoạt động quét theo hướng `sweep` (công tiêu vào `meter`) và trả công phần lyon, chưa tiêu.
    pub(super) fn sweep_units(
        &self,
        tolerance: f32,
        sweep: Orientation,
        far: u64,
        meter: &mut WorkMeter,
    ) -> Result<u64, Stop> {
        meter.charge(self.steps.saturating_mul(weights::ACTIVITY_COUNT))?;
        let activity = self.sweep_activity(tolerance, sweep);
        Ok(fill_lyon_units(self.steps, activity, far))
    }

    /// Đếm cặp đoạn có hộp bao chồng nhau khi TÔ bằng quét theo trục dài hơn. Đoạn gồm cả cạnh đóng của mọi đường
    /// con. Chỉ hai đoạn THẲNG chung đầu mút và chỉ gặp nhau ở đó là không tính ([`Piece::only_touches`]); mọi cặp
    /// khác, kể cả kề nhau, là một cặp (`pairs`). Cặp xa (`far`) là cặp không được miễn ở chỗ nối
    /// ([`Piece::at_junction`]); `Error::Budget` khi số cặp xa vượt `max_far`.
    ///
    /// Mỗi phép so hộp bao tiêu `weights::TEST` đơn vị của `meter` khi nó xảy ra: phép so kế tiếp làm vượt ngân
    /// sách thì dừng (`Deferred`, hay `Budget` ở trần [`U_PATH`]), phần đã chạy vẫn tính. Phép đếm còn tự bị chặn
    /// bởi `MAX_OVERLAP_TESTS` phép so.
    ///
    /// `EXACT`: hai đoạn thẳng chồng hộp bao mà không chạm nhau ([`Piece::apart`]) không phải là cặp.
    pub(super) fn pair_count<const EXACT: bool>(
        &self,
        max_far: u64,
        meter: &mut WorkMeter,
    ) -> Result<PairCount, Stop> {
        let pieces = &self.pieces;
        let mut spans = [
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
        ];
        for piece in pieces {
            let b = piece.bbox;
            spans = [
                spans[0].min(b[0]),
                spans[1].max(b[2]),
                spans[2].min(b[1]),
                spans[3].max(b[3]),
            ];
        }
        // Quét theo trục có độ dài lớn hơn: bớt số so sánh cho đường dài và mảnh.
        let (lo, hi, other_lo, other_hi) = if spans[1] - spans[0] >= spans[3] - spans[2] {
            (0, 2, 1, 3)
        } else {
            (1, 3, 0, 2)
        };
        let mut order: Vec<usize> = (0..pieces.len()).collect();
        order.sort_unstable_by(|&a, &b| pieces[a].bbox[lo].total_cmp(&pieces[b].bbox[lo]));
        // Số phép so còn tiêu được trước khi chạm ngân sách khung hay trần của path.
        let affordable = meter.allowance() / weights::TEST;
        let mut count = PairCount {
            pairs: 0,
            far: 0,
            tests: 0,
        };
        for (position, &i) in order.iter().enumerate() {
            let a = &pieces[i];
            for &j in &order[position + 1..] {
                let b = &pieces[j];
                if b.bbox[lo] > a.bbox[hi] {
                    break;
                }
                if count.tests == affordable {
                    // Phép so kế tiếp không vừa: tính phần đã chạy, rồi để đồng hồ báo lý do dừng.
                    meter.charge(count.tests * weights::TEST)?;
                    meter.charge(weights::TEST)?;
                    return Err(Stop::Deferred);
                }
                count.tests += 1;
                if count.tests > MAX_OVERLAP_TESTS {
                    meter.charge((count.tests - 1) * weights::TEST)?;
                    return Err(Stop::Failed(Error::Budget(format!(
                        "path is too dense to tessellate: more than {MAX_OVERLAP_TESTS} bounding \
                         box comparisons"
                    ))));
                }
                let overlaps =
                    b.bbox[other_lo] <= a.bbox[other_hi] && a.bbox[other_lo] <= b.bbox[other_hi];
                if overlaps && !a.only_touches(b) && !(EXACT && a.apart(b)) {
                    count.pairs += 1;
                    if !a.at_junction(i, b, j) {
                        count.far += 1;
                        if count.far > max_far {
                            meter.charge(count.tests * weights::TEST)?;
                            return Err(Stop::Failed(Error::Budget(format!(
                                "path has more than {max_far} overlapping pairs of segments that do not \
                                 meet at a joint (too many possible self-intersections to fill)"
                            ))));
                        }
                    }
                }
            }
        }
        meter.charge(count.tests * weights::TEST)?;
        Ok(count)
    }

    /// Có ít nhất hai đường con là đa giác lồi (sau snap): tô theo phần thì chúng không cần đếm cặp, không cần lyon.
    pub(super) fn has_convex_contours(&self) -> bool {
        let convex = |ring: &&[Piece]| {
            (3..=MAX_SEPARATION_EDGES).contains(&ring.len())
                && ring.iter().all(|piece| piece.line)
                && convex_turn(&nodes_of(ring)) != 0
        };
        let mut rings = self.pieces.chunk_by(|a, b| a.ring == b.ring);
        rings.by_ref().find(convex).is_some() && rings.any(|ring| convex(&ring))
    }

    /// Kiểm một path tô theo phần: tách nó thành các phần có vùng trong rời nhau ([`Self::split`]), rồi đếm cặp cắt nhau
    /// thật trong từng phần. Tổng số cặp xa không vượt `max_crossing_pairs`, tổng công không vượt [`U_PATH`]. Trả các phần
    /// và công phần lyon của chúng, chưa tiêu. Chạy trước [`Self::check_fill`] khi [`Self::has_convex_contours`], và sau
    /// khi [`Self::check_fill`] từ chối một path khác vì trần (công của lần kiểm đó vẫn tính).
    ///
    /// `None` khi [`Self::split`] dừng vì đỉnh chữ T. `rings` là của path này, trống ở lần tách đầu.
    pub(super) fn check_parts(
        &self,
        tolerance: f32,
        limits: MeshLimits,
        tees: Tees,
        rings: &mut Option<Rings>,
        meter: &mut WorkMeter,
    ) -> Result<Option<(Parts, u64)>, Stop> {
        // Công làm phẳng đường cong không giảm khi tách: không vừa thì khỏi tách.
        let curve_steps = self.steps.saturating_sub(self.pieces.len() as u64);
        meter.check_path(weights::STEP_FILL.saturating_mul(curve_steps))?;
        let Some(parts) = self.split(tolerance, tees, rings, meter)? else {
            return Ok(None);
        };
        let mut far = 0;
        let mut units = 0_u64;
        for part in &parts.rest {
            let pairs = part.pair_count::<true>(limits.max_crossing_pairs - far, meter)?;
            far += pairs.far;
            let edges = part.pieces.len() as u64;
            let activity = if edges <= SMALL_PART_EDGES && part.steps == edges {
                edges * edges
            } else {
                meter.charge(part.steps.saturating_mul(weights::ACTIVITY_COUNT))?;
                part.sweep_activity(tolerance, Orientation::Vertical)
            };
            units = units.saturating_add(fill_lyon_units(part.steps, activity, pairs.far));
            meter.check_path(units)?;
        }
        Ok(Some((parts, units)))
    }

    /// Path này với đường cong có chỗ uốn gấp thay bằng các dây cung của nó, để lyon nối tròn ở đó (nét kiểu nối `Round`,
    /// nửa bề rộng `half`). Trong một đường cong, lyon nối hai dây cung quay dưới 90° bằng miter không giới hạn, thò ra ngoài nét
    /// `half·(1/cos(θ/2) − 1)`. `None`: không chỗ nào thò quá `limit` pixel. Gọi sau [`Self::check_work`], vốn chặn số bước.
    pub(super) fn round_turns(&self, half: f32, tolerance: f32, limit: f32) -> Option<Self> {
        // cos(θ/2) nhỏ nhất còn chấp nhận; quay từ 90° lyon đã dùng kiểu nối thật.
        let least = half / (half + limit);
        if self.turns == 0 || least <= std::f32::consts::FRAC_1_SQRT_2 {
            return None;
        }
        let sharp = |points: &[lyon::math::Point]| {
            points.windows(3).any(|w| {
                let (a, b) = (w[1] - w[0], w[2] - w[1]);
                let cos = a.dot(b) / (a.length() * b.length());
                cos > 0.0 && ((1.0 + cos) / 2.0).sqrt() < least
            })
        };
        // Các đỉnh làm phẳng của `event`, như lyon tự làm; rỗng nếu không phải đường cong.
        let flatten = |event: PathEvent, points: &mut Vec<lyon::math::Point>| {
            points.clear();
            match event {
                PathEvent::Quadratic { from, ctrl, to } => {
                    points.push(from);
                    lyon::geom::QuadraticBezierSegment { from, ctrl, to }
                        .for_each_flattened(tolerance, &mut |line| points.push(line.to));
                }
                PathEvent::Cubic {
                    from,
                    ctrl1,
                    ctrl2,
                    to,
                } => {
                    points.push(from);
                    lyon::geom::CubicBezierSegment {
                        from,
                        ctrl1,
                        ctrl2,
                        to,
                    }
                    .for_each_flattened(tolerance, &mut |line| points.push(line.to));
                }
                _ => {}
            }
        };
        let mut points = Vec::new();
        // Hầu hết path không có chỗ uốn gấp: dò trước, không chép path.
        let found = self.path.iter().any(|event| {
            flatten(event, &mut points);
            sharp(&points)
        });
        if !found {
            return None;
        }
        let mut builder = lyon::path::Path::builder();
        let mut chords = 0_u64;
        for event in &self.path {
            flatten(event, &mut points);
            if sharp(&points) {
                chords += points.len() as u64 - 2;
                for &to in &points[1..] {
                    builder.line_to(to);
                }
            } else {
                builder.path_event(event);
            }
        }
        Some(Self {
            path: builder.build(),
            extent: self.extent,
            steps: self.steps,
            subpaths: self.subpaths,
            drawn: self.drawn.saturating_add(chords),
            turns: self.turns,
            pieces: Vec::new(),
        })
    }

    /// Số đoạn mà lyon thật sự sinh khi làm phẳng path ở `tolerance` (kể cả đỉnh đầu mỗi đường con).
    pub(super) fn flattened_steps(&self, tolerance: f32) -> u64 {
        self.path.iter().flattened(tolerance).count() as u64
    }

    /// Hoạt động quét `A` của path đã làm phẳng ở `tolerance`: Σ qua mọi đỉnh, số cạnh
    /// (cả cạnh đóng ngầm của mọi đường con) có `y_min < y_đỉnh < y_max`. Tính bằng Σ qua cạnh, số đỉnh nằm hẳn
    /// trong khoảng `y` của cạnh: một lần sắp xếp, hai tìm kiếm nhị phân mỗi cạnh. Bão hoà. `Horizontal`: như thế với `x` thay
    /// cho `y` (lyon quét path đã xoay 90°).
    pub(super) fn sweep_activity(&self, tolerance: f32, sweep: Orientation) -> u64 {
        let along = |p: lyon::math::Point| match sweep {
            Orientation::Vertical => p.y,
            Orientation::Horizontal => p.x,
        };
        let mut ys: Vec<f32> = Vec::new();
        let mut edges: Vec<(f32, f32)> = Vec::new();
        for event in self.path.iter().flattened(tolerance) {
            match event {
                PathEvent::Begin { at } => ys.push(along(at)),
                PathEvent::Line { from, to } => {
                    ys.push(along(to));
                    edges.push((along(from), along(to)));
                }
                PathEvent::End { last, first, .. } => {
                    if last != first {
                        edges.push((along(last), along(first)));
                    }
                }
                // `flattened` chỉ sinh đoạn thẳng.
                PathEvent::Quadratic { .. } | PathEvent::Cubic { .. } => {}
            }
        }
        ys.sort_unstable_by(f32::total_cmp);
        let mut activity = 0u64;
        for (y0, y1) in edges {
            let (lo, hi) = (y0.min(y1), y0.max(y1));
            let below = ys.partition_point(|&y| y < hi);
            let at_or_above = ys.partition_point(|&y| y <= lo);
            activity = activity.saturating_add(below.saturating_sub(at_or_above) as u64);
        }
        activity
    }
}
