//! Vòng lặp cửa sổ nhìn từ các bước không biết winit: thay bộ vẽ, treo và chạy lại, dừng, và một `user_event`.

use std::task::Poll;

use winit::event_loop::ActiveEventLoop;
use winit::window::Window;

use crate::error::Error;
use crate::gpu::{CreateError, Renderer};
use crate::runtime::event::{App, PlatformEvent};
use crate::time::{Clock, Instant, SystemClock};

use super::gpu_slot::{GpuHost, GpuSlot};
use super::menu::MenuQueue;
use super::physical_to_logical;
use super::runner::Runner;
use super::suspend::SuspendHost;
use super::teardown::{StopHost, serve_stop};
use super::window_frame::{FrameWindow, has_area};

/// Phía vòng lặp của một `user_event`. Tách khỏi winit để test chạy đúng `serve_message` mà cửa sổ dùng.
pub(super) trait MessageHost {
    type Window: FrameWindow;
    fn menu(&self) -> &MenuQueue<Self::Window>;
    /// Xử lý bộ vẽ đang mở và yêu cầu từ `Proxy`.
    fn take_requests(&mut self);
    /// Ứng dụng đang thoát.
    fn leaving(&self) -> bool;
    /// Phát các hẹn đến hạn, rồi phần việc theo giờ của engine.
    fn serve_deadlines(&mut self);
    /// Đặt chuông theo hẹn gần nhất.
    fn set_alarm(&mut self);
}

/// Một `user_event`. Trong vòng lặp riêng của Windows (menu, kéo cửa sổ) không có `new_events`: lời đánh thức của chuông xử
/// lý hẹn đến hạn ở đây. Lúc khác thì `new_events` vừa chạy, thường không còn gì đến hạn.
pub(super) fn serve_message(host: &mut impl MessageHost) {
    host.menu().drop_stale();
    host.take_requests();
    if !host.leaving() {
        host.serve_deadlines();
    }
    host.set_alarm();
}

/// Vòng lặp cửa sổ nhìn từ việc thay bộ vẽ, treo và chạy lại, và từ một `user_event`.
pub(super) struct WindowHost<'r, A: App> {
    pub(super) runner: &'r mut Runner<A>,
    pub(super) event_loop: &'r ActiveEventLoop,
}

impl<A: App> GpuHost for WindowHost<'_, A> {
    type Renderer = Renderer;

    fn slot(&mut self) -> Option<&mut GpuSlot<Renderer>> {
        Some(&mut self.runner.state.as_mut()?.gpu)
    }

    fn now(&self) -> Instant {
        SystemClock.now()
    }

    fn exiting(&self) -> bool {
        self.event_loop.exiting()
    }

    fn create(&mut self, accept_software: bool) -> Poll<Result<Renderer, CreateError>> {
        let Some(gfx) = self.runner.state.as_ref() else {
            return Poll::Ready(Err(Error::Window("no window".into()).into()));
        };
        let window = gfx.window.clone();
        let created = if cfg!(target_arch = "wasm32") {
            self.runner.poll_renderer(&window, accept_software)
        } else {
            Poll::Ready(self.runner.create_renderer(&window, accept_software))
        };
        if matches!(created, Poll::Ready(Ok(_))) {
            self.runner.loop_state.surface_renewed();
        }
        created
    }

    fn dispatch(&mut self, event: PlatformEvent) -> bool {
        self.runner.dispatch_event(self.event_loop, event)
    }

    fn request_frame(&mut self) {
        self.runner.request_frame();
    }

    fn frame_failed(&mut self, attempt: u64) {
        self.runner.profiler.fail_late(attempt);
    }
}

impl<A: App> StopHost for WindowHost<'_, A> {
    fn stop_requested(&self) -> bool {
        self.runner.proxy.stop_requested()
    }

    fn opening(&self) -> bool {
        self.runner.opening.is_some()
    }

    fn running(&self) -> bool {
        self.runner.state.is_some()
    }

    fn ended(&self) -> bool {
        self.event_loop.exiting()
    }

    fn tell_app(&mut self) {
        self.runner.loop_state.leave();
        self.runner
            .dispatch(self.event_loop, PlatformEvent::CloseRequested);
    }

    fn leave(&mut self) {
        self.event_loop.exit();
    }
}

impl<A: App> SuspendHost for WindowHost<'_, A> {
    fn mark_suspended(&mut self, suspended: bool, now: Instant) -> bool {
        self.runner.state.is_some() && self.runner.loop_state.set_suspended(suspended, now)
    }

    fn cancel_touch(&mut self) -> Vec<PlatformEvent> {
        self.runner.touch.cancel()
    }

    fn restart_opening(&mut self, now: Instant) {
        self.runner.restart_opening(now);
    }

    fn measure(&mut self, now: Instant) -> Option<((u32, u32), PlatformEvent)> {
        let scale = self.runner.state.as_ref()?.window.scale_factor();
        self.runner.read_safe_area(scale);
        let window = &self.runner.state.as_ref()?.window;
        let physical = self.runner.frame.physical_size(&**window);
        self.runner
            .loop_state
            .set_minimized(!has_area(physical), now);
        let resized = PlatformEvent::Resized {
            size: physical_to_logical(physical, scale),
            scale_factor: scale as f32,
        };
        Some(((physical.width, physical.height), resized))
    }

    fn update_pressure(&mut self, now: Instant) {
        self.runner.update_pressure(self.event_loop, now);
    }

    fn arm_alarm(&mut self) {
        self.runner.arm_alarm(self.event_loop.exiting());
    }
}

impl<A: App> MessageHost for WindowHost<'_, A> {
    type Window = Window;

    fn menu(&self) -> &MenuQueue<Window> {
        &self.runner.menu
    }

    fn take_requests(&mut self) {
        self.runner.poll_opening(self.event_loop);
        if !serve_stop(self) {
            self.runner.drain_proxy(self.event_loop);
        }
    }

    fn leaving(&self) -> bool {
        self.event_loop.exiting()
    }

    fn serve_deadlines(&mut self) {
        self.runner.fire_due_timers(self.event_loop);
        self.runner.maintain(self.event_loop.exiting());
        self.runner
            .update_pressure(self.event_loop, SystemClock.now());
        self.runner.serve_gpu(self.event_loop);
    }

    fn set_alarm(&mut self) {
        self.runner.arm_alarm(self.event_loop.exiting());
    }
}
