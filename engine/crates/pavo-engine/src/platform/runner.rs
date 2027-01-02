//! Trạng thái của vòng lặp cửa sổ ([`Runner`]): cửa sổ, bộ vẽ, ứng dụng và một lượt phát sự kiện. Thứ tự trường của
//! `Runner` là thứ tự huỷ. Các callback của winit nằm ở `events`.

use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;

use winit::event_loop::{ActiveEventLoop, EventLoop};
#[cfg(target_arch = "wasm32")]
use winit::platform::web::WindowExtWebSys;
use winit::window::{Window, WindowAttributes};

use crate::error::Error;
use crate::geometry::Point;
use crate::gpu::{CreateError, Renderer, abandon_release};
use crate::memory::MemoryLedger;
use crate::profile::{FrameAttemptOutcome, FrameProfiler, TextCounters};
use crate::resource::ResourceStats;
use crate::runtime::context::Context;
use crate::runtime::event::{App, PlatformEvent, WindowConfig};
use crate::runtime::input::{Modifiers, TextDedup};
use crate::runtime::loop_state::{Commands, LoopState, fire_due, settle};
use crate::runtime::scheduler::{Proxy, Timers};
use crate::runtime::title::{apply_title, sanitize_title};
use crate::runtime::window::{SystemTheme, WindowMaterial};
use crate::text::TextSystem;
use crate::time::{Clock, Instant, SystemClock};

use super::accessibility::{Accessibility, Bridge};
use super::alarm::Alarm;
use super::background::Background;
use super::dispatch::{
    Reveal, deliver_to_app, dispatch_follow_ups, dispatch_in_order, dispatch_start, drag_release,
    finish_turn, reveal_after,
};
use super::events::earliest;
use super::file_drop::FileDrop;
use super::gpu_slot::{GpuSlot, connected, serve_gpu};
use super::host::WindowHost;
use super::menu::MenuQueue;
use super::opening::{ANSWER_LIMIT, Opening};
use super::safe_area::SafeArea;
use super::teardown::{Opened, opened};
use super::touch::TouchPointer;
use super::window_frame::{FrameState, Reaction, can_hide, has_area};
use super::{
    DEFAULT_FOCUSED, DEFAULT_IME_ALLOWED, MOBILE, WinitWaker, clipboard, ime_change, input,
    maintenance, material, physical_to_logical, safe_area, theme, window_options,
};
#[cfg(target_arch = "wasm32")]
use super::{page, web};

/// Bộ vẽ đang được tạo bất đồng bộ.
pub(super) type OpeningRenderer = Opening<Result<Renderer, CreateError>>;

/// Đóng ứng dụng chờ luồng thả GPU tối đa chừng này. Số tạm, chưa đo trên driver thật.
const CLOSE_LIMIT: Duration = Duration::from_secs(5);

#[cfg(test)]
thread_local! {
    /// Móc test: thay `CLOSE_LIMIT` trên luồng này.
    pub(super) static TEST_CLOSE_LIMIT: std::cell::Cell<Option<Duration>> = const { std::cell::Cell::new(None) };
}

fn close_limit() -> Duration {
    #[cfg(test)]
    if let Some(limit) = TEST_CLOSE_LIMIT.get() {
        return limit;
    }
    CLOSE_LIMIT
}

pub(super) struct Gfx {
    /// Bộ nối trợ năng. TRƯỚC `window`: nó gỡ lớp chặn thông điệp của mình khi cửa sổ còn sống.
    accessibility: Option<Bridge>,
    pub(super) window: Arc<Window>,
    /// Bộ vẽ; tạm vắng từ lúc GPU mất tới lúc tạo lại được.
    pub(super) gpu: GpuSlot<Renderer>,
}

/// Đóng ứng dụng mà không để driver treo giữ cửa sổ. Nằm ở `Drop` để mọi lối ra khỏi `run_on` đi qua đây, kể cả
/// panic của ứng dụng, và để giữ thứ tự huỷ của [`Runner`]: ứng dụng trước, GPU sau, cửa sổ cuối cùng.
impl Drop for Gfx {
    fn drop(&mut self) {
        let window = &self.window;
        // winit panic nếu đã mất kết nối tới máy chủ X; panic ở đây sẽ thay kết quả của `run`, hoặc abort nếu đang có panic khác.
        let hide = || drop(catch_unwind(AssertUnwindSafe(|| window.set_visible(false))));
        let closed = self.gpu.close(SystemClock.now(), close_limit(), hide);
        // Lần thả đã quá hạn từ trước (`RELEASE_LIMIT`) cũng còn có thể đang giữ khoá GPU.
        abandon_release();
        let why = match closed {
            Poll::Ready(Ok(())) => return,
            Poll::Ready(Err(why)) => why,
            Poll::Pending => "the driver is not responding".into(),
        };
        // Không `eprintln!`: nó panic khi stderr đã đóng.
        let _ = writeln!(
            std::io::stderr(),
            "pavo-engine: closing without releasing the GPU: {why}"
        );
    }
}

pub(super) struct Runner<A: App> {
    pub(super) config: WindowConfig,
    /// Vật liệu gắn vào cửa sổ: `config.material` nếu hệ điều hành vẽ được nó.
    material: Option<WindowMaterial>,
    /// Giá trị của `Context::window_material`: theo bộ vẽ gần nhất, giữ nguyên trong lúc GPU mất.
    shown_material: Option<WindowMaterial>,
    /// Thuộc tính gốc của cửa sổ, trước khi áp `config` (web: canvas của trang).
    attributes: WindowAttributes,
    pub(super) app: A,
    text: TextSystem,
    /// Sổ cái bộ nhớ của vòng lặp; `Context` mượn nó, cache của engine đăng ký vào nó.
    memory: MemoryLedger,
    pub(super) pointer: Point,
    pub(super) modifiers: Modifiers,
    pub(super) text_dedup: TextDedup,
    pub(super) held_keys: input::HeldKeys,
    /// Trạng thái IME đã áp lên cửa sổ (khởi đầu `DEFAULT_IME_ALLOWED`).
    ime_allowed: bool,
    /// Theo `WindowEvent::Focused` cuối cùng (khởi đầu `DEFAULT_FOCUSED`); cổng ghi/đọc clipboard.
    pub(super) focused: bool,
    /// Clipboard của hệ điều hành; giữ suốt vòng đời cửa sổ.
    clipboard: clipboard::SystemClipboard,
    pub(super) loop_state: LoopState,
    /// Kéo, phóng to và nút đang giữ của cửa sổ.
    pub(super) frame: FrameState,
    /// Ngón đang đóng vai con trỏ (Windows, di động và web, xem `TOUCH_IS_POINTER`).
    pub(super) touch: TouchPointer,
    /// Tệp đang kéo từ hệ thống vào cửa sổ.
    pub(super) files: FileDrop,
    /// Vùng an toàn (chỉ di động khác 0) và giá trị đã báo ứng dụng.
    safe_area: SafeArea,
    /// Theme của hệ thống, cũng là giá trị ứng dụng đã biết; `None` là không biết.
    pub(super) system_theme: Option<SystemTheme>,
    pub(super) timers: Timers,
    /// Giữ hẹn giờ chạy khi Windows chạy vòng lặp riêng (người dùng giữ thanh tiêu đề, kéo mép cửa sổ).
    pub(super) alarm: Alarm,
    /// Menu hệ thống đang chờ mở; chưa nối waker (web) thì mở ngay.
    pub(super) menu: MenuQueue<Window>,
    pub(super) proxy: Proxy,
    /// Cây trợ năng và yêu cầu của trình đọc màn hình.
    accessibility: Accessibility,
    /// Việc chạy ở luồng khác và kết quả chưa phát của nó.
    background: Background,
    /// Tiêu đề đã áp lên cửa sổ gần nhất (ban đầu là `config.title`); chỉ gọi hệ điều hành khi đổi.
    last_title: Option<String>,
    /// Id khung và `FrameStats` của cửa sổ (ADR 0017 QĐ-14.1).
    pub(super) profiler: FrameProfiler,
    pub(super) state: Option<Gfx>,
    /// Cửa sổ đang chờ bộ vẽ được tạo bất đồng bộ (chỉ web; native tạo xong ngay). `state` là `None`: bộ vẽ đầu tiên; có
    /// `state`: bộ vẽ thay cái đã mất GPU.
    pub(super) opening: Option<(Arc<Window>, OpeningRenderer)>,
    /// Đánh thức vòng lặp để hỏi lại `opening`.
    task_waker: std::task::Waker,
    /// Cửa sổ đã được hiện chưa (tạo ẩn; xem `reveal_after`).
    shown: bool,
    pub(super) error: Option<Error>,
    /// Canvas của trang: còn để báo lỗi khi winit không tạo được cửa sổ trên nó.
    #[cfg(target_arch = "wasm32")]
    pub(super) canvas: Option<wgpu::web_sys::HtmlCanvasElement>,
    /// Chỗ con trỏ mà sự kiện cuộn của trình duyệt mang theo (winit không chuyển nó).
    #[cfg(target_arch = "wasm32")]
    pub(super) wheel: Option<web::WheelPosition>,
    /// Canvas có thể đã bị gỡ khỏi trang mà trang không báo.
    #[cfg(target_arch = "wasm32")]
    pub(super) detach: page::DetachWatch,
    /// CUỐI CÙNG: báo trang ứng dụng đã dừng khi mọi trường trên, kể cả `app` và GPU, đã bị thả xong.
    #[cfg(target_arch = "wasm32")]
    pub(super) _ended: Option<web::Ended>,
}

impl<A: App> Runner<A> {
    /// Trạng thái ban đầu của vòng lặp, chưa có cửa sổ (nó được tạo ở `resumed`).
    pub(super) fn new(
        event_loop: &EventLoop<()>,
        attributes: WindowAttributes,
        config: WindowConfig,
        app: A,
        mut text: TextSystem,
    ) -> Result<Self, Error> {
        // Sổ cái bộ nhớ của vòng lặp (ADR 0017 QĐ-12): cache chữ đăng ký ngay, pool viewport khi có bộ vẽ.
        let memory = MemoryLedger::new();
        text.attach_memory(&memory)
            .map_err(|e| Error::Budget(e.to_string()))?;
        let waker = || WinitWaker(Mutex::new(event_loop.create_proxy()));
        let proxy = Proxy::new(waker());
        Ok(Self {
            last_title: Some(sanitize_title(&config.title)),
            frame: FrameState::new(config.frame, config.resizable),
            touch: TouchPointer::new(config.pinch),
            files: FileDrop::default(),
            safe_area: SafeArea::default(),
            system_theme: None,
            material: material::attachable(config.material),
            shown_material: None,
            config,
            attributes,
            app,
            text,
            memory,
            pointer: Point::default(),
            modifiers: Modifiers::default(),
            text_dedup: TextDedup::default(),
            held_keys: input::HeldKeys::for_platform(),
            ime_allowed: DEFAULT_IME_ALLOWED,
            focused: DEFAULT_FOCUSED,
            clipboard: clipboard::SystemClipboard::default(),
            loop_state: LoopState::default(),
            timers: Timers::default(),
            // Chỉ Windows có vòng lặp riêng làm `ControlFlow::WaitUntil` đứng.
            alarm: Alarm::new(cfg!(windows).then(|| Box::new(waker()) as _)),
            menu: MenuQueue::default(),
            accessibility: Accessibility::new(proxy.clone()),
            background: Background::new(proxy.clone()),
            proxy,
            profiler: FrameProfiler::default(),
            state: None,
            opening: None,
            task_waker: Arc::new(waker()).into(),
            shown: false,
            error: None,
            #[cfg(target_arch = "wasm32")]
            canvas: None,
            #[cfg(target_arch = "wasm32")]
            wheel: None,
            #[cfg(target_arch = "wasm32")]
            detach: page::DetachWatch::default(),
            #[cfg(target_arch = "wasm32")]
            _ended: None,
        })
    }

    fn create_window(&self, event_loop: &ActiveEventLoop) -> Result<Arc<Window>, Error> {
        // Tạo ẩn: hiện ngay thì người dùng thấy khung trắng suốt lúc khởi tạo GPU. Khởi tạo lỗi thì
        // cửa sổ bị huỷ và `run` trả lỗi, không có gì để hiện.
        let attributes = self.attributes.clone().with_visible(false);
        let attributes = window_options::apply(attributes, &self.config)?;
        let attributes = material::attach(attributes, self.material);
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .map_err(|e| Error::Window(e.to_string()))?,
        );
        window.set_ime_allowed(DEFAULT_IME_ALLOWED);
        Ok(window)
    }

    /// Cửa sổ và bộ vẽ, chặn luồng tới khi GPU sẵn sàng (native).
    pub(super) fn create(&self, event_loop: &ActiveEventLoop) -> Result<Gfx, Error> {
        let window = self.create_window(event_loop)?;
        // Cửa sổ phải còn ẩn, và trước mọi lần nó xử lý thông điệp của trình đọc.
        let accessibility = Bridge::attach(&window, &self.accessibility.inbox);
        let gpu = GpuSlot::new(self.create_renderer(&window, true).map_err(|e| e.error)?);
        Ok(Gfx {
            accessibility,
            window,
            gpu,
        })
    }

    /// Bộ vẽ mới cho `window`, chặn luồng (native); bộ vẽ cũ của nó phải đã bị thả. `accept_software`: chỉ còn card phần
    /// mềm cũng nhận.
    pub(super) fn create_renderer(
        &self,
        window: &Arc<Window>,
        accept_software: bool,
    ) -> Result<Renderer, CreateError> {
        let size = self.frame.physical_size(&**window);
        self.attach(Renderer::new(
            window.clone(),
            (size.width, size.height),
            self.config.msaa,
            accept_software,
            self.material.is_some(),
        )?)
    }

    /// Như `create_renderer` nhưng không chặn luồng (web, ADR 0018 QĐ-3): lần gọi đầu bắt đầu việc tạo, các lần sau hỏi lại
    /// chính việc đó. `Pending`: `task_waker` đánh thức vòng lặp khi có tiến triển. Quá `ANSWER_LIMIT` mà trình duyệt chưa
    /// trả lời thì việc tạo hỏng với `Error::Device`.
    pub(super) fn poll_renderer(
        &mut self,
        window: &Arc<Window>,
        accept_software: bool,
    ) -> Poll<Result<Renderer, CreateError>> {
        let (window, mut opening) = self.opening.take().unwrap_or_else(|| {
            let size = self.frame.physical_size(&**window);
            let renderer = Renderer::open(
                window.clone(),
                (size.width, size.height),
                self.config.msaa,
                accept_software,
                self.material.is_some(),
            );
            let opening = Opening::new(renderer, self.task_waker.clone(), SystemClock.now());
            (window.clone(), opening)
        });
        match opening.poll(SystemClock.now()) {
            Some(answer) => {
                let created = answer.unwrap_or_else(|_| {
                    let seconds = ANSWER_LIMIT.as_secs();
                    let message =
                        format!("the browser did not answer the GPU request within {seconds} s");
                    Err(Error::Device(message).into())
                });
                Poll::Ready(created.and_then(|renderer| self.attach(renderer)))
            }
            None => {
                self.opening = Some((window, opening));
                Poll::Pending
            }
        }
    }

    /// Nối bộ vẽ vừa tạo vào sổ bộ nhớ và vòng lặp; hỏng thì bỏ nó (`connected`).
    fn attach(&self, renderer: Renderer) -> Result<Renderer, CreateError> {
        connected(renderer, cfg!(target_arch = "wasm32"), |renderer| {
            self.connect(renderer)
        })
    }

    fn connect(&self, renderer: &mut Renderer) -> Result<(), CreateError> {
        renderer
            .attach_memory(&self.memory)
            .map_err(|e| Error::Budget(e.to_string()))?;
        if self.config.damage_rendering {
            renderer
                .enable_damage_rendering()
                .map_err(|e| Error::Budget(e.to_string()))?;
        }
        // Mất device lúc rảnh: đánh thức vòng lặp để `drain_proxy` báo ngay. Vòng lặp đã đóng thì `Proxy` bỏ qua.
        let proxy = self.proxy.clone();
        renderer.on_device_lost(move || proxy.device_lost());
        // Web không có hẹn bảo trì: callback GPU xong tự đánh thức vòng lặp. Nơi khác thì không, chỉ hẹn mới thức.
        if cfg!(target_arch = "wasm32") {
            let proxy = self.proxy.clone();
            renderer.on_gpu_done(move || proxy.gpu_done());
        }
        Ok(())
    }

    /// Bộ vẽ của cửa sổ; `None` khi chưa có cửa sổ hoặc GPU đang mất.
    pub(super) fn renderer_mut(&mut self) -> Option<&mut Renderer> {
        self.state.as_mut()?.gpu.renderer_mut()
    }

    /// Lúc phải thức để bỏ cuộc với yêu cầu GPU chưa được trả lời. Đang treo thì không có: `serve_gpu` không hỏi lại, hẹn
    /// đã qua sẽ làm vòng lặp quay bận.
    pub(super) fn opening_deadline(&self) -> Option<Instant> {
        let (_, opening) = self.opening.as_ref()?;
        (!self.loop_state.is_suspended()).then(|| opening.deadline())
    }

    /// Đếm lại hạn chờ GPU: thời gian trang bị treo không tính.
    pub(super) fn restart_opening(&mut self, now: Instant) {
        if let Some((_, opening)) = &mut self.opening {
            opening.restart(now);
        }
    }

    /// Gắn vào canvas rồi xin GPU mà không chặn luồng (web, ADR 0018 QĐ-3). `App` chưa nhận gì tới khi có bộ vẽ.
    pub(super) fn open(&mut self, event_loop: &ActiveEventLoop) {
        let window = match self.create_window(event_loop) {
            Ok(window) => window,
            Err(e) => {
                #[cfg(target_arch = "wasm32")]
                web::failed(self.canvas.as_ref(), &e);
                return self.start(event_loop, Err(e));
            }
        };
        #[cfg(target_arch = "wasm32")]
        web::opening(&window);
        self.finish_opening(event_loop, window);
    }

    /// Hỏi lại việc tạo bộ vẽ đầu tiên đang chờ (nếu có). Việc thay bộ vẽ đã mất GPU do `serve_gpu` hỏi.
    pub(super) fn poll_opening(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_none()
            && let Some((window, _)) = &self.opening
        {
            let window = window.clone();
            self.finish_opening(event_loop, window);
        }
    }

    /// Đẩy việc tạo bộ vẽ đầu tiên đi tiếp; xong thì chạy `App`, trừ khi trang đã xin dừng trong lúc đợi.
    fn finish_opening(&mut self, event_loop: &ActiveEventLoop, window: Arc<Window>) {
        let Poll::Ready(renderer) = self.poll_renderer(&window, true) else {
            return;
        };
        let answer = renderer.map(GpuSlot::new).map_err(|e| e.error);
        match opened(self.proxy.stop_requested(), answer) {
            Opened::Run(gpu) => {
                #[cfg(target_arch = "wasm32")]
                web::opened(&window);
                self.start(
                    event_loop,
                    Ok(Gfx {
                        accessibility: None,
                        window,
                        gpu,
                    }),
                );
            }
            Opened::Failed(error) => {
                #[cfg(target_arch = "wasm32")]
                web::failed(window.canvas().as_ref(), &error);
                self.start(event_loop, Err(error));
            }
            Opened::Stopped(gpu) => {
                // `Gfx::drop` đóng bộ vẽ.
                drop(gpu.map(|gpu| Gfx {
                    accessibility: None,
                    window,
                    gpu,
                }));
                event_loop.exit();
            }
        }
    }

    /// Có cửa sổ và bộ vẽ: phát chuỗi sự kiện đầu tiên cho `App`. Không có: ghi lỗi và dừng vòng lặp.
    pub(super) fn start(&mut self, event_loop: &ActiveEventLoop, created: Result<Gfx, Error>) {
        match created {
            Ok(gfx) => {
                let physical = self.frame.physical_size(&*gfx.window);
                let scale = gfx.window.scale_factor();
                let size = physical_to_logical(physical, scale);
                let scale_factor = scale as f32;
                self.system_theme = theme::read(&gfx.window);
                self.state = Some(gfx);
                // Sự kiện trước lúc này bị bỏ: canvas mất trong lúc chờ GPU chỉ thấy được ở đây.
                #[cfg(target_arch = "wasm32")]
                self.detach.resized(has_area(physical), SystemClock.now());
                self.read_safe_area(scale);
                // `wake` đến trước khi có cửa sổ được giữ lại; xử lý ngay sau `Resized`.
                dispatch_start(
                    self,
                    PlatformEvent::Resized { size, scale_factor },
                    |runner, event| runner.dispatch_event(event_loop, event),
                    |runner| runner.drain_proxy(event_loop),
                );
            }
            Err(e) => {
                self.error = Some(e);
                event_loop.exit();
            }
        }
    }

    /// Cho cache của engine (chữ, pool viewport) đuổi về dưới hạn mức hiện tại của sổ, đồng bộ.
    fn fit_engine_caches(&mut self) {
        self.text.fit_memory();
        if let Some(renderer) = self.renderer_mut() {
            renderer.fit_memory();
        }
    }

    /// Áp mức áp lực theo trạng thái hiển thị của cửa sổ lúc `now` (`Hidden` chỉ sau khi ẩn liên tục
    /// `HIDDEN_LONG`; bảng trạng thái ở `LoopState::sync_hidden`). Đổi mức thì cache của engine đuổi
    /// ngay, rồi app nhận `PlatformEvent::MemoryPressure` trong cùng lần xử lý. Trả về lúc vòng lặp
    /// phải thức để áp `Hidden` (`None` khi chưa có cửa sổ: chưa có cửa sổ thì không theo dõi ẩn/hiện).
    /// App đã thoát (`exit`, kể cả ngay trong `MemoryPressure` này) thì không phát gì và trả `None`:
    /// app gọi `exit` thì không nhận thêm sự kiện.
    pub(super) fn update_pressure(
        &mut self,
        event_loop: &ActiveEventLoop,
        now: Instant,
    ) -> Option<Instant> {
        self.state.as_ref()?;
        if event_loop.exiting() {
            return None;
        }
        let sync = self.loop_state.sync_hidden(&mut self.memory, now);
        if let Some(level) = sync.changed {
            self.fit_engine_caches();
            if self.dispatch_event(event_loop, PlatformEvent::MemoryPressure(level)) {
                return None;
            }
        }
        sync.wake_at
    }

    /// Như `dispatch_event` nhưng bỏ kết quả thoát: CHỈ dùng khi sự kiện là việc cuối của callback winit
    /// (không còn gì để bỏ qua sau `exit`). Còn việc nối tiếp thì dùng `dispatch_event` và `dispatch_then`.
    pub(super) fn dispatch(&mut self, event_loop: &ActiveEventLoop, event: PlatformEvent) {
        self.dispatch_event(event_loop, event);
    }

    /// Phát một sự kiện, áp lệnh của app, rồi phát các sự kiện theo sau (xem `dispatch_follow_ups`).
    /// Trả `true` nếu app đã yêu cầu thoát (khi đó không phát gì thêm, kể cả ở các callback sau).
    pub(super) fn dispatch_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        event: PlatformEvent,
    ) -> bool {
        let is_redraw_event = event == PlatformEvent::RedrawRequested;
        // Cache bị drop mà chưa hủy đăng ký: trả hạn mức trước khi app chạy.
        self.memory.sweep_orphans();
        let stats = self
            .state
            .as_ref()
            .map_or_else(ResourceStats::default, |gfx| gfx.gpu.stats());
        // Lần thử khung bắt đầu ở đầu dispatch `RedrawRequested`, TRƯỚC khi app được gọi (QĐ-14.1).
        let renderer = self.state.as_mut().and_then(|gfx| gfx.gpu.renderer_mut());
        if let Some(renderer) = &renderer {
            self.shown_material = self.material.filter(|_| renderer.see_through());
        }
        let attempt = match renderer {
            Some(renderer) if is_redraw_event => {
                let level = self.profiler.level();
                let id = self
                    .profiler
                    .begin(Instant::now, TextCounters::read(Some(&self.text), level));
                renderer.begin_attempt(id, level);
                Some(id)
            }
            _ => None,
        };
        let mut ctx = Context::new(
            &mut self.text,
            &mut self.memory,
            &mut self.timers,
            &self.proxy,
            SystemClock.now(),
        );
        ctx.stats = stats;
        ctx.frame_stats = self.profiler.last();
        ctx.frame_attempt = attempt;
        ctx.safe_area = self.safe_area.current();
        ctx.system_theme = self.system_theme;
        ctx.window_material = self.shown_material;
        ctx.windowed = true;
        ctx.hideable = can_hide(event_loop);
        ctx.accessibility = self.accessibility.is_active();
        ctx.image_pending = self.background.image_pending();
        #[cfg(feature = "file-dialog")]
        {
            ctx.dialog_ready = self.background.dialog_ready();
        }
        #[cfg(feature = "open-file")]
        {
            ctx.open_slots = self.background.open_slots();
        }
        ctx.resources = self.state.as_mut().map(|gfx| gfx.gpu.resources());
        // Ghi/đọc clipboard ngay sau `event`; kết quả đọc (nếu có) phát sau (xem `dispatch_follow_ups`).
        // App đã thoát từ trước: dừng, không vẽ (lần thử khung vừa mở, nếu có, bị bỏ).
        let Some((mut commands, clipboard_replies, image)) = deliver_to_app(
            &mut self.app,
            event,
            ctx,
            &mut self.clipboard,
            self.focused,
            &self.loop_state,
        ) else {
            return true;
        };
        if let Some(image) = image {
            self.background.decode(image);
        }
        // Trước mọi lối ra sớm: lời xin đã nhận phải có câu trả lời. App đã `exit` thì không mở gì nữa.
        #[cfg(feature = "open-file")]
        if !commands.exit {
            for path in std::mem::take(&mut commands.open_files) {
                self.background.open_file(path);
            }
            for url in std::mem::take(&mut commands.open_links) {
                self.background.open_link(url);
            }
        }
        let render = settle(is_redraw_event, &mut commands);
        self.loop_state.app_released(&commands);
        if let Some(profile) = commands.memory_profile.take()
            && profile != self.memory.memory_profile()
        {
            self.memory.set_memory_profile(profile);
        }
        // Hạn mức có thể vừa giảm trong callback (app đăng ký cache cùng loại, đổi trọng số, đổi hồ
        // sơ): cache của engine cắt về hạn mức mới ngay, trước khung kế tiếp. Không vượt thì gần như
        // không tốn gì.
        self.fit_engine_caches();
        if let Some(level) = commands.profile_level {
            self.profiler.set_level(level);
        }
        let Some(gfx) = self.state.as_mut() else {
            return false;
        };
        if let Some(budget) = commands.budget {
            gfx.gpu.set_budget(budget);
        }
        if let Some(icon) = commands.cursor
            && let Some(icon) = self.frame.app_cursor(icon)
        {
            gfx.window.set_cursor(icon);
        }
        apply_title(&mut self.last_title, commands.title.take(), |title| {
            gfx.window.set_title(title);
        });
        if let Some(allowed) = ime_change(&mut self.ime_allowed, commands.ime_allowed) {
            gfx.window.set_ime_allowed(allowed);
        }
        if let Some(area) = commands.ime_area {
            let (position, size) = input::ime_area_to_physical(area, gfx.window.scale_factor());
            gfx.window.set_ime_cursor_area(position, size);
        }
        if let Some(tree) = commands.accessibility_tree.take() {
            self.accessibility.set(tree, &self.memory);
        }
        // Không chờ khung nào: cửa sổ thu nhỏ hay đang mất GPU vẫn phải đọc được (ADR 0021 QĐ-5).
        if !commands.exit
            && let Some(bridge) = &mut gfx.accessibility
            && let Some(batch) = self.accessibility.next_batch(
                self.last_title.as_deref().unwrap_or_default(),
                gfx.window.scale_factor(),
            )
        {
            bridge.deliver(&batch);
        }
        let window_command = commands.window.take();
        #[cfg(feature = "file-dialog")]
        let file_dialog = commands.file_dialog.take();
        let physical = self.frame.physical_size(&*gfx.window);
        let mut needs_redraw = false;
        let mut frame_report = None;
        let mut attempt_outcome = FrameAttemptOutcome::NotDrawn;
        if render && let Some(renderer) = gfx.gpu.renderer_mut() {
            let asked = self.config.material.is_some();
            let clear = material::clear_color(commands.clear, asked, renderer.see_through());
            let (frame, outcome) = renderer.render(
                clear,
                &commands.list.unwrap_or_default(),
                &mut self.text,
                gfx.window.scale_factor() as f32,
                (physical.width, physical.height),
            );
            attempt_outcome = outcome;
            // Atlas glyph vừa xoá, hoặc có path bị hoãn mà van còn cho xin khung.
            needs_redraw = frame.wants_redraw() || renderer.wants_path_frame();
            let told = self.loop_state.frame_refused(
                renderer.refused(),
                attempt_outcome,
                SystemClock.now(),
            );
            if told && frame.should_report() {
                frame_report = Some(frame);
            }
            // Đối chiếu cache chữ với sổ mỗi khung (phần dựng lười).
            self.text.reconcile_memory();
        }
        if attempt.is_some()
            && let Some(renderer) = gfx.gpu.renderer_mut()
        {
            let work = renderer.end_attempt();
            let level = self.profiler.attempt_level();
            let text = TextCounters::read(Some(&self.text), level);
            self.profiler
                .finish(attempt_outcome, work, text, Instant::now);
            self.loop_state.frame_attempted(attempt_outcome);
        }
        let renderer = gfx.gpu.renderer();
        // GPU đang mất: vòng liên tục ngừng, và lời xin khung bị bỏ (có GPU lại thì engine tự xin một khung).
        let has_gpu = renderer.is_some();
        self.loop_state
            .set_surface_stalled(renderer.is_none_or(Renderer::surface_stalled));
        let outcome = self.loop_state.apply(
            &Commands {
                clear: None,
                list: None,
                ..commands
            },
            has_area(physical),
            needs_redraw,
        );
        let reveal = reveal_after(
            &mut self.shown,
            attempt.map(|_| attempt_outcome),
            outcome.exit,
        );
        // Hiện TRƯỚC khi xin khung: yêu cầu vẽ lúc cửa sổ còn ẩn có thể bị mất trên Windows.
        if reveal != Reveal::Keep {
            gfx.window.set_visible(true);
        }
        if has_gpu && (outcome.request_redraw || reveal == Reveal::ShowAndRedraw) {
            gfx.window.request_redraw();
        }
        let Some(dragged) = finish_turn(
            &mut self.frame,
            &self.menu,
            &gfx.window,
            window_command,
            self.shown,
            outcome.exit,
        ) else {
            event_loop.exit();
            return true;
        };
        let withdrawn = self.frame.is_withdrawn();
        let shown_again = self.loop_state.set_withdrawn(withdrawn, SystemClock.now());
        if shown_again && has_gpu {
            gfx.window.request_redraw();
        }
        // App đã `exit` thì không tới đây: không mở hộp thoại lúc đang thoát.
        #[cfg(feature = "file-dialog")]
        if let Some(dialog) = file_dialog {
            let wait = super::file_dialog::show(dialog, &gfx.window);
            self.background.wait_for_dialog(wait);
        }
        // Như cửa sổ vừa hết bị che: GPU đang mất thì đáng thử lại.
        if shown_again {
            self.nudge_gpu();
        }
        let release = dragged.then(|| drag_release(self.pointer));
        // Menu sắp mở: hẹn ứng dụng vừa đặt ở lần này phải có chuông.
        if self.menu.is_pending() {
            self.arm_alarm(event_loop.exiting());
        }
        let cancelled = self.touch.before_menu(self.menu.is_pending());
        // Báo kết quả khung SAU khi vòng lặp đã cập nhật trạng thái; `Frame` không tự vẽ (xem `settle`).
        dispatch_follow_ups(clipboard_replies, frame_report, release, |event| {
            self.dispatch_event(event_loop, event)
        }) || dispatch_in_order(cancelled, |event| self.dispatch_event(event_loop, event))
    }
}

impl<A: App> Runner<A> {
    /// Đặt hình con trỏ rồi giao sự kiện của `reaction` (luôn do CHUỘT gây ra, xem `TouchPointer::mouse_event`). Trả `true`
    /// nếu app đã thoát.
    pub(super) fn react(&mut self, event_loop: &ActiveEventLoop, reaction: Reaction) -> bool {
        if let Some(cursor) = reaction.cursor
            && let Some(gfx) = self.state.as_ref()
        {
            gfx.window.set_cursor(cursor);
        }
        let event = self.touch.mouse_event(reaction.event);
        dispatch_in_order(event, |event| self.dispatch_event(event_loop, event))
    }

    /// Đọc lại vùng an toàn, trước mỗi `Resized` để `Context` trong đó đã có giá trị mới. Desktop và web không đọc gì.
    pub(super) fn read_safe_area(&mut self, scale: f64) {
        let Some(gfx) = &self.state else {
            return;
        };
        let active = MOBILE && !self.loop_state.is_suspended();
        self.safe_area.refresh(active, || {
            let size = self.frame.physical_size(&*gfx.window);
            safe_area::read(&gfx.window, (size.width, size.height), scale)
        });
    }

    /// Đọc lại vùng an toàn và phát `SafeAreaChanged` nếu nó khác lần báo trước. winit không có sự kiện nào cho việc này, nhưng
    /// trên Android thay đổi đánh thức vòng lặp, nên hỏi ở cuối mỗi lượt là đủ.
    pub(super) fn announce_safe_area(&mut self, event_loop: &ActiveEventLoop) {
        let Some(gfx) = &self.state else {
            return;
        };
        let scale = gfx.window.scale_factor();
        self.read_safe_area(scale);
        if !event_loop.exiting()
            && !self.loop_state.is_suspended()
            && let Some(event) = self.safe_area.take_change()
        {
            self.dispatch(event_loop, event);
        }
    }

    /// Xử lý yêu cầu từ `Proxy`. Chưa có cửa sổ thì giữ lại (không xoá) tới `resumed`.
    pub(super) fn drain_proxy(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_none() {
            return;
        }
        let requests = self.proxy.take();
        if requests.redraw {
            self.request_frame();
        }
        if requests.gpu_done
            && !event_loop.exiting()
            && let Some(renderer) = self.renderer_mut()
        {
            renderer.drain_progress();
        }
        // Mất device mà chưa khung nào báo: phát đúng một `Frame`. App đang thoát thì không phát.
        if requests.device_lost
            && !event_loop.exiting()
            && let Some(renderer) = self.renderer_mut()
            && let Some(lost) = renderer.take_loss_report()
            && self.dispatch_event(event_loop, PlatformEvent::Frame(lost))
        {
            return;
        }
        if requests.accessibility && !event_loop.exiting() {
            let events = self.accessibility.take_events();
            if dispatch_in_order(events, |event| self.dispatch_event(event_loop, event)) {
                return;
            }
        }
        if requests.answered {
            while let Some(answer) = self.background.take() {
                if self.dispatch_event(event_loop, answer) {
                    return;
                }
            }
        }
        if requests.woken {
            self.dispatch(event_loop, PlatformEvent::Woken);
        }
    }

    /// Bắn các hẹn đến hạn (`fire_due`): hẹn "báo" thành `Timer(id)`, hẹn redraw, khung bị từ chối và
    /// lần thử lại của lớp thiếu chất lượng gộp thành một khung.
    pub(super) fn fire_due_timers(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_none() {
            return;
        }
        let now = SystemClock.now();
        // Trước khi phát: ứng dụng xin khung trong các sự kiện này thì không bị giữ nữa.
        let held = self.loop_state.take_held_redraw(now);
        // Một hẹn làm app thoát thì các hẹn cùng đến hạn còn lại không được phát, và không xin khung.
        let redraw = fire_due(
            self,
            |runner| &mut runner.timers,
            now,
            |runner, event| runner.dispatch_event(event_loop, event),
        );
        let visible = !self.loop_state.is_hidden();
        if redraw.is_some_and(|redraw| {
            redraw || held || maintenance::retry_due(self.renderer_mut(), visible, now)
        }) {
            self.request_frame();
        }
    }

    /// Lúc phải thức để trả byte target mà GPU đã xong (`maintenance`).
    pub(super) fn maintenance_deadline(&mut self, exiting: bool) -> Option<Instant> {
        maintenance::deadline(self.renderer_mut(), exiting, SystemClock.now())
    }

    /// Lúc phải thức để xin khung thử lại lớp thiếu chất lượng (`maintenance`).
    pub(super) fn retry_deadline(&mut self, exiting: bool) -> Option<Instant> {
        let visible = !self.loop_state.is_hidden();
        maintenance::retry_deadline(self.renderer_mut(), exiting, visible, SystemClock.now())
    }

    /// Chạy hẹn bảo trì nếu đã tới; ứng dụng không nhận sự kiện nào.
    pub(super) fn maintain(&mut self, exiting: bool) {
        maintenance::serve(self.renderer_mut(), exiting, SystemClock.now());
    }

    /// Đặt chuông theo hẹn gần nhất hiện tại (hẹn giờ của app, mốc "ẩn lâu", bảo trì).
    pub(super) fn arm_alarm(&mut self, exiting: bool) {
        let timer = earliest(self.timers.next_deadline(), self.next_gpu_attempt());
        let timer = earliest(timer, self.maintenance_deadline(exiting));
        let timer = earliest(timer, self.retry_deadline(exiting));
        let next = self
            .loop_state
            .alarm_deadline(timer, self.memory.memory_pressure());
        self.alarm.set(next);
    }

    /// Lúc phải thức để thử tạo lại GPU đã mất; đang treo thì không có.
    pub(super) fn next_gpu_attempt(&self) -> Option<Instant> {
        self.state.as_ref()?.gpu.next_attempt()
    }

    /// Cửa sổ vừa được focus hoặc hiện lại: GPU mất mà engine đã thôi thử thì thử thêm một lần.
    pub(super) fn nudge_gpu(&mut self) {
        if let Some(gfx) = self.state.as_mut() {
            gfx.gpu.nudge(SystemClock.now());
        }
    }

    /// Canvas đã rời trang mà trang không gọi `stop_on_canvas` thì tự xin dừng.
    #[cfg(target_arch = "wasm32")]
    pub(super) fn watch_canvas(&mut self) {
        let in_page = || self.canvas.as_ref().is_some_and(|c| c.is_connected());
        if self.detach.check(SystemClock.now(), in_page) {
            // Vòng lặp đang chạy nên `Proxy` chưa đóng.
            let _ = self.proxy.stop();
        }
    }

    /// Thay bộ vẽ nếu GPU đã mất (`serve_gpu`). Gọi giữa hai sự kiện.
    pub(super) fn serve_gpu(&mut self, event_loop: &ActiveEventLoop) {
        serve_gpu(&mut self.host(event_loop));
    }

    /// Vòng lặp này nhìn từ `gpu_slot`, `suspend` và `serve_message`.
    pub(super) fn host<'r>(&'r mut self, event_loop: &'r ActiveEventLoop) -> WindowHost<'r, A> {
        WindowHost {
            runner: self,
            event_loop,
        }
    }

    /// Xin một khung ngoài lượt xử lý sự kiện (hẹn giờ, `Proxy`, GPU vừa có lại); cửa sổ đang ẩn thì giữ lại
    /// (`LoopState::admit_redraw`). GPU đang mất thì bỏ: có lại thì engine tự xin một khung.
    pub(super) fn request_frame(&mut self) {
        let Some(gfx) = self.state.as_ref() else {
            return;
        };
        if gfx.gpu.renderer().is_none() {
            return;
        }
        let physical = gfx.window.inner_size();
        let drawable = physical.width > 0 && physical.height > 0;
        if self.loop_state.admit_redraw(true, drawable) {
            gfx.window.request_redraw();
        }
    }
}
