//! The items of pavo-engine that an application needs, under the paths they have there.
//!
//! Every item is named here, so an addition to pavo-engine is not an addition to pavo-ui. What is missing is missing on
//! purpose: quads, which need the `Context` of the engine, profiling, the index functions for text, and the simulated GPU,
//! which [`FakeHost`](crate::testing::FakeHost) has inside.

pub use pavo_engine::{Diagnostics, Error, FrameOutcome, RetryReason};

/// What a screen reader sees of the window.
pub mod accessibility {
    pub use pavo_engine::accessibility::{
        AccessAction, AccessActionKind, AccessNode, AccessNodeId, AccessRole, AccessTextPosition,
        AccessTextRun, AccessTextSelection, AccessToggle, AccessTree, MAX_ACCESS_DEPTH,
        MAX_ACCESS_NODES, MAX_ACCESS_RUN_CHARACTERS, MAX_ACCESS_TEXT_BYTES,
    };
}

/// The clipboard of the system.
pub mod clipboard {
    pub use pavo_engine::clipboard::{ClipboardError, MAX_CLIPBOARD_TEXT_BYTES};
}

/// What a `Canvas` paints, and what a test reads back from a frame.
pub mod display_list {
    pub use pavo_engine::display_list::{
        Border, ClipGroup, ClipShape, DisplayList, ImagePrimitive, ImageSampling, MAX_CLIP_DEPTH,
        PathPrimitive, Primitive, RectPrimitive, SegmentKey, SegmentPrimitive, TextPrimitive,
        ViewportPrimitive,
    };
}

/// The dialogs of the system for files and folders. Needs the Cargo feature `file-dialog`.
#[cfg(feature = "file-dialog")]
pub mod file_dialog {
    pub use pavo_engine::file_dialog::{FileDialog, FileDialogError};
}

/// Opening a file in the application that the system uses for it, and a link in the browser. Needs the Cargo feature `open-file`.
#[cfg(feature = "open-file")]
pub mod open_file {
    pub use pavo_engine::open_file::{OpenFileError, OpenLinkError, check_link};
}

/// Points, sizes and colours.
pub mod geometry {
    pub use pavo_engine::geometry::{Color, EdgeInsets, Point, Rect, Size, Zoom};
}

/// Images, textures, paths, paints and 3D scenes.
pub mod graphics {
    pub use pavo_engine::graphics::{
        Camera3d, Light3d, MeshData, MeshFailure, MeshHandle, MeshStatus, Object3d, ObjectTexture,
        Scene3dPrimitive, TextureWrap,
    };

    /// Shadows of a box.
    pub mod effect {
        pub use pavo_engine::graphics::effect::BoxShadow;
    }

    /// Colours that change across a shape.
    pub mod gradient {
        pub use pavo_engine::graphics::gradient::{
            GradientStop, Interpolation, LinearGradient, MAX_GRADIENT_STOPS, Paint, RadialGradient,
            Spread,
        };
    }

    /// Images in memory, and the PNG and JPEG decoders.
    pub mod image {
        pub use pavo_engine::graphics::image::{
            DecodeLimits, DecodedImage, decode_jpeg, decode_jpeg_upright, decode_png,
        };
    }

    /// Samples for each pixel.
    pub mod msaa {
        pub use pavo_engine::graphics::msaa::Msaa;
    }

    /// Lines, curves and filled shapes.
    pub mod path {
        pub use pavo_engine::graphics::path::{
            Dash, FillRule, LineCap, LineJoin, Path, PathBuilder, PathStyle, StrokeStyle,
        };
    }

    /// Images on the GPU.
    pub mod texture {
        pub use pavo_engine::graphics::texture::{
            PixelRegion, TextureFailure, TextureHandle, TextureInfo, TextureStatus,
        };
    }
}

/// Runs an application without a window, with a script of events.
pub mod headless {
    pub use pavo_engine::headless::{HeadlessConfig, HeadlessRunner, InputScript, TimeMode, run};
}

/// Keys, buttons, the wheel and the cursor.
pub mod input {
    pub use pavo_engine::input::{
        ButtonState, CursorIcon, Key, Modifiers, NamedKey, PhysicalKey, PinchPhase, PointerButton,
        ScrollDelta,
    };
}

/// Memory of the application.
pub mod memory {
    pub use pavo_engine::memory::MemoryPressure;
}

/// Renders a frame to an image.
pub mod offscreen {
    pub use pavo_engine::offscreen::{Image, OffscreenConfig, OffscreenRenderer};
}

/// The window, its events and the loop that runs an application.
pub mod platform {
    pub use pavo_engine::platform::{
        App, Context, PlatformEvent, RedrawMode, SystemTheme, WindowCommand, WindowConfig,
        WindowFrame, WindowMaterial, run,
    };
    #[cfg(target_arch = "wasm32")]
    pub use pavo_engine::platform::{run_on_canvas, stop_on_canvas};

    /// One running copy of an application. Needs the Cargo feature `single-instance`.
    #[cfg(feature = "single-instance")]
    pub mod instance {
        pub use pavo_engine::platform::instance::{Claim, Instance, InstanceError, Launch, claim};
    }

    /// Notifications of the system, as the engine knows them. An application sends them with `UiCx::notify` instead; this is for a host.
    /// Needs the Cargo feature `notifications`.
    #[cfg(feature = "notifications")]
    pub mod notification {
        pub use pavo_engine::platform::notification::{
            BODY_LIMIT, Notification, NotificationError, NotificationEvent, Notifier, TITLE_LIMIT,
        };
    }

    /// The icon in the system tray, as the engine knows it. An application describes it with `pavo_ui::tray` instead; this is for a
    /// host. Needs the Cargo feature `tray`.
    #[cfg(feature = "tray")]
    pub mod tray {
        pub use pavo_engine::platform::tray::{Tray, TrayConfig, TrayError, TrayEvent, TrayMenu};
    }

    /// The start of an application on Android.
    #[cfg(target_os = "android")]
    pub mod android {
        pub use pavo_engine::platform::android::{AndroidApp, run};
    }
}

/// Timers, and waking the application from another thread.
pub mod scheduler {
    pub use pavo_engine::scheduler::{Proxy, TimerId};
}

/// Fonts and text styles.
pub mod text {
    pub use pavo_engine::text::{
        FontConfig, FontFace, FontFamily, FontFamilyInfo, FontId, FontStyle, FontWeight,
        MAX_FONT_DP, Span, TextAlign, TextContrast, TextDirection, TextLayoutError, TextStyle,
        TextSystem,
    };
}

/// The clock of the engine, which also works on the web.
pub mod time {
    pub use pavo_engine::time::Instant;
}
