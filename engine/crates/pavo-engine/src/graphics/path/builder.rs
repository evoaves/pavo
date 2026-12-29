//! Dựng [`Path`] có kiểm tra, và dữ liệu bất biến của nó: số nhận dạng, hộp bao, các đoạn.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::Error;
use crate::geometry::Point;

use super::work::{MAX_PATH_COORD, MAX_PATH_SEGMENTS, MAX_PIXEL_COORD};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Segment {
    MoveTo(Point),
    LineTo(Point),
    QuadTo(Point, Point),
    CubicTo(Point, Point, Point),
    Close,
}

/// Builds a [`Path`] piece by piece. Errors (wrong coordinates, drawing before `move_to`, too many segments) are recorded
/// and returned by [`PathBuilder::finish`], so a chain of calls does not need a check at each step.
///
/// After `close`, a drawing segment without `move_to` starts again from the start point of the subpath that was just closed.
#[derive(Debug, Clone, Default)]
pub struct PathBuilder {
    pub(super) segments: Vec<Segment>,
    /// Điểm đầu của đường con hiện tại (đích của `close`); `None` nếu chưa có `move_to`.
    start: Option<Point>,
    /// Có đường con đang mở (chưa `close`).
    open: bool,
    pub(super) error: Option<String>,
}

impl PathBuilder {
    /// An empty path.
    pub fn new() -> Self {
        Self::default()
    }

    fn fail(&mut self, message: String) {
        if self.error.is_none() {
            self.error = Some(message);
        }
    }

    /// Còn chỗ cho `extra` đoạn nữa không (ghi lỗi nếu không). Đoạn vẽ sau `close` còn kèm một
    /// `move_to` ngầm, nên phải tính cả đoạn đó.
    fn has_room(&mut self, extra: usize) -> bool {
        if self.error.is_some() {
            return false;
        }
        if self.segments.len().saturating_add(extra) > MAX_PATH_SEGMENTS {
            self.fail(format!("path has more than {MAX_PATH_SEGMENTS} segments"));
            return false;
        }
        true
    }

    /// Số đoạn một đoạn vẽ mới sẽ thêm: chính nó, cộng `move_to` ngầm nếu đường con trước đã đóng.
    fn drawing_cost(&self) -> usize {
        1 + usize::from(!self.open && self.start.is_some())
    }

    fn check_points(&mut self, points: &[Point]) -> bool {
        if self.error.is_some() {
            return false;
        }
        for p in points {
            if !(p.x.is_finite() && p.y.is_finite()) {
                self.fail(format!("path point {p:?} is not finite"));
                return false;
            }
            if p.x.abs() > MAX_PATH_COORD || p.y.abs() > MAX_PATH_COORD {
                self.fail(format!("path point {p:?} is beyond +/-{MAX_PATH_COORD} dp"));
                return false;
            }
        }
        true
    }

    /// Starts a new subpath at `to`.
    pub fn move_to(&mut self, to: Point) -> &mut Self {
        if self.has_room(1) && self.check_points(&[to]) {
            self.segments.push(Segment::MoveTo(to));
            self.start = Some(to);
            self.open = true;
        }
        self
    }

    /// Bảo đảm có đường con mở trước một đoạn vẽ; false (và ghi lỗi) nếu chưa từng `move_to`.
    fn begin_drawing(&mut self) -> bool {
        match (self.open, self.start) {
            (true, _) => true,
            (false, Some(start)) => {
                self.segments.push(Segment::MoveTo(start));
                self.open = true;
                true
            }
            (false, None) => {
                self.fail("path draws before any move_to".into());
                false
            }
        }
    }

    /// A straight line to `to`.
    pub fn line_to(&mut self, to: Point) -> &mut Self {
        if self.has_room(self.drawing_cost()) && self.check_points(&[to]) && self.begin_drawing() {
            self.segments.push(Segment::LineTo(to));
        }
        self
    }

    /// A quadratic Bézier with the control point `control`, to `to`.
    pub fn quad_to(&mut self, control: Point, to: Point) -> &mut Self {
        if self.has_room(self.drawing_cost())
            && self.check_points(&[control, to])
            && self.begin_drawing()
        {
            self.segments.push(Segment::QuadTo(control, to));
        }
        self
    }

    /// A cubic Bézier with two control points, to `to`.
    pub fn cubic_to(&mut self, control1: Point, control2: Point, to: Point) -> &mut Self {
        if self.has_room(self.drawing_cost())
            && self.check_points(&[control1, control2, to])
            && self.begin_drawing()
        {
            self.segments.push(Segment::CubicTo(control1, control2, to));
        }
        self
    }

    /// Closes the current subpath with a straight line back to its start point. It does nothing if there is no open subpath.
    pub fn close(&mut self) -> &mut Self {
        if self.open && self.has_room(1) {
            self.segments.push(Segment::Close);
            self.open = false;
        }
        self
    }

    /// Finishes. Error ([`Error::InvalidPath`]): there is a recorded error from above, the path has no drawing segment, or all
    /// points are the same (it degenerates to one point).
    pub fn finish(&self) -> Result<Path, Error> {
        if let Some(message) = &self.error {
            return Err(Error::InvalidPath(message.clone()));
        }
        if self.segments.is_empty() {
            return Err(Error::InvalidPath("path is empty".into()));
        }
        // Một lượt duyệt, không cấp phát: có đoạn vẽ không, và có điểm nào khác điểm đầu không.
        let mut drawn = false;
        let mut first: Option<Point> = None;
        let mut extent = false;
        for segment in &self.segments {
            if drawn && extent {
                break;
            }
            match *segment {
                Segment::MoveTo(a) => extent |= differs_from_first(&mut first, a),
                Segment::LineTo(a) => {
                    drawn = true;
                    extent |= differs_from_first(&mut first, a);
                }
                Segment::QuadTo(a, b) => {
                    drawn = true;
                    extent |= differs_from_first(&mut first, a);
                    extent |= differs_from_first(&mut first, b);
                }
                Segment::CubicTo(a, b, c) => {
                    drawn = true;
                    extent |= differs_from_first(&mut first, a);
                    extent |= differs_from_first(&mut first, b);
                    extent |= differs_from_first(&mut first, c);
                }
                Segment::Close => {}
            }
        }
        if !drawn {
            return Err(Error::InvalidPath("path has no drawing segment".into()));
        }
        if !extent {
            return Err(Error::InvalidPath(
                "all path points are the same (a point has no extent)".into(),
            ));
        }
        let mut bounds = [
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        ];
        for segment in &self.segments {
            let (points, count) = match *segment {
                Segment::MoveTo(a) | Segment::LineTo(a) => ([a; 3], 1),
                Segment::QuadTo(a, b) => ([a, b, b], 2),
                Segment::CubicTo(a, b, c) => ([a, b, c], 3),
                Segment::Close => ([Point::new(0.0, 0.0); 3], 0),
            };
            for p in &points[..count] {
                bounds = [
                    bounds[0].min(p.x),
                    bounds[1].min(p.y),
                    bounds[2].max(p.x),
                    bounds[3].max(p.y),
                ];
            }
        }
        Ok(Path {
            data: Arc::new(PathData {
                id: NEXT_PATH_ID.fetch_add(1, Ordering::Relaxed),
                bounds,
                segments: self.segments.as_slice().into(),
            }),
        })
    }
}

/// Số nhận dạng của path kế tiếp. Không bao giờ cấp lại (`u64` không cạn trong đời một tiến trình).
static NEXT_PATH_ID: AtomicU64 = AtomicU64::new(1);

/// Ghi điểm đầu tiên vào `first` (trả `false`); các điểm sau trả `true` nếu khác điểm đầu.
fn differs_from_first(first: &mut Option<Point>, p: Point) -> bool {
    match *first {
        None => {
            *first = Some(p);
            false
        }
        Some(f) => p != f,
    }
}

/// A checked path: it consists of subpaths of straight lines and quadratic and cubic Béziers, open or closed (dp).
///
/// It does not change after it is built; `clone` does not allocate and keeps the same data. Two paths are equal when they
/// have the same segments.
#[derive(Debug, Clone)]
pub struct Path {
    pub(super) data: Arc<PathData>,
}

/// Dữ liệu dùng chung của [`Path`]: số nhận dạng (khoá cache của bộ vẽ), hộp bao điểm (dp, kể cả điểm
/// điều khiển) và các đoạn.
#[derive(Debug)]
pub(super) struct PathData {
    pub(super) id: u64,
    pub(super) bounds: [f32; 4],
    pub(super) segments: Box<[Segment]>,
}

impl PartialEq for Path {
    /// The same identifier means equal (the same `finish`, and a path does not change); otherwise the segments are compared.
    /// All coordinates are finite (checked by [`PathBuilder::finish`]), so no NaN can make "the same path but different".
    fn eq(&self, other: &Self) -> bool {
        if self.data.id == other.data.id {
            return true;
        }
        #[cfg(test)]
        content_compares::count();
        self.data.segments == other.data.segments
    }
}

impl Path {
    /// The number of segments (including `move_to` and `close`).
    pub fn segment_count(&self) -> usize {
        self.data.segments.len()
    }

    /// Số nhận dạng, cấp ở [`PathBuilder::finish`], không bao giờ cấp lại; `clone` giữ nguyên.
    pub(crate) fn id(&self) -> u64 {
        self.data.id
    }

    /// Hộp bao `[min_x, min_y, max_x, max_y]` (dp) của mọi điểm, kể cả điểm điều khiển.
    pub(crate) fn control_bounds(&self) -> [f32; 4] {
        self.data.bounds
    }

    /// Kiểm toạ độ pixel của path ở `scale`: mọi điểm (kể cả điểm điều khiển) nhân `scale` phải hữu hạn và có độ lớn
    /// `≤ MAX_PIXEL_COORD`, nếu không là `InvalidPath`. Phép kiểm DUY NHẤT, dùng chung cho tessellation (`prepare`) và
    /// cull của bộ vẽ: path tràn là lỗi của path dù nằm ngoài clip. Đủ khi kiểm bốn cạnh hộp bao: với
    /// `scale` hữu hạn (cả âm) phép nhân `f32` đơn điệu, nên `x·scale` của mọi điểm nằm giữa `x0·scale` và `x1·scale`.
    pub(crate) fn check_pixel_range(&self, scale: f32) -> Result<(), Error> {
        let [x0, y0, x1, y1] = self.data.bounds;
        let fits = |v: f32| {
            let p = v * scale;
            p.is_finite() && p.abs() <= MAX_PIXEL_COORD
        };
        if [x0, y0, x1, y1].into_iter().all(fits) {
            Ok(())
        } else {
            Err(Error::InvalidPath(format!(
                "path bounds {:?} at scale {scale} are not finite pixel coordinates within \
                 +/-{MAX_PIXEL_COORD}",
                self.data.bounds
            )))
        }
    }

    /// Cạnh lớn hơn (pixel) của hộp bao ở `scale`, đúng số `prepare` tính (nhân `f32` đơn điệu nên min/max đổi chỗ
    /// được với phép nhân), không dựng path lyon.
    pub(crate) fn pixel_extent(&self, scale: f32) -> f64 {
        let [x0, y0, x1, y1] = self.data.bounds;
        let width = f64::from(x1 * scale) - f64::from(x0 * scale);
        let height = f64::from(y1 * scale) - f64::from(y0 * scale);
        width.max(height).max(0.0)
    }

    /// Số bản `Path` đang chia dữ liệu này (chỉ test).
    #[cfg(test)]
    pub(crate) fn strong_count(&self) -> usize {
        Arc::strong_count(&self.data)
    }

    /// Địa chỉ khối dữ liệu dùng chung (chỉ test, móc PA-33).
    #[cfg(test)]
    pub(crate) fn data_address(&self) -> usize {
        Arc::as_ptr(&self.data) as usize
    }
}

/// Bộ đếm chỉ test: số lần [`Path::eq`] phải so các đoạn (hai path khác số nhận dạng), theo luồng.
/// Cấu trúc nội bộ, không đo thời gian: test damage dùng nó để chứng minh path giữ nguyên (`clone` của cùng `Path`) không
/// bao giờ bị so nội dung.
#[cfg(test)]
pub(crate) mod content_compares {
    use std::cell::Cell;

    thread_local! {
        static COUNT: Cell<u64> = const { Cell::new(0) };
    }

    /// Một lần so nội dung.
    pub(super) fn count() {
        COUNT.with(|n| n.set(n.get() + 1));
    }

    /// Số lần so nội dung trên luồng này từ lần gọi trước, rồi đặt lại.
    pub(crate) fn take() -> u64 {
        COUNT.with(|n| n.replace(0))
    }
}
