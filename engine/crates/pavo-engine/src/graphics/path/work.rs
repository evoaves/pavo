//! Các trần của path và mô hình công: trọng số, công ước lượng của từng phần, đồng hồ công [`WorkMeter`].

use crate::error::Error;
use crate::geometry::Point;

use super::prepare::{Prepared, flatten_steps};
use super::style::{LineCap, LineJoin, StrokeStyle};

/// The maximum number of segments of a path (an initial proposal, not measured).
pub const MAX_PATH_SEGMENTS: usize = 100_000;
/// The maximum magnitude of a coordinate (dp); a larger one is rejected so that tessellation does not blow up.
pub const MAX_PATH_COORD: f32 = 1.0e6;
/// Độ lớn tối đa của một toạ độ SAU khi nhân `scale` (pixel vật lý), và của độ rộng nét sau `scale`.
/// Chặn tràn `f32`/vô cực do `scale` lớn mà kiểm tra ở dp không bắt được (`1e6 dp * 1e30`).
pub(crate) const MAX_PIXEL_COORD: f32 = 1.0e7;
/// Số bước mỗi pixel của lưới mà dịch pixel bị làm tròn về: `1/256` px, đúng lưới snap đỉnh của rasterizer đã đo
/// (llvmpipe: `b = 8`).
pub(crate) const OFFSET_STEPS_PER_PX: f64 = 256.0;

/// Dịch pixel mà bộ vẽ cộng vào đỉnh của lưới trong cache cho `offset` (dp) của `PathPrimitive` ở `scale`: `offset ×
/// scale` tính bằng `f64`, làm tròn về lưới [`OFFSET_STEPS_PER_PX`]. Lưới tô trong cache đã lọc tam giác lật và tô lại
/// biên theo snap ở dịch 0 (I-P8, [`refill_outline`]); dịch theo nút snap dời nguyên khối lưới đã snap (trừ đỉnh đúng điểm
/// giữa hai nút), nên lưới không có nút bị phủ hai lần thì không chồng ở mọi độ dịch. Dịch lẻ thì không giữ được điều đó.
/// Hình lệch tối đa `1/512` px so với dịch chính xác. Không hữu hạn thì kết quả không hữu hạn (bên gọi coi là path lỗi).
pub(crate) fn offset_pixels(offset: Point, scale: f32) -> [f64; 2] {
    let scale = f64::from(scale);
    [offset.x, offset.y]
        .map(|v| (f64::from(v) * scale * OFFSET_STEPS_PER_PX).round() / OFFSET_STEPS_PER_PX)
}

/// Số đỉnh tối đa của một lưới tessellation (đề xuất ban đầu, chưa đo); vượt thì `Error::Budget`.
pub(crate) const MAX_MESH_VERTICES: usize = 1 << 20;
/// Số chỉ số tối đa của một lưới (6 chỉ số mỗi đỉnh: dư cho tô và nét thông thường). Bộ nhớ tối đa của
/// một lưới = đỉnh 8 B + chỉ số 4 B = 32 MiB, kiểm cả hai, không chỉ đỉnh.
pub(crate) const MAX_MESH_INDICES: usize = 6 * MAX_MESH_VERTICES;

/// Tolerance nhỏ nhất (pixel vật lý) mà tessellation chấp nhận: nhỏ hơn thế không thấy được và chỉ
/// làm bùng nổ số đỉnh.
pub(crate) const MIN_TOLERANCE: f32 = 0.01;
/// Tolerance lớn nhất (pixel vật lý): lớn hơn thế đường cong thành đa giác thô, không còn là "độ mịn".
pub(crate) const MAX_TOLERANCE: f32 = 10.0;
/// Tolerance tối thiểu theo kích thước path: `tolerance >= MIN_RELATIVE_TOLERANCE * kích thước`
/// (2^-20, gần bằng độ phân giải tương đối của `f32` là 2^-23 nhân dư an toàn).
pub(crate) const MIN_RELATIVE_TOLERANCE: f64 = 1.0 / 1_048_576.0;
/// Số bước làm phẳng ước lượng tối đa của một lần tessellation; vượt thì `Error::Budget` trước khi gọi lyon.
/// 2^18 (D-3; đo được 47–929 ms trước khi lyon trả lỗi ở trần cũ 2^21).
pub(crate) const MAX_FLATTEN_STEPS: u64 = 1 << 18;

/// Số cặp XA tối đa khi TÔ. Cặp xa là cặp đoạn (cả cạnh đóng) có hộp bao chồng nhau, trừ hai loại: (1) hai đoạn thẳng
/// chỉ gặp nhau ở đầu mút chung (không cắt nhau ở đâu khác); (2) hai đoạn liền nhau của cùng một đường con (kể cả đoạn
/// cuối với đoạn đầu) mà cả hai là đoạn thẳng, hoặc chỉ chung đúng một đầu mút. Quét cạnh của lyon tốn thời gian theo số
/// giao điểm, không theo số đoạn; trần này chặn số cặp **có thể** cắt nhau ngoài các chỗ nối, nhưng **không** là cận
/// trên số giao điểm lyon phải xử lý: một cặp Bézier cắt nhau tới 9 lần, và cặp loại (2) vẫn có thể cắt nhau ở lòng
/// (Bézier kề nhau, đoạn gập ngược). Mỗi chỗ nối miễn nhiều nhất một cặp, nên số cặp loại (2) không quá số đoạn (không
/// tăng theo bình phương); công của chúng chỉ nằm trong các hạng theo đoạn và theo bước của mô hình công (chưa đo riêng
/// nhóm đoạn kề cắt nhau). Mọi cặp chung đầu mút khác là cặp xa: đường cong với dây cung của nó (chung cả hai đầu mút),
/// quạt đường cong cùng xuất phát từ một đỉnh, cạnh thẳng chồng khít ở hai đường con (trước đây mọi cặp chung
/// đầu mút đều được miễn). 4.096 (D-3; đo được: sao 4.004 cặp xa 5,5 ms, 65.340 cặp 236–265 ms). Chuỗi đường
/// cong dài (mọi cặp là loại (2)) bị trần công [`U_PATH`] chặn.
///
/// Path có từ hai đa giác lồi trở lên, không có đỉnh chữ T, thử [`Prepared::check_parts`] trước, không qua phép đếm này
/// (issue). Path khác vượt trần này được đếm lại ở [`Prepared::check_parts`]: cặp ở hai phần rời nhau, và hai đoạn thẳng
/// chồng hộp bao mà không chạm nhau, không còn tính.
pub(crate) const MAX_CROSSING_PAIRS: u64 = 1 << 12;
/// Số lần so sánh hộp bao tối đa khi đếm cặp chồng nhau (chặn chính phép đếm; đo được 7,3 ms ở trần).
pub(crate) const MAX_OVERLAP_TESTS: u64 = 4 << 20;

/// Trần công tessellation của MỘT path, theo đơn vị của mô hình công: 1 đơn vị ≈ 1 ns
/// bản release trên máy đo. Vượt thì `Error::Budget`.
pub(crate) const U_PATH: u64 = 16_000_000;

/// Path tô sắp bị bỏ vì quá nhiều đoạn làm phẳng được nới tolerance tối đa chừng này lần (0,05 px thành 0,2 px).
pub(super) const MAX_COARSER: u8 = 4;

/// Phần thò ra ngoài nét `Round` chấp nhận được ở một chỗ uốn trong đường cong, pixel vật lý; quá thì đường cong được vẽ bằng
/// các dây cung với nối tròn thật ([`Prepared::round_turns`]).
pub(super) const MAX_TURN_OVERSHOOT: f32 = 0.25;

/// Trọng số của mô hình công (D-1). Mọi phép nhân, cộng bão hoà.
pub(crate) mod weights {
    /// Phí nền của mọi lần tessellate (tô hay nét).
    pub(crate) const BASE: u64 = 8_000;
    /// Mỗi đoạn khi tô (đổi toạ độ, sắp xếp).
    pub(crate) const SEGMENT_FILL: u64 = 150;
    /// Mỗi đoạn khi nét.
    pub(crate) const SEGMENT_STROKE: u64 = 100;
    /// Mỗi phép so hộp bao lúc đếm cặp (tô).
    pub(crate) const TEST: u64 = 3;
    /// Mỗi bước làm phẳng ước lượng khi tô (phần lyon).
    pub(crate) const STEP_FILL: u64 = 220;
    /// Mỗi bước làm phẳng ước lượng khi nét (phần lyon, `steps_gốc`).
    pub(crate) const STEP_STROKE: u64 = 100;
    /// Mỗi đơn vị hoạt động quét `A` (tô, phần lyon).
    pub(crate) const ACTIVITY: u64 = 7;
    /// Mỗi bước làm phẳng khi ĐẾM `A` trong kiểm trước (tô). Đo bằng (`Prepared::sweep_activity`, release, máy đo):
    /// 35–152 ns mỗi bước ước lượng, lớn nhất ở vòng 99.998 đoạn (sắp xếp `n log n`), nên chốt 170.
    pub(crate) const ACTIVITY_COUNT: u64 = 170;
    /// Mỗi bước làm phẳng ước lượng khi chỉ đếm số đoạn thật ([`super::super::prepare::Prepared::flattened_steps`]).
    pub(crate) const FLATTEN_COUNT: u64 = 20;
    /// Mỗi cặp xa (tô, phần lyon); cộng thêm `⌊far²/16⌋`.
    pub(crate) const FAR_PAIR: u64 = 1_300;
    /// Mỗi bước thêm của nối/đầu tròn (nét, `steps_thêm`).
    pub(crate) const EXTRA_STEP: u64 = 30;
    /// Mỗi đường con khi tách path tô ([`super::super::prepare::Prepared::split`]), gồm cả lưới của phần lồi.
    pub(crate) const CONTOUR: u64 = 1_200;
    /// Phí nền của mỗi phần phải qua lyon sau khi tách (dựng path, một lượt lyon, ghép lưới).
    pub(crate) const PART: u64 = 1_500;
    /// Mỗi đoạn khi hàn đỉnh ([`super::super::Path::weld`]): tra và ghi bảng băm. Ước lượng, CHƯA đo. Mỗi đỉnh gốc phải xét tính thêm
    /// [`TEST`].
    pub(crate) const WELD: u64 = 100;
    /// Mỗi đỉnh chữ T chèn vào một cạnh ([`super::super::tees`]): ghi, sắp xếp, thêm một tam giác. Ước lượng: đo thô
    /// (`measure_tees`, release, máy đo thứ hai) ra khoảng 113 ns, tức 50 là thấp; nhưng [`CONTOUR`] của cùng tường đo được khoảng 250 ns,
    /// nên tổng công của tường vẫn tính dư. Chốt lại cả hai khi đo trên máy đo.
    pub(crate) const TEE: u64 = 50;
    /// Mỗi bước làm phẳng khi đo độ dài cung để cắt nét đứt (ước lượng, chưa đo).
    pub(crate) const DASH_STEP: u64 = 60;
    /// Mỗi nét của nét đứt: tìm hai đầu, cắt đường cong, một đường con nữa cho lyon (ước lượng, chưa đo).
    pub(crate) const DASH: u64 = 300;
}

/// Số cạnh tối đa của một đường con toàn đoạn thẳng mà phép tìm đường phân cách còn thử ([`separated`]).
pub(super) const MAX_SEPARATION_EDGES: usize = 16;
/// Phần toàn đoạn thẳng có không quá chừng này cạnh thì lấy `n²` làm cận của hoạt động quét, khỏi đếm.
pub(super) const SMALL_PART_EDGES: u64 = 16;
/// Khoảng cách (nút snap) từ một đỉnh tới một cạnh mà [`meets_in_a_tee`] còn coi là chạm: snap dời đỉnh và cạnh, mỗi bên
/// không quá `√2 / 2` nút.
pub(super) const TEE_NODES: i64 = 2;
/// Khoảng hàn hai đỉnh khi tô, tính theo toạ độ lớn nhất của path ([`Path::weld`]): `2^-21`, bằng 4 tới 8 lần khoảng cách
/// hai số `f32` liền nhau ở đó. Đo trên lưới ô tính góc từ tâm: lệch tối đa 2 lần khoảng cách ấy.
pub(super) const WELD_RELATIVE: f64 = 1.0 / 2_097_152.0;
/// Khoảng hàn lớn nhất (pixel vật lý): nửa nút snap.
pub(super) const MAX_WELD: f64 = 1.0 / 512.0;

/// Vì sao một lần tessellate không cho lưới.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Stop {
    /// Lỗi tất định theo path, kiểu, scale, tolerance (`Budget`, `InvalidPath`): vào cache.
    Failed(Error),
    /// Hết ngân sách công của khung: không phải lỗi, không vào cache.
    Deferred,
}

impl From<Error> for Stop {
    fn from(error: Error) -> Self {
        Self::Failed(error)
    }
}

#[cfg(test)]
impl Stop {
    /// Lỗi của lần chạy không có ngân sách khung (ở đó không bao giờ hoãn).
    pub(super) fn into_error(self) -> Error {
        match self {
            Self::Failed(error) => error,
            Self::Deferred => Error::Budget("path tessellation was deferred".into()),
        }
    }
}

/// Đồng hồ công tessellation: đơn vị của mô hình công, không đo giờ. Đếm công đã tiêu của khung
/// (`used`, mọi path) và của path đang chạy (`path`, trần `path_cap` = [`U_PATH`]).
#[derive(Debug, Clone)]
pub(crate) struct WorkMeter {
    pub(super) used: u64,
    pub(super) budget: Option<u64>,
    pub(super) exempt: bool,
    pub(super) path: u64,
    pub(super) path_cap: u64,
}

impl WorkMeter {
    /// Không có ngân sách khung (offscreen); trần mỗi path [`U_PATH`] vẫn áp.
    pub(crate) fn unlimited() -> Self {
        Self {
            used: 0,
            budget: None,
            exempt: false,
            path: 0,
            path_cap: U_PATH,
        }
    }

    /// Ngân sách khung `budget` đơn vị.
    pub(crate) fn frame(budget: u64) -> Self {
        Self {
            budget: Some(budget),
            ..Self::unlimited()
        }
    }

    /// Không ngân sách, không trần (chỉ test: đo công của path vượt trần).
    #[cfg(test)]
    pub(super) fn uncapped() -> Self {
        Self {
            path_cap: u64::MAX,
            ..Self::unlimited()
        }
    }

    /// Bắt đầu một path; `exempt` = path được chạy bất kể ngân sách khung (trần [`U_PATH`] vẫn áp).
    pub(crate) fn begin_path(&mut self, exempt: bool) {
        self.exempt = exempt;
        self.path = 0;
    }

    /// Công đã tiêu trong khung.
    pub(crate) fn used(&self) -> u64 {
        self.used
    }

    /// Công đã tiêu của path hiện tại, tính vào trần của path (chỉ test).
    #[cfg(test)]
    pub(crate) fn path_units(&self) -> u64 {
        self.path
    }

    /// `units` đơn vị nữa có vừa ngân sách khung không (path không được miễn); không tính trần của path.
    pub(crate) fn fits_frame(&self, units: u64) -> bool {
        match self.budget {
            Some(budget) if !self.exempt => self.used.saturating_add(units) <= budget,
            _ => true,
        }
    }

    /// Số đơn vị còn tiêu được trước khi chạm trần của path hay ngân sách khung.
    pub(super) fn allowance(&self) -> u64 {
        let path_left = self.path_cap.saturating_sub(self.path);
        match self.budget {
            Some(budget) if !self.exempt => path_left.min(budget.saturating_sub(self.used)),
            _ => path_left,
        }
    }

    /// `Failed(Budget)` khi `units` đơn vị nữa vượt trần của path; không tiêu gì.
    pub(super) fn check_path(&self, units: u64) -> Result<(), Stop> {
        if self.path.saturating_add(units) > self.path_cap {
            return Err(Stop::Failed(Error::Budget(format!(
                "path needs more than {} work units to tessellate (the limit of one path)",
                self.path_cap
            ))));
        }
        Ok(())
    }

    /// Tiêu `units` đơn vị: vượt [`U_PATH`] của path ⇒ `Failed(Budget)`; vượt ngân sách khung (path không được
    /// miễn) ⇒ `Deferred`. Không vừa thì không tiêu gì.
    pub(crate) fn charge(&mut self, units: u64) -> Result<(), Stop> {
        self.check_path(units)?;
        if !self.fits_frame(units) {
            return Err(Stop::Deferred);
        }
        self.path += units;
        self.used = self.used.saturating_add(units);
        Ok(())
    }

    /// Như [`Self::charge`] nhưng chỉ tính vào khung, không vào công của path.
    pub(super) fn charge_frame(&mut self, units: u64) -> Result<(), Stop> {
        if !self.fits_frame(units) {
            return Err(Stop::Deferred);
        }
        self.used = self.used.saturating_add(units);
        Ok(())
    }

    /// Như [`Self::charge`] nhưng chỉ tính vào công của path: kết quả đã có từ lần thử trước, khung không làm lại.
    pub(super) fn charge_path(&mut self, units: u64) -> Result<(), Stop> {
        self.check_path(units)?;
        self.path += units;
        Ok(())
    }
}

/// Kết quả đếm cặp khi tô.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PairCount {
    /// Cặp đoạn có hộp bao chồng nhau (trừ hai đoạn thẳng chỉ chạm ở đầu mút chung).
    pub(crate) pairs: u64,
    /// Trong `pairs`, cặp xa: mọi cặp trừ hai đoạn liền nhau của một đường con gặp nhau ở một chỗ nối (xem
    /// [`MAX_CROSSING_PAIRS`]).
    pub(crate) far: u64,
    /// Số phép so hộp bao.
    pub(crate) tests: u64,
}

/// Công phần kiểm trước (`check`) và phần lyon (`lyon`) của một path (chỉ test).
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct WorkSplit {
    pub(crate) check: u64,
    pub(crate) lyon: u64,
}

/// Công trước khi chạm đoạn nào khi tô `segments` đoạn: `BASE + SEGMENT_FILL · n`.
pub(crate) fn fill_front_units(segments: u64) -> u64 {
    weights::BASE.saturating_add(weights::SEGMENT_FILL.saturating_mul(segments))
}

/// Như [`fill_front_units`] cho nét: `BASE + SEGMENT_STROKE · n`.
pub(crate) fn stroke_front_units(segments: u64) -> u64 {
    weights::BASE.saturating_add(weights::SEGMENT_STROKE.saturating_mul(segments))
}

/// Công phần lyon khi tô: `STEP_FILL · steps + ACTIVITY · A + FAR_PAIR · far + ⌊far²/16⌋`, bão hoà (`far²` tràn
/// `u64` thì cả tổng là `u64::MAX`).
pub(crate) fn fill_lyon_units(steps: u64, activity: u64, far: u64) -> u64 {
    weights::STEP_FILL
        .saturating_mul(steps)
        .saturating_add(weights::ACTIVITY.saturating_mul(activity))
        .saturating_add(weights::FAR_PAIR.saturating_mul(far))
        .saturating_add(far.checked_mul(far).map_or(u64::MAX, |square| square / 16))
}

/// Công phần lyon khi nét: `STEP_STROKE · steps_gốc + EXTRA_STEP · steps_thêm`.
pub(crate) fn stroke_lyon_units(steps: u64, extra: u64) -> u64 {
    weights::STEP_STROKE
        .saturating_mul(steps)
        .saturating_add(weights::EXTRA_STEP.saturating_mul(extra))
}

/// Chi phí thêm của nét ngoài việc làm phẳng: cung của nối tròn và đầu tròn, mỗi cung xấp xỉ
/// `ceil(sqrt(bán kính / tolerance))` đoạn. Nối tròn có ở mỗi chỗ nối giữa hai đoạn vẽ, và ở chỗ quay gắt (góc giữa
/// hai dây cung liên tiếp từ 90°) trong đường cong, nơi lyon dùng kiểu nối thật; ở các bước làm phẳng khác lyon nối
/// bằng miter (`stroke.rs` của lyon 1.0.23, `fixed_width_step_impl`). Bậc 2 có tối đa 1 chỗ như vậy, bậc 3 tối đa 3
/// (tổng góc quay của chúng dưới 180° và 360°). Trước đây hàm tính một cung ở MỌI bước làm phẳng, đếm thừa
/// tới 8 lần với nét tròn trên đường cong.
pub(super) fn stroke_extra_steps(
    prepared: &Prepared,
    style: &StrokeStyle,
    width: f32,
    tolerance: f32,
) -> u64 {
    let arc = flatten_steps(f64::from(width) / 2.0, f64::from(tolerance));
    let joins = if style.join == LineJoin::Round {
        prepared
            .drawn
            .saturating_add(prepared.turns)
            .saturating_mul(arc)
    } else {
        0
    };
    let caps = if style.cap == LineCap::Round {
        prepared.subpaths.saturating_mul(2).saturating_mul(arc)
    } else {
        0
    };
    joins.saturating_add(caps)
}
