//! The result of ONE frame (a pure data type that knows nothing about wgpu): the runtime reports it to the application
//! with `PlatformEvent::Frame`; the mapping from the GPU result is in `gpu/frame.rs`.

use crate::error::Error;

/// Why the frame has to be drawn again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum RetryReason {
    /// The glyph atlas was full and has just been cleared: draw again to load the missing glyphs.
    AtlasReset,
    /// The surface was lost or outdated and has been configured again.
    SurfaceReconfigured,
    /// The wait for a frame from the surface timed out.
    SurfaceTimeout,
}

/// The result of ONE frame on the window path, reported to the application with `PlatformEvent::Frame`.
///
/// A `Frame` event does not cause a new frame by itself: the application must NOT redraw unconditionally every time
/// it receives one (that would be an endless loop made by the application).
///
/// Known limits of the contract:
/// - Validation and out-of-memory errors are caught with synchronous error scopes around reconfiguring, getting the
///   texture and drawing, but `present` is still called before the errors are looked at (on purpose: a texture that
///   was taken is not abandoned). So a frame with an error may already be on the screen although the result is
///   `GpuError`/`ResourceExhausted`.
/// - A lost device is detected through the callback of wgpu (`GpuHealth`), not through error scopes (creating
///   resources on a destroyed device gives no error). If the callback has not run yet, a frame may still report
///   `Success`; the next frame reports the error.
/// - A device that is lost before any frame reports it: the loop wakes by itself and sends exactly one
///   `Frame(GpuError(Error::DeviceLost))`, without the need for `RedrawRequested`. wgpu only detects a lost device when
///   the engine calls it, so a completely idle app still learns of it only the next time the engine uses the GPU.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum FrameOutcome {
    /// The frame is done. `presented = false` when the window is covered or has size 0 (not an error).
    Success {
        /// Whether the frame was put on the screen.
        presented: bool,
    },
    /// It has to be drawn again (retries are limited: `MAX_FRAME_RETRIES`, once for the atlas).
    NeedsRetry(RetryReason),
    /// The part over the budget was dropped, the atlas was out of room or the GPU was out of memory; the number dropped
    /// is in `Diagnostics`.
    ResourceExhausted,
    /// A validation or device error, or a surface that kept failing until the retry limit. Lost device
    /// (`Error::DeviceLost`): the engine creates the GPU again by itself, then sends
    /// [`PlatformEvent::GpuRestored`](crate::platform::PlatformEvent::GpuRestored), or
    /// [`GpuUnavailable`](crate::platform::PlatformEvent::GpuUnavailable) if it cannot.
    GpuError(Error),
}

impl FrameOutcome {
    /// Cần yêu cầu vẽ lại khung nữa.
    pub(crate) fn wants_redraw(&self) -> bool {
        matches!(self, Self::NeedsRetry(_))
    }

    /// `Some(self)` nếu là kết quả lỗi cứng (`GpuError`, `ResourceExhausted`), ngược lại `None`.
    pub(crate) fn into_failure(self) -> Option<Self> {
        matches!(self, Self::GpuError(_) | Self::ResourceExhausted).then_some(self)
    }

    /// Có báo cho ứng dụng bằng `PlatformEvent::Frame` không: mọi kết quả trừ khung đã present bình thường.
    pub(crate) fn should_report(&self) -> bool {
        !matches!(self, Self::Success { presented: true })
    }
}
