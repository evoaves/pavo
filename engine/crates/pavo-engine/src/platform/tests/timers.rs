//! Hẹn giờ và mốc "ẩn lâu" trong vòng lặp mô phỏng (đồng hồ ảo, dùng đúng `fire_due`/`LoopState`).

use super::*;

/// Vòng lặp mô phỏng có thời gian ảo. `step` phát một sự kiện; `advance` tiến đồng hồ rồi xử lý
/// hẹn đến hạn như `new_events` của vòng lặp thật.
struct TimedSim<A: App> {
    app: A,
    text: TextSystem,
    memory: MemoryLedger,
    state: LoopState,
    clock: crate::time::ManualClock,
    timers: Timers,
    proxy: Proxy,
    frames: u32,
    timer_events: Vec<TimerId>,
    redraw_pending: bool,
    /// Thay cho bộ vẽ của cửa sổ trong các lời gọi texture.
    textures: Option<CpuTextures>,
}

impl<A: App> TimedSim<A> {
    fn new(app: A) -> Option<Self> {
        let text = match TextSystem::new() {
            Ok(text) => text,
            Err(e) => {
                assert!(
                    std::env::var_os("PAVO_REQUIRE_GPU").is_none(),
                    "PAVO_REQUIRE_GPU set but no system fonts: {e}"
                );
                eprintln!("SKIPPED: {e}");
                return None;
            }
        };
        Some(Self {
            app,
            text,
            memory: MemoryLedger::new(),
            state: LoopState::default(),
            clock: crate::time::ManualClock::new(),
            timers: Timers::default(),
            proxy: Proxy::new(NoWaker),
            frames: 0,
            timer_events: Vec::new(),
            redraw_pending: false,
            textures: None,
        })
    }

    fn deliver(&mut self, event: PlatformEvent) {
        let is_redraw = event == PlatformEvent::RedrawRequested;
        if is_redraw {
            self.frames += 1;
        }
        if let PlatformEvent::Timer(id) = event {
            self.timer_events.push(id);
        }
        let mut ctx = Context::new(
            &mut self.text,
            &mut self.memory,
            &mut self.timers,
            &self.proxy,
            self.clock.now(),
        );
        ctx.resources = self.textures.as_mut().map(|t| t as _);
        self.app.event(event, &mut ctx);
        let mut commands = ctx.commands;
        settle(is_redraw, &mut commands);
        let outcome = self.state.apply(&commands, true, false);
        self.redraw_pending |= outcome.request_redraw;
    }

    /// Các lượt phát của `about_to_wait` tới khi vòng lặp được ngủ; trả số lượt.
    fn wait(&mut self) -> u32 {
        let mut turns = 1;
        while texture_turn(
            self,
            |sim| sim.textures.as_mut().map(|t| t as _),
            |sim, event| {
                sim.deliver(event);
                false
            },
        ) {
            turns += 1;
            assert!(turns < 100, "the loop never sleeps");
        }
        turns
    }

    /// Phát các khung đang chờ (tối đa `cap` để vòng liên tục không treo test).
    fn pump(&mut self, cap: u32) {
        let mut n = 0;
        while self.redraw_pending && n < cap {
            self.redraw_pending = false;
            self.deliver(PlatformEvent::RedrawRequested);
            n += 1;
        }
    }

    fn step(&mut self, event: PlatformEvent) {
        self.deliver(event);
        self.pump(10);
    }

    fn advance(&mut self, by: Duration) {
        self.clock.advance(by);
        let now = self.clock.now();
        let redraw = fire_due(
            self,
            |sim| &mut sim.timers,
            now,
            |sim, event| {
                sim.deliver(event);
                sim.state.has_exited()
            },
        );
        self.redraw_pending |= redraw == Some(true);
        self.pump(10);
    }
}

fn resized() -> PlatformEvent {
    PlatformEvent::Resized {
        size: Size::new(100.0, 100.0),
        scale_factor: 1.0,
    }
}

/// Hẹn một khung sau `delay` ngay ở `Resized` đầu tiên.
struct FrameAfter {
    delay: Duration,
    count: usize,
}
impl App for FrameAfter {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if matches!(event, PlatformEvent::Resized { .. }) {
            for _ in 0..self.count {
                ctx.request_redraw_after(self.delay).unwrap();
            }
        }
    }
}

#[test]
fn redraw_timer_gives_exactly_one_frame_at_its_deadline() {
    let app = FrameAfter {
        delay: Duration::from_millis(50),
        count: 1,
    };
    let Some(mut sim) = TimedSim::new(app) else {
        return;
    };
    sim.step(resized());
    assert_eq!(sim.frames, 0, "hẹn giờ chưa đến hạn thì không vẽ");
    sim.advance(Duration::from_millis(49));
    assert_eq!(sim.frames, 0, "không bao giờ sớm");
    sim.advance(Duration::from_millis(1));
    assert_eq!(sim.frames, 1);
    sim.advance(Duration::from_secs(10));
    assert_eq!(sim.frames, 1, "hẹn giờ chạy một lần; rảnh sau đó = 0 khung");
    assert_eq!(sim.timers.next_deadline(), None);
}

#[test]
fn many_redraw_timers_due_together_give_one_frame() {
    let app = FrameAfter {
        delay: Duration::from_millis(20),
        count: 50,
    };
    let Some(mut sim) = TimedSim::new(app) else {
        return;
    };
    sim.step(resized());
    sim.advance(Duration::from_millis(20));
    assert_eq!(sim.frames, 1);
}

/// Hẹn một khung rồi huỷ ngay.
struct ScheduleThenCancel;
impl App for ScheduleThenCancel {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if matches!(event, PlatformEvent::Resized { .. }) {
            let id = ctx.request_redraw_after(Duration::from_millis(5)).unwrap();
            assert!(ctx.cancel_timer(id));
            assert!(!ctx.cancel_timer(id));
        }
    }
}

#[test]
fn cancelled_redraw_timer_draws_nothing() {
    let Some(mut sim) = TimedSim::new(ScheduleThenCancel) else {
        return;
    };
    sim.step(resized());
    sim.advance(Duration::from_secs(1));
    assert_eq!(sim.frames, 0);
}

/// Hai hẹn "báo" và một hẹn khung cùng quá hạn; nhận hẹn đầu thì huỷ hai hẹn sau.
#[derive(Default)]
struct CancelTheRest {
    first: Option<TimerId>,
    rest: Vec<TimerId>,
    cancelled: Vec<bool>,
}
impl App for CancelTheRest {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        let after = Duration::from_millis;
        match event {
            PlatformEvent::Resized { .. } => {
                self.first = Some(ctx.set_timer_after(after(10)).unwrap());
                self.rest = vec![
                    ctx.set_timer_after(after(20)).unwrap(),
                    ctx.request_redraw_after(after(20)).unwrap(),
                ];
            }
            PlatformEvent::Timer(_) => {
                for id in self.rest.drain(..) {
                    self.cancelled.push(ctx.cancel_timer(id));
                    assert!(!ctx.cancel_timer(id), "huỷ lần hai");
                }
            }
            _ => {}
        }
    }
}

/// `cancel_timer` có hiệu lực ngay cả với hẹn đã đến hạn cùng loạt mà chưa phát, như ở headless.
#[test]
fn cancelling_a_timer_due_in_the_same_turn_stops_it() {
    let Some(mut sim) = TimedSim::new(CancelTheRest::default()) else {
        return;
    };
    sim.step(resized());
    sim.advance(Duration::from_millis(50));
    assert_eq!(sim.timer_events, vec![sim.app.first.unwrap()]);
    assert_eq!(sim.app.cancelled, vec![true, true]);
    assert_eq!(sim.frames, 0, "hẹn khung đã huỷ thì không vẽ");
    assert_eq!(sim.timers.next_deadline(), None);
}

/// Mỗi hẹn đến hạn đặt ngay một hẹn 0 ms.
#[derive(Default)]
struct RearmNow {
    rearmed: Vec<TimerId>,
}
impl App for RearmNow {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        match event {
            PlatformEvent::Resized { .. } => {
                for ms in [10, 20] {
                    ctx.set_timer_after(Duration::from_millis(ms)).unwrap();
                }
            }
            PlatformEvent::Timer(_) => self
                .rearmed
                .push(ctx.set_timer_after(Duration::ZERO).unwrap()),
            _ => {}
        }
    }
}

/// Hẹn đặt trong lúc phát chờ lượt sau: vòng lặp không quay mãi, hẹn cũ không bị chen.
#[test]
fn a_timer_set_while_timers_fire_waits_for_the_next_turn() {
    let Some(mut sim) = TimedSim::new(RearmNow::default()) else {
        return;
    };
    sim.step(resized());
    sim.advance(Duration::from_millis(20));
    assert_eq!(sim.timer_events.len(), 2);
    let rearmed = sim.app.rearmed.clone();
    sim.advance(Duration::ZERO);
    assert_eq!(sim.timer_events[2..], rearmed[..]);
}

/// Hẹn một `Timer` và nhớ id.
struct NotifyApp {
    id: Option<TimerId>,
}
impl App for NotifyApp {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if matches!(event, PlatformEvent::Resized { .. }) {
            self.id = Some(ctx.set_timer_after(Duration::from_millis(30)).unwrap());
        }
    }
}

#[test]
fn notify_timer_delivers_its_own_id_once_without_a_frame() {
    let Some(mut sim) = TimedSim::new(NotifyApp { id: None }) else {
        return;
    };
    sim.step(resized());
    sim.advance(Duration::from_millis(29));
    assert!(sim.timer_events.is_empty());
    sim.advance(Duration::from_millis(1));
    let id = sim.app.id.unwrap();
    assert_eq!(sim.timer_events, vec![id]);
    sim.advance(Duration::from_secs(5));
    assert_eq!(sim.timer_events, vec![id], "một lần");
    assert_eq!(sim.frames, 0, "hẹn báo không tự vẽ");
}

/// Hẹn giờ lỗi (tràn) phải trả lỗi cho app, không panic, không hẹn gì.
struct Overflow {
    result: Option<Result<TimerId, Error>>,
}
impl App for Overflow {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if matches!(event, PlatformEvent::Resized { .. }) {
            self.result = Some(ctx.request_redraw_after(Duration::MAX));
        }
    }
}

#[test]
fn timer_overflow_is_reported_to_the_app() {
    let Some(mut sim) = TimedSim::new(Overflow { result: None }) else {
        return;
    };
    sim.step(resized());
    assert!(matches!(sim.app.result, Some(Err(Error::Budget(_)))));
    assert_eq!(sim.timers.next_deadline(), None);
}

#[test]
fn idle_loop_sleeps_until_next_deadline_or_forever() {
    let clock = crate::time::ManualClock::new();
    assert!(matches!(control_flow(None), ControlFlow::Wait));
    let deadline = clock.now() + Duration::from_millis(7);
    assert!(matches!(
        control_flow(Some(deadline)),
        ControlFlow::WaitUntil(d) if d == deadline
    ));
}

#[test]
fn timer_events_do_not_break_continuous_or_idle_rules() {
    let Some(mut sim) = TimedSim::new(Idle) else {
        return;
    };
    sim.step(resized());
    for event in noisy_input(500) {
        sim.step(event);
    }
    sim.step(PlatformEvent::Woken);
    sim.advance(Duration::from_secs(60));
    assert_eq!(sim.frames, 0, "idle = 0 khung kể cả khi Woken");
}

/// T50 (V15, E3): cùng ứng dụng, cùng chuỗi như `headless_sends_the_conformance_texture_events`.
/// Lần cập nhật trong lúc phát chờ lượt thứ hai (E4).
#[test]
fn window_simulation_matches_headless_texture_events() {
    use crate::runtime::conformance::*;
    let Some(mut sim) = TimedSim::new(TextureApp::default()) else {
        return;
    };
    sim.textures = Some(CpuTextures::new());
    sim.step(PlatformEvent::Resized {
        size: size(),
        scale_factor: 1.0,
    });
    assert_eq!(sim.wait(), 2);
    sim.advance(PERIOD);
    assert_eq!(sim.wait(), 1);
    assert_eq!(sim.app.log, expected_textures());
    assert_eq!(sim.frames, 0);
}

#[test]
fn window_simulation_gets_the_conformance_event_sequence() {
    use crate::runtime::conformance::*;
    let ticker = Ticker::default();
    let log = ticker.log.clone();
    let Some(mut sim) = TimedSim::new(ticker) else {
        return;
    };
    sim.step(PlatformEvent::Resized {
        size: size(),
        scale_factor: 1.0,
    });
    for _ in 0..TICKS {
        sim.advance(PERIOD);
    }
    sim.advance(Duration::from_secs(1));
    assert_eq!(*log.lock().unwrap(), expected());
}

/// Vẽ lại vô điều kiện mỗi lần nhận `Frame` (kiểu app sai) và đếm số `Frame` nhận được.
struct DrawOnFrame {
    frames_seen: u32,
}
impl App for DrawOnFrame {
    fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
        if matches!(event, PlatformEvent::Frame(_)) {
            self.frames_seen += 1;
            ctx.draw(DisplayList::new());
        }
    }
}

#[test]
fn frame_event_alone_does_not_generate_a_frame() {
    let Some(mut sim) = TimedSim::new(Idle) else {
        return;
    };
    sim.step(resized());
    let before = sim.frames;
    sim.step(PlatformEvent::Frame(FrameOutcome::ResourceExhausted));
    assert_eq!(sim.frames, before, "Frame không tự sinh khung");
}

#[test]
fn drawing_inside_frame_event_schedules_exactly_one_redraw() {
    let Some(mut sim) = TimedSim::new(DrawOnFrame { frames_seen: 0 }) else {
        return;
    };
    sim.step(resized());
    let before = sim.frames;
    sim.step(PlatformEvent::Frame(FrameOutcome::ResourceExhausted));
    // Lệnh vẽ ngoài RedrawRequested chỉ hẹn một khung; sim không phát thêm `Frame` nên dừng ở đó.
    assert_eq!(sim.frames, before + 1);
    assert_eq!(sim.app.frames_seen, 1);
}

/// 7.1 R0-MEM (3), Q8 "ẩn lâu": bị che hoặc thu nhỏ LIÊN TỤC `HIDDEN_LONG` ⇒ áp lực `Hidden` (một
/// lần), hạn mức hạ (GPU Layer về 0) và cache của engine về dưới hạn mức trong cùng lần xử lý; hiện
/// lại ⇒ `Normal`. Thời gian ảo (`ManualClock`), không ngủ.
#[test]
fn occlusion_and_minimize_raise_memory_pressure_once() {
    use crate::memory::{CacheDesc, CacheKind, MemoryPressure};
    use crate::runtime::loop_state::HIDDEN_LONG;
    use crate::text::TextStyle;
    let clock = crate::time::ManualClock::new();
    let mut memory = MemoryLedger::new();
    let mut text = TextSystem::with_font_data(
        include_bytes!("../../../tests/fonts/BeVietnamPro-Regular.ttf").to_vec(),
    )
    .unwrap();
    text.attach_memory(&memory).unwrap();
    for i in 0..20 {
        text.measure(&format!("dòng {i}"), &TextStyle::new(14.0));
    }
    // Một cache GPU Layer đang giữ byte (như pool viewport hay `R`).
    let layer = memory
        .register_cache(CacheDesc::new("layer", CacheKind::GpuLayer))
        .unwrap();
    assert!(memory.try_reserve(&layer, 1 << 20).is_granted());
    let mut state = LoopState::default();
    let none = HiddenSync {
        changed: None,
        wake_at: None,
    };
    assert_eq!(state.sync_hidden(&mut memory, clock.now()), none);

    state.set_occluded(true, clock.now());
    let deadline = clock.now() + HIDDEN_LONG;
    assert_eq!(
        state.hidden_wakeup(memory.memory_pressure()),
        Some(deadline)
    );
    // Chưa đủ "ẩn lâu": chưa đổi mức, cache GPU còn nguyên, vẫn hẹn thức đúng mốc.
    clock.advance(HIDDEN_LONG - Duration::from_millis(1));
    assert_eq!(
        state.sync_hidden(&mut memory, clock.now()),
        HiddenSync {
            changed: None,
            wake_at: Some(deadline),
        }
    );
    assert_eq!(memory.cache_quota(&layer), 64 << 20);
    // Đã qua mốc mà chưa đồng bộ: mốc thức VẪN còn (thức ngay), không bị bỏ vì "đã qua".
    clock.advance(Duration::from_millis(1));
    assert_eq!(clock.now(), deadline);
    assert_eq!(
        state.hidden_wakeup(memory.memory_pressure()),
        Some(deadline)
    );
    // Vòng lặp thức dậy: áp `Hidden`, hết mốc chờ.
    assert_eq!(
        state.sync_hidden(&mut memory, clock.now()),
        HiddenSync {
            changed: Some(MemoryPressure::Hidden),
            wake_at: None,
        }
    );
    assert_eq!(memory.kind_limit(CacheKind::GpuLayer), Some(0));
    assert_eq!(memory.cache_quota(&layer), 0);
    text.fit_memory();
    let stats = memory.memory_stats();
    let kind = stats.kind(CacheKind::TextLayout).unwrap();
    assert!(kind.held <= kind.limit.unwrap(), "cache chữ ≤ L_k");
    // Thu nhỏ khi đang bị che: không đổi mức, không phát lại.
    state.set_minimized(true, clock.now());
    assert_eq!(state.sync_hidden(&mut memory, clock.now()), none);
    state.set_occluded(false, clock.now());
    assert_eq!(state.sync_hidden(&mut memory, clock.now()), none);
    state.set_minimized(false, clock.now());
    assert_eq!(
        state.sync_hidden(&mut memory, clock.now()),
        HiddenSync {
            changed: Some(MemoryPressure::Normal),
            wake_at: None,
        }
    );
    assert_eq!(memory.kind_limit(CacheKind::GpuLayer), Some(64 << 20));
    memory.unregister_cache(layer).unwrap();
}

/// Q8 "ẩn lâu": che thoáng qua (hiện lại trước `HIDDEN_LONG`) không bao giờ thành `Hidden` và huỷ
/// đếm; ẩn lại thì đếm từ đầu. Chuyển giữa "bị che" và "thu nhỏ" mà không hiện lại vẫn là ẩn liên
/// tục, tính từ lần ẩn đầu. Thời gian ảo.
#[test]
fn brief_hiding_never_raises_hidden_pressure_and_showing_resets_the_count() {
    use crate::memory::MemoryPressure;
    use crate::runtime::loop_state::HIDDEN_LONG;
    let clock = crate::time::ManualClock::new();
    let almost = HIDDEN_LONG - Duration::from_millis(1);
    let mut state = LoopState::default();
    // Che gần đủ ngưỡng rồi hiện lại: không áp lực, không còn mốc chờ.
    state.set_occluded(true, clock.now());
    clock.advance(almost);
    assert_eq!(state.memory_pressure(clock.now()), MemoryPressure::Normal);
    state.set_occluded(false, clock.now());
    assert_eq!(state.hidden_wakeup(MemoryPressure::Normal), None);
    clock.advance(HIDDEN_LONG);
    assert_eq!(state.memory_pressure(clock.now()), MemoryPressure::Normal);
    // Che lại: đếm từ lúc che lại, không cộng dồn lần trước.
    state.set_occluded(true, clock.now());
    let restart = clock.now();
    clock.advance(almost);
    assert_eq!(state.memory_pressure(clock.now()), MemoryPressure::Normal);
    assert_eq!(
        state.hidden_wakeup(MemoryPressure::Normal),
        Some(restart + HIDDEN_LONG)
    );
    // Thu nhỏ rồi hết bị che (vẫn thu nhỏ): vẫn ẩn liên tục từ `restart`.
    state.set_minimized(true, clock.now());
    state.set_occluded(false, clock.now());
    assert_eq!(
        state.hidden_wakeup(MemoryPressure::Normal),
        Some(restart + HIDDEN_LONG)
    );
    clock.advance(Duration::from_millis(1));
    assert_eq!(state.memory_pressure(clock.now()), MemoryPressure::Hidden);
    // Hiện lại: `Normal` ngay.
    state.set_minimized(false, clock.now());
    assert_eq!(state.memory_pressure(clock.now()), MemoryPressure::Normal);
}

/// splitmix64 tự viết, hạt giống cố định (mô hình "ẩn lâu").
struct HiddenRng(u64);

impl HiddenRng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Việc của `about_to_wait` với bộ hẹn giờ "ẩn lâu": trả về mốc thức của nó.
type BeforeSleep = fn(&LoopState, &mut MemoryLedger, Instant) -> Option<Instant>;

/// `about_to_wait` thật (`Runner::update_pressure`): đồng bộ (áp nếu đã quá hạn) rồi lấy mốc thức.
fn real_before_sleep(
    state: &LoopState,
    memory: &mut MemoryLedger,
    now: Instant,
) -> Option<Instant> {
    state.sync_hidden(memory, now).wake_at
}

/// Đột biến tái hiện lỗi cũ: không áp trước khi ngủ, bỏ mốc khi mốc đã qua `now`.
fn old_before_sleep(state: &LoopState, memory: &mut MemoryLedger, now: Instant) -> Option<Instant> {
    state
        .hidden_wakeup(memory.memory_pressure())
        .filter(|&at| at > now)
}

/// Độ phủ của một lần chạy mô hình, để chắc chuỗi ngẫu nhiên thật sự đi qua các nhánh khó.
#[derive(Debug, Default)]
struct HiddenCoverage {
    /// Số lần `Hidden` được áp.
    applied: u32,
    /// Số lần chính `about_to_wait` áp `Hidden` (mốc trôi qua giữa hai callback).
    applied_before_sleep: u32,
    /// Số lần hiện lại khi đang ẩn mà chưa áp.
    shown_before_expiry: u32,
}

/// Mô hình tham chiếu cho bộ hẹn giờ "ẩn lâu" với thời gian ảo: chuỗi ngẫu nhiên (hạt `seed`) gồm sự
/// kiện che/thu nhỏ, `new_events` do sự kiện khác, `about_to_wait` và bước thời gian (kể cả khi
/// vòng lặp đang thức, như app xử lý lâu), theo đúng thứ tự callback của `Runner`. Đang ngủ thì
/// "hệ điều hành" thức vòng lặp ở mốc nó hẹn. Bất biến sau mọi bước, so với trạng thái ẩn tham
/// chiếu (tính độc lập với `LoopState`):
/// - vòng lặp đang ngủ, cửa sổ ẩn liên tục từ `t` mà `Hidden` chưa áp ⇒ có lịch thức
///   `≤ now + phần dư` (phần dư = `t + HIDDEN_LONG - now`, 0 nếu đã quá hạn);
/// - `Hidden` đang áp ⇒ cửa sổ đã ẩn liên tục ít nhất `HIDDEN_LONG` (không áp sớm, không giữ sau
///   khi hiện lại);
/// - vòng lặp không thức liên tục (lịch thức đã qua ngay sau khi vừa thức vì nó).
///
/// `Err` mô tả bước vi phạm đầu tiên.
fn run_hidden_model(
    seed: u64,
    steps: u32,
    before_sleep: BeforeSleep,
) -> Result<HiddenCoverage, String> {
    use crate::memory::MemoryPressure;
    use crate::runtime::loop_state::HIDDEN_LONG;
    let clock = crate::time::ManualClock::new();
    let mut memory = MemoryLedger::new();
    let mut state = LoopState::default();
    let mut rng = HiddenRng(seed);
    let mut coverage = HiddenCoverage::default();
    let (mut occluded, mut minimized) = (false, false);
    // Lúc bắt đầu ẩn liên tục theo mô hình tham chiếu.
    let mut ref_since: Option<Instant> = None;
    // `Some(wake)`: vòng lặp đang ngủ tới `wake` (`None` bên trong = ngủ hẳn). `None`: đang thức.
    let mut asleep: Option<Option<Instant>> = None;
    let sync = |state: &LoopState, memory: &mut MemoryLedger, coverage: &mut HiddenCoverage| {
        let changed = state.sync_hidden(memory, clock.now()).changed;
        if changed == Some(MemoryPressure::Hidden) {
            coverage.applied += 1;
        }
    };
    for step in 0..steps {
        match rng.below(8) {
            kind @ (0 | 1) => {
                // Che/thu nhỏ đổi: winit thức vòng lặp (`new_events`) rồi phát `window_event`.
                if asleep.take().is_some() {
                    sync(&state, &mut memory, &mut coverage);
                }
                let value = rng.below(2) == 0;
                let now = clock.now();
                if kind == 0 {
                    occluded = value;
                    state.set_occluded(value, now);
                } else {
                    minimized = value;
                    state.set_minimized(value, now);
                }
                if occluded || minimized {
                    ref_since.get_or_insert(now);
                } else {
                    if ref_since.is_some() && memory.memory_pressure() != MemoryPressure::Hidden {
                        coverage.shown_before_expiry += 1;
                    }
                    ref_since = None;
                }
                sync(&state, &mut memory, &mut coverage);
            }
            2 => {
                // Sự kiện khác (input, `wake`...): chỉ `new_events`.
                if asleep.take().is_some() {
                    sync(&state, &mut memory, &mut coverage);
                }
            }
            3 | 4 => {
                // `about_to_wait` (chỉ khi đang thức): quyết định ngủ tới đâu.
                if asleep.is_none() {
                    let before = memory.memory_pressure();
                    asleep = Some(before_sleep(&state, &mut memory, clock.now()));
                    if before != MemoryPressure::Hidden
                        && memory.memory_pressure() == MemoryPressure::Hidden
                    {
                        coverage.applied += 1;
                        coverage.applied_before_sleep += 1;
                    }
                }
            }
            _ => {
                // Thời gian trôi; nhiều bước quanh mốc `HIDDEN_LONG` để chạm biên.
                let millis = [1, 1_000, 10_000, 29_999, 30_000, 30_001, 45_000];
                let by = Duration::from_millis(millis[rng.below(7) as usize]);
                let target = clock.now() + by;
                let mut wakes = 0;
                while let Some(Some(wake)) = asleep
                    && wake <= target
                {
                    // Hệ điều hành thức vòng lặp ở mốc: `new_events` rồi `about_to_wait`.
                    let now = clock.now().max(wake);
                    clock.advance(now - clock.now());
                    sync(&state, &mut memory, &mut coverage);
                    asleep = Some(before_sleep(&state, &mut memory, now));
                    wakes += 1;
                    if wakes > 2 {
                        return Err(format!("seed {seed} bước {step}: vòng lặp thức liên tục"));
                    }
                }
                clock.advance(target - clock.now());
            }
        }
        let now = clock.now();
        let applied = memory.memory_pressure() == MemoryPressure::Hidden;
        if let (Some(since), Some(wake), false) = (ref_since, asleep, applied) {
            let remaining = (since + HIDDEN_LONG).saturating_duration_since(now);
            if !wake.is_some_and(|at| at <= now + remaining) {
                return Err(format!(
                    "seed {seed} bước {step}: ẩn {:?} (phần dư {remaining:?}) mà chưa áp \
                     `Hidden` và lịch thức là {:?}",
                    now - since,
                    wake.map(|at| at.saturating_duration_since(now)),
                ));
            }
        }
        if applied && !ref_since.is_some_and(|since| now - since >= HIDDEN_LONG) {
            return Err(format!(
                "seed {seed} bước {step}: `Hidden` đang áp mà chưa ẩn đủ lâu"
            ));
        }
    }
    Ok(coverage)
}

/// Q8 "ẩn lâu", mô hình tham chiếu ngẫu nhiên: mọi thứ tự callback và bước thời gian (kể cả mốc
/// trôi qua giữa `new_events` và `about_to_wait`) giữ bất biến của `run_hidden_model`.
#[test]
fn hidden_timer_never_leaves_an_expired_deadline_without_a_wakeup() {
    let mut total = HiddenCoverage::default();
    for seed in 0..64 {
        let coverage = run_hidden_model(seed, 2_000, real_before_sleep).unwrap();
        total.applied += coverage.applied;
        total.applied_before_sleep += coverage.applied_before_sleep;
        total.shown_before_expiry += coverage.shown_before_expiry;
    }
    assert!(total.applied > 0, "{total:?}");
    assert!(
        total.applied_before_sleep > 0,
        "chưa chạm mốc giữa hai callback: {total:?}"
    );
    assert!(total.shown_before_expiry > 0, "{total:?}");
}

/// Đột biến: `about_to_wait` cũ (không áp, bỏ mốc đã qua) phải bị mô hình bắt.
#[test]
fn hidden_timer_model_catches_the_old_about_to_wait() {
    let caught = (0..64).any(|seed| run_hidden_model(seed, 2_000, old_before_sleep).is_err());
    assert!(caught, "mô hình không bắt được lỗi cũ");
}
