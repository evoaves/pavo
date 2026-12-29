//! Định danh khung (ADR 0017 QĐ-14.1): mô hình tham chiếu, đồng hồ giả, không GPU.

use super::*;

/// Bề mặt/bộ vẽ giả cho MỘT `RedrawRequested`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Surface {
    /// Lấy được texture, vẽ, present.
    Present,
    /// Present nhưng atlas glyph tràn: `NeedsRetry(AtlasReset)`.
    AtlasOverflow,
    /// Lấy texture lỗi.
    Fails(SurfaceFailure),
    /// App không gọi `draw`/`clear` ở khung này.
    AppSkips,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum SurfaceFailure {
    Lost,
    Outdated,
    Timeout,
    Occluded,
}

impl SurfaceFailure {
    fn texture(self) -> wgpu::CurrentSurfaceTexture {
        match self {
            Self::Lost => wgpu::CurrentSurfaceTexture::Lost,
            Self::Outdated => wgpu::CurrentSurfaceTexture::Outdated,
            Self::Timeout => wgpu::CurrentSurfaceTexture::Timeout,
            Self::Occluded => wgpu::CurrentSurfaceTexture::Occluded,
        }
    }
}

/// Kết quả của bộ vẽ giả, tính bằng ĐÚNG các hàm ánh xạ mà `Renderer::render` dùng.
fn fake_render(
    surface: Surface,
    failed_before: u32,
) -> (FrameOutcome, crate::profile::FrameAttemptOutcome) {
    use crate::gpu::{
        drawn_outcome, presented_attempt_outcome, surface_attempt_outcome, surface_failure_outcome,
    };
    match surface {
        Surface::Present | Surface::AtlasOverflow => {
            let overflow = surface == Surface::AtlasOverflow;
            let outcome = drawn_outcome(overflow, overflow, 0);
            let attempt = presented_attempt_outcome(&outcome);
            (outcome, attempt)
        }
        Surface::Fails(failure) => {
            let texture = failure.texture();
            (
                surface_failure_outcome(&texture, failed_before),
                surface_attempt_outcome(&texture),
            )
        }
        Surface::AppSkips => unreachable!("app không vẽ thì không gọi bộ vẽ"),
    }
}

/// "FakeHost": ghi id do engine cấp ở mỗi sự kiện và `frame_stats()` thấy được; vẽ trừ khi kịch bản
/// bảo bỏ. Luôn xin khung kế tiếp cho tới hết kịch bản.
#[derive(Default)]
struct IdRecorder {
    /// Kịch bản còn lại (theo thứ tự `RedrawRequested`).
    script: std::collections::VecDeque<Surface>,
    /// Bản ghi mỗi `RedrawRequested`: (id app nhận, `frame_stats().frame_attempt_id` lúc đó).
    redraws: Vec<(Option<u64>, u64)>,
    /// Id thấy ở sự kiện KHÁC `RedrawRequested`.
    other_ids: Vec<Option<u64>>,
    current: Option<Surface>,
}

impl App for IdRecorder {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if event != PlatformEvent::RedrawRequested {
            self.other_ids.push(ctx.frame_attempt_id());
            ctx.request_redraw();
            return;
        }
        self.redraws
            .push((ctx.frame_attempt_id(), ctx.frame_stats().frame_attempt_id));
        self.current = self.script.pop_front();
        if self.current != Some(Surface::AppSkips) {
            ctx.draw(DisplayList::new());
        }
        if !self.script.is_empty() {
            ctx.request_redraw();
        }
    }
}

/// Chạy `script` qua vòng lặp mô phỏng giống `Runner::dispatch`: lần thử bắt đầu trước app, kết thúc sau
/// bộ vẽ; `NeedsRetry` xin thêm khung qua `LoopState`. Trả `FrameStats` của từng lần thử và app.
fn run_attempts(script: &[Surface]) -> (Vec<crate::profile::FrameStats>, IdRecorder) {
    use crate::profile::{FrameProfiler, FrameWork, ProfileLevel, TextCounters};
    let mut text = TextSystem::deterministic();
    let mut memory = MemoryLedger::new();
    let clock = crate::time::ManualClock::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWaker);
    let mut state = LoopState::default();
    let mut profiler = FrameProfiler::new(ProfileLevel::Timings);
    let mut app = IdRecorder {
        script: script.iter().copied().collect(),
        ..IdRecorder::default()
    };
    let mut all = Vec::new();
    let mut failed = 0;
    let mut pending = std::collections::VecDeque::from([PlatformEvent::FocusChanged(true)]);
    let mut redraw = false;
    while all.len() < 50 {
        let event = if let Some(event) = pending.pop_front() {
            event
        } else if std::mem::take(&mut redraw) {
            PlatformEvent::RedrawRequested
        } else {
            break;
        };
        let is_redraw = event == PlatformEvent::RedrawRequested;
        let attempt = is_redraw.then(|| profiler.begin(|| clock.now(), TextCounters::default()));
        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, clock.now());
        ctx.frame_stats = profiler.last();
        ctx.frame_attempt = attempt;
        app.event(event, &mut ctx);
        let mut commands = ctx.into_commands();
        let render = settle(is_redraw, &mut commands);
        let mut needs_redraw = false;
        if attempt.is_some() {
            let outcome = if render {
                let surface = app.current.expect("kịch bản còn bước");
                let (frame, outcome) = fake_render(surface, failed);
                failed = if matches!(surface, Surface::Fails(_)) {
                    failed + 1
                } else {
                    0
                };
                needs_redraw = frame.wants_redraw();
                outcome
            } else {
                crate::profile::FrameAttemptOutcome::NotDrawn
            };
            clock.advance(Duration::from_millis(16));
            let work = FrameWork {
                passes: u32::from(outcome.presented()),
                ..FrameWork::default()
            };
            all.push(profiler.finish(outcome, work, TextCounters::default(), || clock.now()));
        }
        redraw |= state.apply(&commands, true, needs_redraw).request_redraw;
    }
    (all, app)
}

#[test]
fn frame_ids_follow_attempts_not_presents() {
    use crate::profile::FrameAttemptOutcome as A;
    use Surface::*;
    use SurfaceFailure as F;
    let script = [
        Present,
        Fails(F::Lost),
        Present,
        Fails(F::Outdated),
        Fails(F::Timeout),
        Present,
        Fails(F::Occluded),
        AtlasOverflow,
        Present, // khung thử lại sau atlas tràn là một RedrawRequested MỚI
        AppSkips,
        Present,
    ];
    let (all, app) = run_attempts(&script);
    let want = [
        (A::Presented, Some(1)),
        (A::SurfaceLost, None),
        (A::Presented, Some(2)),
        (A::SurfaceOutdated, None),
        (A::SurfaceTimeout, None),
        (A::Presented, Some(3)),
        (A::SkippedHidden, None),
        (A::PresentedNeedsRetry, Some(4)),
        (A::Presented, Some(5)),
        (A::NotDrawn, None),
        (A::Presented, Some(6)),
    ];
    let got: Vec<_> = all
        .iter()
        .map(|s| (s.outcome, s.presented_frame_id))
        .collect();
    assert_eq!(got, want);
    // `frame_attempt_id` tăng đúng 1 mỗi lần thử, kể cả bị bỏ/lỗi/thử lại.
    let ids: Vec<u64> = all.iter().map(|s| s.frame_attempt_id).collect();
    assert_eq!(ids, (1..=script.len() as u64).collect::<Vec<_>>());
    // App (FakeHost) nhận đúng id của lần thử đang chạy, và `frame_stats()` là lần thử trước đó.
    let seen: Vec<_> = app.redraws.iter().map(|(id, _)| *id).collect();
    assert_eq!(seen, ids.iter().map(|&id| Some(id)).collect::<Vec<_>>());
    let previous: Vec<u64> = app.redraws.iter().map(|(_, last)| *last).collect();
    assert_eq!(previous, (0..script.len() as u64).collect::<Vec<_>>());
    // Ngoài `RedrawRequested` không có id.
    assert!(app.other_ids.iter().all(Option::is_none));
    assert!(!app.other_ids.is_empty());
    // Khoảng present chỉ có ở lần present có lần present đo được trước đó, bỏ qua lần thử không present.
    assert_eq!(all[0].present_interval_ns, None);
    assert_eq!(all[2].present_interval_ns, Some(32_000_000));
    assert!(all[1].present_interval_ns.is_none());
}

#[test]
fn report_of_the_simulated_run_counts_outcomes_and_presents() {
    use crate::profile::{FrameAttemptOutcome as A, FrameReport};
    use Surface::*;
    let (all, _) = run_attempts(&[Present, Fails(SurfaceFailure::Lost), AppSkips, Present]);
    let report = FrameReport::from_stats(&all);
    assert_eq!((report.attempts, report.presented), (4, 2));
    assert_eq!(report.missing_attempts, 0);
    assert_eq!(
        report.outcomes,
        vec![(A::Presented, 2), (A::NotDrawn, 1), (A::SurfaceLost, 1)]
    );
    assert_eq!(report.frame_ns.map(|p| p.count), Some(2));
}
