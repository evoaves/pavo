//! What the tests share: a window that records what happens to it, and two small applications.

use std::cell::RefCell;
use std::ops::{Deref, DerefMut};
use std::rc::Rc;
use std::time::Duration;

use pavo_ui::app::{UiApp, UiCx, UiHost};
use pavo_ui::components::Element;
use pavo_ui::engine::accessibility::AccessTree;
use pavo_ui::engine::clipboard::ClipboardError;
use pavo_ui::engine::display_list::DisplayList;
#[cfg(feature = "file-dialog")]
use pavo_ui::engine::file_dialog::FileDialog;
use pavo_ui::engine::geometry::{Color, Point, Rect, Size};
use pavo_ui::engine::graphics::image::{DecodeLimits, DecodedImage};
use pavo_ui::engine::graphics::texture::TextureHandle;
use pavo_ui::engine::graphics::{MeshData, MeshHandle, MeshStatus};
use pavo_ui::engine::input::{ButtonState, CursorIcon, Key, Modifiers, NamedKey, PointerButton};
#[cfg(feature = "open-file")]
use pavo_ui::engine::open_file::{OpenFileError, OpenLinkError};
#[cfg(feature = "notifications")]
use pavo_ui::engine::platform::notification::NotificationError;
#[cfg(feature = "tray")]
use pavo_ui::engine::platform::tray::{TrayConfig, TrayError, TrayEvent};
use pavo_ui::engine::platform::{
    PlatformEvent, RedrawMode, SystemTheme, WindowCommand, WindowConfig, WindowMaterial,
};
use pavo_ui::engine::scheduler::{Proxy, TimerId};
use pavo_ui::engine::text::{FontFamily, FontFamilyInfo, FontId, TextStyle};
use pavo_ui::engine::{self, Diagnostics};
use pavo_ui::id::WidgetId;
#[cfg(feature = "notifications")]
use pavo_ui::notifications::NotifierHandle;
use pavo_ui::runtime::{EventFlow, KeyPress, Ui};
use pavo_ui::testing::{FakeHost, dump_display_list};
#[cfg(feature = "tray")]
use pavo_ui::tray::TrayHandle;
use pavo_ui::widgets::modal::Modal;
use pavo_ui::widgets::text_input::{CaretMetrics, TextInput};

use crate::app::application::{Runner, Window};
use crate::app::{Application, Error};

pub(super) const WINDOW: Size = Size::new(400.0, 300.0);

pub(super) const NONE: Modifiers = Modifiers::new();
pub(super) const CTRL: Modifiers = NONE.with_ctrl(true);
pub(super) const SHIFT: Modifiers = NONE.with_shift(true);
pub(super) const ALT: Modifiers = NONE.with_alt(true);
/// Some systems report AltGr like this.
pub(super) const CTRL_ALT: Modifiers = CTRL.with_alt(true);
pub(super) const CTRL_SHIFT: Modifiers = CTRL.with_shift(true);

/// What the report of a rejected [`Form`] view says.
pub(super) const DUPLICATE_K: &str =
    "two children of / have the key `k`; the window keeps the last good frame";

/// The `FakeHost` of pavo-ui, and the window commands it was given.
#[derive(Debug)]
pub(super) struct Host {
    inner: FakeHost,
    pub(super) commands: Vec<WindowCommand>,
}

impl Deref for Host {
    type Target = FakeHost;

    fn deref(&self) -> &FakeHost {
        &self.inner
    }
}

impl DerefMut for Host {
    fn deref_mut(&mut self) -> &mut FakeHost {
        &mut self.inner
    }
}

// A method that is missing here would answer with its default instead of asking the `FakeHost`.
#[warn(clippy::missing_trait_methods)]
impl UiHost for Host {
    fn accessibility_active(&self) -> bool {
        self.inner.accessibility_active()
    }

    fn set_accessibility_tree(&mut self, tree: AccessTree) -> Result<(), engine::Error> {
        self.inner.set_accessibility_tree(tree)
    }

    fn window_command(&mut self, command: WindowCommand) {
        self.commands.push(command);
        self.inner.window_command(command);
    }

    fn can_hide_window(&self) -> bool {
        self.inner.can_hide_window()
    }

    #[cfg(feature = "tray")]
    fn open_tray(
        &mut self,
        config: TrayConfig,
        on_event: Box<dyn FnMut(TrayEvent) + Send>,
    ) -> Result<Box<dyn TrayHandle>, TrayError> {
        self.inner.open_tray(config, on_event)
    }

    #[cfg(feature = "notifications")]
    fn open_notifier(&mut self) -> Result<Box<dyn NotifierHandle>, NotificationError> {
        self.inner.open_notifier()
    }

    fn measure_text(&mut self, text: &str, style: &TextStyle) -> Size {
        self.inner.measure_text(text, style)
    }

    fn request_redraw(&mut self) {
        self.inner.request_redraw();
    }

    fn request_redraw_after(&mut self, delay: Duration) -> Result<TimerId, engine::Error> {
        self.inner.request_redraw_after(delay)
    }

    fn set_timer_after(&mut self, delay: Duration) -> Result<TimerId, engine::Error> {
        self.inner.set_timer_after(delay)
    }

    fn cancel_timer(&mut self, id: TimerId) -> bool {
        self.inner.cancel_timer(id)
    }

    fn set_redraw_mode(&mut self, mode: RedrawMode) {
        self.inner.set_redraw_mode(mode);
    }

    fn draw(&mut self, list: DisplayList) {
        self.inner.draw(list);
    }

    fn set_cursor(&mut self, icon: CursorIcon) {
        self.inner.set_cursor(icon);
    }

    fn set_ime_cursor_area(&mut self, area: Rect) -> Result<(), engine::Error> {
        self.inner.set_ime_cursor_area(area)
    }

    fn proxy(&self) -> Option<Proxy> {
        self.inner.proxy()
    }

    fn exit(&mut self) {
        self.inner.exit();
    }

    fn text_generation(&self) -> u64 {
        self.inner.text_generation()
    }

    fn caret_metrics(&mut self) -> Option<&mut dyn CaretMetrics> {
        self.inner.caret_metrics()
    }

    fn set_clipboard_text(&mut self, text: String) -> Result<(), ClipboardError> {
        self.inner.set_clipboard_text(text)
    }

    fn request_clipboard_text(&mut self) {
        self.inner.request_clipboard_text();
    }

    fn request_clipboard_files(&mut self) {
        self.inner.request_clipboard_files();
    }

    fn request_clipboard_image(&mut self, limits: DecodeLimits) {
        self.inner.request_clipboard_image(limits);
    }

    #[cfg(feature = "file-dialog")]
    fn open_file_dialog(&mut self, dialog: FileDialog) -> bool {
        self.inner.open_file_dialog(dialog)
    }

    #[cfg(feature = "open-file")]
    fn open_with_default_app(&mut self, path: std::path::PathBuf) -> Result<(), OpenFileError> {
        self.inner.open_with_default_app(path)
    }

    #[cfg(feature = "open-file")]
    fn open_in_browser(&mut self, url: String) -> Result<(), OpenLinkError> {
        self.inner.open_in_browser(url)
    }

    fn set_ime_allowed(&mut self, allowed: bool) {
        self.inner.set_ime_allowed(allowed);
    }

    fn system_theme(&self) -> Option<SystemTheme> {
        self.inner.system_theme()
    }

    fn window_material(&self) -> Option<WindowMaterial> {
        self.inner.window_material()
    }

    fn clear(&mut self, color: Color) {
        self.inner.clear(color);
    }

    fn load_font(&mut self, font_data: Vec<u8>) -> Result<FontId, engine::Error> {
        self.inner.load_font(font_data)
    }

    fn system_font(&mut self, family_name: &str) -> Option<FontId> {
        self.inner.system_font(family_name)
    }

    fn font_families(&self) -> Vec<FontFamilyInfo> {
        self.inner.font_families()
    }

    fn find_font(&mut self, name: &str) -> Option<FontId> {
        self.inner.find_font(name)
    }

    fn set_generic(&mut self, family: FontFamily, font: FontId) -> Result<(), engine::Error> {
        self.inner.set_generic(family, font)
    }

    fn create_texture(&mut self, image: &DecodedImage) -> Result<TextureHandle, engine::Error> {
        self.inner.create_texture(image)
    }

    fn update_texture(
        &mut self,
        texture: TextureHandle,
        origin: (u32, u32),
        image: &DecodedImage,
    ) -> Result<(), engine::Error> {
        self.inner.update_texture(texture, origin, image)
    }

    fn destroy_texture(&mut self, texture: TextureHandle) -> Result<(), engine::Error> {
        self.inner.destroy_texture(texture)
    }

    fn max_texture_dimension(&self) -> Option<u32> {
        self.inner.max_texture_dimension()
    }

    fn create_mesh(&mut self, mesh: &MeshData) -> Result<MeshHandle, engine::Error> {
        self.inner.create_mesh(mesh)
    }

    fn destroy_mesh(&mut self, mesh: MeshHandle) -> Result<(), engine::Error> {
        self.inner.destroy_mesh(mesh)
    }

    fn mesh_status(&self, mesh: MeshHandle) -> Result<MeshStatus, engine::Error> {
        self.inner.mesh_status(mesh)
    }

    fn diagnostics(&self) -> Diagnostics {
        self.inner.diagnostics()
    }
}

pub(super) struct FakeWindow {
    pub(super) host: Host,
    pub(super) titles: Vec<String>,
}

impl Window for FakeWindow {
    fn set_title(&mut self, title: &str) {
        self.titles.push(title.to_owned());
    }

    fn host(&mut self) -> &mut dyn UiHost {
        &mut self.host
    }
}

/// The two ways to run an application: pavo-ui alone, and the runner of the SDK around it.
pub(super) trait Driver {
    fn deliver(&mut self, event: PlatformEvent, window: &mut FakeWindow);
}

impl<A: Ui> Driver for UiApp<A>
where
    A::Msg: Clone + 'static,
{
    fn deliver(&mut self, event: PlatformEvent, window: &mut FakeWindow) {
        self.handle(event, &mut window.host);
    }
}

impl<A: Ui> Driver for Runner<A>
where
    A::Msg: Clone + 'static,
{
    fn deliver(&mut self, event: PlatformEvent, window: &mut FakeWindow) {
        self.handle(event, window);
    }
}

/// An application in a fake window.
pub(super) struct Stage<D> {
    pub(super) driver: D,
    pub(super) window: FakeWindow,
    pub(super) painted: Option<DisplayList>,
}

impl<D: Driver> Stage<D> {
    pub(super) fn new(driver: D) -> Self {
        let window = FakeWindow {
            host: Host {
                inner: FakeHost::new(),
                commands: Vec::new(),
            },
            titles: Vec::new(),
        };
        Self {
            driver,
            window,
            painted: None,
        }
    }

    /// Delivers one event, then the frames it asked for, like the engine.
    pub(super) fn send(&mut self, event: PlatformEvent) -> &mut Self {
        self.deliver(event);
        for _ in 0..8 {
            if self.window.host.exited() || !self.window.host.take_redraw_request() {
                return self;
            }
            self.deliver(PlatformEvent::RedrawRequested);
        }
        panic!("the application asks for frames without end");
    }

    /// Delivers one event, and the answer to a read of the clipboard that it made. Like the engine, the host allows a
    /// read only while a key or a mouse button is handled, and answers right after the event that asked.
    pub(super) fn deliver(&mut self, event: PlatformEvent) {
        self.window.host.begin_event(&event);
        self.driver.deliver(event.clone(), &mut self.window);
        if let Some(list) = self.window.host.end_event(&event) {
            self.painted = Some(list);
        }
        if let Some(answer) = self.window.host.take_clipboard_answer() {
            self.deliver(PlatformEvent::ClipboardText(answer));
        }
    }

    pub(super) fn open(&mut self) -> &mut Self {
        self.send(resized(WINDOW))
    }

    pub(super) fn key(&mut self, key: Key) -> &mut Self {
        self.chord(key, NONE)
    }

    /// Presses and releases `key` while `modifiers` are held.
    pub(super) fn chord(&mut self, key: Key, modifiers: Modifiers) -> &mut Self {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            self.send(PlatformEvent::key(key.clone(), state, false, modifiers));
        }
        self
    }

    /// Like [`chord`](Self::chord), for a press that the engine finds the text `text` in.
    pub(super) fn chord_with_text(&mut self, text: &str, modifiers: Modifiers) -> &mut Self {
        let key = |state| PlatformEvent::key(character(text), state, false, modifiers);
        self.send(key(ButtonState::Pressed).with_text(text))
            .type_text(text)
            .send(key(ButtonState::Released))
    }

    pub(super) fn type_text(&mut self, text: &str) -> &mut Self {
        self.send(PlatformEvent::TextInput(text.to_owned()))
    }
}

impl<A: Ui> Stage<Runner<A>>
where
    A::Msg: Clone + 'static,
{
    pub(super) fn of(application: Application<A>) -> Self {
        Self::new(parts(application).1)
    }

    /// The state of the application. Mutable access makes pavo-ui build the view again at the next frame.
    pub(super) fn state(&mut self) -> &mut A {
        &mut self.driver.ui.app_mut().state
    }

    /// A frame that builds the view again.
    pub(super) fn rebuild(&mut self) -> &mut Self {
        self.driver.ui.app_mut();
        self.send(PlatformEvent::RedrawRequested)
    }
}

pub(super) fn parts<A: Ui>(application: Application<A>) -> (WindowConfig, Runner<A>)
where
    A::Msg: Clone + 'static,
{
    application.into_parts().expect("valid shortcuts")
}

pub(super) fn character(text: &str) -> Key {
    Key::Character(text.to_owned())
}

pub(super) fn resized(size: Size) -> PlatformEvent {
    PlatformEvent::resized(size, 1.0)
}

pub(super) fn pointer(position: Point) -> [PlatformEvent; 3] {
    let button = |state| PlatformEvent::pointer_button(PointerButton::Primary, state, position);
    [
        PlatformEvent::pointer_moved(position),
        button(ButtonState::Pressed),
        button(ButtonState::Released),
    ]
}

#[derive(Clone)]
pub(super) enum Msg {
    Name(String),
    Save,
}

/// A small form. Its view is rejected while `duplicate` names a key that two children get.
#[derive(Debug, Clone, PartialEq, Default)]
pub(super) struct Form {
    pub(super) name: String,
    pub(super) saved: u32,
    pub(super) duplicate: Option<&'static str>,
}

impl Ui for Form {
    type Msg = Msg;

    fn update(&mut self, msg: Msg) {
        match msg {
            Msg::Name(name) => self.name = name,
            Msg::Save => self.saved += 1,
        }
    }

    fn view(&self) -> Element<Msg> {
        let mut children = vec![
            Element::label(format!("{} saved {} times", self.name, self.saved)),
            Element::text_input(TextInput::new(self.name.clone(), Msg::Name)).with_key("name"),
            Element::button("Save", Msg::Save).with_key("save"),
        ];
        if let Some(key) = self.duplicate {
            children.extend([1, 2].map(|_| Element::label("twice").with_key(key)));
        }
        Element::column(children).gap(8.0)
    }
}

pub(super) fn form() -> Application<Form> {
    Application::new("Form", Form::default())
}

/// Collects the reports of an application.
pub(super) type Reports = Rc<RefCell<Vec<Error>>>;

pub(super) fn reporting<A: Ui>(application: Application<A>) -> (Stage<Runner<A>>, Reports)
where
    A::Msg: Clone + 'static,
{
    let reports = Reports::default();
    let log = Rc::clone(&reports);
    let application = application.on_error(move |error| log.borrow_mut().push(error.clone()));
    (Stage::of(application), reports)
}

pub(super) fn texts(reports: &Reports) -> Vec<String> {
    reports.borrow().iter().map(Error::to_string).collect()
}

pub(super) fn name_in_title(form: &Form) -> String {
    format!("Form: {}", form.name)
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Order {
    Text(String),
    Start,
    Save,
    Find,
    Close,
    Stay,
    Quit,
}

/// An application with a text field, which shows the messages that it received.
#[derive(Default)]
pub(super) struct Editor {
    pub(super) text: String,
    pub(super) received: Vec<Order>,
    /// The key that `on_key` handles itself.
    pub(super) own_key: Option<Key>,
    /// `on_platform_event` handles every event itself.
    pub(super) own_events: bool,
    pub(super) asking: bool,
}

impl Ui for Editor {
    type Msg = Order;

    fn update(&mut self, order: Order) {
        match &order {
            Order::Text(text) => self.text.clone_from(text),
            Order::Close => self.asking = true,
            Order::Stay => self.asking = false,
            _ => {}
        }
        self.received.push(order);
    }

    fn view(&self) -> Element<Order> {
        let mut layers = vec![
            Element::label(format!("{:?}", self.received)),
            Element::text_input(TextInput::new(self.text.clone(), Order::Text)).with_key("text"),
        ];
        if self.asking {
            let question = Modal::new(Element::label("Quit?")).on_dismiss(Order::Stay);
            layers.push(Element::modal(question));
        }
        Element::stack(layers)
    }

    fn on_message(&mut self, order: Order, cx: &mut UiCx<'_>) {
        match order {
            Order::Start => {
                cx.focus(&WidgetId::from_keys(["text"]));
            }
            Order::Quit => cx.exit(),
            _ => {}
        }
        self.update(order);
    }

    fn on_key(&mut self, press: &KeyPress, _: &mut UiCx<'_>) -> EventFlow {
        if Some(&press.key) == self.own_key.as_ref() {
            EventFlow::Handled
        } else {
            EventFlow::Continue
        }
    }

    fn on_platform_event(&mut self, _: &PlatformEvent, _: &mut UiCx<'_>) -> EventFlow {
        if self.own_events {
            EventFlow::Handled
        } else {
            EventFlow::Continue
        }
    }
}

pub(super) fn editor() -> Application<Editor> {
    Application::new("Editor", Editor::default())
}

impl Stage<Runner<Editor>> {
    /// A window whose text field has the focus.
    pub(super) fn editing(application: Application<Editor>) -> Self {
        let mut stage = Self::of(application);
        stage.open().key(Key::Named(NamedKey::Tab));
        assert!(stage.driver.ui.runtime().focused().is_some(), "no focus");
        stage
    }

    /// The messages since the last call.
    pub(super) fn received(&mut self) -> Vec<Order> {
        std::mem::take(&mut self.state().received)
    }

    pub(super) fn painted(&self) -> String {
        dump_display_list(self.painted.as_ref().expect("a frame"))
    }
}
