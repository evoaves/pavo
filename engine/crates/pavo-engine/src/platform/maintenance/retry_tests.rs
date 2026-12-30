//! Hẹn thử lại của lớp thiếu chất lượng (ADR 0015 QĐ-15, T-degrade c, d) trên device phần mềm thật và đồng hồ ảo: cửa sổ đứng
//! yên chỉ vẽ ở đúng các hẹn, thôi sau sáu lần, và vẽ ngay khi ngân sách đủ. Thiếu chỗ là lỗi giả (móc `Deny`).

use std::time::Duration;

use super::super::events::earliest;
use super::{deadline, retry_deadline, retry_due, serve};
use crate::display_list::layer::LayerPrimitive;
use crate::display_list::{DisplayList, RectPrimitive, ViewportPrimitive};
use crate::geometry::{Color, Point, Rect, Size};
use crate::gpu::layer_hooks::{self, Deny, Select};
use crate::gpu::pool_harness::PoolWindow;
use crate::gpu::{LayerCheck, LayerDenial};
use crate::graphics::effect::{Blur, DropShadow, Effect};
use crate::resource::ResourceBudget;
use crate::time::{Clock, Instant, ManualClock};

/// Các hẹn cách nhau `0,5; 1; 2; 4; 8; 8` giây, viết lại độc lập với mã.
const DUE_MS: [u64; 6] = [500, 1_500, 3_500, 7_500, 15_500, 23_500];
const ROOM: u64 = 1 << 30;

/// Bỏ móc cả khi test đỏ giữa chừng.
struct Denied;

impl Denied {
    fn new() -> Self {
        layer_hooks::set_deny(Some(Deny {
            check: LayerCheck::Pre,
            cause: LayerDenial::Demand,
            select: Select::All,
        }));
        Self
    }
}

impl Drop for Denied {
    fn drop(&mut self) {
        layer_hooks::reset();
    }
}

struct Loop {
    window: PoolWindow,
    clock: ManualClock,
    start: Instant,
    visible: bool,
    /// Cảnh mà mọi khung thử vẽ.
    list: DisplayList,
    /// Khung hỏng trước khi gửi.
    failing: bool,
    /// Lúc các khung được vẽ vì hẹn thử lại (ms từ `start`).
    frames: Vec<u64>,
}

impl Loop {
    /// Cửa sổ vừa vẽ một khung có một lớp.
    fn open() -> Option<Self> {
        let mut window = PoolWindow::open()?;
        window.set_budget(ResourceBudget::new(ROOM, u64::MAX));
        let clock = ManualClock::new();
        let start = clock.now();
        window.layer_frame(start);
        Some(Self {
            window,
            clock,
            start,
            visible: true,
            list: PoolWindow::layer_list(),
            failing: false,
            frames: Vec::new(),
        })
    }

    /// Chạy vòng lặp đứng yên thêm `time`: ngủ tới hẹn, thức, vẽ nếu được xin.
    fn idle(&mut self, time: Duration) {
        let end = self.clock.now() + time;
        let mut wakes = 0;
        loop {
            let now = self.clock.now();
            let window = &mut self.window;
            let next = earliest(
                deadline(Some(&mut *window), false, now),
                retry_deadline(Some(&mut *window), false, self.visible, now),
            );
            let Some(next) = next.filter(|&next| next <= end) else {
                self.clock.advance(end - now);
                return;
            };
            wakes += 1;
            assert!(wakes < 500, "vòng lặp quay bận");
            self.clock.advance(next.saturating_duration_since(now));
            let now = self.clock.now();
            if retry_due(Some(&mut *window), self.visible, now) {
                assert!(
                    !retry_due(Some(&mut *window), self.visible, now),
                    "một hẹn xin hai khung"
                );
                assert_eq!(
                    retry_deadline(Some(&mut *window), false, self.visible, now),
                    None,
                    "đã xin khung mà còn hẹn"
                );
                if self.failing {
                    window.fail_frame(now);
                } else {
                    window.submit(&self.list, now);
                }
                self.frames.push((now - self.start).as_millis() as u64);
            }
            serve(Some(window), false, now);
        }
    }
}

/// 60 giây đứng yên, lớp luôn thiếu: đúng sáu khung ở sáu hẹn. Trần đổi mà vẫn không vừa: không khung nào. Đủ chỗ: một khung
/// ngay, lớp có lại target, rồi thôi hẳn.
#[test]
fn an_idle_window_retries_a_short_layer_only_when_due() {
    let _gpu = crate::gpu::test_gpu();
    let denied = Denied::new();
    let Some(mut l) = Loop::open() else {
        return;
    };
    assert_eq!(l.window.short_layers(), 1, "tiền đề");
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, DUE_MS);
    l.frames.clear();

    l.window.set_budget(ResourceBudget::new(1, u64::MAX));
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, [0; 0], "không vừa chỗ");

    drop(denied);
    l.window.set_budget(ResourceBudget::new(ROOM, u64::MAX));
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, [120_000], "một khung, ngay khi đủ chỗ");
    assert_eq!(l.window.short_layers(), 0);
}

/// Cửa sổ ẩn không thức vì hẹn; hiện lại thì hẹn đã qua chạy ngay, đúng một lần.
#[test]
fn a_hidden_window_does_not_retry() {
    let _gpu = crate::gpu::test_gpu();
    let _denied = Denied::new();
    let Some(mut l) = Loop::open() else {
        return;
    };
    l.visible = false;
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, [0; 0]);
    l.visible = true;
    l.idle(Duration::from_millis(100));
    assert_eq!(l.frames, [60_000]);
}

/// Không lớp nào thiếu: không hẹn nào, dù ngân sách đổi.
#[test]
fn a_window_without_short_layers_never_wakes_to_retry() {
    let _gpu = crate::gpu::test_gpu();
    layer_hooks::reset();
    let Some(mut l) = Loop::open() else {
        return;
    };
    l.window.set_budget(ResourceBudget::new(2 * ROOM, u64::MAX));
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, [0; 0]);
}

/// Texture rảnh của khung trước không tính vào chỗ mà lớp cần: phép xin chỗ thả nó trước khi từ chối. Trần vừa đủ cho lớp thì
/// khung thử được xin ngay, không chờ hẹn 0,5 s.
#[test]
fn an_idle_target_does_not_delay_the_retry() {
    let _gpu = crate::gpu::test_gpu();
    layer_hooks::reset();
    let Some(mut l) = Loop::open() else {
        return;
    };
    // Target của lớp là 24 × 16 px, texture rảnh là của một viewport 10 × 10 px.
    let (target, idle) = (24 * 16 * 4, 10 * 10 * 4);
    l.window.set_spare(target / 2);
    let mut list = DisplayList::new();
    list.push_viewport(ViewportPrimitive::new(
        Rect::new(Point::default(), Size::new(10.0, 10.0)),
        Color::WHITE,
        DisplayList::new(),
    ));
    l.window.submit(&list, l.start);
    assert_eq!(l.window.gpu.pool_bytes().1, idle, "tiền đề: texture rảnh");
    l.window.layer_frame(l.start);
    assert_eq!(l.window.short_layers(), 1, "tiền đề: lớp thiếu chỗ");
    // Đủ cho target và ba instance của lớp, không đủ thêm texture rảnh.
    l.window.set_spare(target + idle - 100);
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, [0], "một khung, ngay khi đủ chỗ");
    assert_eq!(l.window.short_layers(), 0);
}

/// Khung thử hỏng trước khi gửi, mãi: vẫn theo đúng lịch sáu hẹn rồi thôi, không thành vòng xin khung.
#[test]
fn frames_that_keep_failing_follow_the_schedule_and_stop() {
    let _gpu = crate::gpu::test_gpu();
    let denied = Denied::new();
    let Some(mut l) = Loop::open() else {
        return;
    };
    l.failing = true;
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, DUE_MS);
    l.frames.clear();

    // Đủ chỗ lại mà khung vẫn hỏng: một khung ngay, rồi thêm một lượt sáu hẹn.
    drop(denied);
    l.window.set_budget(ResourceBudget::new(2 * ROOM, u64::MAX));
    l.idle(Duration::from_secs(60));
    let want: Vec<u64> = [0]
        .into_iter()
        .chain(DUE_MS)
        .map(|at| 60_000 + at)
        .collect();
    assert_eq!(l.frames, want);
    l.idle(Duration::from_secs(600));
    assert_eq!(l.frames.len(), want.len(), "đã hết lượt");
}

/// Một khung thử hỏng không làm mất lịch: hẹn kế tiếp vẽ được thì lớp có lại target.
#[test]
fn a_failed_frame_does_not_end_the_retries() {
    let _gpu = crate::gpu::test_gpu();
    let denied = Denied::new();
    let Some(mut l) = Loop::open() else {
        return;
    };
    l.failing = true;
    l.idle(Duration::from_millis(600));
    assert_eq!(l.frames, [500]);
    l.failing = false;
    drop(denied);
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, [500, 1_500]);
    assert_eq!(l.window.short_layers(), 0);
}

/// Lớp hai hình chồng nhau, rộng `width` px, cao 16 px.
fn wide(y: f32, width: f32, blur: f32) -> LayerPrimitive {
    let mut content = DisplayList::new();
    for (x, w) in [(0.0, width), (4.0, 8.0)] {
        let shape = Rect::new(Point::new(x, y), Size::new(w, 16.0));
        content.push_rect(RectPrimitive::new(shape, Color::WHITE));
    }
    let layer = LayerPrimitive::new(content)
        .expect("độ sâu lớp")
        .with_opacity(0.5);
    if blur == 0.0 {
        return layer;
    }
    layer
        .with_effects([Effect::from(Blur::new(blur))])
        .expect("chuỗi hợp lệ")
}

/// Lớp đầu rộng `width` px, lớp sau (thứ tự 1) luôn như nhau.
fn two_layers(width: f32, blur: f32) -> DisplayList {
    let mut list = DisplayList::new();
    list.push_layer(wide(0.0, width, 0.0));
    list.push_layer(wide(24.0, 16.0, blur));
    list
}

/// Byte target của lớp đầu: rộng 48 px thì lớp sau hết chỗ, rộng 16 px thì còn.
const NEAR_EDGE: u64 = 48 * 16 * 4 + 528;

/// Lớp trước đổi cỡ mỗi khung, ngân sách sát mép: lớp đứng yên phía sau chỉ được lên chất lượng khi đã ở mức thấp ít nhất
/// 0,5 s. Mọi mức chỗ trống, lớp thường và lớp mờ.
#[test]
fn a_still_layer_does_not_flicker_at_the_edge_of_the_budget() {
    let _gpu = crate::gpu::test_gpu();
    layer_hooks::reset();
    let (mut lowered, mut raised, mut partly) = (0, 0, 0);
    for blur in [0.0, 3.0] {
        let Some(mut window) = PoolWindow::open() else {
            return;
        };
        let clock = ManualClock::new();
        // Hai bề rộng lệch nhau 2.048 B: bước nhỏ hơn thế thì mép của mọi nấc đều bị chạm. Lớp mờ cần tới gần 80 KB.
        let (step, steps) = if blur == 0.0 { (400, 14) } else { (1_900, 45) };
        for k in 0..steps {
            // Mỗi mức bắt đầu khi mọi lớp đang đủ chất lượng.
            window.set_budget(ResourceBudget::new(ROOM, u64::MAX));
            clock.advance(Duration::from_secs(1));
            window.submit(&two_layers(16.0, blur), clock.now());
            assert_eq!(window.short_layers(), 0, "tiền đề");
            window.set_spare(NEAR_EDGE + k * step);
            let start = clock.now();
            // Nấc của lớp sau (0: đủ), và lúc nó xuống nấc lần cuối.
            let (mut rung, mut since) = (0, None);
            for frame in 0..80 {
                let now = clock.now();
                let width = if frame % 2 == 0 { 16.0 } else { 48.0 };
                window.submit(&two_layers(width, blur), now);
                let rungs = window.rungs();
                let next = rungs.iter().find(|r| r.0 == 1).map_or(0, |r| r.1);
                let what = format!("mờ {blur}, mức {k}, khung {frame} ({:?})", now - start);
                if next > rung {
                    since = Some(now);
                    lowered += 1;
                } else if next < rung {
                    let low = now - since.expect("đã xuống nấc");
                    assert!(
                        low >= Duration::from_millis(500),
                        "{what}: chỉ thấp {low:?}"
                    );
                    raised += 1;
                }
                partly += u32::from(next > 0 && next < u32::MAX);
                rung = next;
                clock.advance(Duration::from_millis(16));
            }
        }
    }
    println!("MEASURED {lowered} lần xuống, {raised} lần lên, {partly} khung ở nấc giữa");
    assert!(raised >= 6 && partly >= 20, "bộ ca lệch");
}

/// Lớp bị giữ mức thấp dù đã có chỗ, rồi cửa sổ đứng yên: đúng một khung khi hết 0,5 s, và lớp đủ chất lượng lại.
#[test]
fn an_idle_window_wakes_to_restore_a_held_layer() {
    let _gpu = crate::gpu::test_gpu();
    layer_hooks::reset();
    let Some(mut l) = Loop::open() else {
        return;
    };
    l.window.set_spare(NEAR_EDGE);
    for (width, short) in [(16.0, 0), (48.0, 1), (16.0, 1)] {
        l.list = two_layers(width, 0.0);
        l.window.submit(&l.list, l.clock.now());
        assert_eq!(l.window.short_layers(), short, "rộng {width}");
        l.clock.advance(Duration::from_millis(16));
    }
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, [516], "một khung, khi hết khoảng giữ");
    assert_eq!(l.window.short_layers(), 0);
}

/// Khung bắt đầu trước lúc hết khoảng giữ mà gửi sau lúc đó: lớp vẫn bị giữ ở khung ấy, nên nó chưa phải một lần thử. Cửa sổ
/// đứng yên ngay sau đó phải thử liền, không đợi lượt kế tiếp.
#[test]
fn a_frame_across_the_end_of_the_hold_is_not_a_try() {
    let _gpu = crate::gpu::test_gpu();
    layer_hooks::reset();
    let Some(mut l) = Loop::open() else {
        return;
    };
    l.window.set_spare(NEAR_EDGE);
    for (width, short) in [(16.0, 0), (48.0, 1)] {
        l.list = two_layers(width, 0.0);
        l.window.submit(&l.list, l.clock.now());
        assert_eq!(l.window.short_layers(), short, "rộng {width}");
    }
    l.list = two_layers(16.0, 0.0);
    l.clock.advance(Duration::from_millis(495));
    let opened = l.clock.now();
    l.clock.advance(Duration::from_millis(10));
    l.window.submit_between(&l.list, opened, l.clock.now());
    assert_eq!(l.window.short_layers(), 1, "tiền đề: còn bị giữ");
    l.idle(Duration::from_secs(60));
    assert_eq!(l.frames, [505], "thử ngay, một khung");
    assert_eq!(l.window.short_layers(), 0);
}

/// Lớp đang bị giữ ở nấc cuối (bỏ hiệu ứng, còn target) đổi sang hiệu ứng có thang ngắn hơn: vẫn giữ target của nó, vì khoảng giữ
/// chỉ chặn nấc cao hơn chứ không đẩy lớp xuống thấp hơn.
#[test]
fn a_held_layer_keeps_its_target_when_its_ladder_gets_shorter() {
    let _gpu = crate::gpu::test_gpu();
    layer_hooks::reset();
    let Some(mut window) = PoolWindow::open() else {
        return;
    };
    let clock = ManualClock::new();
    let shorter = |list: &mut DisplayList| {
        let shadow = DropShadow::new(Point::new(2.0, 2.0), 0.0, Color::BLACK);
        list.push_layer(wide(0.0, 16.0, 0.0));
        let layer = wide(24.0, 16.0, 0.0).with_effects([Effect::from(shadow)]);
        list.push_layer(layer.expect("chuỗi hợp lệ"));
    };
    let mut held = 0;
    for k in 0..200 {
        window.set_budget(ResourceBudget::new(ROOM, u64::MAX));
        clock.advance(Duration::from_secs(1));
        window.submit(&two_layers(16.0, 3.0), clock.now());
        assert_eq!(window.short_layers(), 0, "tiền đề");
        window.set_spare(NEAR_EDGE + k * 400);
        window.submit(&two_layers(48.0, 3.0), clock.now());
        // Mờ 3 px có bốn nấc cỡ, rồi tới nấc bỏ hiệu ứng.
        if window.rungs() != [(1, 4)] {
            continue;
        }
        held += 1;
        clock.advance(Duration::from_millis(16));
        let mut list = DisplayList::new();
        shorter(&mut list);
        window.submit(&list, clock.now());
        assert_eq!(window.rungs(), [(1, 1)], "mức {k}: còn target");
    }
    assert!(held > 0, "bộ ca lệch");
}
