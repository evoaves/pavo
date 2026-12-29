//! The errors of the engine. They do not expose any type of `winit` or `wgpu`.

use std::fmt;

/// Chi tiết lỗi của các điểm vào chưa chạy được trên `wasm32` (ADR 0018): vòng lặp cửa sổ và khởi tạo GPU
/// hiện chặn luồng (`pollster::block_on`), điều trình duyệt không cho; bản bất đồng bộ chưa có. Trả lỗi
/// này thay vì để `block_on` panic trên web.
pub(crate) const WEB_UNSUPPORTED: &str = "not supported on the web yet (ADR 0018)";

/// An error when the platform or the graphics start or run.
///
/// `#[non_exhaustive]`: variants will be added, so outside the crate a `match` must have a `_` arm.
///
/// ```compile_fail,E0004
/// use pavo_engine::Error;
///
/// fn kind(e: &Error) -> &'static str {
///     match e {
///         Error::EventLoop(_) => "event loop",
///         Error::Window(_) => "window",
///         Error::Surface(_) => "surface",
///         Error::NoAdapter(_) => "adapter",
///         Error::Device(_) => "device",
///         Error::DeviceLost(_) => "device lost",
///         Error::Font(_) => "font",
///         Error::InvalidSize(_) => "size",
///         Error::Image(_) => "image",
///         Error::Budget(_) => "budget",
///         Error::InvalidClip(_) => "clip",
///         Error::InvalidHandle(_) => "handle",
///         Error::InvalidPath(_) => "path",
///         Error::InvalidGradient(_) => "gradient",
///         Error::InvalidEffect(_) => "effect",
///         Error::InvalidEvent(_) => "event",
///         Error::InvalidScene(_) => "scene",
///         Error::InvalidAccessibilityTree(_) => "accessibility tree",
///         Error::Unsupported(_) => "unsupported",
///     }
/// }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// The event loop could not be created or could not run.
    EventLoop(String),
    /// The window could not be created.
    Window(String),
    /// The drawing surface could not be created or configured.
    Surface(String),
    /// There is no suitable GPU adapter.
    NoAdapter(String),
    /// The GPU device could not be created, or the GPU reported an error while running (for example a validation
    /// error). A lost device is [`Error::DeviceLost`].
    Device(String),
    /// The GPU device was created and then lost (driver reset, device removed). The string is the reason, only for
    /// reading. The window and headless paths create the device again by themselves (see
    /// [`PlatformEvent::GpuRestored`](crate::platform::PlatformEvent::GpuRestored)). With `OffscreenRenderer` this
    /// error is permanent: drop that renderer FIRST, then create a new one.
    DeviceLost(String),
    /// A font problem: there is no font, the font data has no usable face, or a [`FontId`](crate::text::FontId) or a
    /// glyph is not available where the call demands it.
    Font(String),
    /// An invalid size, for example an image or a window of 0 pixels, or an area outside a texture.
    InvalidSize(String),
    /// An image could not be written, encoded or decoded.
    Image(String),
    /// Above a resource budget (`ResourceBudget`) or another fixed limit, or the size of an allocation overflows.
    Budget(String),
    /// An invalid clip group (a shape that is not finite or is empty, or nesting that is too deep).
    InvalidClip(String),
    /// An invalid resource handle: released, of another renderer, or nonexistent.
    InvalidHandle(String),
    /// An invalid path or stroke style (coordinates that are not finite, a wrong structure, degenerate, too large).
    InvalidPath(String),
    /// An invalid gradient (wrong number of stops, offsets, colours or geometry).
    InvalidGradient(String),
    /// An invalid layer or effect.
    InvalidEffect(String),
    /// An event that must not be in a headless script (an event owned by the engine, or data that breaks the contract
    /// of the event, for example a wrong `cursor` of `ImePreedit`).
    InvalidEvent(String),
    /// **Experimental.** A 3D mesh or camera was refused; the text names it and the broken rule (see
    /// [`MeshData::new`](crate::graphics::MeshData::new) and [`Camera3d::new`](crate::graphics::Camera3d::new)).
    InvalidScene(String),
    /// **Experimental.** An [`AccessTree`](crate::accessibility::AccessTree) was refused. The text names the broken rule and the id of the node, never
    /// the content of the tree.
    InvalidAccessibilityTree(String),
    /// The GPU adapter lacks an ability that the configuration needs (for example `Msaa::X4` or `Msaa::Auto` when the
    /// target format does not support 4 samples); the text names the ability, the adapter and the format. Choose
    /// another configuration and create it again; the engine does not switch by itself.
    Unsupported(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (what, detail) = match self {
            Self::EventLoop(d) => ("event loop", d),
            Self::Window(d) => ("window", d),
            Self::Surface(d) => ("surface", d),
            Self::NoAdapter(d) => ("no suitable GPU adapter", d),
            Self::Device(d) => ("GPU device", d),
            Self::DeviceLost(d) => ("GPU device lost", d),
            Self::Font(d) => ("font", d),
            Self::InvalidSize(d) => ("invalid size", d),
            Self::Image(d) => ("image", d),
            Self::Budget(d) => ("resource budget exceeded", d),
            Self::InvalidClip(d) => ("invalid clip", d),
            Self::InvalidHandle(d) => ("invalid handle", d),
            Self::InvalidPath(d) => ("invalid path", d),
            Self::InvalidGradient(d) => ("invalid gradient", d),
            Self::InvalidEffect(d) => ("invalid effect", d),
            Self::InvalidEvent(d) => ("invalid event", d),
            Self::InvalidScene(d) => ("invalid 3D scene", d),
            Self::InvalidAccessibilityTree(d) => ("invalid accessibility tree", d),
            Self::Unsupported(d) => ("not supported by the GPU adapter", d),
        };
        write!(f, "{what}: {detail}")
    }
}

impl std::error::Error for Error {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_includes_kind_and_detail() {
        let e = Error::Window("boom".into());
        assert_eq!(e.to_string(), "window: boom");
    }

    /// W-11: mất device là loại riêng, chữ hiển thị nêu loại và lý do, không lẫn với `Error::Device`.
    #[test]
    fn device_lost_is_its_own_kind() {
        let lost = Error::DeviceLost("driver reset".into());
        assert_eq!(lost.to_string(), "GPU device lost: driver reset");
        assert_ne!(lost, Error::Device("driver reset".into()));
    }

    #[test]
    fn invalid_effect_display_includes_detail() {
        let error = Error::InvalidEffect("layer depth".into());
        assert_eq!(error.to_string(), "invalid effect: layer depth");
    }
}
