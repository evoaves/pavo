//! The entry point on Android: winit needs an `AndroidApp` to create the event loop.
//! Compiled only for Android. CI only checks that it compiles.

use winit::event_loop::EventLoop;
use winit::platform::android::EventLoopBuilderExtAndroid;

use crate::error::Error;
use crate::runtime::event::{App, WindowConfig};

/// **Experimental.** The type that `android_main` receives, from the version of the `android-activity` crate that winit
/// uses.
pub use winit::platform::android::activity::AndroidApp;

/// **Experimental.** Like [`platform::run`](super::run), for Android: opens the window of the `NativeActivity` and runs
/// the loop until the `App` calls `exit` (or the engine stops because of an error). Android does not send
/// `CloseRequested`, and winit 0.30 ignores the destruction of the `Activity`: see `docs/SDK.md`, section Android,
/// about `configChanges` and how to exit. Call it from `android_main`, the function that the application (a `cdylib`
/// library) exports:
///
/// ```ignore
/// #[unsafe(no_mangle)]
/// fn android_main(android_app: AndroidApp) {
///     let config = WindowConfig::new("app", Size::new(360.0, 640.0));
///     if let Err(error) = pavo_engine::platform::android::run(android_app, config, MyApp) {
///         // write `error` to the log of the application
///     }
/// }
/// ```
///
/// Errors are returned as by `platform::run`. The clipboard is `Unavailable`; IME and the Back button are not done yet.
pub fn run(android_app: AndroidApp, config: WindowConfig, app: impl App) -> Result<(), Error> {
    let mut builder = EventLoop::builder();
    builder.with_android_app(android_app);
    super::run_on(builder, config, app)
}
