//! Khi nào vòng lặp xin khung, đếm bằng vòng lặp mô phỏng trên đúng `LoopState` của vòng lặp thật.

use super::*;

#[test]
fn commands_default_to_nothing() {
    let commands = Commands::default();
    assert!(!commands.redraw && !commands.exit);
    assert!(commands.clear.is_none() && commands.list.is_none());
}

fn commands(f: impl FnOnce(&mut Commands)) -> Commands {
    let mut commands = Commands::default();
    f(&mut commands);
    commands
}

#[test]
fn on_demand_requests_nothing_without_a_command() {
    let mut state = LoopState::default();
    let outcome = state.apply(&Commands::default(), true, false);
    assert_eq!(
        outcome,
        Outcome {
            request_redraw: false,
            exit: false
        }
    );
}

#[test]
fn explicit_request_and_renderer_request_are_honoured() {
    let mut state = LoopState::default();
    assert!(
        state
            .apply(&commands(|c| c.redraw = true), true, false)
            .request_redraw
    );
    assert!(state.apply(&Commands::default(), true, true).request_redraw);
}

#[test]
fn continuous_requests_only_when_visible_and_drawable() {
    let mut state = LoopState::default();
    let go = commands(|c| c.mode = Some(RedrawMode::Continuous));
    assert!(state.apply(&go, true, false).request_redraw);
    assert!(
        !state
            .apply(&Commands::default(), false, false)
            .request_redraw
    ); // size 0
    let now = Instant::now();
    assert!(!state.set_occluded(true, now));
    assert!(
        !state
            .apply(&Commands::default(), true, false)
            .request_redraw
    ); // bị che
    assert!(state.set_occluded(false, now)); // hiện lại → đá lại vòng vẽ
    assert!(
        state
            .apply(&Commands::default(), true, false)
            .request_redraw
    );
}

#[test]
fn exit_wins_over_redraw() {
    let mut state = LoopState::default();
    let outcome = state.apply(
        &commands(|c| {
            c.exit = true;
            c.redraw = true;
            c.mode = Some(RedrawMode::Continuous);
        }),
        true,
        true,
    );
    assert_eq!(
        outcome,
        Outcome {
            request_redraw: false,
            exit: true
        }
    );
}

/// Chạy `script` rồi tiếp tục trả `RedrawRequested` chừng nào `LoopState` còn yêu cầu, tối đa
/// `max_frames` khung. Trả về số `RedrawRequested` đã phát. `None` nếu máy không có font.
fn count_frames(app: impl App, script: Vec<PlatformEvent>, max_frames: u32) -> Option<u32> {
    count_frames_and_renders(app, script, max_frames).map(|(frames, _)| frames)
}

/// Như `count_frames` nhưng trả thêm số lần thực sự vẽ+present (`settle` cho phép vẽ).
fn count_frames_and_renders(
    mut app: impl App,
    script: Vec<PlatformEvent>,
    max_frames: u32,
) -> Option<(u32, u32)> {
    let mut text = match TextSystem::new() {
        Ok(text) => text,
        Err(e) => {
            // CI đặt PAVO_REQUIRE_GPU để thiếu font là lỗi, không phải bỏ qua im lặng.
            assert!(
                std::env::var_os("PAVO_REQUIRE_GPU").is_none(),
                "PAVO_REQUIRE_GPU set but no system fonts: {e}"
            );
            eprintln!("SKIPPED: {e}");
            return None;
        }
    };
    let mut memory = MemoryLedger::new();
    let mut state = LoopState::default();
    let clock = crate::time::ManualClock::new();
    let mut timers = Timers::default();
    let proxy = Proxy::new(NoWaker);
    let mut queue: std::collections::VecDeque<_> = script.into();
    let (mut frames, mut renders, mut redraw_pending) = (0, 0, false);
    loop {
        let event = if redraw_pending && frames < max_frames {
            redraw_pending = false;
            PlatformEvent::RedrawRequested
        } else if let Some(event) = queue.pop_front() {
            event
        } else {
            break;
        };
        let is_redraw = event == PlatformEvent::RedrawRequested;
        if is_redraw {
            frames += 1;
        }
        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, clock.now());
        app.event(event, &mut ctx);
        let mut commands = ctx.commands;
        if settle(is_redraw, &mut commands) {
            renders += 1;
        }
        let outcome = state.apply(&commands, true, false);
        redraw_pending |= outcome.request_redraw;
        if outcome.exit {
            break;
        }
    }
    Some((frames, renders))
}

/// Yêu cầu vẽ đúng một lần cho mỗi sự kiện phím.
struct RedrawOnKey;
impl App for RedrawOnKey {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if matches!(event, PlatformEvent::Key { .. }) {
            ctx.request_redraw();
        }
    }
}

/// Bật vẽ liên tục ở sự kiện đầu tiên, tắt sau `stop_after` khung.
struct Animation {
    frames: u32,
    stop_after: u32,
}
impl App for Animation {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::RedrawRequested => {
                self.frames += 1;
                if self.frames == self.stop_after {
                    ctx.set_redraw_mode(RedrawMode::OnDemand);
                }
            }
            _ => ctx.set_redraw_mode(RedrawMode::Continuous),
        }
    }
}

#[test]
fn idle_draws_zero_frames_for_any_amount_of_input() {
    let frames = count_frames(Idle, noisy_input(1000), 1000);
    assert!(matches!(frames, None | Some(0)), "{frames:?}");
}

#[test]
fn on_demand_draws_exactly_one_frame_per_request() {
    // 1000 sự kiện, 200 trong đó là phím → đúng 200 khung.
    let frames = count_frames(RedrawOnKey, noisy_input(1000), 1000);
    assert!(matches!(frames, None | Some(200)), "{frames:?}");
}

#[test]
fn continuous_draws_every_frame_until_switched_off() {
    let app = Animation {
        frames: 0,
        stop_after: 60,
    };
    let frames = count_frames(app, vec![PlatformEvent::FocusChanged(true)], 10_000);
    assert!(matches!(frames, None | Some(60)), "{frames:?}");
}

#[test]
fn continuous_never_stops_by_itself() {
    let app = Animation {
        frames: 0,
        stop_after: u32::MAX,
    };
    let frames = count_frames(app, vec![PlatformEvent::FocusChanged(true)], 500);
    assert!(matches!(frames, None | Some(500)), "{frames:?}");
}

#[test]
fn dropped_frame_after_surface_loss_is_redrawn_in_on_demand_mode() {
    use crate::gpu::recovery_after;
    // OnDemand: không ai yêu cầu vẽ; chỉ có kết quả của renderer (mất bề mặt) mới đòi khung mới.
    let mut state = LoopState::default();
    let recovery = recovery_after(&wgpu::CurrentSurfaceTexture::Lost, 0);
    let outcome = state.apply(&Commands::default(), true, recovery.redraw);
    assert!(
        outcome.request_redraw,
        "khung bị bỏ vì mất bề mặt phải được vẽ lại, không để màn hình trống tới sự kiện sau"
    );
}

/// App theo sự kiện xin khung ở MỌI `RedrawRequested`. Cửa sổ ẩn thì không khung nào present nên không có gì
/// chặn nhịp: vòng lặp phải giữ lời xin lại, rồi xin đúng một khung khi cửa sổ hiện ra.
#[test]
fn a_hidden_window_keeps_one_redraw_request_until_it_is_shown() {
    // Số khung vòng lặp xin (tối đa 1000) khi app xin lại ở mỗi khung.
    let spin = |state: &mut LoopState, drawable: bool| {
        (0..1000)
            .take_while(|_| {
                let ask = commands(|c| c.redraw = true);
                state.apply(&ask, drawable, false).request_redraw
            })
            .count()
    };
    let quiet = Commands::default();
    let now = Instant::now();

    let mut state = LoopState::default();
    state.set_minimized(true, now);
    assert_eq!(spin(&mut state, false), 0, "thu nhỏ");
    assert!(!state.apply(&quiet, false, true).request_redraw, "bộ vẽ");
    // Mở lại: `Resized` có cỡ thật, app không xin gì thêm.
    state.set_minimized(false, now);
    assert!(state.apply(&quiet, true, false).request_redraw, "mở lại");
    assert!(!state.apply(&quiet, true, false).request_redraw, "một lần");

    assert!(!state.set_occluded(true, now));
    assert_eq!(spin(&mut state, true), 0, "bị che");
    // Hết bị che nhưng còn thu nhỏ: chưa có gì để vẽ, lời xin được giữ tiếp.
    state.set_minimized(true, now);
    assert!(!state.set_occluded(false, now));
    state.set_minimized(false, now);
    assert!(!state.set_occluded(true, now));
    assert!(state.set_occluded(false, now), "hiện lại");
    state.frame_attempted(FrameAttemptOutcome::Presented);
    assert!(!state.apply(&quiet, true, false).request_redraw, "một lần");

    // Ẩn mà không ai xin khung thì hiện lại không vẽ thừa.
    assert!(!state.set_occluded(true, now));
    assert!(!state.set_occluded(false, now));
}

/// Cửa sổ mà ứng dụng ẩn không vẽ khung nào, kể cả ở chế độ liên tục, và vẽ đúng một khung khi hiện lại.
#[test]
fn a_window_hidden_by_the_application_draws_once_when_it_shows() {
    let quiet = Commands::default();
    let now = Instant::now();
    for mode in [RedrawMode::OnDemand, RedrawMode::Continuous] {
        let mut state = LoopState::default();
        state.apply(&commands(|c| c.mode = Some(mode)), true, false);
        state.frame_attempted(FrameAttemptOutcome::Presented);
        assert!(!state.set_withdrawn(true, now));
        assert!(state.is_withdrawn() && state.is_hidden(), "{mode:?}");
        let ask = commands(|c| c.redraw = true);
        for _ in 0..10 {
            assert!(!state.apply(&ask, true, false).request_redraw, "{mode:?}");
        }
        let later = now + crate::runtime::loop_state::HIDDEN_LONG;
        assert_eq!(state.memory_pressure(later), MemoryPressure::Hidden);
        assert!(state.set_withdrawn(false, later), "{mode:?}");
        assert!(!state.set_withdrawn(false, later), "chỉ một lần");
        assert_eq!(state.memory_pressure(later), MemoryPressure::Normal);
    }

    // Hiện lại mà không ai xin gì vẫn phải vẽ; còn thu nhỏ thì chờ tới lúc mở.
    let mut state = LoopState::default();
    state.set_minimized(true, now);
    state.set_withdrawn(true, now);
    assert!(!state.set_withdrawn(false, now));
    state.set_minimized(false, now);
    assert!(state.apply(&quiet, true, false).request_redraw);
}

/// Lời xin đã giao cho winit lúc cửa sổ còn hiện, nhưng cửa sổ ẩn trước khi khung được vẽ. Nó phải còn khi
/// cửa sổ hiện lại, đúng một lần, dù `RedrawRequested` không tới, tới lúc đã ẩn, hay tới trước tin báo ẩn.
#[test]
fn a_redraw_request_accepted_just_before_hiding_is_kept() {
    const SKIPPED: FrameAttemptOutcome = FrameAttemptOutcome::SkippedHidden;
    let now = Instant::now();
    let quiet = Commands::default();
    // Lần thử bị bỏ (nếu có) xảy ra trước hay sau tin báo ẩn.
    for (before, after) in [(false, false), (false, true), (true, false)] {
        for minimize in [false, true] {
            let case = format!("trước {before}, sau {after}, thu nhỏ {minimize}");
            let mut state = LoopState::default();
            let ask = commands(|c| c.redraw = true);
            assert!(state.apply(&ask, true, false).request_redraw, "{case}");
            if before {
                state.frame_attempted(SKIPPED);
                // Chưa biết là ẩn: xin lại ngay thì vòng lặp quay bận.
                assert!(!state.apply(&quiet, true, false).request_redraw, "{case}");
            }
            if minimize {
                state.set_minimized(true, now);
            } else {
                assert!(!state.set_occluded(true, now), "{case}");
            }
            if after {
                state.frame_attempted(SKIPPED);
            }
            for _ in 0..10 {
                let asked = state.apply(&quiet, !minimize, false).request_redraw;
                assert!(!asked, "đang ẩn: {case}");
            }
            let resumed = if minimize {
                state.set_minimized(false, now);
                state.apply(&quiet, true, false).request_redraw
            } else {
                state.set_occluded(false, now)
            };
            assert!(resumed, "hiện lại: {case}");
            state.frame_attempted(FrameAttemptOutcome::Presented);
            for _ in 0..10 {
                let asked = state.apply(&quiet, true, false).request_redraw;
                assert!(!asked, "một lần: {case}");
            }
            // Khung đã vẽ thì ẩn rồi hiện không vẽ thừa.
            assert!(!state.set_occluded(true, now), "{case}");
            assert!(!state.set_occluded(false, now), "{case}");
        }
    }
}

/// `exit` lúc Windows đang chạy vòng lặp kéo: hẹn quá hạn không còn được lấy ra, nên đặt chuông cho nó thì chuông reo
/// ngay, đánh thức, đặt lại, quay bận CPU tới khi thả chuột.
#[test]
fn no_alarm_after_the_app_has_exited() {
    let overdue = Instant::now();
    let mut state = LoopState::default();
    state.set_minimized(true, overdue);
    let level = MemoryPressure::Normal;
    assert_eq!(state.alarm_deadline(Some(overdue), level), Some(overdue));
    state.apply(&commands(|c| c.exit = true), true, false);
    assert_eq!(
        state.alarm_deadline(Some(overdue), level),
        None,
        "hẹn của app"
    );
    assert_eq!(state.alarm_deadline(None, level), None, "mốc ẩn lâu");
}

/// Cửa sổ `Custom` thu nhỏ trên Windows vẫn báo `inner_size` khác 0 (160 x 28): trạng thái thu nhỏ phải tự chặn.
#[test]
fn a_minimized_window_holds_the_redraw_request_even_with_a_nonzero_size() {
    let now = Instant::now();
    let mut state = LoopState::default();
    state.set_minimized(true, now);
    assert!(!state.admit_redraw(true, true), "còn thu nhỏ");
    state.set_minimized(false, now);
    assert!(state.admit_redraw(false, true), "lời xin được giữ");
}

/// Vẽ (clear + draw) ở MỌI sự kiện, kể cả chuột/phím.
struct DrawsOnEveryEvent;
impl App for DrawsOnEveryEvent {
    fn event(&mut self, _event: PlatformEvent, ctx: &mut Context) {
        ctx.clear(Color::BLACK);
        ctx.draw(DisplayList::new());
    }
}

#[test]
fn drawing_commands_are_only_rendered_during_redraw_requested() {
    let mut cmds = Commands {
        clear: Some(Color::WHITE),
        ..Commands::default()
    };
    assert!(
        !settle(false, &mut cmds),
        "clear ngoài RedrawRequested không được present"
    );
    let mut cmds = Commands {
        list: Some(DisplayList::new()),
        ..Commands::default()
    };
    assert!(
        !settle(false, &mut cmds),
        "draw ngoài RedrawRequested không được present"
    );
    let mut cmds = Commands {
        clear: Some(Color::WHITE),
        ..Commands::default()
    };
    assert!(settle(true, &mut cmds), "trong RedrawRequested thì vẽ");
}

#[test]
fn drawing_outside_redraw_requested_is_not_swallowed_but_scheduled() {
    let mut cmds = Commands {
        list: Some(DisplayList::new()),
        ..Commands::default()
    };
    settle(false, &mut cmds);
    assert!(
        cmds.redraw,
        "ứng dụng muốn vẽ → hẹn một RedrawRequested để vẽ đúng chỗ"
    );
    // Không có lệnh vẽ thì không tự hẹn.
    let mut cmds = Commands::default();
    settle(false, &mut cmds);
    assert!(!cmds.redraw);
}

#[test]
fn input_events_never_present_a_frame_by_themselves() {
    let result = count_frames_and_renders(DrawsOnEveryEvent, noisy_input(100), 1000);
    if let Some((frames, renders)) = result {
        // Mỗi lần present phải ứng với một RedrawRequested thật.
        assert_eq!(renders, frames, "frames={frames} renders={renders}");
    }
}

/// Mô phỏng một bề mặt LUÔN lỗi với `failure`: số khung `RedrawRequested` được vẽ trước khi vòng
/// lặp tự dừng (tối đa 1000). Phản ánh đúng logic của `Renderer::render`.
fn frames_until_quiet(mode: RedrawMode, failure: &wgpu::CurrentSurfaceTexture) -> u32 {
    use crate::gpu::recovery_after;
    let mut state = LoopState::default();
    let mut failed = 0;
    let mut frames = 0;
    let mut pending = state
        .apply(
            &Commands {
                mode: Some(mode),
                redraw: true,
                ..Commands::default()
            },
            true,
            false,
        )
        .request_redraw;
    while pending && frames < 1000 {
        frames += 1;
        let recovery = recovery_after(failure, failed);
        failed += 1;
        state.set_surface_stalled(failed >= crate::gpu::MAX_FRAME_RETRIES);
        pending = state
            .apply(&Commands::default(), true, recovery.redraw)
            .request_redraw;
    }
    frames
}

#[test]
fn a_permanently_failing_surface_never_causes_an_endless_retry_loop() {
    use crate::gpu::MAX_FRAME_RETRIES;
    let failures = [
        ("Lost", wgpu::CurrentSurfaceTexture::Lost),
        ("Outdated", wgpu::CurrentSurfaceTexture::Outdated),
        ("Timeout", wgpu::CurrentSurfaceTexture::Timeout),
        ("Validation", wgpu::CurrentSurfaceTexture::Validation),
        ("Occluded", wgpu::CurrentSurfaceTexture::Occluded),
    ];
    for mode in [RedrawMode::OnDemand, RedrawMode::Continuous] {
        for (name, failure) in &failures {
            let frames = frames_until_quiet(mode, failure);
            assert!(
                frames <= MAX_FRAME_RETRIES + 1,
                "{mode:?}/{name}: {frames} khung liên tiếp trên bề mặt luôn lỗi (giới hạn {})",
                MAX_FRAME_RETRIES + 1
            );
        }
    }
}
