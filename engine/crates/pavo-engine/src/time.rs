//! Clocks for the loop and the scheduler. Only `std` (plus `web-time` on `wasm32`); it does not know winit.
//!
//! It is also the only place where the engine takes the time (ADR 0018, decision 2): all code outside tests takes
//! [`Instant`] from here and does not use `std::time::Instant` directly (`tools/check_boundaries.py` checks this). It
//! is a leaf module (it imports no module of the crate), so that every module, also `profile`, which `runtime` uses,
//! can take the time from here without a dependency cycle; before the web version this file was `runtime/time.rs`, and
//! the public path `pavo_engine::time` has not changed.

use std::cell::Cell;
use std::time::Duration;

/// The monotonic point in time used in the whole engine (ADR 0018, decision 2). On native it is `std::time::Instant`
/// itself (the same type, with no wrapper, so it costs nothing extra); on `wasm32` it is `web_time::Instant`, because
/// `std::time::Instant::now()` panics on `wasm32-unknown-unknown` and the web backend of `winit` takes this type. Every
/// host (window, headless, `pavo-ui`) gets the same type through `pavo_engine::time::Instant`.
#[cfg(not(target_arch = "wasm32"))]
pub use std::time::Instant;
/// The monotonic point in time used in the whole engine (ADR 0018, decision 2); the `wasm32` version
/// (`web_time::Instant`, which reads `performance.now()` of the browser). See the native version.
#[cfg(target_arch = "wasm32")]
pub use web_time::Instant;

/// A source of time. Separate from `Instant::now()` so that tests do not have to sleep.
pub trait Clock {
    /// The current time on this clock; it never goes back.
    fn now(&self) -> Instant;
}

/// The system clock (`Instant::now`).
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// A virtual clock: it only moves when a test calls [`ManualClock::advance`]; it never sleeps.
#[derive(Debug)]
pub struct ManualClock {
    base: Instant,
    elapsed: Cell<Duration>,
}

impl ManualClock {
    /// A virtual clock that starts at the real time of its creation.
    pub fn new() -> Self {
        Self {
            base: Instant::now(),
            elapsed: Cell::new(Duration::ZERO),
        }
    }

    /// Moves the virtual time forward by `by` (accumulates, and saturates instead of overflowing).
    pub fn advance(&self, by: Duration) {
        self.elapsed.set(self.elapsed.get().saturating_add(by));
    }
}

impl Default for ManualClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        self.base
            .checked_add(self.elapsed.get())
            .unwrap_or(self.base)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_clock_only_moves_when_advanced() {
        let clock = ManualClock::new();
        let t0 = clock.now();
        assert_eq!(clock.now(), t0);
        clock.advance(Duration::from_millis(250));
        assert_eq!(clock.now() - t0, Duration::from_millis(250));
        clock.advance(Duration::from_millis(50));
        assert_eq!(clock.now() - t0, Duration::from_millis(300));
    }

    #[test]
    fn manual_clock_overflow_does_not_panic_or_go_backwards() {
        let clock = ManualClock::new();
        let t0 = clock.now();
        clock.advance(Duration::MAX);
        assert!(clock.now() >= t0);
    }

    #[test]
    fn system_clock_is_monotonic() {
        let a = SystemClock.now();
        let b = SystemClock.now();
        assert!(b >= a);
    }

    /// Chỉ native. Seam trên native là CHÍNH `std::time::Instant` (re-export, không bọc): giá trị dùng lẫn được và
    /// `Instant::now()` không tốn thêm gì so với std. Dòng gán dưới là bằng chứng lúc biên dịch.
    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn native_seam_is_std_instant() {
        let seam: std::time::Instant = Instant::now();
        assert_eq!(
            std::any::TypeId::of::<Instant>(),
            std::any::TypeId::of::<std::time::Instant>()
        );
        assert!(seam <= std::time::Instant::now());
    }
}
