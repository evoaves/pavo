//! Pass lớp chính bị cắt để target của các con không sống cùng lúc ([`FramePlan::split_root`]).

use super::*;
use crate::damage::model::Rng;

/// Kế hoạch `path` với `sizes.len()` lớp dưới gốc; `attachment`: lớp chính vẽ qua attachment 4 mẫu.
fn siblings(fx: &mut Fx, sizes: &[(u32, u32)], path: PlanPath, attachment: bool) -> FramePlan {
    let mut plan = FramePlan::new();
    let mut reads = Vec::new();
    for (i, &size) in sizes.iter().enumerate() {
        let desc = TargetDesc::viewport(size, FMT);
        let slot = fx.lend(desc);
        let target = plan
            .viewport(desc, slot, LayerIndex(i as u32), BG)
            .expect("khai lớp");
        reads.push(target);
    }
    let attachment = attachment.then(|| {
        let desc = TargetDesc::msaa(SURFACE, FMT);
        let slot = fx.lend(desc);
        plan.declare(desc, TargetKind::MsaaAttachment, slot)
            .expect("khai attachment")
    });
    let root = LayerIndex(sizes.len() as u32);
    plan.root(path, root, BG, reads, SURFACE, attachment);
    plan
}

/// Các đoạn `(đầu, cuối)` của lớp chính.
fn segments(plan: &FramePlan) -> Vec<(u32, u32)> {
    let segment = |pass: &PassDesc| match pass.work {
        PassWork::Segment(s) => Some((s.first, s.end)),
        _ => None,
    };
    plan.passes().iter().filter_map(segment).collect()
}

/// Ba lớp ở lượt 2, 5, 9: ba đoạn, mỗi pass lớp ngay trước đoạn ghép nó, đoạn đầu giữ phép nạp của pass gốc.
#[test]
fn split_puts_each_child_before_its_segment() {
    for (path, load) in [
        (PlanPath::Direct, Load::Clear(BG)),
        (PlanPath::Full, Load::Clear(BG)),
        (PlanPath::Partial(PixelRect::new(1, 1, 9, 9)), Load::Load),
    ] {
        let mut fx = Fx::new().with_scene(true);
        let plan = siblings(&mut fx, &[(8, 8); 3], path, false);
        let split = plan
            .split_root(&[(2, 0), (5, 1), (9, 2)])
            .expect("cắt được");
        fx.check(&split).expect("kế hoạch cắt hợp lệ");
        assert_eq!(segments(&split), [(0, 5), (5, 9), (9, u32::MAX)]);
        let passes = split.passes();
        for (k, pair) in passes[..6].chunks(2).enumerate() {
            assert_eq!(pair[0].work, PassWork::Draw(LayerIndex(k as u32)));
            assert_eq!(pair[1].reads, [pair[0].target], "{path:?} đoạn {k}");
            assert_eq!(pair[1].load, if k == 0 { load } else { Load::Load });
        }
        // Pass chép của F, P vẫn đứng cuối.
        assert_eq!(passes[6..], plan.passes()[4..]);
    }
}

/// Không cắt: gốc 4 mẫu, ít hơn hai con, thứ tự ghép khác thứ tự pass, con không được ghép, đường C.
#[test]
fn split_is_refused_when_it_cannot_help() {
    let two = [(2, 0), (5, 1)];
    let refused = |sizes: &[(u32, u32)], path, attachment, blits: &[(u32, usize)]| {
        let mut fx = Fx::new().with_scene(true);
        siblings(&mut fx, sizes, path, attachment)
            .split_root(blits)
            .is_none()
    };
    let pair = [(8, 8); 2];
    assert!(!refused(&pair, PlanPath::Direct, false, &two), "tiền đề");
    assert!(refused(&pair, PlanPath::Direct, true, &two), "gốc 4 mẫu");
    assert!(refused(&pair[..1], PlanPath::Direct, false, &two[..1]));
    assert!(refused(&pair, PlanPath::Direct, false, &[(2, 1), (5, 0)]));
    assert!(refused(&pair, PlanPath::Direct, false, &two[..1]));
    assert!(refused(&[], PlanPath::Cached, false, &[]));
}

/// Cảnh ngẫu nhiên, một con được ghép ở nhiều chỗ (nhiều vùng hỏng): kế hoạch cắt hợp lệ, các đoạn phủ mọi lượt vẽ đúng một
/// lần, và mỗi lượt ghép nằm trong đoạn khai đọc con đó.
#[test]
fn split_segments_cover_every_batch_once() {
    let mut rng = Rng::new(0x5EED);
    let mut repeated = 0;
    for case in 0..2_000 {
        let n = 2 + rng.below(6);
        let sizes: Vec<_> = (0..n).map(|_| [(8, 8), (16, 4)][rng.below(2)]).collect();
        let mut fx = Fx::new().with_scene(true);
        let plan = siblings(&mut fx, &sizes, PlanPath::Full, false);
        // Vùng đầu ghép mọi con theo thứ tự; vùng sau ghép lại một phần.
        let mut blits = Vec::new();
        let mut at = 0;
        let again: Vec<usize> = (0..n).filter(|_| rng.below(4) == 0).collect();
        for read in (0..n).chain(again) {
            at += 1 + rng.below(3) as u32;
            blits.push((at, read));
        }
        repeated += usize::from(blits.len() > n);
        let split = plan.split_root(&blits).expect("cắt được");
        fx.check(&split)
            .unwrap_or_else(|e| panic!("ca {case}: {e:?}"));
        let parts = segments(&split);
        assert_eq!(parts[0].0, 0, "ca {case}");
        assert_eq!(parts[n - 1].1, u32::MAX, "ca {case}");
        assert!(parts.windows(2).all(|p| p[0].1 == p[1].0), "ca {case}");
        for &(at, read) in &blits {
            let target = plan.passes()[n].reads[read];
            let reads = split.passes().iter().any(|pass| {
                matches!(pass.work, PassWork::Segment(s) if (s.first..s.end).contains(&at))
                    && pass.reads.contains(&target)
            });
            assert!(reads, "ca {case}: lượt {at}");
        }
    }
    assert!(repeated > 200, "{repeated}");
}
