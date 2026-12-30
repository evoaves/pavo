//! Dùng chung target giữa các nút anh em (ADR 0019 mục 6): sau khi kế hoạch của khung đã chốt, gán ô vật lý cho target của
//! lớp, viewport và pass hiệu ứng theo khoảng sống.
//!
//! Lúc dựng, mỗi target chỉ giữ chỗ một ô riêng ([`PoolBook::claim`](crate::gpu::targets::book::PoolBook::claim)), nên mọi
//! quyết định ngân sách lúc dựng tính đủ byte của mọi target. Ở đây khung có hai kế hoạch cùng ảnh: pass của lớp chính liền
//! một mạch, hoặc cắt trước lần ghép đầu của từng con ([`FramePlan::split_root`]) để target của một con hết việc ngay sau
//! đoạn ghép nó. Kế hoạch cắt chỉ được chọn khi mỗi pass thêm bớt được ít nhất [`MIN_SAVED_PER_PASS`] byte vật lý. Texture chỉ
//! được tạo cho ô mà kế hoạch được chọn dùng.

use std::collections::BTreeMap;

use super::*;
use crate::gpu::batch::Batch;
use crate::gpu::targets::alias::{AliasRequest, assign};
use crate::gpu::targets::book::Claimed;

/// Byte vật lý ít nhất mà mỗi pass thêm phải bớt được thì lớp chính mới bị cắt: 512 KiB, bằng một target 512 × 256 px.
///
/// Mỗi đoạn thêm bắt GPU kiểu tile lưu rồi nạp lại cả đích: 2 × 8.294.400 B ở 1920 × 1080, mỗi khung. Byte bớt được thì chỉ là
/// bộ nhớ giữ sẵn, nên vài KB không đáng một pass. Tính theo pass chứ không theo tổng, vì nhiều lớp nhỏ cộng lại cũng thành
/// tổng lớn. Cảnh 20 lớp 600 × 450 px (ADR 0019 mục 6) bớt 1.080.000 B mỗi pass, gấp đôi mức này. Số đề xuất, chưa đo trên GPU
/// thật.
const MIN_SAVED_PER_PASS: u64 = 512 * 1024;

/// Cắt lớp chính có đáng không: bớt `saved` byte vật lý, thêm `added` pass.
fn worth_splitting(saved: u64, added: usize) -> bool {
    #[cfg(test)]
    if hooks::splits_freely() {
        return saved > 0;
    }
    saved >= MIN_SAVED_PER_PASS.saturating_mul(added.max(1) as u64)
}

/// Ô vật lý của từng target tạm trong một kế hoạch, và tổng byte của các ô giữ chỗ khác nhau được dùng.
struct Assigned {
    slots: Vec<PoolSlot>,
    bytes: u64,
}

/// Gán ô cho `plan`; chỉ target đang ở ô giữ chỗ `claims` (xếp theo ô) được đổi ô. Trong các ô giữ chỗ cùng khoá, ô đã có
/// texture được dùng trước.
fn assign_claims(plan: &FramePlan, claims: &[Claimed]) -> Assigned {
    let mut slots: Vec<PoolSlot> = plan.transients().iter().map(|decl| decl.slot).collect();
    let claimed = |slot: PoolSlot| claims.binary_search_by_key(&slot, |claim| claim.slot);
    let (targets, requests): (Vec<usize>, Vec<AliasRequest>) = plan
        .transients()
        .iter()
        .zip(plan.spans())
        .enumerate()
        .filter(|(_, (decl, _))| claimed(decl.slot).is_ok())
        .map(|(i, (decl, span))| {
            let request = AliasRequest {
                desc: decl.desc,
                span,
                held: decl.slot,
            };
            (i, request)
        })
        .unzip();
    // Ô được gán, đổi sang ô giữ chỗ cùng khoá theo thứ tự: đã có texture trước, rồi theo chỉ số.
    let mut moved: BTreeMap<PoolSlot, PoolSlot> = BTreeMap::new();
    let mut taken = vec![false; claims.len()];
    let mut bytes = 0u64;
    for (&i, from) in targets.iter().zip(assign(&requests)) {
        let to = *moved.entry(from).or_insert_with(|| {
            let desc = plan.transients()[i].desc;
            bytes = bytes.saturating_add(desc.bytes());
            let free = (0..claims.len()).filter(|&c| !taken[c] && claims[c].desc == desc);
            let Some(best) = free.min_by_key(|&c| (!claims[c].made, c)) else {
                return from;
            };
            taken[best] = true;
            claims[best].slot
        });
        slots[i] = to;
    }
    Assigned { slots, bytes }
}

/// Lượt ghép của lớp chính trong `batches`: `(vị trí lượt vẽ, thứ tự của con trong reads của pass gốc)`. `shown[k]`: con
/// trực tiếp thứ `k` có được vẽ không; `viewports`: con mà lượt ghép thứ `n` vẽ (đường P), `None`: con thứ `n`.
fn root_blits(batches: &[Batch], viewports: Option<&[usize]>, shown: &[bool]) -> Vec<(u32, usize)> {
    let mut reads = 0;
    let index: Vec<Option<usize>> = shown
        .iter()
        .map(|&shown| {
            reads += usize::from(shown);
            shown.then(|| reads - 1)
        })
        .collect();
    (0u32..)
        .zip(batches)
        .filter(|(_, batch)| batch.kind == BatchKind::Viewport)
        .enumerate()
        .filter_map(|(n, (at, _))| {
            let child = viewports.map_or(Some(n), |list| list.get(n).copied())?;
            Some((at, index.get(child).copied().flatten()?))
        })
        .collect()
}

impl Gpu {
    /// Chốt ô của mọi target giữ chỗ cho `plan` (đã kiểm, đỉnh khoảng sống `peak`): chọn kế hoạch ít byte vật lý hơn, đổi ô
    /// trong `children` theo nó, tạo texture còn thiếu và trả ô thừa. Trả kế hoạch được chọn; ghi đỉnh của nó.
    pub(super) fn share_targets(
        &mut self,
        plan: FramePlan,
        peak: u64,
        surface: TargetDesc,
        children: &mut [ChildLayer],
        skipped: &[bool],
        root: (&[Batch], Option<&[usize]>),
    ) -> FramePlan {
        let claims = self.targets.book().claims();
        if claims.is_empty() {
            self.note_transient_peak(peak);
            return plan;
        }
        let (chosen, peak) = self
            .shared_plan(&plan, &claims, surface, children, skipped, root)
            .unwrap_or_else(|| (plan.clone(), peak));
        self.note_transient_peak(peak);
        let moved: BTreeMap<PoolSlot, PoolSlot> = plan
            .transients()
            .iter()
            .zip(chosen.transients())
            .map(|(from, to)| (from.slot, to.slot))
            .collect();
        let to = |slot: PoolSlot| moved.get(&slot).copied().unwrap_or(slot);
        // Nút không vẽ ở khung này vì `R` đã có nó: texture sẵn có của nó coi như vừa dùng, để khung sau vẽ lại nó thì không
        // phải tạo; texture chưa có thì thôi.
        let mut warm = Vec::new();
        let mut filled: Vec<PoolSlot> = claims
            .iter()
            .filter(|claim| claim.made)
            .map(|claim| claim.slot)
            .collect();
        for (child, &skip) in children.iter_mut().zip(skipped) {
            if !skip {
                child.slot = to(child.slot);
            }
            let ready = filled.contains(&child.slot);
            self.layer_counts.reused += u32::from(ready && child.kind == NodeKind::Layer);
            if skip {
                warm.push(child.slot);
                continue;
            }
            if !ready {
                filled.push(child.slot);
            }
            if let Some(effects) = &mut child.effects {
                effects.move_slots(to);
            }
        }
        let made = claims.iter().filter(|claim| claim.made);
        let kept: Vec<PoolSlot> = made
            .map(|claim| claim.slot)
            .filter(|slot| warm.contains(slot))
            .chain(chosen.transients().iter().map(|decl| decl.slot))
            .collect();
        let used = |slot| kept.contains(&slot);
        self.targets
            .settle_claims(&self.core.device, used, &mut self.frame_pins);
        chosen
    }

    /// Kế hoạch dùng chung ô và đỉnh khoảng sống của nó; `None`: không ô nào dùng chung được.
    fn shared_plan(
        &self,
        plan: &FramePlan,
        claims: &[Claimed],
        surface: TargetDesc,
        children: &[ChildLayer],
        skipped: &[bool],
        (batches, viewports): (&[Batch], Option<&[usize]>),
    ) -> Option<(FramePlan, u64)> {
        #[cfg(test)]
        if hooks::is_off() {
            return None;
        }
        let parents = tree_parents(children.iter().map(|child| child.children))?;
        let shown: Vec<bool> = parents
            .iter()
            .zip(skipped)
            .filter(|(parent, _)| parent.is_none())
            .map(|(_, skip)| !skip)
            .collect();
        let whole = assign_claims(plan, claims);
        let split = plan
            .split_root(&root_blits(batches, viewports, &shown))
            .map(|split| (assign_claims(&split, claims), split))
            .filter(|(assigned, split)| {
                let added = split.passes().len().saturating_sub(plan.passes().len());
                worth_splitting(whole.bytes.saturating_sub(assigned.bytes), added)
            });
        let (assigned, mut chosen) = split.unwrap_or_else(|| (whole, plan.clone()));
        chosen.place(&assigned.slots);
        match self.check_plan(&chosen, surface) {
            Ok(peak) => Some((chosen, peak)),
            Err(error) => {
                debug_assert!(false, "kế hoạch dùng chung ô bị từ chối: {error:?}");
                None
            }
        }
    }
}

/// Tắt dùng chung ô để so ảnh từng byte (chỉ test, theo luồng).
#[cfg(test)]
pub(crate) mod hooks {
    use std::cell::Cell;

    thread_local! {
        static OFF: Cell<bool> = const { Cell::new(false) };
        static FREELY: Cell<bool> = const { Cell::new(false) };
    }

    /// Đặt `flag` trong lúc `f` chạy, kể cả khi `f` panic.
    fn with<T>(flag: &'static std::thread::LocalKey<Cell<bool>>, f: impl FnOnce() -> T) -> T {
        struct Restore(&'static std::thread::LocalKey<Cell<bool>>, bool);
        impl Drop for Restore {
            fn drop(&mut self) {
                self.0.set(self.1);
            }
        }
        let _restore = Restore(flag, flag.replace(true));
        f()
    }

    pub(super) fn splits_freely() -> bool {
        FREELY.get()
    }

    /// Chạy `f` với pass gốc bị cắt mỗi khi cắt bớt được byte, dù ít: cảnh nhỏ cũng kiểm được ảnh của đường cắt.
    pub(crate) fn splitting_freely<T>(f: impl FnOnce() -> T) -> T {
        with(&FREELY, f)
    }

    pub(super) fn is_off() -> bool {
        OFF.get()
    }

    /// Chạy `f` với mỗi target một ô riêng và pass gốc không bị cắt.
    pub(crate) fn without_sharing<T>(f: impl FnOnce() -> T) -> T {
        with(&OFF, f)
    }
}

#[cfg(test)]
mod tests {
    use super::{MIN_SAVED_PER_PASS, worth_splitting};

    #[test]
    fn a_split_must_save_enough_for_every_added_pass() {
        for (saved, added, worth) in [
            (0, 1, false),
            (MIN_SAVED_PER_PASS - 1, 1, false),
            (MIN_SAVED_PER_PASS, 1, true),
            (19 * MIN_SAVED_PER_PASS - 1, 19, false),
            // S20 của ADR 0019 mục 6, và 100 lớp 150 × 150 px.
            (20_520_000, 19, true),
            (99 * 90_000, 99, false),
        ] {
            assert_eq!(
                worth_splitting(saved, added),
                worth,
                "{saved} B, {added} pass"
            );
        }
    }
}
