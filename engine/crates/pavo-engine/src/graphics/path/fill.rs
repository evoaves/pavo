//! Dựng lưới tô và nét bằng lyon; lưới tô được lọc tam giác lật và tô lại biên theo lưới snap.

use lyon_tessellation as lyon;
use lyon_tessellation::Orientation;
use lyon_tessellation::math::point;

use crate::error::Error;

use super::builder::Path;
use super::mesh::{Mesh, MeshLimits, check_scale_and_tolerance, map_tessellation_error};
use super::prepare::{Bounds, Piece, Prepared};
use super::split::{Parts, Tees};
use super::style::{FillRule, LineCap, LineJoin, MeshStyle, StrokeStyle};
use super::work::{
    MAX_COARSER, MAX_PIXEL_COORD, MAX_TOLERANCE, MAX_TURN_OVERSHOOT, Stop, WorkMeter,
    fill_front_units, fill_lyon_units, stroke_extra_steps, stroke_front_units, stroke_lyon_units,
    weights,
};
#[cfg(test)]
use super::work::{PairCount, WorkSplit};

// Lưới không qua đồng hồ công của khung: chỉ test và tham chiếu CPU gọi; renderer đi qua cache (`gpu/path.rs`,
// [`Path::tessellate`]).
#[cfg(test)]
impl Path {
    /// Lưới tô của path ở `scale` (dp → pixel) với `tolerance` pixel; tối đa `MAX_MESH_VERTICES` đỉnh
    /// và `MAX_MESH_INDICES` chỉ số.
    ///
    /// Cũng trả `Err(Budget)` khi công ước lượng vượt [`U_PATH`] đơn vị, khi số cặp xa vượt
    /// [`MAX_CROSSING_PAIRS`] (4.096, trước là 65.536 cặp tính cả cặp kề nhau) và khi số bước làm phẳng ước lượng
    /// vượt [`MAX_FLATTEN_STEPS`] (2^18, trước là 2^21). Lưới bỏ tam giác ngược chiều sau snap 1/256 px ở toạ độ của
    /// lưới (I-P8). Lưới nào phải bỏ tam giác lật thì biên được tô lại, nên không còn chỗ chồng trong
    /// 2.000 lưới tô ngẫu nhiên và 2.000 mũi tên xoay của tham chiếu CPU. Ngoại lệ: `docs/SDK.md`, mục path, "Cạnh".
    pub(crate) fn fill_mesh(
        &self,
        rule: FillRule,
        scale: f32,
        tolerance: f32,
    ) -> Result<Mesh, Error> {
        self.fill_mesh_limited(rule, scale, tolerance, MeshLimits::DEFAULT)
    }

    pub(super) fn fill_mesh_limited(
        &self,
        rule: FillRule,
        scale: f32,
        tolerance: f32,
        limits: MeshLimits,
    ) -> Result<Mesh, Error> {
        let mut meter = WorkMeter::unlimited();
        meter.begin_path(false);
        self.tessellate_limited(&MeshStyle::Fill(rule), scale, tolerance, limits, &mut meter)
            .map_err(Stop::into_error)
    }

    /// Lưới nét của path ở `scale` với `tolerance` pixel; độ rộng nét cũng nhân `scale` và, sau khi
    /// nhân, phải hữu hạn và không vượt `MAX_PIXEL_COORD`.
    ///
    /// Cũng trả `Err(Budget)` khi công ước lượng vượt [`U_PATH`] đơn vị và khi số bước làm phẳng ước
    /// lượng (gồm cung của nối/đầu tròn, nay tính mỗi chỗ nối một cung) vượt [`MAX_FLATTEN_STEPS`] (2^18, trước là
    /// 2^21).
    pub(crate) fn stroke_mesh(
        &self,
        style: &StrokeStyle,
        scale: f32,
        tolerance: f32,
    ) -> Result<Mesh, Error> {
        self.stroke_mesh_limited(style, scale, tolerance, MeshLimits::DEFAULT)
    }

    pub(super) fn stroke_mesh_limited(
        &self,
        style: &StrokeStyle,
        scale: f32,
        tolerance: f32,
        limits: MeshLimits,
    ) -> Result<Mesh, Error> {
        let mut meter = WorkMeter::unlimited();
        meter.begin_path(false);
        self.tessellate_limited(
            &MeshStyle::Stroke(*style),
            scale,
            tolerance,
            limits,
            &mut meter,
        )
        .map_err(Stop::into_error)
    }
}

impl Path {
    /// Lưới của path theo `style`, có đồng hồ công `meter` (ngân sách khung, trần [`U_PATH`]); `meter.begin_path`
    /// đã gọi.
    pub(crate) fn tessellate(
        &self,
        style: &MeshStyle,
        scale: f32,
        tolerance: f32,
        meter: &mut WorkMeter,
    ) -> Result<Mesh, Stop> {
        self.tessellate_limited(style, scale, tolerance, MeshLimits::DEFAULT, meter)
    }

    fn tessellate_limited(
        &self,
        style: &MeshStyle,
        scale: f32,
        tolerance: f32,
        limits: MeshLimits,
        meter: &mut WorkMeter,
    ) -> Result<Mesh, Stop> {
        let (plan, lyon_units) = self.plan(style, scale, tolerance, limits, meter)?;
        meter.charge(lyon_units)?;
        match plan {
            Plan::Fill { prepared, options } => {
                let mut tessellator = lyon::FillTessellator::new();
                prepared.fill(&mut tessellator, &options, limits, meter)
            }
            Plan::FillParts { parts, options } => {
                let mut tessellator = lyon::FillTessellator::new();
                let mut mesh = Mesh::default();
                mesh.append(&parts.convex, limits)?;
                for part in &parts.rest {
                    let part = part.fill(&mut tessellator, &options, limits, meter)?;
                    mesh.append(&part, limits)?;
                }
                Ok(mesh)
            }
            Plan::Stroke { prepared, options } => {
                let mut out = limits.collector();
                lyon::StrokeTessellator::new()
                    .tessellate_path(&prepared.path, &options, &mut out)
                    .map_err(map_tessellation_error)?;
                Ok(out.finish()?)
            }
        }
    }

    /// Kiểm trước: mọi kiểm tra đầu vào, đếm cặp và hoạt động quét khi tô; công của từng phần tiêu
    /// vào `meter` khi nó xảy ra. Trả kế hoạch cho lyon và công phần lyon (chưa tiêu).
    pub(super) fn plan(
        &self,
        style: &MeshStyle,
        scale: f32,
        tolerance: f32,
        limits: MeshLimits,
        meter: &mut WorkMeter,
    ) -> Result<(Plan, u64), Stop> {
        check_scale_and_tolerance(scale, tolerance)?;
        let segments = self.segment_count() as u64;
        match style {
            MeshStyle::Fill(rule) => {
                let rule = match rule {
                    FillRule::NonZero => lyon::path::FillRule::NonZero,
                    FillRule::EvenOdd => lyon::path::FillRule::EvenOdd,
                };
                let options = lyon::FillOptions::tolerance(tolerance).with_fill_rule(rule);
                meter.charge(fill_front_units(segments))?;
                let prepared = self.prepare_fill(scale, tolerance, meter)?;
                prepared.check_work(tolerance, 0)?;
                // Lần tách đầu vượt trần thì không thử lần hai. Lần hai không tốn công dò đỉnh chữ T nên path sát trần có thể
                // vừa, nhưng path đó bị từ chối chứ không thử lại. Lần đầu dừng vì đỉnh chữ T mà tô chung vượt trần thì hàn các
                // đỉnh đó rồi tách, không hàn được mới tách mà giữ nguyên đỉnh.
                let (mut splits, mut has_tees) = (true, false);
                let mut rings = None;
                if prepared.has_convex_contours() {
                    let spent = meter.path;
                    match prepared.check_parts(tolerance, limits, Tees::Refuse, &mut rings, meter) {
                        Ok(Some((parts, units))) => {
                            return Ok((Plan::FillParts { parts, options }, units));
                        }
                        Ok(None) => {
                            meter.path = spent;
                            has_tees = true;
                        }
                        Err(Stop::Deferred) => return Err(Stop::Deferred),
                        // Path sát trần công có thể chỉ vừa khi tô chung: trả lại phần đã tiêu của path (công của khung
                        // vẫn tính), để path nào tô chung được thì vẫn tô được.
                        Err(Stop::Failed(_)) => {
                            meter.path = spent;
                            splits = false;
                        }
                    }
                }
                // Số cặp xa, và công của path ngay sau khi đếm chúng.
                let mut counted = None;
                let checked = prepared
                    .check_pairs(tolerance, limits, meter)
                    .and_then(|far| {
                        counted = Some((far, meter.path));
                        prepared.sweep_units(tolerance, Orientation::Vertical, far, meter)
                    })
                    .and_then(|units| meter.check_path(units).map(|()| units));
                let refused = match checked {
                    Ok(units) => return Ok((Plan::Fill { prepared, options }, units)),
                    Err(Stop::Failed(Error::Budget(message))) => message,
                    Err(stop) => return Err(stop),
                };
                if has_tees {
                    let spent = meter.path;
                    match prepared.check_parts(tolerance, limits, Tees::Weld, &mut rings, meter) {
                        Ok(Some((parts, units))) => {
                            return Ok((Plan::FillParts { parts, options }, units));
                        }
                        Err(Stop::Deferred) => return Err(Stop::Deferred),
                        // Không hàn được: như không có lần này (công của khung vẫn tính).
                        Ok(None) | Err(Stop::Failed(_)) => meter.path = spent,
                    }
                }
                if splits {
                    match prepared.check_parts(tolerance, limits, Tees::Keep, &mut rings, meter) {
                        Ok(Some((parts, units))) => {
                            return Ok((Plan::FillParts { parts, options }, units));
                        }
                        Err(Stop::Deferred) => return Err(Stop::Deferred),
                        Ok(None) | Err(Stop::Failed(_)) => {}
                    }
                }
                // Lyon quét từ trên xuống, tốn theo số cạnh cắt đường quét: biểu đồ dài có hàng nghìn cạnh ở mỗi `y` mà chỉ
                // vài cạnh ở mỗi `x`. Quét ngang chỉ thử sau cùng, nên path nào trước đây tô được thì giữ nguyên lưới. Công
                // của các lần thử trên trả lại cho path (công của khung vẫn tính).
                if let Some((far, spent)) = counted {
                    meter.path = spent;
                    let sweep = Orientation::Horizontal;
                    let checked = prepared
                        .sweep_units(tolerance, sweep, far, meter)
                        .and_then(|units| meter.check_path(units).map(|()| units));
                    match checked {
                        Ok(units) => {
                            let options = options.with_sweep_orientation(sweep);
                            return Ok((Plan::Fill { prepared, options }, units));
                        }
                        Err(Stop::Deferred) => return Err(Stop::Deferred),
                        Err(Stop::Failed(_)) => {}
                    }
                    meter.path = spent;
                    if let Some((options, units)) = prepared.fit_steps(&options, far, meter)? {
                        return Ok((Plan::Fill { prepared, options }, units));
                    }
                }
                // Vẫn vượt trần: báo lý do của cả path.
                Err(Stop::Failed(Error::Budget(refused)))
            }
            MeshStyle::Stroke(style) => {
                let width = stroke_pixel_width(style, scale)?;
                let join = match style.join {
                    LineJoin::Miter => lyon::LineJoin::Miter,
                    LineJoin::Round => lyon::LineJoin::Round,
                    LineJoin::Bevel => lyon::LineJoin::Bevel,
                };
                let cap = match style.cap {
                    LineCap::Butt => lyon::LineCap::Butt,
                    LineCap::Round => lyon::LineCap::Round,
                    LineCap::Square => lyon::LineCap::Square,
                };
                let options = lyon::StrokeOptions::tolerance(tolerance)
                    .with_line_width(width)
                    .with_line_join(join)
                    .with_line_cap(cap)
                    .with_miter_limit(style.miter_limit);
                meter.charge(stroke_front_units(segments))?;
                let mut prepared = self.prepare(scale, tolerance)?;
                if let Some(dash) = &style.dash {
                    let dash = dash.pixels(scale, tolerance)?;
                    prepared.check_work(tolerance, 0)?;
                    prepared = prepared.dashed(&dash, tolerance, meter)?;
                }
                let units = |prepared: &Prepared| {
                    let extra = stroke_extra_steps(prepared, style, width, tolerance);
                    prepared.check_work(tolerance, extra)?;
                    Ok::<_, Error>(stroke_lyon_units(prepared.steps, extra))
                };
                let plain = units(&prepared)?;
                if style.join == LineJoin::Round
                    && let Some(rounded) =
                        prepared.round_turns(width / 2.0, tolerance, MAX_TURN_OVERSHOOT)
                    && let Ok(units) = units(&rounded)
                    // Nối tròn thêm mà vượt trần thì giữ lưới như cũ, không bỏ path.
                    && meter.check_path(units).is_ok()
                {
                    let prepared = rounded;
                    return Ok((Plan::Stroke { prepared, options }, units));
                }
                Ok((Plan::Stroke { prepared, options }, plain))
            }
        }
    }
}

/// Độ rộng nét theo pixel vật lý, `width × scale` tính bằng `f32` (đúng số lyon nhận), sau khi kiểm kiểu nét như
/// [`StrokeStyle::new`] và [`StrokeStyle::with_miter_limit`] (các trường là công khai, có thể bị sửa sau khi dựng).
/// `Err(InvalidPath)` khi kiểu bị từ chối, hay khi tích bằng 0 (hụt), không hữu hạn hoặc vượt `MAX_PIXEL_COORD`.
/// Tessellation và cull (`gpu::path`) cùng gọi hàm này nên không thể bất đồng: kiểu nào tessellation từ chối thì cull
/// không bỏ. `scale` do bên gọi kiểm.
pub(crate) fn stroke_pixel_width(style: &StrokeStyle, scale: f32) -> Result<f32, Error> {
    let checked = StrokeStyle::new(style.width)?.with_miter_limit(style.miter_limit)?;
    let width = checked.width * scale;
    if !width.is_finite() || width <= 0.0 || width > MAX_PIXEL_COORD {
        return Err(Error::InvalidPath(format!(
            "stroke width {} at scale {scale} is {width} pixels, outside (0, {MAX_PIXEL_COORD}]",
            checked.width
        )));
    }
    Ok(width)
}

/// Đầu vào của lyon sau kiểm trước.
pub(super) enum Plan {
    Fill {
        prepared: Prepared,
        options: lyon::FillOptions,
    },
    /// Các phần có vùng trong rời nhau của một path ([`Prepared::split`]).
    FillParts {
        parts: Parts,
        options: lyon::FillOptions,
    },
    Stroke {
        prepared: Prepared,
        options: lyon::StrokeOptions,
    },
}

/// Số nút snap trên một pixel: rasterizer đã đo (llvmpipe) snap đỉnh về lưới 1/256 px (`b = 8`).
pub(super) const SNAP_NODES: f64 = 256.0;

/// Toạ độ pixel `v` snap về lưới `1/256` px, đơn vị nút.
pub(super) fn snap_node(v: f32) -> i64 {
    // |v| ≤ khoảng `MAX_PIXEL_COORD`, nên tích nằm xa giới hạn của `i64`.
    (f64::from(v) * SNAP_NODES).round_ties_even() as i64
}

/// I-P8: bỏ khỏi lưới tô mọi tam giác mà, sau khi snap toạ độ pixel về lưới `1/256` px, có hướng ngược với hướng
/// chung của lưới (dấu của tổng diện tích có hướng, trước snap), và trả các tam giác đã bỏ. Lyon dựng mọi tam giác tô
/// cùng một hướng; tam giác mảnh có thể đổi hướng vì sai số `f32` hay vì snap, và khi đó gập lên tam giác kề (mẫu bị phủ
/// nhiều lần, ca 705 và 1767). Bỏ tam giác ngược chiều không làm thủng lưới: ở mọi điểm nó phủ, số tam
/// giác cùng hướng lớn hơn số tam giác ngược hướng (số vòng quấn của biên là 0 hoặc 1), nên vẫn còn tam giác phủ. Nhưng
/// hai tam giác kề nó vẫn chồng nhau trên vùng của nó: [`refill_outline`] sửa phần đó. Tam giác diện tích 0 sau snap không
/// phủ mẫu nào nên giữ nguyên.
fn drop_folded_triangles(mesh: &mut Mesh) -> Vec<[u32; 3]> {
    let mut dropped = Vec::new();
    let positions = &mesh.positions;
    let exact = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| positions[i as usize].map(f64::from));
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let total: f64 = mesh.indices.as_chunks::<3>().0.iter().map(exact).sum();
    if total == 0.0 {
        return dropped;
    }
    let snapped = |t: &[u32; 3]| {
        let [a, b, c] = t.map(|i| positions[i as usize].map(|v| i128::from(snap_node(v))));
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let positive = total > 0.0;
    let mut kept = 0;
    for t in 0..mesh.indices.len() / 3 {
        let tri = [
            mesh.indices[3 * t],
            mesh.indices[3 * t + 1],
            mesh.indices[3 * t + 2],
        ];
        let o = snapped(&tri);
        if o == 0 || (o > 0) == positive {
            mesh.indices[3 * kept..3 * kept + 3].copy_from_slice(&tri);
            kept += 1;
        } else {
            dropped.push(tri);
        }
    }
    mesh.indices.truncate(3 * kept);
    dropped
}

/// Một nút của lưới snap.
pub(super) type Node = [i64; 2];

/// Biên có hướng của các tam giác `triangles` sau snap: cạnh đi ngược chiều nhau triệt tiêu, phần còn lại nối thành các
/// vòng khép kín. Số vòng quấn của biên ở mọi điểm bằng tổng hướng của các tam giác phủ điểm đó.
fn snapped_outline<'a>(
    positions: &[[f32; 2]],
    triangles: impl Iterator<Item = &'a [u32; 3]>,
) -> Vec<Vec<Node>> {
    let mut sides: Vec<(Node, Node, i32)> = Vec::new();
    for t in triangles {
        let nodes = t.map(|i| positions[i as usize].map(snap_node));
        for (a, b) in [
            (nodes[0], nodes[1]),
            (nodes[1], nodes[2]),
            (nodes[2], nodes[0]),
        ] {
            if a < b {
                sides.push((a, b, 1));
            } else if b < a {
                sides.push((b, a, -1));
            }
        }
    }
    sides.sort_unstable();
    let mut edges: Vec<(Node, Node)> = Vec::new();
    for same in sides.chunk_by(|p, q| (p.0, p.1) == (q.0, q.1)) {
        let (a, b, _) = same[0];
        let net: i32 = same.iter().map(|side| side.2).sum();
        let edge = if net > 0 { (a, b) } else { (b, a) };
        edges.extend((0..net.unsigned_abs()).map(|_| edge));
    }
    edges.sort_unstable();
    // `taken[k]`: số cạnh đã đi, trong các cạnh rời đỉnh có cạnh đầu tiên ở `k`.
    let mut taken = vec![0_usize; edges.len()];
    let mut rings = Vec::new();
    for i in 0..edges.len() {
        let start = edges[i].0;
        let first = edges.partition_point(|e| e.0 < start);
        if first + taken[first] > i {
            continue;
        }
        // Mỗi tam giác khép kín, nên ở mọi đỉnh số cạnh vào bằng số cạnh ra: đường đi luôn quay về `start`.
        let mut ring = Vec::new();
        let mut at = start;
        loop {
            ring.push(at);
            let first = edges.partition_point(|e| e.0 < at);
            let next = edges[first + taken[first]].1;
            taken[first] += 1;
            at = next;
            if at == start {
                break;
            }
        }
        rings.push(ring);
    }
    rings
}

impl Prepared {
    /// Lần cuối trước khi bỏ một path tô chỉ vì quá nhiều đoạn làm phẳng: tính công theo số đoạn thật (số ước lượng cao hơn,
    /// [`flatten_steps`](super::prepare::flatten_steps)), rồi nới tolerance ít nhất tới khi vừa, tối đa [`MAX_COARSER`] lần. Hình lệch
    /// thêm vài phần mười pixel thay vì mất hẳn. `None`: không vừa.
    fn fit_steps(
        &self,
        options: &lyon::FillOptions,
        far: u64,
        meter: &mut WorkMeter,
    ) -> Result<Option<(lyon::FillOptions, u64)>, Stop> {
        // Toàn cạnh thẳng: số ước lượng đã là số thật, và tolerance không đổi gì.
        if self.turns == 0 {
            return Ok(None);
        }
        let spent = meter.path;
        // Phép đếm số đoạn chỉ là việc của khung: kết quả không phụ thuộc nó.
        meter.charge_frame(self.steps.saturating_mul(weights::FLATTEN_COUNT))?;
        let real = self.flattened_steps(options.tolerance);
        let each = weights::ACTIVITY_COUNT + weights::STEP_FILL;
        for coarser in [1_u8, 2, MAX_COARSER] {
            // Số đoạn của một đường cong tỉ lệ nghịch với căn bậc hai của tolerance.
            let expected = (real as f64 / f64::from(coarser).sqrt()) as u64;
            let tolerance = options.tolerance * f32::from(coarser);
            if meter.check_path(expected.saturating_mul(each)).is_err() || tolerance > MAX_TOLERANCE
            {
                continue;
            }
            for sweep in [Orientation::Horizontal, Orientation::Vertical] {
                meter.path = spent;
                let steps = self.flattened_steps(tolerance);
                let checked = meter
                    .charge(steps.saturating_mul(weights::ACTIVITY_COUNT))
                    .and_then(|()| {
                        let activity = self.sweep_activity(tolerance, sweep);
                        let units = fill_lyon_units(steps, activity, far);
                        meter.check_path(units).map(|()| units)
                    });
                match checked {
                    Ok(units) => {
                        let options = options
                            .with_tolerance(tolerance)
                            .with_sweep_orientation(sweep);
                        return Ok(Some((options, units)));
                    }
                    Err(Stop::Deferred) => return Err(Stop::Deferred),
                    Err(Stop::Failed(_)) => {}
                }
            }
        }
        meter.path = spent;
        Ok(None)
    }

    /// Lưới tô, đã lọc tam giác lật và tô lại biên khi cần ([`refill_outline`]); công lyon của lượt đầu đã tiêu.
    pub(super) fn fill(
        &self,
        tessellator: &mut lyon::FillTessellator,
        options: &lyon::FillOptions,
        limits: MeshLimits,
        meter: &mut WorkMeter,
    ) -> Result<Mesh, Stop> {
        let mut out = limits.collector();
        tessellator
            .tessellate_path(&self.path, options, &mut out)
            .map_err(map_tessellation_error)?;
        let mut mesh = out.finish()?;
        let folded = drop_folded_triangles(&mut mesh);
        if folded.is_empty() {
            return Ok(mesh);
        }
        match refill_outline(&mesh, &folded, options, limits, meter) {
            Ok(refilled) => Ok(refilled),
            // Hoãn chứ không trả lưới chưa tô lại: lưới vào cache không được phụ thuộc ngân sách của khung.
            Err(Stop::Deferred) => Err(Stop::Deferred),
            // Tất định theo path (trần của path, đỉnh, chỉ số, lỗi lyon): giữ lưới đã lọc, vẫn vẽ được.
            Err(Stop::Failed(_)) => Ok(mesh),
        }
    }

    /// Các vòng khép kín `rings` làm đầu vào của lyon: mọi đỉnh nằm đúng trên nút snap.
    fn from_rings(rings: &[Vec<Node>]) -> Self {
        let mut builder = lyon::path::Path::builder();
        let mut bounds = Bounds::default();
        let mut pieces = Vec::new();
        for ring in rings {
            let points: Vec<_> = ring
                .iter()
                .map(|n| n.map(|v| (v as f64 / SNAP_NODES) as f32))
                .map(|[x, y]| {
                    bounds.add(x, y);
                    point(x, y)
                })
                .collect();
            let span = [pieces.len(), pieces.len() + points.len() - 1];
            for (k, &from) in points.iter().enumerate() {
                if k == 0 {
                    builder.begin(from);
                } else {
                    builder.line_to(from);
                }
                let mut piece = Piece::line(from, points[(k + 1) % points.len()]);
                piece.ring = span;
                pieces.push(piece);
            }
            builder.end(true);
        }
        Self {
            path: builder.build(),
            extent: bounds.extent(),
            steps: pieces.len() as u64,
            subpaths: rings.len() as u64,
            drawn: pieces.len() as u64,
            turns: 0,
            pieces,
        }
    }
}

/// Tô lại biên đã snap của một lưới có tam giác lật. Khi tam giác mảnh giữa hai tam giác A và B lật, A và B
/// chồng nhau trên vùng của nó; bỏ nó đi thì mẫu ở đó vẫn bị phủ hai lần, ở độ dịch nào có mẫu rơi vào. Biên của lưới
/// CHƯA lọc (`mesh` cộng `folded`) có số vòng quấn đúng (`1 + 1 − 1`), nên tô nó theo `NonZero` rồi lọc lại cho lưới phủ
/// cùng vùng mà không chồng.
///
/// Chỉ chạy khi bộ lọc có bỏ tam giác, tức chỉ ở một phần nhỏ các lần trượt cache. Công tiêu vào `meter` như một path nữa:
/// phí nền và phí đoạn cho ba cạnh mỗi tam giác (snap, sắp xếp), rồi mô hình tô thường trên các cạnh biên. `first`: tuỳ chọn
/// của lượt đầu; lượt này giữ tolerance và hướng quét của nó.
fn refill_outline(
    mesh: &Mesh,
    folded: &[[u32; 3]],
    first: &lyon::FillOptions,
    limits: MeshLimits,
    meter: &mut WorkMeter,
) -> Result<Mesh, Stop> {
    let kept = mesh.indices.as_chunks::<3>().0;
    let sides = 3 * (kept.len() + folded.len()) as u64;
    meter.charge(fill_front_units(sides))?;
    let rings = snapped_outline(&mesh.positions, kept.iter().chain(folded));
    let outline = Prepared::from_rings(&rings);
    let units = outline.check_fill(first.tolerance, first.sweep_orientation, limits, meter)?;
    meter.charge(units)?;
    let options = first.with_fill_rule(lyon::path::FillRule::NonZero);
    let mut out = limits.collector();
    lyon::FillTessellator::new()
        .tessellate_path(&outline.path, &options, &mut out)
        .map_err(map_tessellation_error)?;
    let mut refilled = out.finish()?;
    drop_folded_triangles(&mut refilled);
    Ok(refilled)
}

impl Path {
    /// Công của path chia theo lúc tiêu, không trần (chỉ test).
    #[cfg(test)]
    pub(crate) fn work_split(
        &self,
        style: &MeshStyle,
        scale: f32,
        tolerance: f32,
    ) -> Result<WorkSplit, Error> {
        let mut meter = WorkMeter::uncapped();
        meter.begin_path(false);
        let (_, lyon) = self
            .plan(style, scale, tolerance, MeshLimits::DEFAULT, &mut meter)
            .map_err(Stop::into_error)?;
        Ok(WorkSplit {
            check: meter.used(),
            lyon,
        })
    }

    /// Số cặp của path ở `scale` (tolerance 0,1), không trần (chỉ test).
    #[cfg(test)]
    pub(crate) fn pair_count_for_test(&self, scale: f32) -> PairCount {
        self.prepare(scale, 0.1)
            .expect("prepared")
            .pair_count::<false>(u64::MAX, &mut WorkMeter::uncapped())
            .expect("count")
    }
}
