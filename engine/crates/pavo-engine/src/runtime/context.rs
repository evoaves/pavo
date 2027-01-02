//! `Context`: the tool the application uses in `App::event`. Knows nothing about `winit`.

use std::time::Duration;

use crate::accessibility::AccessTree;
use crate::display_list::DisplayList;
use crate::error::Error;
use crate::geometry::{Color, EdgeInsets, Rect, Size};
use crate::graphics::image::{DecodeLimits, DecodedImage};
use crate::graphics::quads::{Quad, QuadEdges, QuadGroupHandle, QuadGroupStatus};
use crate::graphics::scene3d::{MeshData, MeshHandle, MeshStatus};
use crate::graphics::texture::{TextureHandle, TextureInfo, TextureStatus};
use crate::memory::{
    CacheDesc, CacheError, CacheHandle, MemoryLedger, MemoryPressure, MemoryProfile, MemoryStats,
    Reservation,
};
use crate::profile::{FrameStats, ProfileLevel};
use crate::resource::{ResourceBudget, ResourceStats};
use crate::runtime::clipboard::{ClipboardError, PendingWrite, check_text_len};
use crate::runtime::event::RedrawMode;
use crate::runtime::input::CursorIcon;
use crate::runtime::loop_state::Commands;
use crate::runtime::resources::ResourceService;
use crate::runtime::scheduler::{Proxy, TimerId, TimerKind, Timers};
use crate::runtime::title::sanitize_title;
use crate::runtime::window::{SystemTheme, WindowCommand, WindowMaterial};
use crate::text::{
    FontConfig, FontFamily, FontFamilyInfo, FontId, Span, TextLayout, TextLayoutError, TextStyle,
    TextSystem,
};
use crate::time::Instant;

/// The tool the application uses in `App::event`. Commands take effect after `event` returns, except the text, timer,
/// texture and 3D mesh parts.
///
/// The texture functions (`create_texture`, `update_texture`, `destroy_texture`, ...) take effect right away inside
/// `event`; the GPU result comes later with
/// [`PlatformEvent::TextureStatus`](crate::platform::PlatformEvent::TextureStatus). In headless, the first texture
/// creation creates the renderer, so it needs a GPU adapter even if the application draws nothing; an application that
/// neither draws nor creates textures does not need one.
pub struct Context<'a> {
    pub(crate) text: &'a mut TextSystem,
    pub(crate) memory: &'a mut MemoryLedger,
    pub(crate) timers: &'a mut Timers,
    pub(crate) proxy: &'a Proxy,
    pub(crate) now: Instant,
    pub(crate) stats: ResourceStats,
    /// `FrameStats` của lần thử khung gần nhất đã kết thúc, chụp lúc sự kiện bắt đầu.
    pub(crate) frame_stats: FrameStats,
    /// Id của lần thử khung đang chạy: `Some` chỉ trong dispatch `RedrawRequested`.
    pub(crate) frame_attempt: Option<u64>,
    /// Vùng an toàn lúc sự kiện bắt đầu.
    pub(crate) safe_area: EdgeInsets,
    /// Theme của hệ thống lúc sự kiện bắt đầu; `None` là không biết.
    pub(crate) system_theme: Option<SystemTheme>,
    /// Vật liệu nền đang lộ ra được qua vùng trong suốt của khung.
    pub(crate) window_material: Option<WindowMaterial>,
    /// Hệ thống này ẩn được cửa sổ (`WindowCommand::Hide`).
    pub(crate) hideable: bool,
    /// Chạy bằng `platform::run`, không phải headless.
    pub(crate) windowed: bool,
    /// Trình đọc màn hình đã hỏi cây trợ năng của cửa sổ này.
    pub(crate) accessibility: bool,
    /// Ảnh dán trước đó còn đang được giải mã.
    pub(crate) image_pending: bool,
    /// Có cửa sổ mở được hộp thoại, và chưa hộp thoại nào đang mở.
    #[cfg(feature = "file-dialog")]
    pub(crate) dialog_ready: bool,
    /// Còn mở thêm được bao nhiêu tệp bằng ứng dụng khác; `None` là nền này không mở được.
    #[cfg(feature = "open-file")]
    pub(crate) open_slots: Option<usize>,
    pub(crate) commands: Commands,
    /// Bộ vẽ giữ texture của ứng dụng; `None` khi `Context` không có bộ vẽ. `+ 'static` là bắt buộc: thiếu nó, giới hạn mặc
    /// định của `dyn` là `'a` và `Context<'a>` mất tính hiệp biến theo `'a`.
    pub(crate) resources: Option<&'a mut (dyn ResourceService + 'static)>,
}

impl<'a> Context<'a> {
    /// Dựng `Context` cho một lần `App::event` (dùng chung với đường headless).
    pub(crate) fn new(
        text: &'a mut TextSystem,
        memory: &'a mut MemoryLedger,
        timers: &'a mut Timers,
        proxy: &'a Proxy,
        now: Instant,
    ) -> Self {
        Self {
            text,
            memory,
            timers,
            proxy,
            now,
            stats: ResourceStats::default(),
            frame_stats: FrameStats::default(),
            frame_attempt: None,
            safe_area: EdgeInsets::ZERO,
            system_theme: None,
            window_material: None,
            hideable: false,
            windowed: false,
            accessibility: false,
            image_pending: false,
            #[cfg(feature = "file-dialog")]
            dialog_ready: false,
            #[cfg(feature = "open-file")]
            open_slots: None,
            commands: Commands::default(),
            resources: None,
        }
    }

    /// Bộ vẽ nhận các lời gọi texture. Không có bộ vẽ không phải là mất device, nên lỗi là `Error::Device`.
    pub(crate) fn service(&mut self) -> Result<&mut (dyn ResourceService + 'static), Error> {
        self.resources.as_deref_mut().ok_or_else(no_renderer)
    }

    /// Như [`service`](Self::service), cho hàm chỉ đọc.
    fn reader(&self) -> Result<&(dyn ResourceService + 'static), Error> {
        self.resources.as_deref().ok_or_else(no_renderer)
    }

    /// Lấy các lệnh ứng dụng đã ghi.
    pub(crate) fn into_commands(self) -> Commands {
        self.commands
    }
}

fn no_renderer() -> Error {
    Error::Device("no GPU renderer in this context".into())
}

impl Context<'_> {
    /// Asks for one more `RedrawRequested` frame.
    pub fn request_redraw(&mut self) {
        self.commands.redraw = true;
    }

    /// A handle that lets a background thread call `Proxy::wake`/`request_redraw`. Get it at the first event and give
    /// it to the thread.
    pub fn proxy(&self) -> Proxy {
        self.proxy.clone()
    }

    /// Schedules a `RedrawRequested` frame after `delay`. Redraw timers that are due together merge into one frame.
    /// Gives `Error::Budget` on an `Instant` overflow or when too many timers are pending. Cancel with `cancel_timer`.
    pub fn request_redraw_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
        self.timers.after(self.now, delay, TimerKind::Redraw)
    }

    /// Schedules a `RedrawRequested` frame at `deadline` (if it has passed, at the next loop turn).
    pub fn request_redraw_at(&mut self, deadline: Instant) -> Result<TimerId, Error> {
        self.timers.at(deadline, TimerKind::Redraw)
    }

    /// Schedules a `PlatformEvent::Timer(id)` after `delay` (once; to repeat, schedule it again).
    pub fn set_timer_after(&mut self, delay: Duration) -> Result<TimerId, Error> {
        self.timers.after(self.now, delay, TimerKind::Notify)
    }

    /// Schedules a `PlatformEvent::Timer(id)` at `deadline`.
    pub fn set_timer_at(&mut self, deadline: Instant) -> Result<TimerId, Error> {
        self.timers.at(deadline, TimerKind::Notify)
    }

    /// Cancels a timer that has not fired, with effect at once. `false` if the id is unknown, has fired or was
    /// cancelled.
    pub fn cancel_timer(&mut self, id: TimerId) -> bool {
        self.timers.cancel(id)
    }

    /// Changes the redraw mode; it stays until changed again. The default is `OnDemand`.
    pub fn set_redraw_mode(&mut self, mode: RedrawMode) {
        self.commands.mode = Some(mode);
    }

    /// **Experimental.** How much of each side of the client area is covered by the system (status bar, navigation bar,
    /// notch).
    ///
    /// The unit is dp, in the same coordinates as `Resized::size`; each inset is finite and not negative. The engine
    /// does not shrink the drawing area by itself: draw the background over the whole window and place the content away
    /// from the edges by these insets. There is a value from the first `Resized` if the system has reported one; when
    /// it changes later, a [`PlatformEvent::SafeAreaChanged`](crate::platform::PlatformEvent::SafeAreaChanged) comes.
    ///
    /// Only Android and iOS (not run on iOS yet) can differ from 0. Desktop and web are always [`EdgeInsets::ZERO`];
    /// headless follows the script. Do not use it to guess the on-screen keyboard: on Android the bottom inset may
    /// include the keyboard. From Android 15 with `targetSdk` 35, the value may be 0 although the system bars still
    /// cover content (not checked).
    pub fn safe_area_insets(&self) -> EdgeInsets {
        self.safe_area
    }

    /// **Experimental.** The light or dark mode the user set for the operating system; `None` means the system does not
    /// say (it does not mean "light"), and the application then chooses.
    ///
    /// There is a value from the first event on; when it changes later, a
    /// [`PlatformEvent::SystemThemeChanged`](crate::platform::PlatformEvent::SystemThemeChanged) comes. The engine only
    /// reports it and changes no colour by itself.
    ///
    /// Available on Windows, macOS (not run yet) and web. Windows with high contrast turned on gives
    /// [`SystemTheme::Light`]. Linux, Android and iOS are always `None`. Headless follows the script, and is `None`
    /// before it.
    pub fn system_theme(&self) -> Option<SystemTheme> {
        self.system_theme
    }

    /// **Experimental.** The material that shows through the transparent parts of this window. `None`: the application did not ask
    /// for one ([`WindowConfig::with_material`](crate::platform::WindowConfig::with_material)), or this computer cannot show it
    /// and the background is the clear colour, opaque.
    ///
    /// Most applications do not need it. Use it to draw differently on a plain background, for example without half-transparent
    /// cards. It is known from the first event. It can change only when the GPU was lost and replaced, so read it again at
    /// [`PlatformEvent::GpuRestored`](crate::platform::PlatformEvent::GpuRestored); while the GPU is lost it keeps its value.
    ///
    /// `Some` does not mean that the user sees the effect right now: Windows shows a plain colour instead while the window is
    /// inactive, in battery saver, or when transparency effects are off. Headless and offscreen rendering always have `None`.
    pub fn window_material(&self) -> Option<WindowMaterial> {
        self.window_material
    }

    /// Whether the application runs with a window ([`run`](crate::platform::run)): `false` in a headless run, where nothing should
    /// appear on the desktop of the user, such as an icon in the system tray. **Experimental.**
    pub fn has_window(&self) -> bool {
        self.windowed
    }

    /// **Experimental.** Whether [`WindowCommand::Hide`] works for this window; where it does not, the command is ignored.
    ///
    /// `true` on Windows, macOS and Linux with X11. `false` with Wayland, whose protocol cannot hide a window, on the web, Android and
    /// iOS, and in headless. It says nothing about a way back for the user: see [`WindowCommand::Hide`].
    pub fn can_hide_window(&self) -> bool {
        self.hideable
    }

    /// **Experimental.** Whether a screen reader or another assistive program has asked for the content of this window.
    ///
    /// It starts as `false` and then stays `true` until the window closes. While it is `false` there is no use in building an
    /// [`AccessTree`]. The change is reported once with
    /// [`PlatformEvent::AccessibilityRequested`](crate::platform::PlatformEvent::AccessibilityRequested).
    ///
    /// Only windows on Windows can become active. Headless follows
    /// [`HeadlessConfig::with_accessibility`](crate::headless::HeadlessConfig::with_accessibility).
    pub fn accessibility_active(&self) -> bool {
        self.accessibility
    }

    /// **Experimental.** Sets what a screen reader sees in this window, replacing the previous tree.
    ///
    /// Send a tree after [`PlatformEvent::AccessibilityRequested`](crate::platform::PlatformEvent::AccessibilityRequested) and
    /// again whenever something in it changes. Do not wait for a frame: a minimized window has none, but it can still be read.
    /// The tree is applied after `event` returns, and the last call in one event wins. While
    /// [`accessibility_active`](Self::accessibility_active) is `false` the tree is dropped and the result is `Ok`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidAccessibilityTree`]; the previous tree then stays. The rules are:
    ///
    /// - the root and the focus are in the tree, and no id is used twice;
    /// - every child is in the tree and has one parent, and every node can be reached from the root;
    /// - numbers are finite, sizes are not negative, a numeric range is ordered and its step is above zero;
    /// - a [`MenuItem`](crate::accessibility::AccessRole::MenuItem) has no selected state;
    /// - a [`TextRun`](crate::accessibility::AccessRole::TextRun) is a child of a text field, which has no other children. It has a
    ///   value, bounds and characters that match the value, and a selection lies inside the runs of its field;
    /// - a run is empty only if it is the only one of its field, see [`AccessTextRun`](crate::accessibility::AccessTextRun);
    /// - the tree is within [`MAX_ACCESS_NODES`](crate::accessibility::MAX_ACCESS_NODES),
    ///   [`MAX_ACCESS_TEXT_BYTES`](crate::accessibility::MAX_ACCESS_TEXT_BYTES),
    ///   [`MAX_ACCESS_DEPTH`](crate::accessibility::MAX_ACCESS_DEPTH) and
    ///   [`MAX_ACCESS_RUN_CHARACTERS`](crate::accessibility::MAX_ACCESS_RUN_CHARACTERS).
    ///
    /// The root may change from one tree to the next.
    ///
    /// ```
    /// use pavo_engine::accessibility::{AccessNode, AccessNodeId, AccessRole, AccessTree};
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Hello;
    /// impl App for Hello {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         if event == PlatformEvent::AccessibilityRequested {
    ///             let (window, label) = (AccessNodeId(1), AccessNodeId(2));
    ///             let mut tree = AccessTree::new(window, window);
    ///             tree.push(window, AccessNode::new(AccessRole::Window).with_children(vec![label]));
    ///             tree.push(label, AccessNode::new(AccessRole::Label).with_name("Hello"));
    ///             if let Err(error) = ctx.set_accessibility_tree(tree) {
    ///                 eprintln!("{error}");
    ///             }
    ///         }
    ///     }
    /// }
    /// ```
    pub fn set_accessibility_tree(&mut self, tree: AccessTree) -> Result<(), Error> {
        if self.accessibility {
            tree.check()?;
            self.commands.accessibility_tree = Some(tree);
        }
        Ok(())
    }

    /// GPU resource numbers of the window renderer at the start of this event (a snapshot, not updated during the
    /// handling). Window: the numbers of the window renderer. Headless: those of the `OffscreenRenderer` (0 until the
    /// first frame or the first texture creation creates the lazy renderer).
    pub fn resource_stats(&self) -> ResourceStats {
        self.stats
    }

    /// Sets the resource budget for the frames and texture calls AFTER this event (see [`ResourceBudget`]); the last
    /// call wins. The budget includes an estimate of the surface textures. Headless applies it to the
    /// `OffscreenRenderer` (a frame over the budget returns `Error::Budget`).
    pub fn set_budget(&mut self, budget: ResourceBudget) {
        self.commands.budget = Some(budget);
    }

    /// Creates a texture from `image` (RGBA8 sRGB, straight alpha; stored with the alpha premultiplied in linear
    /// space). It takes effect at once, without waiting for `event` to return.
    ///
    /// `Ok` means the engine has accepted it: the texture is `Pending` until the engine has resolved the GPU result,
    /// after `event` returns and without the need to draw a frame. The result comes with
    /// [`PlatformEvent::TextureStatus`](crate::platform::PlatformEvent::TextureStatus). Draw the texture with
    /// `Primitive::Image`.
    ///
    /// The call premultiplies the alpha and writes the data on the calling thread, so a large image slows down the UI
    /// thread: decode on a background thread, send the [`DecodedImage`] back and then call [`Proxy::wake`]. When the
    /// budget is short and the bytes of destroyed textures would make up for it, or when the written data that the GPU
    /// has not copied yet is over 64 MiB, the call may wait for the GPU, at most 10 seconds.
    ///
    /// On the web the call never waits. When only the bytes of destroyed resources would make room, it returns
    /// `Error::Budget`: draw a frame, then try again in a later event. The 64 MiB limit does not apply. The texture stays
    /// [`TextureStatus::Pending`] until the browser answers, so the event can come a few turns later.
    ///
    /// Errors, in which case no texture is created:
    ///
    /// - `Error::InvalidSize`: a side is over [`max_texture_dimension`](Self::max_texture_dimension);
    /// - `Error::Budget`: over the [`ResourceBudget`] in effect ([`set_budget`](Self::set_budget) in the same event is
    ///   not in effect yet), or the wait for the GPU took too long;
    /// - `Error::DeviceLost`: the device is lost;
    /// - `Error::NoAdapter`: headless only, when this is the first call that needs the GPU and the machine has no
    ///   adapter;
    /// - `Error::Device`: the `Context` has no renderer, or the device cannot be created.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::image::DecodedImage;
    /// use pavo_engine::graphics::texture::TextureHandle;
    /// use pavo_engine::platform::Context;
    ///
    /// fn show(ctx: &mut Context) -> Result<TextureHandle, pavo_engine::Error> {
    ///     let image = DecodedImage::from_rgba8(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 128])?;
    ///     ctx.create_texture(&image)
    /// }
    /// ```
    pub fn create_texture(&mut self, image: &DecodedImage) -> Result<TextureHandle, Error> {
        self.service()?.create_texture(image)
    }

    /// Replaces the region of the size of `image` at `origin` (pixels, top left corner) of `texture`. It takes effect
    /// at once; `Ok` ⇒ the texture is `Pending` again until the next resolve, as with
    /// [`create_texture`](Self::create_texture). Several updates in one event give one
    /// [`PlatformEvent::TextureStatus`](crate::platform::PlatformEvent::TextureStatus).
    ///
    /// Errors, in which case the texture does not change:
    ///
    /// - `Error::InvalidSize`: the region is not entirely inside the texture;
    /// - `Error::InvalidHandle`: the handle was destroyed or belongs to another renderer, or the texture is `Failed`
    ///   (destroy it and create it again);
    /// - `Error::Budget`: no room in the CPU budget for the buffer that premultiplies the alpha, 1,024 operations already
    ///   pending on this texture, or the wait for the GPU took too long;
    /// - `Error::DeviceLost`: the device is lost;
    /// - `Error::Device`: the `Context` has no renderer.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::image::DecodedImage;
    /// use pavo_engine::graphics::texture::TextureHandle;
    /// use pavo_engine::platform::Context;
    ///
    /// fn mark(ctx: &mut Context, texture: TextureHandle) -> Result<(), pavo_engine::Error> {
    ///     let dot = DecodedImage::from_rgba8(1, 1, vec![0, 255, 0, 255])?;
    ///     ctx.update_texture(texture, (4, 2), &dot)
    /// }
    /// ```
    pub fn update_texture(
        &mut self,
        texture: TextureHandle,
        origin: (u32, u32),
        image: &DecodedImage,
    ) -> Result<(), Error> {
        self.service()?.update_texture(texture, origin, image)
    }

    /// Destroys `texture` in any state, including `Pending`, `Failed` and after the device was lost. The handle is dead
    /// at once, and the texture produces no more events.
    ///
    /// Its bytes stay in [`ResourceStats::gpu_bytes_held`] until the GPU has finished and the engine knows it. In a
    /// window this needs at least two frames after the destroy, and the engine does not ask for frames by itself: an
    /// idle window keeps the bytes until there are more frames or until a creation runs out of room.
    ///
    /// Errors: `Error::InvalidHandle` when the handle was destroyed or belongs to another renderer; `Error::Device`
    /// when the `Context` has no renderer.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::texture::TextureHandle;
    /// use pavo_engine::platform::Context;
    ///
    /// fn hide(ctx: &mut Context, shown: &mut Option<TextureHandle>) -> Result<(), pavo_engine::Error> {
    ///     match shown.take() {
    ///         Some(texture) => ctx.destroy_texture(texture),
    ///         None => Ok(()),
    ///     }
    /// }
    /// ```
    pub fn destroy_texture(&mut self, texture: TextureHandle) -> Result<(), Error> {
        self.service()?.destroy_texture(texture)?;
        self.commands.freed = true;
        Ok(())
    }

    /// Creates a group of quads that stays on the GPU (**Experimental**). Draw it with
    /// [`DisplayList::push_quads`](crate::display_list::DisplayList::push_quads); see [`graphics::quads`](crate::graphics::quads).
    ///
    /// It takes 28 bytes per quad from the [`ResourceBudget`] until it is destroyed. The number of quads is fixed: to add
    /// or remove some, create another group. When the GPU is lost the group is gone; create it again on
    /// [`PlatformEvent::GpuRestored`](crate::platform::PlatformEvent::GpuRestored).
    ///
    /// Errors, which change nothing: `Error::InvalidSize` for an empty slice, a number that is not finite or a negative
    /// size; `Error::Budget` when it does not fit the budget or the device; `Error::DeviceLost`;
    /// `Error::Device` when there is no renderer yet.
    ///
    /// When only the bytes of destroyed resources would make room, the call waits for the GPU, up to 10 seconds. On the web
    /// it cannot wait and returns `Error::Budget`: draw a frame, then try again in a later event.
    ///
    /// On the web `Ok` does not mean that the GPU accepted the group: the browser answers after the event has returned. Read
    /// the answer with [`quad_group_status`](Self::quad_group_status); a group that ran out of memory becomes
    /// [`QuadGroupStatus::Failed`]. The same holds for [`update_quads`](Self::update_quads),
    /// [`set_quad_colors`](Self::set_quad_colors) and [`set_quad_edges`](Self::set_quad_edges).
    pub fn create_quads(&mut self, quads: &[Quad]) -> Result<QuadGroupHandle, Error> {
        self.service()?.create_quads(quads)
    }

    /// Replaces the quads of `group` starting at index `first` (**Experimental**). Uploads only those quads.
    ///
    /// Coordinates keep the precision of the area the group covered when it was created. Errors: `Error::InvalidSize` when
    /// the range does not fit the group or a quad is not valid, `Error::InvalidHandle` for a dead or foreign handle,
    /// `Error::Budget` when the GPU does not take earlier uploads in time (never on the web), `Error::DeviceLost`;
    /// `Error::Device` when there is no renderer yet. A group that the GPU refused ([`QuadGroupStatus::Failed`], only on the
    /// web) also gives `Error::InvalidHandle`: destroy it and create it again. Ask for a
    /// frame with [`request_redraw`](Self::request_redraw) to see the change.
    pub fn update_quads(
        &mut self,
        group: QuadGroupHandle,
        first: usize,
        quads: &[Quad],
    ) -> Result<(), Error> {
        self.service()?.update_quads(group, first, quads)
    }

    /// Replaces only the colors of the quads of `group` starting at index `first` (**Experimental**): 4 bytes per quad.
    /// Errors as in [`update_quads`](Self::update_quads).
    pub fn set_quad_colors(
        &mut self,
        group: QuadGroupHandle,
        first: usize,
        colors: &[Color],
    ) -> Result<(), Error> {
        self.service()?.set_quad_colors(group, first, colors)
    }

    /// Chooses which edges of the quads of `group` get the outline, starting at index `first` (**Experimental**). See
    /// [`QuadEdges`] and [`QuadGroupPrimitive::with_outline`](crate::graphics::quads::QuadGroupPrimitive::with_outline).
    ///
    /// Quads that were never named here have all four edges, and [`update_quads`](Self::update_quads) keeps the edges. It
    /// uploads 4 bytes per quad named. The first call that leaves out an edge also takes 4 bytes for **every** quad of the
    /// group from the [`ResourceBudget`], until the group is destroyed; a group that never needs it takes nothing.
    ///
    /// Errors as in [`update_quads`](Self::update_quads), and `Error::Budget` when those bytes do not fit; an error changes
    /// no edge. On the web the call never waits for the GPU, as in [`create_quads`](Self::create_quads).
    pub fn set_quad_edges(
        &mut self,
        group: QuadGroupHandle,
        first: usize,
        edges: &[QuadEdges],
    ) -> Result<(), Error> {
        self.service()?.set_quad_edges(group, first, edges)
    }

    /// Destroys `group` (**Experimental**), also after the GPU was lost. The handle is dead at once; its bytes return to
    /// the budget when the GPU is done with it. A second call gives `Error::InvalidHandle`.
    pub fn destroy_quads(&mut self, group: QuadGroupHandle) -> Result<(), Error> {
        self.service()?.destroy_quads(group)?;
        self.commands.freed = true;
        Ok(())
    }

    /// **Experimental.** What the GPU said about `group`. Read-only. On the web this is [`QuadGroupStatus::Pending`] until
    /// the browser answers, after the event that created or changed the group has returned. No event reports the change:
    /// ask when a frame fails, or before you draw.
    ///
    /// Errors: `Error::InvalidHandle` when the handle is dead or belongs to another renderer; `Error::DeviceLost` while the
    /// GPU is lost, for any handle; `Error::Device` when this `Context` has no renderer.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::quads::{QuadGroupHandle, QuadGroupStatus};
    /// use pavo_engine::platform::Context;
    ///
    /// /// Destroys the groups that the GPU refused.
    /// fn drop_refused(ctx: &mut Context, groups: &mut Vec<QuadGroupHandle>) {
    ///     groups.retain(|&group| {
    ///         let refused = matches!(ctx.quad_group_status(group), Ok(QuadGroupStatus::Failed(_)));
    ///         if refused {
    ///             let _ = ctx.destroy_quads(group);
    ///         }
    ///         !refused
    ///     });
    /// }
    /// ```
    pub fn quad_group_status(&self, group: QuadGroupHandle) -> Result<QuadGroupStatus, Error> {
        self.reader()?.quad_group_status(group)
    }

    /// The size, bytes and status of `texture`. Read only, it resolves nothing. Errors as for
    /// [`texture_status`](Self::texture_status).
    ///
    /// ```no_run
    /// use pavo_engine::graphics::texture::TextureHandle;
    /// use pavo_engine::platform::Context;
    ///
    /// fn bytes(ctx: &Context, texture: TextureHandle) -> Result<u64, pavo_engine::Error> {
    ///     let info = ctx.texture_info(texture)?;
    ///     println!("{}x{}: {:?}", info.width, info.height, info.status);
    ///     Ok(info.bytes)
    /// }
    /// ```
    pub fn texture_info(&self, texture: TextureHandle) -> Result<TextureInfo, Error> {
        self.reader()?.texture_info(texture)
    }

    /// The status of the GPU result of `texture`. Read only: a texture created or updated in this event is always
    /// `Pending`, unless the `*_blocking` versions are used.
    ///
    /// Errors: `Error::InvalidHandle` when the handle was destroyed or belongs to another renderer; `Error::DeviceLost`
    /// when the device is lost, for every handle; `Error::Device` when the `Context` has no renderer.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::texture::{TextureHandle, TextureStatus};
    /// use pavo_engine::platform::Context;
    ///
    /// fn usable(ctx: &Context, texture: TextureHandle) -> bool {
    ///     ctx.texture_status(texture) == Ok(TextureStatus::Ready)
    /// }
    /// ```
    pub fn texture_status(&self, texture: TextureHandle) -> Result<TextureStatus, Error> {
        self.reader()?.texture_status(texture)
    }

    /// **Experimental.** Copies `mesh` to the GPU and returns its handle, to be used in an
    /// [`Object3d`](crate::graphics::Object3d). It takes effect at once, and the mesh can be drawn in this very event.
    ///
    /// The mesh lives until [`destroy_mesh`](Self::destroy_mesh) or until the GPU is lost. After
    /// [`PlatformEvent::GpuRestored`](crate::platform::PlatformEvent::GpuRestored) every old handle gives
    /// `Error::InvalidHandle`: create the meshes again there. No event reports the result; read
    /// [`mesh_status`](Self::mesh_status).
    ///
    /// The call writes the data on the calling thread, so build large meshes on another thread and send the
    /// [`MeshData`] back. When the budget is short but the bytes of destroyed meshes, textures and quad groups would cover
    /// it, the call waits for the GPU, up to 10 seconds. On the web it cannot wait and returns `Error::Budget`: draw a frame,
    /// then try again in a later event.
    ///
    /// Errors, none of which creates a mesh:
    ///
    /// - `Error::Budget`: the mesh does not fit the [`ResourceBudget`] in force, one of its buffers is larger than the
    ///   device allows, or the wait timed out;
    /// - `Error::DeviceLost`: the GPU is lost;
    /// - `Error::NoAdapter`: headless only, when this is the first call that needs a GPU and the machine has none;
    /// - `Error::Device`: this `Context` has no renderer, or the device could not be created.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::{MeshData, MeshHandle};
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Viewer {
    ///     data: MeshData,
    ///     mesh: Option<MeshHandle>,
    /// }
    ///
    /// impl App for Viewer {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             // The new GPU has none of the old meshes.
    ///             PlatformEvent::GpuRestored => self.mesh = ctx.create_mesh(&self.data).ok(),
    ///             PlatformEvent::RedrawRequested if self.mesh.is_none() => {
    ///                 self.mesh = ctx.create_mesh(&self.data).ok();
    ///             }
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    pub fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshHandle, Error> {
        self.service()?.create_mesh(mesh)
    }

    /// **Experimental.** Destroys `mesh`, whatever its status. The handle dies at once, and cells that still use it are
    /// drawn without the object.
    ///
    /// Its bytes stay in [`ResourceStats::gpu_bytes_held`] until the GPU is done with it, like those of a
    /// [destroyed texture](Self::destroy_texture). While the GPU of a window is lost the call returns `Ok`: the mesh is
    /// already gone.
    ///
    /// Errors: `Error::InvalidHandle` when the handle is dead or belongs to another renderer; `Error::Device` when this
    /// `Context` has no renderer.
    pub fn destroy_mesh(&mut self, mesh: MeshHandle) -> Result<(), Error> {
        self.service()?.destroy_mesh(mesh)?;
        self.commands.freed = true;
        Ok(())
    }

    /// **Experimental.** What the GPU said about `mesh`. Read-only. On the web this is [`MeshStatus::Pending`] until the
    /// browser answers, after the event that created the mesh has returned.
    ///
    /// Errors: `Error::InvalidHandle` when the handle is dead or belongs to another renderer; `Error::DeviceLost` while the
    /// GPU is lost, for any handle; `Error::Device` when this `Context` has no renderer.
    pub fn mesh_status(&self, mesh: MeshHandle) -> Result<MeshStatus, Error> {
        self.reader()?.mesh_status(mesh)
    }

    /// The largest side (pixels) of a texture on this device; it may be smaller than the limit of the image decoder.
    /// `None` while there is no renderer: headless only creates the renderer at the first texture creation or the first
    /// frame, and asking does not create it.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::image::DecodedImage;
    /// use pavo_engine::platform::Context;
    ///
    /// fn fits(ctx: &Context, image: &DecodedImage) -> bool {
    ///     let side = image.width().max(image.height());
    ///     ctx.max_texture_dimension().is_none_or(|max| side <= max)
    /// }
    /// ```
    pub fn max_texture_dimension(&self) -> Option<u32> {
        self.resources.as_deref()?.max_texture_dimension()
    }

    /// Native-only, blocking: [`create_texture`](Self::create_texture) and then resolves that texture at once. `Ok` ⇒
    /// the texture is `Ready`; its event still comes after `event`. It does not wait for the GPU to finish copying.
    ///
    /// Errors as for `create_texture`, plus the errors the GPU reports for this creation: out of memory ⇒
    /// `Error::Budget`, a validation error ⇒ `Error::Device`, lost device ⇒ `Error::DeviceLost`. The engine has then
    /// destroyed the texture itself; its bytes come back as with [`destroy_texture`](Self::destroy_texture), so a
    /// creation right after may have to wait for the GPU.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::image::DecodedImage;
    /// use pavo_engine::graphics::texture::TextureStatus;
    /// use pavo_engine::platform::Context;
    ///
    /// fn load(ctx: &mut Context, image: &DecodedImage) -> Result<(), pavo_engine::Error> {
    ///     let texture = ctx.create_texture_blocking(image)?;
    ///     assert_eq!(ctx.texture_status(texture)?, TextureStatus::Ready);
    ///     Ok(())
    /// }
    /// ```
    #[cfg(not(target_arch = "wasm32"))]
    pub fn create_texture_blocking(
        &mut self,
        image: &DecodedImage,
    ) -> Result<TextureHandle, Error> {
        self.service()?.create_texture_blocking(image)
    }

    /// Native-only, blocking: [`update_texture`](Self::update_texture) and then resolves at once every pending
    /// operation of `texture` only. `Ok` ⇒ the texture is `Ready`. It does not wait for the GPU to finish copying.
    ///
    /// There are two kinds of errors, and the error type does **not** tell them apart (for example `Error::Budget` can
    /// mean more than 1,024 pending operations or the GPU out of memory):
    ///
    /// - the call is refused, as with `update_texture`: the texture does not change;
    /// - the GPU reports an error after the call was accepted (out of memory ⇒ `Error::Budget`, a validation error ⇒
    ///   `Error::Device`, lost device ⇒ `Error::DeviceLost`): it cannot be undone, the texture becomes `Failed`. The
    ///   error is that of the **first** failed operation still pending, so it may belong to an earlier `update_texture`
    ///   although this write succeeded.
    ///
    /// After an `Err`, call [`texture_status`](Self::texture_status): if it is `Failed`, destroy the texture and create
    /// it again.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::image::DecodedImage;
    /// use pavo_engine::graphics::texture::{TextureHandle, TextureStatus};
    /// use pavo_engine::platform::Context;
    ///
    /// fn replace(ctx: &mut Context, texture: TextureHandle, image: &DecodedImage) {
    ///     if let Err(e) = ctx.update_texture_blocking(texture, (0, 0), image) {
    ///         eprintln!("cập nhật lỗi: {e}");
    ///         if let Ok(TextureStatus::Failed(_)) = ctx.texture_status(texture) {
    ///             let _ = ctx.destroy_texture(texture);
    ///         }
    ///     }
    /// }
    /// ```
    #[cfg(not(target_arch = "wasm32"))]
    pub fn update_texture_blocking(
        &mut self,
        texture: TextureHandle,
        origin: (u32, u32),
        image: &DecodedImage,
    ) -> Result<(), Error> {
        self.service()?
            .update_texture_blocking(texture, origin, image)
    }

    /// The numbers of the LAST frame attempt that has FINISHED (a snapshot taken when this event started; see
    /// [`FrameStats`]). In `RedrawRequested` that is the attempt before the one that is running. If there has been no
    /// attempt, it is `FrameStats::default()` (`frame_attempt_id == 0`). The engine keeps no history: for p50/p95/p99,
    /// read it at every event, collect the values and then use [`crate::profile::FrameReport`] (records with a repeated
    /// id are dropped).
    ///
    /// Window, headless: each `RedrawRequested` is one attempt.
    pub fn frame_stats(&self) -> FrameStats {
        self.frame_stats
    }

    /// The id of the frame attempt that is running: `Some` ONLY in `RedrawRequested` (the attempt starts before the
    /// application is called), `None` in every other event. A UI records exactly this number to match its own numbers
    /// with the `FrameStats` of the engine; do not derive the id yourself (no `+ 1` from `frame_stats()`), because an
    /// attempt may be dropped, fail or be retried without a present (ADR 0017, decision 14.1).
    pub fn frame_attempt_id(&self) -> Option<u64> {
        self.frame_attempt
    }

    /// Sets the measuring level of the profiler (see [`ProfileLevel`]). A deferred command: applied from the NEXT frame
    /// attempt; the last call in an event wins. The default is `ProfileLevel::Counters`.
    pub fn set_profile_level(&mut self, level: ProfileLevel) {
        self.commands.profile_level = Some(level);
    }

    /// Exits the loop.
    pub fn exit(&mut self) {
        self.commands.exit = true;
    }

    /// Sets the display list of the current frame (drawn over the clear colour, black by default). Contract: a present
    /// only happens in `RedrawRequested`, at the end of the handling of that event; the last call wins; if neither
    /// `draw` nor `clear` is called, the previous frame is kept. A call in another event does not present but schedules
    /// a `RedrawRequested` itself.
    pub fn draw(&mut self, list: DisplayList) {
        self.commands.list = Some(list);
    }

    /// Clears the current frame with `color` and presents it; the same contract as [`Context::draw`].
    pub fn clear(&mut self, color: Color) {
        self.commands.clear = Some(color);
    }

    /// Sets the shape of the mouse pointer.
    pub fn set_cursor(&mut self, icon: CursorIcon) {
        self.commands.cursor = Some(icon);
    }

    /// Changes the window title after `event` returns; the last call in an event wins. The engine only calls the
    /// operating system when the title differs from the one applied before, so setting the same string again makes no
    /// further call to the operating system; the cost of filtering on each call is bounded (see below) and does not
    /// grow with the length of the string.
    ///
    /// The title may come from an untrusted source (for example an OSC string of a program running in a terminal), so
    /// the engine filters it before applying it: it DROPS every control character (C0 and C1, including `\x1b`, `\n`,
    /// `\r`, `\t`, DEL), the line and paragraph separators U+2028/2029 and the bidirectional formatting characters
    /// (U+061C, U+200E, U+200F, U+202A..202E, U+2066..2069); then it cuts to at most 1024 Unicode characters at a
    /// grapheme boundary (a cluster that the cut would split is dropped whole). Vietnamese text with diacritics, emoji
    /// and ZWJ are kept. The cost is bounded: only the first 8192 input characters are looked at (filtered characters
    /// included), the rest is dropped; the string is not copied.
    ///
    /// Headless: does NOTHING (there is no window); it is valid to call.
    pub fn set_title(&mut self, title: impl AsRef<str>) {
        self.commands.title = Some(sanitize_title(title.as_ref()));
    }

    /// Sends a command to the window of the event being handled (drag, minimize, bring back, maximize, system menu; see
    /// [`WindowCommand`]). **Experimental.**
    ///
    /// A deferred command: applied after `event` returns; the last call in an event wins. It does nothing if the
    /// application called `exit` in the same event, there is no window yet, it runs headless, or the platform does not
    /// support the command. [`WindowCommand::Hide`] where [`can_hide_window`](Self::can_hide_window) is `false` does not count as
    /// a call.
    pub fn window_command(&mut self, command: WindowCommand) {
        if command == WindowCommand::Hide && !self.hideable {
            return;
        }
        self.commands.window = Some(command);
    }

    /// Reports the area (dp, origin at the top left corner of the window) of the cursor or the input field, so that the
    /// operating system can put the IME candidate window next to it. It is converted to physical pixels exactly once,
    /// at the platform boundary. Call it again every time the cursor moves; the last call in an event wins.
    ///
    /// Headless: does NOTHING (there is no IME); it is valid to call, only the argument is checked. Gives
    /// `Error::InvalidSize` if a coordinate is not finite or the size is negative (nothing is applied).
    pub fn set_ime_cursor_area(&mut self, area: Rect) -> Result<(), Error> {
        let finite = [
            area.origin.x,
            area.origin.y,
            area.size.width,
            area.size.height,
        ]
        .iter()
        .all(|v| v.is_finite());
        if !finite || area.size.width < 0.0 || area.size.height < 0.0 {
            return Err(Error::InvalidSize(format!(
                "IME cursor area must be finite with non-negative size: {area:?}"
            )));
        }
        self.commands.ime_area = Some(area);
        Ok(())
    }

    /// Turns the IME (input method) of the window on or off. A deferred command: it takes effect after `App::event`
    /// returns, the last call in an event wins, and the engine only tells the operating system when the value really
    /// changes. If it is not called, the value stays.
    ///
    /// The default when the window opens is `true` (IME on). Turn the IME off when there is no input field, so that the
    /// input method does not swallow shortcuts; turn it on again when an input field gets focus. While the IME is off,
    /// character keys reach the application through `PlatformEvent::Key` and `PlatformEvent::TextInput`, with no
    /// `ImePreedit`.
    ///
    /// What happens when the IME is turned off in the middle of composing (whether `ImeDisabled` is sent, whether an
    /// unfinished composition is committed) has not been checked; see the list of manual checks in section 9 of
    /// `docs/SDK.md`.
    ///
    /// Headless: does NOTHING (there is no IME); it is valid to call.
    pub fn set_ime_allowed(&mut self, allowed: bool) {
        self.commands.ime_allowed = Some(allowed);
    }

    /// Writes `text` to the system clipboard after `App::event` returns (a deferred command); the last call in an event
    /// wins. It is applied only when the window has focus (by the last `FocusChanged`; before any `FocusChanged` the
    /// window counts as focused); without focus the command is dropped. Write errors of the operating system are not
    /// reported.
    ///
    /// Gives `ClipboardError::TooLarge` at once (synchronously) if `text` is longer than
    /// [`MAX_CLIPBOARD_TEXT_BYTES`](crate::clipboard::MAX_CLIPBOARD_TEXT_BYTES) bytes; a valid write command set
    /// earlier in the same event then stays. A write followed by a read request in the same event reads back the text
    /// just written ONLY IF the operating system writes it successfully. If the operating system refuses the write (the
    /// error is not reported) and the read request qualifies (a `Key`/`PointerButton` gesture and a focused window),
    /// the read returns the content of the clipboard at that moment, which may be the old content. If the write is
    /// dropped for lack of focus, a read request of the same event does not qualify either (the same focus gate): the
    /// result is `Err(NotAllowed)`, the old content is not seen. The engine does not log the clipboard content.
    ///
    /// Headless: writes to the in-memory clipboard of the run (always counted as focused); the system clipboard is not
    /// touched.
    pub fn set_clipboard_text(&mut self, text: impl Into<String>) -> Result<(), ClipboardError> {
        let text = text.into();
        check_text_len(text.len())?;
        self.commands.clipboard_write = Some(PendingWrite(text));
        Ok(())
    }

    /// Asks to read the text in the clipboard. The result comes as `PlatformEvent::ClipboardText` right after the
    /// current event returns and the commands are applied, before any later input or timer event, and (when the current
    /// event is a `RedrawRequested` that has a `Frame`) BEFORE the `Frame` of that same frame. Several calls in one
    /// event still give one result.
    ///
    /// Order: replies always come in the order of the requests. A reply carries no request id, so the application
    /// relies on this order only: if both the `RedrawRequested` callback and the `Frame` callback ask to read, it
    /// receives in turn `ClipboardText` (of `RedrawRequested`), `Frame`, `ClipboardText` (of `Frame`). Once the
    /// application calls `exit` it receives no more events, pending replies included.
    ///
    /// Privacy gate: the clipboard is only read when the request is sent while a `PlatformEvent::Key` or
    /// `PlatformEvent::PointerButton` (press or release) is handled AND the window has focus; otherwise the result is
    /// `Err(ClipboardError::NotAllowed)` and the clipboard is not read. For example, pasting with a shortcut or the
    /// middle mouse button is allowed; a read from a timer, from `TextInput` or a request with no gesture (OSC 52) is
    /// refused. A call made while `ClipboardText` itself is handled is ignored and gives no result (to avoid an endless
    /// loop; that is not a gesture, so the result would always be `NotAllowed` anyway).
    ///
    /// Result: `Ok(text)` (not empty, at most `MAX_CLIPBOARD_TEXT_BYTES` bytes, byte for byte as the clipboard returns
    /// it); `Err(NotText)` if the clipboard has no text or the text is empty; `Err(TooLarge { len })` if it is over the
    /// limit (the content is dropped); `Err(Unavailable)`/`Err(Os(..))` on an operating system error. The read
    /// currently runs synchronously on the loop thread: a very large clipboard may slow down a frame.
    ///
    /// What the limit covers: on Linux and Windows a text above
    /// [`MAX_CLIPBOARD_TEXT_BYTES`](crate::clipboard::MAX_CLIPBOARD_TEXT_BYTES) is refused before the engine copies it
    /// (Windows itself may already have brought it into the process). On macOS the limit is only on the data HANDED TO
    /// THE APPLICATION, not on how much the backend (`arboard`) reads or allocates: the engine receives the whole string
    /// and only then compares the length and drops it if it is over. That cost has not been measured.
    ///
    /// On Linux the text comes through Wayland when the compositor has the protocol `ext-data-control-v1` or the older
    /// `zwlr_data_control_manager_v1`, otherwise through X11 or XWayland; without all of them the answer is
    /// `Err(Unavailable)`. Through Wayland the read stops after about 4 seconds in which the other application sends
    /// nothing; through X11 it waits that long for each text format. It takes 24 seconds at most.
    ///
    /// Headless: reads the in-memory clipboard of the run (empty at the start: `Err(NotText)`), with the same gesture
    /// gate (events from `InputScript`), always counted as focused.
    ///
    /// ```no_run
    /// use pavo_engine::input::{ButtonState, Key};
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Terminal;
    ///
    /// impl App for Terminal {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             PlatformEvent::Key { key: Key::Character(c), state: ButtonState::Pressed, modifiers, .. }
    ///                 if modifiers.ctrl && modifiers.shift =>
    ///             {
    ///                 match c.as_str() {
    ///                     "C" | "c" => {
    ///                         if let Err(error) = ctx.set_clipboard_text("vùng chọn") {
    ///                             eprintln!("không chép được: {error}");
    ///                         }
    ///                     }
    ///                     "V" | "v" => ctx.request_clipboard_text(),
    ///                     _ => {}
    ///                 }
    ///             }
    ///             PlatformEvent::ClipboardText(Ok(text)) => println!("dán {} byte", text.len()),
    ///             PlatformEvent::ClipboardText(Err(error)) => eprintln!("không dán được: {error}"),
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    pub fn request_clipboard_text(&mut self) {
        self.commands.clipboard_read = true;
    }

    /// **Experimental.** Asks for the files copied in a file manager. The answer is
    /// [`PlatformEvent::ClipboardFiles`](crate::platform::PlatformEvent::ClipboardFiles), right after the current event.
    ///
    /// The rules are those of [`request_clipboard_text`](Self::request_clipboard_text): the clipboard is only read while
    /// handling a `Key` or `PointerButton` event of a focused window, otherwise the answer is `Err(NotAllowed)`. A request made
    /// while handling `ClipboardText` or `ClipboardFiles` is ignored, so to accept both kinds, ask for both in the same event:
    /// the text answer comes first.
    ///
    /// `Ok` is never empty; no files gives `Err(NoFiles)`. The clipboard does not tell a copy from a cut, so never delete the
    /// originals. The length of the list is not limited. Works on Windows, macOS and X11; a Wayland window reads through
    /// XWayland. The web, Android and iOS give `Err(Unavailable)`, headless `Err(NoFiles)`. Not yet checked with a real file
    /// manager.
    ///
    /// The read blocks the event loop. On X11 (and XWayland) it waits up to about 4 seconds when the application that owns the
    /// clipboard does not answer, and longer while a long list still arrives. Asking for the text in the same event adds the
    /// wait for the text, which can be longer because several text formats are tried in turn.
    ///
    /// On Linux some files can be missing from the list without an error: those whose name is not valid UTF-8, and those given
    /// with a host name (`file://host/...`). If no file is left, the answer is `Err(NoFiles)`.
    ///
    /// ```
    /// use pavo_engine::input::{ButtonState, Key};
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Viewer;
    /// impl App for Viewer {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             PlatformEvent::Key { key: Key::Character(c), state: ButtonState::Pressed, modifiers, .. }
    ///                 if modifiers.ctrl && c.eq_ignore_ascii_case("v") =>
    ///             {
    ///                 ctx.request_clipboard_files();
    ///             }
    ///             PlatformEvent::ClipboardFiles(Ok(paths)) => println!("{} files", paths.len()),
    ///             PlatformEvent::ClipboardFiles(Err(error)) => eprintln!("cannot paste: {error}"),
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    pub fn request_clipboard_files(&mut self) {
        self.commands.clipboard_files = true;
    }

    /// **Experimental.** Asks for the image on the clipboard, for example a screenshot. The answer is
    /// [`PlatformEvent::ClipboardImage`](crate::platform::PlatformEvent::ClipboardImage). It works on Windows,
    /// Linux and macOS; the web, Android and iOS give `Err(Unavailable)`, headless `Err(NoImage)`.
    ///
    /// The rules are those of [`request_clipboard_text`](Self::request_clipboard_text): the clipboard is only read while
    /// handling a `Key` or `PointerButton` event of a focused window, otherwise the answer is `Err(NotAllowed)`. A request made
    /// while handling an answer of the clipboard is ignored.
    ///
    /// **An image arrives later**, after other events, because it is decoded on another thread. A refusal (`NotAllowed`,
    /// `NoImage`, `Unavailable`, too many bytes) comes right after the current event, after the text and the files if those were
    /// asked for too; on Linux only `NotAllowed` does, and every other answer arrives later.
    ///
    /// **One image at a time**, so a held Ctrl+V does not pile up copies. A request is accepted when its answer is going to
    /// arrive later: on Windows and macOS once the data has been copied, on Linux every request that is not refused with
    /// `NotAllowed`, also one that will find no image. Until that answer has arrived, a new request is ignored: nothing is
    /// read, its `limits` are dropped and **no event answers it**, not even `NotAllowed`. `ClipboardImage` does not say which
    /// request it answers: it is the accepted one, read with its limits. So do not count on one answer for each call.
    /// Several requests in one event are one request, with the limits of the last. A refusal that comes right away does not
    /// hold back the next request; so neither does anything on the web, Android, iOS or headless.
    ///
    /// On Windows the engine reads the registered format `PNG` first, then `CF_DIBV5`, which Windows makes from any other bitmap. A bitmap
    /// must have 16, 24 or 32 bits per pixel without compression. If its alpha is zero everywhere, it is taken as opaque.
    /// On Linux and macOS it reads PNG and nothing else. Colour profiles are ignored.
    ///
    /// `limits` bounds the image. The engine refuses data over `max_decoded_bytes` (plus 64 KiB for headers) and images over the
    /// limits with `Err(Image(Error::Budget))`. It asks for the size of the data before it copies anything; where the system
    /// does not know the size (Wayland, and large images on X11) it stops copying at the limit. While an
    /// image is decoded, the copied data and the pixels are both in memory. A texture has its own limit: see
    /// [`max_texture_dimension`](Self::max_texture_dimension).
    ///
    /// On Windows and macOS, copying blocks the event loop. If the application that owns the clipboard makes the image only when
    /// asked and does not respond, the system decides how long that takes. On Linux the event loop never waits: another thread reads the
    /// image, and gives up with `Err(Os)` when the other application sends nothing for 10 seconds, has not finished after 30, or
    /// closes in the middle.
    ///
    /// In a Wayland session the engine uses the protocol `ext-data-control-v1`. A compositor without it (GNOME) is asked through
    /// XWayland; without that too, the answer is `Err(Unavailable)`. Some compositors show the clipboard to XWayland only while
    /// an X11 window has the focus, and then the answer is `Err(NoImage)`.
    ///
    /// ```no_run
    /// use pavo_engine::graphics::image::DecodeLimits;
    /// use pavo_engine::input::{ButtonState, Key};
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Canvas;
    /// impl App for Canvas {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             PlatformEvent::Key { key: Key::Character(c), state: ButtonState::Pressed, modifiers, .. }
    ///                 if modifiers.ctrl && c.eq_ignore_ascii_case("v") =>
    ///             {
    ///                 ctx.request_clipboard_image(DecodeLimits::default());
    ///             }
    ///             PlatformEvent::ClipboardImage(Ok(image)) => match ctx.create_texture(&image) {
    ///                 Ok(_texture) => ctx.request_redraw(),
    ///                 Err(error) => eprintln!("cannot show the image: {error}"),
    ///             },
    ///             PlatformEvent::ClipboardImage(Err(error)) => eprintln!("cannot paste: {error}"),
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    pub fn request_clipboard_image(&mut self, limits: DecodeLimits) {
        if !self.image_pending {
            self.commands.clipboard_image = Some(limits);
        }
    }

    /// **Experimental.** Opens a file dialog of the operating system in front of this window, after the current event. Needs the
    /// Cargo feature `file-dialog`.
    ///
    /// `true`: the dialog will open, and exactly one [`PlatformEvent::FileDialogClosed`](crate::platform::PlatformEvent::FileDialogClosed)
    /// follows when it closes. `false`: nothing opens and no event follows, because a dialog is already open or requested, or
    /// because there is no window that can show one (headless, web, Android, iOS). Calling [`exit`](Self::exit) in the same event
    /// cancels the dialog.
    ///
    /// The event loop keeps running while the dialog is open: timers, frames and [`Proxy::wake`] still arrive. The system blocks
    /// input to the window until the dialog closes. If the application exits first, the answer is lost.
    ///
    /// The answer is the chosen paths, [`FileDialogError::Cancelled`](crate::runtime::file_dialog::FileDialogError::Cancelled) or
    /// [`FileDialogError::Failed`](crate::runtime::file_dialog::FileDialogError::Failed). Windows and Linux say which of the two it
    /// is. On macOS they look the same to the engine, which tells them apart by time: an answer within a tenth of a second,
    /// sooner than a user can give one, is a failure, and a later one is reported as `Cancelled`. On Linux the dialog comes from
    /// the desktop portal, or from `zenity` if there is no portal; with neither, it fails. On Wayland it is attached to this
    /// window only if the compositor has the protocol `xdg-foreign`; otherwise, and with `zenity`, the window still takes input. Not yet
    /// checked on a real Linux desktop or on macOS.
    ///
    /// ```no_run
    /// use pavo_engine::file_dialog::{FileDialog, FileDialogError};
    /// use pavo_engine::input::{ButtonState, Key};
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Editor;
    /// impl App for Editor {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             PlatformEvent::Key { key: Key::Character(c), state: ButtonState::Pressed, modifiers, .. }
    ///                 if modifiers.ctrl && c.eq_ignore_ascii_case("o") =>
    ///             {
    ///                 let dialog = FileDialog::open_file().with_filter("Text", &["txt", "md"]);
    ///                 if !ctx.open_file_dialog(dialog) {
    ///                     eprintln!("a dialog is already open");
    ///                 }
    ///             }
    ///             PlatformEvent::FileDialogClosed(Ok(paths)) => println!("open {}", paths[0].display()),
    ///             PlatformEvent::FileDialogClosed(Err(FileDialogError::Cancelled)) => {}
    ///             PlatformEvent::FileDialogClosed(Err(error)) => eprintln!("{error}"),
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    #[cfg(feature = "file-dialog")]
    pub fn open_file_dialog(&mut self, dialog: crate::runtime::file_dialog::FileDialog) -> bool {
        let accepted = self.dialog_ready && self.commands.file_dialog.is_none();
        if accepted {
            self.commands.file_dialog = Some(dialog);
        }
        accepted
    }

    /// **Experimental.** Opens the file at `path` in the application that the system uses for it, after the current event, as if the user
    /// had opened it in the file manager. Needs the Cargo feature `open-file`.
    ///
    /// # Security
    ///
    /// **Opening a program runs it.** On Windows this call starts `.exe`, `.bat`, `.cmd`, `.msi`, `.lnk`, `.js` and every other kind that
    /// a double click starts, and other systems have such kinds too, for example scripts and `.desktop` files or installers. The
    /// engine does **not** look at the kind of the file. The application must decide which kinds it opens, best with a list of allowed
    /// extensions, and must not pass a path that it cannot trust, for example one from a document, a message, an archive or the network.
    /// Do not rely on a list of dangerous extensions: no such list is complete.
    ///
    /// **The extension does not always decide.** Windows goes by it, but Linux desktops also look at the content, and some look at nothing
    /// else: there a `film.mp4` that holds a web page opens in the browser, and one that holds a Java archive can run. An extension in
    /// the list is therefore no reason to trust a file from a stranger. A symbolic link can have another extension than its target.
    ///
    /// # Answer
    ///
    /// `Ok(())`: the request is taken, and exactly one [`PlatformEvent::FileOpened`](crate::platform::PlatformEvent::FileOpened) with the
    /// same path follows. `Err`: nothing happens and no event follows.
    /// [`Unsupported`](crate::runtime::open_file::OpenFileError::Unsupported) is for headless, the web, Android, iOS and other systems;
    /// [`Busy`](crate::runtime::open_file::OpenFileError::Busy) is for a ninth request while eight files and links are being opened. Calling
    /// [`exit`](Self::exit) in the same event drops the request, and if the application exits before the answer, the file may not open.
    ///
    /// `path` is the path of an existing file. A relative one starts at the current directory of the process. An address such as
    /// `https://...` is taken as the name of a file, so the answer is
    /// [`NotFound`](crate::runtime::open_file::OpenFileError::NotFound); a folder is refused. There are no arguments.
    ///
    /// The event loop never waits: the disk, the system and its questions to the user are on another thread.
    ///
    /// | System | How | Note |
    /// |---|---|---|
    /// | Windows | `ShellExecuteExW`, default action of the file | The folder of the file is the working directory, unless it is very long. A name that the shell takes for another one gives `Failed`: a file or a folder whose name ends in a dot or a space, and with `\\?\` also the name of a device. Windows may ask the user which application to use, or whether to trust the file |
    /// | Linux | The program `xdg-open` | If it still runs after five seconds, the file counts as opened. A path with a line break or a backslash gives `Failed`, because `xdg-open` can take it for another file |
    /// | macOS | The program `/usr/bin/open` | Not yet run on a Mac |
    ///
    /// ```no_run
    /// use std::path::Path;
    ///
    /// use pavo_engine::input::{ButtonState, Key};
    /// use pavo_engine::open_file::OpenFileError;
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// /// Only kinds that the application knows to be documents, never programs.
    /// fn may_open(path: &Path) -> bool {
    ///     let kind = path.extension().and_then(|kind| kind.to_str());
    ///     kind.is_some_and(|kind| ["mp4", "mp3", "pdf"].contains(&kind.to_ascii_lowercase().as_str()))
    /// }
    ///
    /// struct Viewer;
    /// impl App for Viewer {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             PlatformEvent::Key { key: Key::Character(c), state: ButtonState::Pressed, .. } if c == "o" => {
    ///                 let film = Path::new("film.mp4");
    ///                 if may_open(film)
    ///                     && let Err(error) = ctx.open_with_default_app(film)
    ///                 {
    ///                     eprintln!("{error}");
    ///                 }
    ///             }
    ///             PlatformEvent::FileOpened { result: Err(OpenFileError::NoApplication), .. } => {
    ///                 eprintln!("install a player first");
    ///             }
    ///             PlatformEvent::FileOpened { result: Err(error), .. } => eprintln!("{error}"),
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    #[cfg(feature = "open-file")]
    pub fn open_with_default_app(
        &mut self,
        path: impl Into<std::path::PathBuf>,
    ) -> Result<(), crate::runtime::open_file::OpenFileError> {
        use crate::runtime::open_file::OpenFileError;

        let slots = self.open_slots.ok_or(OpenFileError::Unsupported)?;
        if self.commands.openings() >= slots {
            return Err(OpenFileError::Busy);
        }
        self.commands.open_files.push(path.into());
        Ok(())
    }

    /// **Experimental.** Opens `url` in the browser of the user, after the current event. Needs the Cargo feature `open-file`.
    ///
    /// Only links that start with `http://` or `https://` are opened, so a link from a text that you do not trust cannot open a file, run
    /// a program or reach another application by an address of its own. A link with a character that no address contains, or with a
    /// user name as in `https://bank.example@other.example/`, is refused and not repaired: [`check_link`](crate::runtime::open_file::check_link) has the rules. The engine opens a link only when the application
    /// calls this function.
    ///
    /// **The page can still be a bad one.** Call it when the user pressed the link, not when a text arrives, and show the whole target if the
    /// text comes from a stranger: what a link says and where it leads are two things.
    ///
    /// # Answer
    ///
    /// `Ok(())`: the request is taken, and exactly one [`PlatformEvent::LinkOpened`](crate::platform::PlatformEvent::LinkOpened) with the
    /// same link follows. `Err`: nothing happens and no event follows. A link that breaks the rules is refused on every system, also
    /// headless. [`Unsupported`](crate::runtime::open_file::OpenLinkError::Unsupported) is for headless, the web, Android, iOS and other
    /// systems; [`Busy`](crate::runtime::open_file::OpenLinkError::Busy) is for a ninth request while eight files and links are being opened.
    /// Calling [`exit`](Self::exit) in the same event drops the request, and if the application exits before the answer, the page may not
    /// open.
    ///
    /// The event loop never waits. The system gets the link as it is, through what
    /// [`open_with_default_app`](Self::open_with_default_app) uses: `ShellExecuteExW` on Windows, `xdg-open` on Linux and `/usr/bin/open` on
    /// macOS. The user or the system can have chosen another application than a browser for web addresses or for some of them, and that
    /// one opens then. Not yet tried with a real browser on any system.
    ///
    /// ```no_run
    /// use pavo_engine::input::{ButtonState, Key};
    /// use pavo_engine::open_file::OpenLinkError;
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// struct Help;
    /// impl App for Help {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         match event {
    ///             PlatformEvent::Key { key: Key::Character(c), state: ButtonState::Pressed, .. } if c == "h" => {
    ///                 if let Err(error) = ctx.open_in_browser("https://example.com/help") {
    ///                     eprintln!("{error}");
    ///                 }
    ///             }
    ///             PlatformEvent::LinkOpened { result: Err(OpenLinkError::NoApplication), .. } => {
    ///                 eprintln!("install a browser first");
    ///             }
    ///             PlatformEvent::LinkOpened { result: Err(error), .. } => eprintln!("{error}"),
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    ///
    /// # Errors
    ///
    /// Those of [`check_link`](crate::runtime::open_file::check_link), then `Unsupported` and `Busy`.
    #[cfg(feature = "open-file")]
    pub fn open_in_browser(
        &mut self,
        url: impl Into<String>,
    ) -> Result<(), crate::runtime::open_file::OpenLinkError> {
        use crate::runtime::open_file::{OpenLinkError, check_link};

        let url = url.into();
        check_link(&url)?;
        let slots = self.open_slots.ok_or(OpenLinkError::Unsupported)?;
        if self.commands.openings() >= slots {
            return Err(OpenLinkError::Busy);
        }
        self.commands.open_links.push(url);
        Ok(())
    }

    /// The size (dp) of `text` when laid out with `style`; 0 in both directions with an invalid font size (0, negative, NaN,
    /// infinite) or without any font.
    pub fn measure_text(&mut self, text: &str, style: &TextStyle) -> Size {
        self.text.measure(text, style)
    }

    /// Experimental: lays out `text` with `spans`, in dp, with the fonts that draw it. Use it to measure a
    /// [`TextPrimitive`](crate::display_list::TextPrimitive) that has spans: [`TextLayout::size`],
    /// [`TextLayout::caret_rect`] and [`TextLayout::hit_test`] follow the size, weight, style and family
    /// of every span. Errors are those of [`TextSystem::layout_text`].
    ///
    /// ```
    /// use pavo_engine::platform::Context;
    /// use pavo_engine::text::{FontFamily, Span, TextLayoutError, TextStyle};
    ///
    /// fn paragraph_width(ctx: &mut Context) -> Result<f32, TextLayoutError> {
    ///     let code = Span::new(4..14).with_family(FontFamily::Monospace);
    ///     let layout = ctx.layout_text("Run cargo test first.", &TextStyle::new(16.0), &[code])?;
    ///     Ok(layout.size().width)
    /// }
    /// ```
    pub fn layout_text(
        &mut self,
        text: &str,
        style: &TextStyle,
        spans: &[Span],
    ) -> Result<TextLayout, TextLayoutError> {
        self.text.layout_text(text, style, spans)
    }

    /// Loads a font from memory (TTF/OTF/TTC) into the text system of the loop itself: the returned `FontId` can be
    /// used in any `TextStyle`/`DisplayList` of the same run. It takes effect at once, like [`Context::cancel_timer`].
    /// Call it at the first event: each load clears the layout cache, so strings have to be laid out again at the next
    /// frame.
    ///
    /// A loaded font does NOT become a generic family by itself on the window/headless path (the system has system
    /// fonts): call [`Context::set_generic`] if you want that. There is no API to remove a font; it lives until the run
    /// ends. The font bytes count towards a separate font budget (see `TextSystem::set_font_byte_budget`), not towards
    /// `ResourceBudget`. Gives `Error::Font` if the data contains no usable face, `Error::Budget` if the budget or the
    /// maximum number of fonts is exceeded.
    pub fn load_font(&mut self, font_data: Vec<u8>) -> Result<FontId, Error> {
        self.text.load_font(font_data)
    }

    /// The `FontId` of a loaded font (or one requested with [`Context::system_font`]) with the family name `name`,
    /// matched exactly. It does not search system fonts that have no id yet. When a font loaded by the application and
    /// a system font have the same name, the application font wins (see `TextSystem::font_by_name`).
    pub fn font_by_name(&self, name: &str) -> Option<FontId> {
        self.text.font_by_name(name)
    }

    /// Finds a font of the operating system by family name (for example `"Cascadia Mono"`, `"Consolas"`) and gives it a
    /// `FontId`. It uses none of the font byte budget; calling again with the same name returns the same id; generic
    /// families do not change. `None` if the machine does not have that font, or if `MAX_FONTS` is reached and the face
    /// has no id yet. When `MAX_FONTS` is reached, a face that already has an id can still be looked up, also through
    /// another family name of that face. Details: `TextSystem::system_font`.
    ///
    /// Headless uses `TextSystem::new()` (the fonts of the machine), so it also finds system fonts, but the result
    /// depends on the machine.
    ///
    /// `App::event` returns `()`, so `?` cannot be used directly: put the part that can fail in a helper function that
    /// returns `Result` and handle the error in the callback.
    ///
    /// ```no_run
    /// use pavo_engine::platform::{Context, PlatformEvent};
    /// use pavo_engine::text::FontFamily;
    ///
    /// // Use a monospace font that exists on the machine as `Monospace`.
    /// fn pick_monospace(ctx: &mut Context) -> Result<(), pavo_engine::Error> {
    ///     if let Some(id) = ctx.system_font("Cascadia Mono").or_else(|| ctx.system_font("Consolas")) {
    ///         ctx.set_generic(FontFamily::Monospace, id)?;
    ///     }
    ///     Ok(())
    /// }
    ///
    /// // Called at the first event of `App::event` (which returns `()`): the error is handled here.
    /// fn on_first_event(_event: PlatformEvent, ctx: &mut Context) {
    ///     if let Err(error) = pick_monospace(ctx) {
    ///         eprintln!("không đặt được font đơn cách: {error}");
    ///     }
    /// }
    /// ```
    pub fn system_font(&mut self, family_name: &str) -> Option<FontId> {
        self.text.system_font(family_name)
    }

    /// Experimental: the font families that text can use now, sorted by name: those of the operating system and those loaded
    /// with [`Context::load_font`]. For a font picker. On the web there are only the loaded ones. It reads what was found
    /// when the loop started, so it opens no file and does not see a font installed later. Details:
    /// `TextSystem::font_families`.
    ///
    /// ```
    /// use pavo_engine::platform::Context;
    /// use pavo_engine::text::{FontFamily, TextStyle};
    ///
    /// fn code_style(ctx: &mut Context, saved: &str) -> TextStyle {
    ///     let font = ctx.find_font(saved);
    ///     TextStyle::new(14.0).with_family(font.map_or(FontFamily::Monospace, FontFamily::Font))
    /// }
    ///
    /// fn monospace_names(ctx: &Context) -> Vec<String> {
    ///     let families = ctx.font_families().into_iter();
    ///     families.filter(|f| f.monospace).map(|f| f.name).collect()
    /// }
    /// ```
    pub fn font_families(&self) -> Vec<FontFamilyInfo> {
        self.text.font_families()
    }

    /// Experimental: the font of the family `name`, as [`Context::font_families`] lists it: its regular face or the
    /// closest one, and of two equally close ones that of a font loaded by the application. `None` if there is no such family, or if `MAX_FONTS` is reached and the
    /// font has no id yet. Changes no text by itself. Details: `TextSystem::find_font`.
    pub fn find_font(&mut self, name: &str) -> Option<FontId> {
        self.text.find_font(name)
    }

    /// `Some(true)` if the font `id` declares itself monospace; `None` if `id` is unknown. Details:
    /// `TextSystem::is_monospace`.
    pub fn is_monospace(&self, id: FontId) -> Option<bool> {
        self.text.is_monospace(id)
    }

    /// Assigns a generic family (`SansSerif`, `Serif`, `Monospace`) to a font that already has a `FontId`. It takes
    /// effect at once and clears the layout cache. Fails if `family` is not generic or `font` is unknown.
    pub fn set_generic(&mut self, family: FontFamily, font: FontId) -> Result<(), Error> {
        self.text.set_generic(family, font)
    }

    /// Sets the font configuration (fallback list and mode). Fails if there is an unknown `FontId` (the old
    /// configuration stays). It takes effect at once.
    pub fn set_font_config(&mut self, config: FontConfig) -> Result<(), Error> {
        self.text.set_font_config(config)
    }

    /// The text generation: an OPAQUE value that is only for equal/not-equal comparison and never decreases. Read in
    /// O(1), with no allocation, cheap to read every frame. It only has a meaning when compared with a value read
    /// earlier from the SAME text system (the same run). There is NO promise that the first value is 0 or any other
    /// baseline: building the text system may already have increased it (for example on Windows `TextSystem::new`
    /// assigns the default generic families from the system fonts; `with_font_data` assigns the generics to the first
    /// font), so the first value the application sees may differ between platforms. Do not save it to disk, do not
    /// compare it between two runs or two text systems.
    ///
    /// A UI uses it as one part of the cache key of layout and text drawing (ADR 0017, decision 3.4, K6): if the value
    /// differs from the one recorded, the result of measuring, laying out or drawing text may have changed and the
    /// cache must be dropped. ONLY compare for equal/not equal; do not infer "how much changed" from the difference of
    /// two values, and do not infer "how many times it changed".
    ///
    /// It increases when: [`Context::load_font`] succeeds, [`Context::set_generic`] succeeds,
    /// [`Context::set_font_config`] succeeds (even when the new configuration equals the old one: an extra increase is
    /// safe, a missed one is not). A failed call changes no state, so there is no increase. It does NOT increase when:
    /// text is measured or drawn, `scale_factor` changes (it has its own key in `Resized`), [`Context::system_font`],
    /// [`Context::find_font`] or [`Context::font_by_name`] is called (they do not change text layout results), and when the layout cache is
    /// evicted because of the memory budget (laying out again gives the same result). The value may increase although
    /// the actual text result did not change; never the other way round.
    ///
    /// The only exception: the `u64` counter saturates at `u64::MAX` (it uses `saturating_add`, no wrap-around), so
    /// there a change no longer makes the value differ. That needs 2^64 font changes, so it cannot be reached in
    /// practice; saturating was chosen over wrapping so that an old value never appears again.
    ///
    /// Headless: the same meaning as in a window; the application reads it at any event (events from `InputScript`
    /// included) and writes it to its own log; no GPU is needed.
    pub fn text_generation(&self) -> u64 {
        self.text.generation()
    }

    // --- Sổ cái bộ nhớ (ADR 0017 QĐ-12). Có hiệu lực NGAY, trừ `set_memory_profile` (lệnh hoãn). ---

    /// Registers a cache of the application in the memory ledger of the loop (see [`MemoryLedger::register_cache`]).
    /// The same `(name, instance)` as a live cache gives `Err(CacheError::DuplicateName)`. Names starting with
    /// `"pavo."` are reserved for the caches of the engine (`"pavo.text_layout"`, `"pavo.viewport_pool"`, even when the
    /// renderer has not been created yet), so they always give `Err(CacheError::ReservedName)`. Adding a cache divides
    /// the quota of its kind again: the engine caches of the same kind are cut to the new quota right after
    /// `App::event` returns.
    ///
    /// The quota of an application cache ([`Context::cache_quota`]) can go down with NO
    /// `PlatformEvent::MemoryPressure`: another cache of the same kind is registered, a weight changes, the profile
    /// changes ([`Context::set_memory_profile`] is applied after `App::event` returns). So cut to the current quota at
    /// the START of every event (one `u64` comparison when not over), not only on `MemoryPressure`: a change made
    /// during one handling is cut at the start of the next event at the latest.
    ///
    /// The bytes reserved must be the memory the application REALLY holds, not the length of the content: a `Vec<u8>`
    /// may have a `capacity()` larger than `len()` (an empty `Vec::with_capacity(4096)` reserves 0 bytes but still
    /// holds 4096 bytes), and a `Vec` of rows also grows its capacity silently. The example below holds each row as a
    /// `Box<[u8]>` (`into_boxed_slice` drops the excess, so `len() == capacity()`) in a `LinkedList` (exactly one
    /// allocation per node, no spare capacity), and counts the cost = row length + node size. That is the number of
    /// bytes the application can measure; the rounding of the allocator cannot be measured.
    ///
    /// ```
    /// use std::collections::LinkedList;
    ///
    /// use pavo_engine::memory::{CacheDesc, CacheHandle, CacheKind, MemoryProfile, Reservation};
    /// use pavo_engine::platform::{App, Context, PlatformEvent};
    ///
    /// /// The bytes a row REALLY holds: the content (a `Box<[u8]>`, so `len == capacity`) plus the list node
    /// /// (the boxed pointer and two links). Do not use `Vec::len` of a row that has not been shrunk.
    /// fn cost(row: &[u8]) -> u64 {
    ///     (row.len() + size_of::<Box<[u8]>>() + 2 * size_of::<usize>()) as u64
    /// }
    ///
    /// /// The application's cache of built rows: reserves first, evicts LRU itself, falls back to no cache.
    /// struct Rows {
    ///     cache: Option<CacheHandle>,
    ///     rows: LinkedList<Box<[u8]>>, // oldest entry first
    ///     held: u64,                   // sum of the `cost` held (already reserved)
    /// }
    ///
    /// impl Rows {
    ///     /// Evicts the oldest entries until the memory held is not over the current quota.
    ///     fn trim(&mut self, ctx: &mut Context) {
    ///         let Some(cache) = &self.cache else { return };
    ///         let quota = ctx.cache_quota(cache);
    ///         while self.held > quota {
    ///             let Some(row) = self.rows.pop_front() else { break };
    ///             let freed = cost(&row);
    ///             ctx.release(cache, freed);
    ///             self.held -= freed;
    ///         }
    ///     }
    ///
    ///     fn store(&mut self, ctx: &mut Context, row: Vec<u8>) {
    ///         let Some(cache) = &self.cache else { return };
    ///         let row = row.into_boxed_slice(); // drop the excess of the Vec before counting
    ///         let bytes = cost(&row);
    ///         if let Reservation::Denied { shortfall } = ctx.try_reserve(cache, bytes) {
    ///             let mut freed = 0;
    ///             while freed < shortfall {
    ///                 let Some(old) = self.rows.pop_front() else { break };
    ///                 freed += cost(&old);
    ///             }
    ///             ctx.release(cache, freed);
    ///             self.held -= freed;
    ///             if !ctx.try_reserve(cache, bytes).is_granted() {
    ///                 return; // do not store: compute again next time
    ///             }
    ///         }
    ///         self.held += bytes;
    ///         self.rows.push_back(row);
    ///     }
    /// }
    ///
    /// impl App for Rows {
    ///     fn event(&mut self, event: PlatformEvent, ctx: &mut Context) {
    ///         if self.cache.is_none() {
    ///             self.cache = ctx
    ///                 .register_cache(CacheDesc::new("app.rows", CacheKind::DisplayList))
    ///                 .ok();
    ///         }
    ///         // Every event, `MemoryPressure` included: cut to the CURRENT quota (it may have gone down because a
    ///         // cache of the same kind was registered, or a weight or the profile changed, with no event to say so).
    ///         self.trim(ctx);
    ///         match event {
    ///             PlatformEvent::RedrawRequested => self.store(ctx, vec![0; 256]),
    ///             // The application changes the profile: the new quota applies after `event` returns, cut next time.
    ///             PlatformEvent::FocusChanged(false) => {
    ///                 ctx.set_memory_profile(MemoryProfile::LowMemory);
    ///             }
    ///             _ => {}
    ///         }
    ///     }
    /// }
    /// ```
    pub fn register_cache(&mut self, desc: CacheDesc) -> Result<CacheHandle, CacheError> {
        self.memory.register_cache(desc)
    }

    /// Removes a cache (consumes the handle); its bytes go back to the kind at once. A handle that does not belong to
    /// this ledger changes nothing and is given back in `Err`. See [`MemoryLedger::unregister_cache`].
    pub fn unregister_cache(&mut self, cache: CacheHandle) -> Result<(), CacheHandle> {
        self.memory.unregister_cache(cache)
    }

    /// Changes the weight of a cache when the quota of its kind is divided; the engine caches of the same kind are cut
    /// to the new quota right after `App::event` returns. See [`MemoryLedger::set_cache_weight`].
    pub fn set_cache_weight(&mut self, cache: &CacheHandle, weight: u32) {
        self.memory.set_cache_weight(cache, weight);
    }

    /// Reserves `bytes` bytes BEFORE the cache increases the memory it holds. See [`MemoryLedger::try_reserve`].
    pub fn try_reserve(&mut self, cache: &CacheHandle, bytes: u64) -> Reservation {
        self.memory.try_reserve(cache, bytes)
    }

    /// Gives bytes back after evicting or shrinking. See [`MemoryLedger::release`].
    pub fn release(&mut self, cache: &CacheHandle, bytes: u64) {
        self.memory.release(cache, bytes);
    }

    /// Reconciles the real numbers of a cache (every frame). See [`MemoryLedger::report_cache`].
    pub fn report_cache(&mut self, cache: &CacheHandle, bytes: u64, entries: u64) {
        self.memory.report_cache(cache, bytes, entries);
    }

    /// The current quota of a cache. See [`MemoryLedger::cache_quota`].
    pub fn cache_quota(&self, cache: &CacheHandle) -> u64 {
        self.memory.cache_quota(cache)
    }

    /// The memory profile in use (the default is [`MemoryProfile::Balanced`]).
    pub fn memory_profile(&self) -> MemoryProfile {
        self.memory.memory_profile()
    }

    /// Changes the memory profile. A deferred command: applied after `App::event` returns (the last call wins), then
    /// the engine caches evict down to the new quotas at once. It sends no `PlatformEvent::MemoryPressure` (the
    /// application made the change, so it knows): application caches cut by [`Context::cache_quota`] at the start of
    /// the next event, as with every other quota change (for example by [`Context::register_cache`]).
    pub fn set_memory_profile(&mut self, profile: MemoryProfile) {
        self.commands.memory_profile = Some(profile);
    }

    /// The current level of memory pressure (see `PlatformEvent::MemoryPressure`).
    pub fn memory_pressure(&self) -> MemoryPressure {
        self.memory.memory_pressure()
    }

    /// A snapshot of the ledger: profile, pressure, every cache (engine caches included) and every kind.
    pub fn memory_stats(&self) -> MemoryStats {
        self.memory.memory_stats()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::scheduler::Waker;

    struct NoWake;
    impl Waker for NoWake {
        fn wake(&self) -> bool {
            true
        }
    }

    #[test]
    fn layout_text_measures_the_spans() {
        const FONT: &[u8] = include_bytes!("../../tests/fonts/BeVietnamPro-Regular.ttf");
        let mut text = TextSystem::with_font_data(FONT.to_vec()).unwrap();
        let mut memory = MemoryLedger::new();
        let mut timers = Timers::default();
        let proxy = Proxy::new(NoWake);
        let mut ctx = Context::new(&mut text, &mut memory, &mut timers, &proxy, Instant::now());
        let small = TextStyle::new(20.0);
        let spans = [Span::new(0..2).with_size(40.0)];
        let layout = ctx.layout_text("ab", &small, &spans).unwrap();
        assert_eq!(layout.size(), ctx.measure_text("ab", &TextStyle::new(40.0)));
        let outside = [Span::new(0..3)];
        assert_eq!(
            ctx.layout_text("ab", &small, &outside).err(),
            Some(TextLayoutError::SpanOutOfRange)
        );
    }
}
