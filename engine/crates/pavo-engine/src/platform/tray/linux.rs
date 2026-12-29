//! Khay trên Linux: giao thức StatusNotifierItem và menu `com.canonical.dbusmenu`, tự viết trên `zbus` (ADR 0024 QĐ-2).
//!
//! `zbus` trả lời desktop trên luồng của nó, đọc từ [`Face`]; mọi việc khác chạy trên luồng khay. Kết nối D-Bus thuộc
//! [`SystemBackend`]: dựng lại icon là mở kết nối mới.

use std::collections::HashMap;
use std::pin::{Pin, pin};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use pollster::block_on;
// Trait để đọc luồng tín hiệu của `zbus`. Lấy từ chỗ macro của `zbus` lấy, để không khai thêm một phụ thuộc trực tiếp (ADR 0024 QĐ-2).
use zbus::export::futures_core::Stream;
use zbus::object_server::SignalEmitter;
use zbus::proxy::{CacheProperties, OwnerChangedStream, SignalStream};
use zbus::{Connection, ObjectPath, OwnedVariant, Proxy, Variant, fdo, interface};

use super::rules::{
    ClickQueue, MenuChange, NextClick, NumberedMenu, argb, cgroup_is_snap, menu_label,
};
use super::worker::{Backend, Changes, Desired, Refused, Sink};
use super::{Item, TrayError, TrayEvent};
use crate::graphics::image::DecodedImage;
use crate::time::Instant;

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";

/// Mất D-Bus lần nữa trong khoảng này sau khi dựng lại thì dừng, để không lặp mãi.
const LOSS_LIMIT: Duration = Duration::from_secs(10);

/// Ảnh như giao thức đòi: rộng, cao, điểm ảnh ARGB.
type Pixmap = (i32, i32, Vec<u8>);

/// Tooltip như giao thức đòi: tên icon, ảnh, tiêu đề, mô tả.
type ToolTip = (String, Vec<Pixmap>, String, String);

/// Thuộc tính của một mục menu. Thiếu nghĩa là giá trị mặc định của giao thức.
type Properties = HashMap<&'static str, Variant<'static>>;

/// Một mục menu, thuộc tính và các mục con của nó.
type Layout = (i32, Properties, Vec<Variant<'static>>);

/// Một sự kiện của menu: mã số, tên, dữ liệu, lúc xảy ra.
type MenuEvent = (i32, String, OwnedVariant, u32);

/// Những gì desktop đọc được, và những cú bấm nó gửi tới. Khoá chỉ giữ trong chốc lát.
struct Face {
    state: Mutex<State>,
    /// Báo khi có token mới.
    token: Condvar,
}

struct State {
    id: String,
    icon: DecodedImage,
    tooltip: String,
    menu: NumberedMenu,
    /// `None`: cú bấm vào chỗ không còn trong menu. Nó vẫn ở trong hàng để nhận token đi kèm.
    clicks: ClickQueue<Option<TrayEvent>>,
    /// Đánh thức luồng khay khi có cú bấm.
    waker: Option<Waker>,
}

/// Phần của [`Face`] thật sự đã đổi.
struct Changed {
    icon: bool,
    tooltip: bool,
    menu: Option<MenuChange>,
}

impl Face {
    fn new(desired: &Desired) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State {
                id: desired.id.clone(),
                icon: desired.icon.clone(),
                tooltip: desired.tooltip.clone(),
                menu: NumberedMenu::new(&desired.menu),
                clicks: ClickQueue::default(),
                waker: None,
            }),
            token: Condvar::new(),
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn update(&self, desired: &Desired, changes: Changes) -> Changed {
        let mut state = self.lock();
        let changed = Changed {
            icon: changes.icon && state.icon != desired.icon,
            tooltip: changes.tooltip && state.tooltip != desired.tooltip,
            menu: changes.menu.then(|| state.menu.replace(&desired.menu)),
        };
        if changed.icon {
            state.icon = desired.icon.clone();
        }
        if changed.tooltip {
            state.tooltip.clone_from(&desired.tooltip);
        }
        changed
    }

    /// Xếp một cú bấm vào hàng. Không gửi thẳng tới ứng dụng: token của nó có thể tới sau.
    fn click(&self, event: Option<TrayEvent>) {
        let mut state = self.lock();
        state.clicks.click(event, Instant::now());
        let waker = state.waker.clone();
        drop(state);
        if let Some(waker) = waker {
            waker.wake();
        }
    }

    /// Bấm mục số `number`. `false`: menu không có số đó, thường là cú bấm của menu cũ.
    fn click_item(&self, number: i32) -> bool {
        let item = self.lock().menu.item(number).cloned();
        let found = item.is_some();
        self.click(match item {
            Some(Item::Action { id, .. } | Item::Check { id, .. }) => Some(TrayEvent::MenuItem {
                id,
                activation_token: None,
            }),
            Some(Item::Disabled { .. } | Item::Separator) | None => None,
        });
        found
    }

    fn give_token(&self, token: String) {
        self.lock().clicks.token(token, Instant::now());
        self.token.notify_all();
    }

    /// Chuyển các cú bấm tới ứng dụng. Cú bấm chưa có token thì chờ, tối đa 20 ms: `zbus` nhận token trên luồng của nó.
    fn deliver_clicks(&self, sink: &Sink, waker: &Waker) {
        let mut state = self.lock();
        state.waker = Some(waker.clone());
        loop {
            match state.clicks.next(Instant::now()) {
                NextClick::Ready(event, token) => {
                    if let Some(event) = event {
                        sink.event(with_token(event, token));
                    }
                }
                NextClick::Wait(time) => {
                    let waited = self.token.wait_timeout(state, time);
                    state = waited.unwrap_or_else(PoisonError::into_inner).0;
                }
                NextClick::Empty => return,
            }
        }
    }
}

fn with_token(mut event: TrayEvent, token: Option<String>) -> TrayEvent {
    if let TrayEvent::Activated { activation_token }
    | TrayEvent::MenuItem {
        activation_token, ..
    } = &mut event
    {
        *activation_token = token;
    }
    event
}

/// Icon trên D-Bus. `spawn = false`: lời gọi được xử lý đúng thứ tự tới, nên token gửi trước cú bấm luôn tới trước nó.
struct ItemInterface(Arc<Face>);

#[interface(name = "org.kde.StatusNotifierItem", spawn = false)]
impl ItemInterface {
    fn activate(&self, _x: i32, _y: i32) {
        self.0.click(Some(TrayEvent::Activated {
            activation_token: None,
        }));
    }

    fn provide_xdg_activation_token(&self, token: String) {
        self.0.give_token(token);
    }

    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> String {
        self.0.lock().id.clone()
    }

    #[zbus(property)]
    fn title(&self) -> String {
        self.0.lock().id.clone()
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    /// `false`: bấm trái là `Activate`, không phải mở menu.
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<Pixmap> {
        let icon = self.0.lock().icon.clone();
        // Cạnh đã kiểm là từ 16 đến 256.
        vec![(icon.width() as i32, icon.height() as i32, argb(icon.rgba()))]
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn overlay_icon_pixmap(&self) -> Vec<Pixmap> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn attention_icon_pixmap(&self) -> Vec<Pixmap> {
        Vec::new()
    }

    #[zbus(property)]
    fn attention_movie_name(&self) -> &str {
        ""
    }

    /// Chữ nằm ở tiêu đề, không ở mô tả: chỗ đó đọc thẻ HTML.
    #[zbus(property)]
    fn tool_tip(&self) -> ToolTip {
        let title = self.0.lock().tooltip.clone();
        (String::new(), Vec::new(), title, String::new())
    }

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

/// Menu trên D-Bus: một gốc (số 0) và một tầng mục.
struct MenuInterface(Arc<Face>);

/// Thuộc tính của mục số `number`, chỉ những tên trong `names` (rỗng là tất cả). `None`: không có mục đó.
fn properties(menu: &NumberedMenu, number: i32, names: &[String]) -> Option<Properties> {
    let mut properties = match number {
        0 => HashMap::from([("children-display", "submenu".into())]),
        _ => item_properties(menu.item(number)?),
    };
    if !names.is_empty() {
        properties.retain(|name, _| names.iter().any(|wanted| wanted == name));
    }
    Some(properties)
}

fn item_properties(item: &Item) -> Properties {
    let label = |text: &str| ("label", menu_label(text, '_').into());
    match item {
        Item::Action { label: text, .. } => HashMap::from([label(text)]),
        Item::Check {
            label: text,
            checked,
            ..
        } => HashMap::from([
            label(text),
            ("toggle-type", "checkmark".into()),
            ("toggle-state", i32::from(*checked).into()),
        ]),
        Item::Disabled { label: text } => HashMap::from([label(text), ("enabled", false.into())]),
        Item::Separator => HashMap::from([("type", "separator".into())]),
    }
}

fn unknown_item() -> fdo::Error {
    fdo::Error::InvalidArgs("no such menu item".into())
}

#[interface(name = "com.canonical.dbusmenu", spawn = false)]
impl MenuInterface {
    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> fdo::Result<(u32, Layout)> {
        let state = self.0.lock();
        let of = |number| properties(&state.menu, number, &property_names);
        let own = of(parent_id).ok_or_else(unknown_item)?;
        let mut children = Vec::new();
        // Độ sâu âm là không giới hạn. Chỉ gốc có mục con.
        if parent_id == 0 && recursion_depth != 0 {
            for number in state.menu.numbers() {
                let row: Layout = (number, of(number).unwrap_or_default(), Vec::new());
                children.push(row.into());
            }
        }
        Ok((state.menu.revision(), (parent_id, own, children)))
    }

    /// `ids` rỗng là mọi mục.
    fn get_group_properties(
        &self,
        ids: Vec<i32>,
        property_names: Vec<String>,
    ) -> Vec<(i32, Properties)> {
        let state = self.0.lock();
        let ids = if ids.is_empty() {
            std::iter::once(0).chain(state.menu.numbers()).collect()
        } else {
            ids
        };
        let of = |id| Some((id, properties(&state.menu, id, &property_names)?));
        ids.into_iter().filter_map(of).collect()
    }

    fn get_property(&self, id: i32, name: String) -> fdo::Result<OwnedVariant> {
        let mut found = properties(&self.0.lock().menu, id, &[]).ok_or_else(unknown_item)?;
        let value = found
            .remove(name.as_str())
            .ok_or_else(|| fdo::Error::InvalidArgs("the property has its default value".into()))?;
        Ok(value.try_into_owned()?)
    }

    fn event(
        &self,
        id: i32,
        event_id: &str,
        _data: Variant<'_>,
        _timestamp: u32,
    ) -> fdo::Result<()> {
        self.handle(id, event_id)
            .then_some(())
            .ok_or_else(unknown_item)
    }

    /// Trả các số không có trong menu; không số nào có thì là lỗi, như giao thức đòi.
    fn event_group(&self, events: Vec<MenuEvent>) -> fdo::Result<Vec<i32>> {
        let mut unknown = Vec::new();
        for (id, event_id, ..) in &events {
            if !self.handle(*id, event_id) {
                unknown.push(*id);
            }
        }
        if !events.is_empty() && unknown.len() == events.len() {
            return Err(unknown_item());
        }
        Ok(unknown)
    }

    /// Luôn `false`: menu đổi thì đã có tín hiệu.
    fn about_to_show(&self, id: i32) -> fdo::Result<bool> {
        self.has(id).then_some(false).ok_or_else(unknown_item)
    }

    fn about_to_show_group(&self, ids: Vec<i32>) -> fdo::Result<(Vec<i32>, Vec<i32>)> {
        let count = ids.len();
        let unknown: Vec<_> = ids.into_iter().filter(|id| !self.has(*id)).collect();
        if count > 0 && unknown.len() == count {
            return Err(unknown_item());
        }
        Ok((Vec::new(), unknown))
    }

    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        Vec::new()
    }

    #[zbus(signal)]
    async fn items_properties_updated(
        emitter: &SignalEmitter<'_>,
        updated: Vec<(i32, Properties)>,
        removed: Vec<(i32, Vec<String>)>,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn layout_updated(
        emitter: &SignalEmitter<'_>,
        revision: u32,
        parent: i32,
    ) -> zbus::Result<()>;
}

impl MenuInterface {
    fn has(&self, number: i32) -> bool {
        number == 0 || self.0.lock().menu.item(number).is_some()
    }

    /// `false`: menu không có mục đó, hay gốc bị bấm.
    fn handle(&self, number: i32, event: &str) -> bool {
        if event == "clicked" {
            self.0.click_item(number)
        } else {
            self.has(number)
        }
    }
}

/// Những tin làm đổi câu trả lời "desktop có hiện được icon không".
struct WatcherSignals {
    owner: OwnerChangedStream<'static>,
    hosts: [SignalStream<'static>; 2],
}

enum WatcherChange {
    /// Có watcher mới (`true`), hay watcher biến mất.
    Owner(bool),
    Host,
}

impl WatcherSignals {
    async fn subscribe(watcher: &Proxy<'static>) -> zbus::Result<Self> {
        Ok(Self {
            owner: watcher.receive_owner_changed().await?,
            hosts: [
                watcher
                    .receive_signal("StatusNotifierHostRegistered")
                    .await?,
                watcher
                    .receive_signal("StatusNotifierHostUnregistered")
                    .await?,
            ],
        })
    }

    /// `None`: kết nối đã đóng.
    fn poll_next(&mut self, cx: &mut Context<'_>) -> Poll<Option<WatcherChange>> {
        if let Poll::Ready(owner) = Pin::new(&mut self.owner).poll_next(cx) {
            return Poll::Ready(owner.map(|owner| WatcherChange::Owner(owner.is_some())));
        }
        for hosts in &mut self.hosts {
            if let Poll::Ready(signal) = Pin::new(hosts).poll_next(cx) {
                return Poll::Ready(signal.map(|_| WatcherChange::Host));
            }
        }
        Poll::Pending
    }
}

/// Đăng ký icon với khay của desktop, đăng ký lại khi khay trở lại, và báo khi desktop hiện được hay không hiện được icon.
///
/// Hiện được khi có cả watcher lẫn nơi hiển thị (host). Desktop trả lỗi hay chưa có khay không phải lỗi của ta: chờ nó đổi.
async fn watch(watcher: &Proxy<'static>, mut signals: WatcherSignals, name: &str, sink: &Sink) {
    let register = async || {
        let answer: zbus::Result<()> = watcher.call("RegisterStatusNotifierItem", &(name,)).await;
        answer.is_ok()
    };
    let mut registered = register().await;
    loop {
        // Tin của host chỉ là lời nhắc hỏi lại: nó có thể đã cũ.
        let host = watcher.get_property("IsStatusNotifierHostRegistered");
        sink.available(registered && host.await.unwrap_or(false));
        match std::future::poll_fn(|cx| signals.poll_next(cx)).await {
            Some(WatcherChange::Owner(present)) => registered = present && register().await,
            Some(WatcherChange::Host) => {}
            None => return,
        }
    }
}

pub(super) struct SystemBackend {
    face: Arc<Face>,
    sink: Sink,
    connection: Connection,
    /// Phục vụ watcher; xong khi kết nối đã đóng.
    lost: Pin<Box<dyn Future<Output = ()>>>,
    send_failed: bool,
}

impl SystemBackend {
    /// Desktop chưa có khay thì vẫn thành công, và báo qua `sink`.
    pub(super) fn create(desired: &Desired, sink: Sink) -> Result<Self, TrayError> {
        block_on(Self::connect(desired, sink))
            .map_err(|error| TrayError::Unavailable(format!("D-Bus: {error}")))
    }

    async fn connect(desired: &Desired, sink: Sink) -> zbus::Result<Self> {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        let face = Face::new(desired);
        let mut builder = zbus::connection::Builder::session()
            .serve_at(ITEM_PATH, ItemInterface(face.clone()))
            .serve_at(MENU_PATH, MenuInterface(face.clone()));
        // Giao thức đòi một tên theo tiến trình; nơi không cho lấy tên thì dùng tên riêng của kết nối.
        let own_name = (!is_sandboxed()).then(|| {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            format!("org.kde.StatusNotifierItem-{}-{number}", std::process::id())
        });
        if let Some(name) = &own_name {
            builder = builder.name(name.clone());
        }
        let connection = builder.build().await?;
        let unique = || connection.unique_name().map(ToString::to_string);
        let name = own_name.or_else(unique).unwrap_or_default();

        let watcher: Proxy<'static> = zbus::proxy::Builder::new(&connection)
            .destination(WATCHER)
            .path("/StatusNotifierWatcher")
            .interface(WATCHER)
            // Bộ nhớ đệm gọi `GetAll`, mà Snap cấm.
            .cache_properties(CacheProperties::No)
            .build()
            .await?;
        // Nghe trước rồi mới đăng ký, để không lỡ thay đổi nào ở giữa.
        let signals = WatcherSignals::subscribe(&watcher).await?;
        let lost = {
            let (connection, sink) = (connection.clone(), sink.clone());
            async move {
                let mut watch = pin!(watch(&watcher, signals, &name, &sink));
                let mut closed = pin!(connection.closed());
                let mut watching = true;
                std::future::poll_fn(|cx| {
                    watching = watching && watch.as_mut().poll(cx).is_pending();
                    closed.as_mut().poll(cx)
                })
                .await;
            }
        };
        Ok(Self {
            face,
            sink,
            connection,
            lost: Box::pin(lost),
            send_failed: false,
        })
    }

    /// Báo cho desktop những gì đã đổi.
    async fn announce(&self, changed: Changed) -> zbus::Result<()> {
        let item = SignalEmitter::new(&self.connection, ITEM_PATH)?;
        if changed.icon {
            ItemInterface::new_icon(&item).await?;
        }
        if changed.tooltip {
            ItemInterface::new_tool_tip(&item).await?;
        }
        let menu = SignalEmitter::new(&self.connection, MENU_PATH)?;
        match changed.menu {
            Some(MenuChange::Items(numbers)) if !numbers.is_empty() => {
                let updated = {
                    let state = self.face.lock();
                    let of = |number| Some((number, properties(&state.menu, number, &[])?));
                    numbers.into_iter().filter_map(of).collect()
                };
                MenuInterface::items_properties_updated(&menu, updated, Vec::new()).await?;
            }
            Some(MenuChange::Layout) => {
                let revision = self.face.lock().menu.revision();
                MenuInterface::layout_updated(&menu, revision, 0).await?;
            }
            Some(MenuChange::Items(_)) | None => {}
        }
        Ok(())
    }
}

impl Backend for SystemBackend {
    fn block_on(future: impl Future<Output = ()>) {
        block_on(future);
    }

    /// Không gửi được là đã mất kết nối: `poll_broken` báo ở lượt sau, để luật [`LOSS_LIMIT`] tính cả lần này.
    fn apply(&mut self, desired: &Desired, changes: Changes) -> Result<(), Refused> {
        let changed = self.face.update(desired, changes);
        self.send_failed |= block_on(self.announce(changed)).is_err();
        Ok(())
    }

    fn poll_broken(&mut self, cx: &mut Context<'_>) -> Poll<()> {
        self.face.deliver_clicks(&self.sink, cx.waker());
        if self.send_failed {
            return Poll::Ready(());
        }
        self.lost.as_mut().poll(cx)
    }

    fn loss_limit(&self) -> Option<Duration> {
        Some(LOSS_LIMIT)
    }
}

impl Drop for SystemBackend {
    /// Đóng kết nối là gỡ icon: khay của desktop thấy tên của nó biến mất.
    fn drop(&mut self) {
        let _ = block_on(self.connection.clone().close());
    }
}

/// Flatpak và Snap không cho lấy tên D-Bus mà giao thức đòi.
fn is_sandboxed() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
        || std::fs::read_to_string("/proc/self/cgroup").is_ok_and(|text| cgroup_is_snap(&text))
}
