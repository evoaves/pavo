//! Tách path tô thành các phần có vùng trong rời nhau ([`Prepared::split`]).

use lyon_tessellation as lyon;
use lyon_tessellation::path::PathEvent;

use super::fill::{Node, snap_node};
use super::mesh::Mesh;
use super::prepare::{Piece, Prepared, flatten_steps, polygon_length};
use super::tees;
use super::work::{MAX_SEPARATION_EDGES, Stop, TEE_NODES, WorkMeter, weights};

/// Một đường con của path tô, dùng khi tách path ([`Prepared::split`]).
pub(super) struct Contour {
    /// Hộp bao (nút snap), kể cả điểm điều khiển.
    pub(super) bbox: [i64; 4],
    /// Chỉ có đoạn thẳng, không quá [`MAX_SEPARATION_EDGES`]: thử được đường phân cách.
    polygon: bool,
    /// Các đoạn trong `Prepared::pieces`, kể cả cạnh đóng.
    pub(super) pieces: std::ops::Range<usize>,
    /// Ước lượng số bước làm phẳng, như `Prepared::steps`.
    steps: u64,
    /// Sự kiện lyon của đường con (trong danh sách sự kiện của path), từ `Begin` tới `End`.
    events: std::ops::Range<usize>,
    /// [`convex_turn`] của đường con khi `polygon`, không thì 0.
    pub(super) turn: i128,
}

/// Cách [`Prepared::split`] xử lý hai đa giác rời nhau mà gặp nhau ở đỉnh chữ T.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tees {
    /// Dừng: tô chung thì kín hơn ([`meets_in_a_tee`]).
    Refuse,
    /// Chèn đỉnh vào cạnh bên kia ([`tees`]); dừng khi có hai hình sát nhau mà không hàn được.
    Weld,
    /// Vẫn tách: cạnh chung có thể hở hay phủ hai lần vài mẫu.
    Keep,
}

/// Những gì [`Prepared::split`] cần mà không phụ thuộc [`Tees`]: dựng một lần, dùng lại cho các lần tách sau của cùng path.
pub(super) struct Rings {
    /// Điểm đầu đã snap của mỗi đoạn trong `Prepared::pieces`.
    nodes: Vec<Node>,
    /// Sự kiện lyon của path.
    events: Vec<PathEvent>,
    pub(super) contours: Vec<Contour>,
}

/// Các phần của một path tô, vùng trong đôi một rời nhau ([`Prepared::split`]).
#[derive(Default)]
pub(super) struct Parts {
    /// Lưới của mọi phần chỉ gồm một đa giác lồi: số vòng quấn ±1 nên luật tô nào cũng tô kín, không cần lyon.
    pub(super) convex: Mesh,
    /// Các phần còn lại, tô bằng lyon.
    pub(super) rest: Vec<Prepared>,
}

/// Hướng quay (1 hay −1, dấu của [`cross`]) của đa giác lồi chặt đi đúng một vòng; 0 cho mọi đa giác khác.
pub(super) fn convex_turn(ring: &[Node]) -> i128 {
    let n = ring.len();
    if n < 3 {
        return 0;
    }
    let turn = cross(ring[0], ring[1], ring[2]).signum();
    let same =
        (1..n).all(|k| cross(ring[k], ring[(k + 1) % n], ring[(k + 2) % n]).signum() == turn);
    // Góc quay ở mỗi đỉnh khác 0, cùng dấu và dưới 180°, nên số lần hướng cạnh đổi từ nửa trên sang nửa dưới là số vòng.
    let up = |k: usize| {
        let (p, q) = (ring[k % n], ring[(k + 1) % n]);
        (q[1], q[0]) > (p[1], p[0])
    };
    let turns = (0..n).filter(|&k| up(k) && !up(k + 1)).count();
    if same && turns == 1 { turn } else { 0 }
}

/// Tích có hướng `(q − p) × (v − p)`: dấu cho biết `v` ở phía nào của đường thẳng `pq`. Số nguyên nên chính xác.
pub(super) fn cross(p: Node, q: Node, v: Node) -> i128 {
    let side = |a: i64, b: i64| i128::from(a) * i128::from(b);
    side(q[0] - p[0], v[1] - p[1]) - side(q[1] - p[1], v[0] - p[0])
}

/// Điểm đầu của mỗi đoạn, đã snap.
pub(super) fn nodes_of(pieces: &[Piece]) -> Vec<Node> {
    pieces
        .iter()
        .map(|piece| [snap_node(piece.start.x), snap_node(piece.start.y)])
        .collect()
}

/// Gốc của phần chứa đường con `c`, rút ngắn đường đi trên đường tới gốc.
pub(super) fn root(parent: &mut [usize], mut c: usize) -> usize {
    while parent[c] != c {
        parent[c] = parent[parent[c]];
        c = parent[c];
    }
    c
}

/// Có đường thẳng chứa một cạnh của `a` hay `b` mà `a` và `b` nằm về hai phía của nó (được chạm vào nó): vùng trong của
/// hai đa giác, lồi hay không, chắc chắn rời nhau. Mỗi đa giác đi kèm [`convex_turn`] của nó. Cộng số đỉnh đã xét vào
/// `tests`.
pub(super) fn separated(a: (&[Node], i128), b: (&[Node], i128), tests: &mut u64) -> bool {
    let mut by_edge_of = |(own, turn): (&[Node], i128), other: &[Node]| {
        (0..own.len()).any(|k| {
            let (p, q) = (own[k], own[(k + 1) % own.len()]);
            // Mọi đỉnh của `ring` ở cùng phía `side`; `side` bằng 0 thì đỉnh đầu tiên nằm ngoài đường thẳng quyết định.
            let mut one_side = |ring: &[Node], side: &mut i128| {
                ring.iter().all(|&v| {
                    *tests += 1;
                    let at = cross(p, q, v).signum();
                    if *side == 0 {
                        *side = at;
                    }
                    at == 0 || at == *side
                })
            };
            // Đa giác lồi luôn nằm về phía `turn` của mọi cạnh của nó.
            let mut side = turn;
            p != q && (turn != 0 || one_side(own, &mut side)) && {
                side = -side;
                one_side(other, &mut side)
            }
        })
    };
    by_edge_of(a, b.0) || by_edge_of(b, a.0)
}

/// Một đỉnh của đa giác này nằm giữa một cạnh của đa giác kia (đỉnh chữ T, vd. gạch so le), cách cạnh không quá
/// [`TEE_NODES`]. Sau snap, cạnh dài và hai cạnh ngắn ở phía bên kia không còn trùng khít: tô riêng hai đa giác để hở hay phủ
/// hai lần vài mẫu, còn tô chung thì lyon chèn đỉnh đó vào cạnh. Đỉnh trùng một đỉnh của đa giác kia không phải chữ T. Mỗi đa
/// giác đi kèm hộp bao. Cộng số phép so vào `tests`.
pub(super) fn meets_in_a_tee(
    a: (&[Node], [i64; 4]),
    b: (&[Node], [i64; 4]),
    tests: &mut u64,
) -> bool {
    let mut on_edge_of = |(ring, bbox): (&[Node], [i64; 4]), others: &[Node]| {
        others.iter().any(|&v| {
            *tests += 1;
            let near = |axis: usize| {
                bbox[axis] - TEE_NODES <= v[axis] && v[axis] <= bbox[axis + 2] + TEE_NODES
            };
            if !(near(0) && near(1)) {
                return false;
            }
            let mut tee = false;
            for (k, &p) in ring.iter().enumerate() {
                *tests += 1;
                if v == p {
                    return false;
                }
                let q = ring[(k + 1) % ring.len()];
                let along = |from: Node, to: Node| {
                    let side = |axis: usize| {
                        i128::from(to[axis] - from[axis]) * i128::from(v[axis] - from[axis])
                    };
                    side(0) + side(1)
                };
                let length = ((q[0] - p[0]) as f64).hypot((q[1] - p[1]) as f64);
                tee |= along(p, q) > 0
                    && along(q, p) > 0
                    && cross(p, q, v).unsigned_abs() as f64 <= TEE_NODES as f64 * length;
            }
            tee
        })
    };
    on_edge_of(a, b.0) || on_edge_of(b, a.0)
}

impl Prepared {
    /// Tách path thành các phần tô riêng được. Hai đường con ở hai phần khác nhau có vùng trong rời nhau (sau khi snap về
    /// lưới 1/256 px của rasterizer), nên ở mọi mẫu nhiều nhất một phần có số vòng quấn khác 0: tô từng phần rồi ghép
    /// lưới cho đúng hình tô chung, với cả `EvenOdd` lẫn `NonZero`. Rời nhau khi hộp bao rời nhau, hoặc khi cả hai chỉ có
    /// đoạn thẳng và [`separated`]. Mọi cặp khác (chồng nhau, lồng nhau, đường cong có hộp bao chạm nhau) ở chung phần.
    ///
    /// `None` khi `tees` bảo dừng. Với [`Tees::Weld`], hai hình sát nhau phải cùng là đa giác lồi và không chồng nhau.
    ///
    /// `rings` đã có thì công dựng nó ([`weights::CONTOUR`]) chỉ tính vào path, không tính vào khung lần nữa.
    pub(super) fn split(
        &self,
        tolerance: f32,
        tees: Tees,
        rings: &mut Option<Rings>,
        meter: &mut WorkMeter,
    ) -> Result<Option<Parts>, Stop> {
        let known = rings.is_some();
        let Rings {
            nodes,
            events,
            contours,
        } = &*rings.get_or_insert_with(|| self.rings(f64::from(tolerance)));
        let units = weights::CONTOUR.saturating_mul(contours.len() as u64);
        if known {
            meter.charge_path(units)?;
        } else {
            meter.charge(units)?;
        }
        let span = |axis: usize| {
            let lo = contours.iter().map(|c| c.bbox[axis]).min();
            let hi = contours.iter().map(|c| c.bbox[axis + 2]).max();
            hi.unwrap_or(0) - lo.unwrap_or(0)
        };
        let (axis, other) = if span(0) >= span(1) { (0, 1) } else { (1, 0) };
        let mut order: Vec<usize> = (0..contours.len()).collect();
        order.sort_unstable_by_key(|&c| contours[c].bbox[axis]);
        // Hai hộp bao hở nhau một nút sau snap vẫn có thể là một chỗ chạm.
        let slack = match tees {
            Tees::Refuse => TEE_NODES,
            Tees::Weld => tees::SLACK_NODES,
            Tees::Keep => 0,
        };
        let mut welds = Vec::new();
        // Hợp-tìm: `parent[c]` là một đường con cùng phần, gốc trỏ vào chính nó.
        let mut parent: Vec<usize> = (0..contours.len()).collect();
        for (position, &i) in order.iter().enumerate() {
            let a = &contours[i];
            for &j in &order[position + 1..] {
                let b = &contours[j];
                if b.bbox[axis] > a.bbox[axis + 2] + slack {
                    break;
                }
                meter.charge(weights::TEST)?;
                if b.bbox[other] > a.bbox[other + 2] + slack
                    || a.bbox[other] > b.bbox[other + 2] + slack
                {
                    continue;
                }
                if tees == Tees::Weld {
                    let convex = |c: usize| tees::Convex {
                        contour: c,
                        edges: &self.pieces[contours[c].pieces.clone()],
                        turn: contours[c].turn,
                    };
                    let (mut tests, known) = (0, welds.len());
                    let joined = a.turn != 0
                        && b.turn != 0
                        && tees::join(convex(i), convex(j), &mut welds, &mut tests);
                    let added = (welds.len() - known) as u64;
                    meter.charge(tests * weights::TEST + added * weights::TEE)?;
                    if !joined {
                        return Ok(None);
                    }
                    continue;
                }
                let boxes_apart = b.bbox[axis] > a.bbox[axis + 2]
                    || b.bbox[other] > a.bbox[other + 2]
                    || a.bbox[other] > b.bbox[other + 2];
                let (root_a, root_b) = (root(&mut parent, i), root(&mut parent, j));
                if root_a == root_b {
                    continue;
                }
                let mut tests = 0;
                let polygons = a.polygon && b.polygon;
                let (ring_a, ring_b) = (&nodes[a.pieces.clone()], &nodes[b.pieces.clone()]);
                let apart = boxes_apart
                    || polygons && separated((ring_a, a.turn), (ring_b, b.turn), &mut tests);
                let tee = tees == Tees::Refuse
                    && apart
                    && polygons
                    && meets_in_a_tee((ring_a, a.bbox), (ring_b, b.bbox), &mut tests);
                meter.charge(tests * weights::TEST)?;
                if tee {
                    return Ok(None);
                }
                if !apart {
                    parent[root_b] = root_a;
                }
            }
        }
        tees::sort(&mut welds);
        // Mỗi phần giữ thứ tự đường con của path.
        let mut members: Vec<(usize, usize)> = (0..contours.len())
            .map(|c| (root(&mut parent, c), c))
            .collect();
        members.sort_unstable();
        let mut parts = Parts::default();
        for part in members.chunk_by(|a, b| a.0 == b.0) {
            let c = part[0].1;
            let first = &contours[c];
            if part.len() == 1 && first.turn != 0 {
                let edges = &self.pieces[first.pieces.clone()];
                let own = welds.partition_point(|tee| tee.contour < c)
                    ..welds.partition_point(|tee| tee.contour <= c);
                if own.is_empty() {
                    parts.convex.fan(edges, first.turn);
                    continue;
                }
                let shape = tees::Convex {
                    contour: c,
                    edges,
                    turn: first.turn,
                };
                if !parts.convex.fan_with_tees(shape, &welds[own]) {
                    return Ok(None);
                }
            } else {
                meter.charge(weights::PART)?;
                let part = part.iter().map(|&(_, c)| &contours[c]);
                parts.rest.push(self.part(events, part));
            }
        }
        Ok(Some(parts))
    }

    pub(super) fn rings(&self, tolerance: f64) -> Rings {
        let nodes = nodes_of(&self.pieces);
        let events: Vec<PathEvent> = self.path.iter().collect();
        let contours = self.contours(&events, &nodes, tolerance);
        Rings {
            nodes,
            events,
            contours,
        }
    }

    /// Các đường con có đoạn vẽ, theo thứ tự trong path. `events` là sự kiện của path, `nodes` là điểm đầu đã snap của
    /// mỗi đoạn trong `pieces`.
    fn contours(&self, events: &[PathEvent], nodes: &[Node], tolerance: f64) -> Vec<Contour> {
        let mut contours = Vec::new();
        let (mut begin, mut first, mut curves) = (0, 0, 0);
        for (k, event) in events.iter().enumerate() {
            match *event {
                PathEvent::Begin { .. } => begin = k,
                PathEvent::Line { .. } => {}
                PathEvent::Quadratic { from, ctrl, to } => {
                    curves += flatten_steps(polygon_length(&[from, ctrl, to]), tolerance);
                }
                PathEvent::Cubic {
                    from,
                    ctrl1,
                    ctrl2,
                    to,
                } => curves += flatten_steps(polygon_length(&[from, ctrl1, ctrl2, to]), tolerance),
                // Đường con chỉ có `Begin`, `End` không có đoạn nào.
                PathEvent::End { .. } if k == begin + 1 => {}
                PathEvent::End { .. } => {
                    let pieces = first..self.pieces[first].ring[1] + 1;
                    first = pieces.end;
                    let edges = &self.pieces[pieces.clone()];
                    let bbox = edges.iter().skip(1).fold(edges[0].bbox, |b, piece| {
                        let c = piece.bbox;
                        [
                            b[0].min(c[0]),
                            b[1].min(c[1]),
                            b[2].max(c[2]),
                            b[3].max(c[3]),
                        ]
                    });
                    let lines = edges.iter().filter(|piece| piece.line).count();
                    let polygon = lines == edges.len() && lines <= MAX_SEPARATION_EDGES;
                    contours.push(Contour {
                        bbox: bbox.map(snap_node),
                        polygon,
                        turn: if polygon {
                            convex_turn(&nodes[pieces.clone()])
                        } else {
                            0
                        },
                        pieces,
                        steps: std::mem::take(&mut curves) + lines as u64,
                        events: begin..k + 1,
                    });
                }
            }
        }
        contours
    }

    /// Path chỉ gồm các đường con `contours`.
    fn part<'a>(&self, events: &[PathEvent], contours: impl Iterator<Item = &'a Contour>) -> Self {
        let mut builder = lyon::path::Path::builder();
        let mut part_pieces: Vec<Piece> = Vec::new();
        let mut steps = 0;
        let mut subpaths = 0;
        for contour in contours {
            let first = part_pieces.len();
            let ring = [first, first + contour.pieces.len() - 1];
            part_pieces.extend(
                self.pieces[contour.pieces.clone()]
                    .iter()
                    .map(|&piece| Piece { ring, ..piece }),
            );
            subpaths += 1;
            for &event in &events[contour.events.clone()] {
                builder.path_event(event);
            }
            steps += contour.steps;
        }
        Self {
            path: builder.build(),
            extent: self.extent,
            steps,
            subpaths,
            drawn: part_pieces.len() as u64,
            turns: 0,
            pieces: part_pieces,
        }
    }
}
