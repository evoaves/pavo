//! Component library: Text, Button, Input, Checkbox, ScrollView... High-level layouts built on the engine's layout
//! (Split, Dock, Responsive...). Typed style API, design tokens (color, typography, spacing, radius). Light/Dark theme.
//! Icon set.
//!
//! Currently available (experimental): the immutable description tree [`Element`] with element-level layout properties.
//! The layout and paint algorithms live in other modules; event handling is in `dispatch`, configured by
//! element-level interaction properties ([`InteractionProps`]).

use std::sync::Arc;

use crate::callback::Callback;
use crate::components::kinds::canvas::Canvas;
use crate::components::kinds::checkbox::Checkbox;
use crate::components::kinds::dock::DockParts;
use crate::components::kinds::drag::{DragEvent, DragReport};
use crate::components::kinds::icon_button::IconButton;
use crate::components::kinds::image::Image;
use crate::components::kinds::list::ListEntry;
use crate::components::kinds::modal::Placement;
use crate::components::kinds::popup::Anchor;
use crate::components::kinds::progress::ProgressBar;
use crate::components::kinds::radio::{Radio, RadioSpec};
use crate::components::kinds::rich_text::{RichText, TextLink};
use crate::components::kinds::slider::Slider;
use crate::components::kinds::split::{SplitAxis, SplitSpec};
use crate::components::kinds::switch::Switch;
use crate::components::kinds::tabs::TabBar;
use crate::components::kinds::text_area::TextArea;
use crate::components::kinds::text_input::TextInput;
use crate::components::kinds::virtual_list::VirtualList;
use crate::components::kinds::window_buttons::WindowButton;
use crate::engine::geometry::{Point, Size};
use crate::engine::input::{CursorIcon, Key as InputKey, NamedKey};
use crate::engine::text::{FontStyle, FontWeight, TextDirection, TextStyle};
use crate::id::Key;
use crate::layout_types::{Align, Insets, Justify, LayoutProps, Length};
use crate::themes::{ColorRole, Typography};

pub use crate::themes::roles::{BorderRole, Elevation, SurfaceRole, TextRole};

pub(crate) mod kinds;

/// Experimental: The tone of a button.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum Tone {
    /// Secondary button (`surface_variant` background, `on_surface` text).
    #[default]
    Secondary,
    /// Primary button (`primary` background, `on_primary` text).
    Primary,
    /// Danger button (`error` background, `on_error` text).
    Danger,
    /// Button with no background and no border (`primary` text).
    Ghost,
}

/// Experimental: What happens to a text of one line that is wider than its place, see [`Element::text_overflow`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum TextOverflow {
    /// Nothing marks it: the text of a label or a button is drawn whole, also outside its place, and the label of a tab and
    /// the text of a table cell are cut off at the edge.
    #[default]
    Plain,
    /// The start stays and the end becomes "…": `Annual rep…`.
    Ellipsis,
    /// The end stays and the start becomes "…": `…/2026/report.pdf`. For paths, whose last part says the most.
    EllipsisStart,
}

/// Experimental: Element-level style properties (set with builders). The default style depends on the kind:
/// `Element::panel` presets `surface = Surface`; a secondary button (`Tone::Secondary`) gets an `Outline` border by
/// itself when `border` is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub struct StyleProps {
    /// Text role (type style).
    pub text: TextRole,
    /// Text weight; `None` follows the style of the role in the theme.
    pub font_weight: Option<FontWeight>,
    /// Text slant; `None` follows the style of the role in the theme.
    pub font_style: Option<FontStyle>,
    /// Explicit text color; `None` picks the "on" color of the nearest painted background.
    pub color: Option<ColorRole>,
    /// Background color (for buttons the background is decided by [`Tone`], so this field is ignored).
    pub surface: SurfaceRole,
    /// Border.
    pub border: BorderRole,
    /// Corner radius (dp); `None` follows the theme (Panel: `radius.medium`, Button: `radius.small`, others: 0).
    pub radius: Option<f32>,
    /// Elevation (see [`Element::elevation`]).
    pub elevation: Elevation,
    /// Tone (used by buttons only).
    pub tone: Tone,
    /// Lets the label text wrap according to the width.
    pub wrap: bool,
    /// What a text of one line does when it is too wide (see [`Element::text_overflow`]).
    pub text_overflow: TextOverflow,
    /// The reading direction of the text (see [`Element::text_direction`]).
    pub text_direction: TextDirection,
    /// Disabled: painted dimmed and with no hover/pressed state layer.
    pub disabled: bool,
}

impl StyleProps {
    /// Kiểu chữ của phần tử: kiểu của vai trò [`StyleProps::text`] trong `typography`, đè bằng độ đậm, kiểu nghiêng và
    /// hướng chữ đã đặt. Đo (`layouts`), vẽ (`widgets`) và khung ô nhập (`dispatch`) đều dựng kiểu chữ của phần tử ở đây, nên không lệch
    /// nhau; trường mới đổi kiểu chữ thì thêm ở đây và ở nhánh `LAYOUT | PAINT` của `invalidation::classify_style`.
    pub(crate) fn text_style(&self, typography: &Typography) -> TextStyle {
        let mut style = typography.style_for(self.text);
        if let Some(weight) = self.font_weight {
            style = style.with_weight(weight);
        }
        if let Some(slant) = self.font_style {
            style = style.with_style(slant);
        }
        style.with_direction(self.text_direction)
    }
}

/// Experimental: The widget kind together with its description data.
///
/// A closed `enum` was chosen over a `trait Widget` because: the Beta widget set is finite and owned by this crate; the
/// tree gets `Clone`/`PartialEq`/`Debug` from `derive` (no `dyn`, `Any`, or `box_clone` needed); the later
/// layout/paint/dispatch phases are exhaustively checked `match`es, so a missing implementation is a compile error. If
/// user-defined widgets are needed, add a `Custom` variant later. `#[non_exhaustive]` so that adding variants does not
/// break the API.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ElementKind<Msg> {
    /// Text label.
    Label {
        /// Content.
        text: String,
    },
    /// Push button.
    Button {
        /// Text on the button.
        label: String,
        /// Message emitted when pressed (None: the button is behaviorally disabled).
        on_press: Option<Msg>,
    },
    /// Background frame with border/rounded corners that contains children.
    Panel,
    /// Lays out children in a horizontal row.
    Row,
    /// Lays out children in a vertical column.
    Column,
    /// Stacks the children on top of each other.
    Stack,
    /// Vertical scroll area containing children.
    ScrollView,
    /// Experimental: Horizontal scroll area containing children; built with [`Element::scroll_row`].
    ScrollRow,
    /// Focus-trapping overlay (dialog, command palette); built with [`Element::modal`], has exactly one child, the
    /// content.
    Modal {
        /// Message emitted when the user clicks the scrim or presses Esc (`None`: there is nothing to emit, but the
        /// overlay still blocks what is underneath).
        on_dismiss: Option<Msg>,
        /// Position of the content within the overlay area.
        placement: Placement,
        /// Paints a dimming background (`scrim`) over the overlay area.
        scrim: bool,
        /// Key of the widget that receives focus when the modal opens (`None`, or not found: the first focusable
        /// widget).
        initial_focus: Option<Key>,
    },
    /// Area the app paints itself (see [`crate::widgets::canvas`]).
    Canvas {
        /// Canvas description (painter, event handler...).
        canvas: Canvas<Msg>,
    },
    /// Tab bar: a leaf element; the tabs are sub-areas computed by `widgets::tabs::TabStrip`.
    TabBar(TabBar<Msg>),
    /// Single-line text input (see [`crate::widgets::text_input`]): a leaf element.
    TextInput(TextInput<Msg>),
    /// Grouped list: a container that stacks [`ElementKind::ListEntry`] in a column; built with
    /// [`Element::list`]. Focusable (one Tab stop for the whole list).
    List,
    /// One row of a list: a group header or an item; a leaf element `controls.list_row_height` tall, built by
    /// [`Element::list`].
    ListEntry(ListEntry<Msg>),
    /// Multi-line text editor (see [`crate::widgets::text_area`]): a leaf element.
    TextArea(TextArea<Msg>),
    /// Virtual list (see [`crate::widgets::virtual_list`]): a container for which `UiApp` itself builds
    /// the [`ElementKind::ListEntry`] around the viewport; built with [`Element::virtual_list`].
    VirtualList(VirtualList<Msg>),
    /// Experimental: Panes separated by draggable dividers (see [`crate::widgets::split`]): the children are
    /// pane, divider, pane...; built with [`Element::split_pane`].
    SplitPane(SplitSpec<Msg>),
    /// Experimental: One divider of [`ElementKind::SplitPane`], built by [`Element::split_pane`]. Focusable with the
    /// keyboard; placed outside `split_pane` it does nothing.
    Splitter(SplitAxis),
    /// Experimental: Image (see [`crate::widgets::image`]): a leaf element, no focus; built with
    /// [`Element::image`].
    Image(Image),
    /// Experimental: Table (see [`crate::widgets::table`]): the first child is the header (`split_pane`), the
    /// next is a scroll area containing the list of rows; built with [`Element::table`].
    Table,
    /// Experimental: Labeled checkbox (see [`crate::widgets::checkbox`]); built with [`Element::checkbox`].
    Checkbox(Checkbox<Msg>),
    /// Experimental: Labeled on/off switch (see [`crate::widgets::switch`]); built with [`Element::switch`].
    Switch(Switch<Msg>),
    /// Experimental: Determinate progress bar (see [`crate::widgets::progress`]): a leaf element, takes no
    /// input; built with [`Element::progress_bar`].
    ProgressBar(ProgressBar),
    /// Experimental: Exactly-one-choice group (see [`crate::widgets::radio`]): a container that stacks
    /// [`ElementKind::Radio`] in a column, one Tab stop; built with [`Element::radio_group`].
    RadioGroup(RadioSpec<Msg>),
    /// Experimental: One item of [`ElementKind::RadioGroup`], built by [`Element::radio_group`]. Not focusable; placed
    /// outside a group it does nothing.
    Radio(Radio),
    /// Experimental: Slider that selects a number (see [`crate::widgets::slider`]): a leaf element, focusable;
    /// built with [`Element::slider`].
    Slider(Slider<Msg>),
    /// Experimental: Composable panel frame (see [`crate::widgets::dock`]): the children are the tab bar,
    /// content and dividers of every pane, laid out flat in tree order; built with [`Element::dock`].
    Dock(DockParts<Msg>),
    /// Experimental: Overlay anchored to a widget or a point (see [`crate::widgets::popup`]); built with
    /// [`Element::popup`], has exactly one child, the content.
    #[non_exhaustive]
    Popup {
        /// Where the content attaches.
        anchor: Anchor,
        /// Message emitted when the user clicks outside the content or presses Esc (`None`: there is nothing to emit,
        /// but the overlay still blocks what is underneath).
        on_dismiss: Option<Msg>,
        /// Key of the widget that receives focus when the popup opens (`None`, or not found: the first focusable
        /// widget).
        initial_focus: Option<Key>,
        /// The content is no narrower than the anchor.
        match_width: bool,
    },
    /// Experimental: Text made of styled runs that the user can select and copy (see
    /// [`crate::widgets::rich_text`]): a leaf element; built with [`Element::rich_text`].
    RichText(RichText),
    /// Experimental: Button that shows only an icon (see [`crate::widgets::icon_button`]): a leaf element; built with
    /// [`Element::icon_button`].
    IconButton(IconButton<Msg>),
    /// Experimental: One of the minimize, maximize and close buttons of the window (see
    /// [`crate::widgets::window_buttons`]): a leaf element; built with [`Element::window_buttons`].
    WindowButton(WindowButton),
    /// Experimental: A link inside an [`ElementKind::RichText`], its parent: it takes the place of its part of the text.
    /// Built by [`Element::markdown`](crate::widgets::markdown); anywhere else it has no area.
    TextLink(TextLink<Msg>),
}

/// Dữ liệu của phần tử mà chỉ trình đọc màn hình dùng.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Accessible {
    pub(crate) name: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) hint: Option<AccessibleHint>,
}

/// Vai của một phần tử trong widget ghép.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum AccessibleHint {
    /// Chỉ để sắp chỗ: không có node, các con thuộc tổ tiên gần nhất có node.
    Transparent,
    /// Lớp phủ là một menu.
    Menu,
    /// Lớp phủ là danh sách lựa chọn của `Select`.
    Choices,
    /// Nút mở danh sách lựa chọn; giá trị là lựa chọn hiện tại (nhãn nút có thêm mũi tên).
    Choice(String),
}

impl<Msg> ElementKind<Msg> {
    /// Experimental: Stable kind name (used to tell whether old state is still valid for the new widget).
    pub fn tag(&self) -> &'static str {
        match self {
            Self::Label { .. } => "label",
            Self::Button { .. } => "button",
            Self::Panel => "panel",
            Self::Row => "row",
            Self::Column => "column",
            Self::Stack => "stack",
            Self::ScrollView => "scroll_view",
            Self::ScrollRow => "scroll_row",
            Self::Modal { .. } => "modal",
            Self::Canvas { .. } => "canvas",
            Self::TabBar(_) => "tab_bar",
            Self::TextInput(_) => "text_input",
            Self::List => crate::components::kinds::list::LIST_TAG,
            Self::ListEntry(_) => crate::components::kinds::list::ENTRY_TAG,
            Self::TextArea(_) => "text_area",
            Self::VirtualList(_) => crate::components::kinds::virtual_list::VIRTUAL_TAG,
            Self::SplitPane(_) => crate::components::kinds::split::SPLIT_TAG,
            Self::Splitter(_) => crate::components::kinds::split::SPLITTER_TAG,
            Self::Image(_) => "image",
            Self::Table => crate::components::kinds::table::TABLE_TAG,
            Self::Checkbox(_) => "checkbox",
            Self::Switch(_) => "switch",
            Self::ProgressBar(_) => "progress_bar",
            Self::RadioGroup(_) => crate::components::kinds::radio::GROUP_TAG,
            Self::Radio(_) => crate::components::kinds::radio::RADIO_TAG,
            Self::Slider(_) => "slider",
            Self::Dock(_) => crate::components::kinds::dock::DOCK_TAG,
            Self::Popup { .. } => "popup",
            Self::RichText(_) => "rich_text",
            Self::IconButton(_) => "icon_button",
            Self::WindowButton(_) => "window_button",
            Self::TextLink(_) => "text_link",
        }
    }
}

/// Experimental: The navigation key groups a widget **keeps for itself** while focused, instead of letting the UI use
/// them (for example a terminal canvas keeps Tab, Esc and the arrows for the program running inside it).
///
/// Keys outside every group (letters, digits, Space, F1..F12...) always reach the focused widget; exception:
/// ContextMenu and Shift+F10 when it or an ancestor has [`Element::on_context_menu`] (a canvas with an event handler
/// still receives them first). App-level shortcuts ([`Ui::on_key`](crate::runtime::Ui::on_key)) and the focus-escape
/// chord (default `Ctrl+Shift+F6`) always run FIRST, so a widget that keeps every key still does not trap the user.
///
/// The struct is `#[non_exhaustive]`: build it with [`KeyCapture::NONE`], [`KeyCapture::ALL`] or the `with_*`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct KeyCapture {
    /// Tab (including Shift+Tab).
    pub tab: bool,
    /// Escape.
    pub escape: bool,
    /// The four arrow keys.
    pub arrows: bool,
    /// Enter.
    pub enter: bool,
    /// PageUp and PageDown.
    pub page_keys: bool,
    /// Home and End.
    pub home_end: bool,
}

impl KeyCapture {
    /// Experimental: Keeps no key (default): the UI uses every navigation key.
    pub const NONE: Self = Self {
        tab: false,
        escape: false,
        arrows: false,
        enter: false,
        page_keys: false,
        home_end: false,
    };

    /// Experimental: Keeps every navigation key group.
    pub const ALL: Self = Self {
        tab: true,
        escape: true,
        arrows: true,
        enter: true,
        page_keys: true,
        home_end: true,
    };

    /// Experimental: Sets the Tab group.
    #[must_use]
    pub const fn with_tab(mut self, yes: bool) -> Self {
        self.tab = yes;
        self
    }

    /// Experimental: Sets the Escape group.
    #[must_use]
    pub const fn with_escape(mut self, yes: bool) -> Self {
        self.escape = yes;
        self
    }

    /// Experimental: Sets the arrow group.
    #[must_use]
    pub const fn with_arrows(mut self, yes: bool) -> Self {
        self.arrows = yes;
        self
    }

    /// Experimental: Sets the Enter group.
    #[must_use]
    pub const fn with_enter(mut self, yes: bool) -> Self {
        self.enter = yes;
        self
    }

    /// Experimental: Sets the PageUp/PageDown group.
    #[must_use]
    pub const fn with_page_keys(mut self, yes: bool) -> Self {
        self.page_keys = yes;
        self
    }

    /// Experimental: Sets the Home/End group.
    #[must_use]
    pub const fn with_home_end(mut self, yes: bool) -> Self {
        self.home_end = yes;
        self
    }

    /// Experimental: Whether `key` belongs to a kept group (modifiers are ignored: `Shift+Tab` counts as Tab). Keys
    /// outside every navigation group always return `false` (they need no keeping, as they always reach the widget).
    pub fn holds(&self, key: &InputKey) -> bool {
        let InputKey::Named(named) = key else {
            return false;
        };
        match named {
            NamedKey::Tab => self.tab,
            NamedKey::Escape => self.escape,
            NamedKey::ArrowUp
            | NamedKey::ArrowDown
            | NamedKey::ArrowLeft
            | NamedKey::ArrowRight => self.arrows,
            NamedKey::Enter => self.enter,
            NamedKey::PageUp | NamedKey::PageDown => self.page_keys,
            NamedKey::Home | NamedKey::End => self.home_end,
            _ => false,
        }
    }

    /// Hợp của hai tập nhóm phím: giữ nhóm nào một trong hai giữ (canvas hợp `Canvas::key_capture` với
    /// `Element::key_capture`).
    pub(crate) const fn union(self, other: Self) -> Self {
        Self {
            tab: self.tab || other.tab,
            escape: self.escape || other.escape,
            arrows: self.arrows || other.arrows,
            enter: self.enter || other.enter,
            page_keys: self.page_keys || other.page_keys,
            home_end: self.home_end || other.home_end,
        }
    }

    /// Phím có thuộc nhóm điều hướng (Tab, Escape, mũi tên, Enter, PageUp/Down, Home/End) không, bất kể
    /// widget có giữ hay không.
    pub(crate) fn is_navigation(key: &InputKey) -> bool {
        Self::ALL.holds(key)
    }
}

/// Experimental: The keys that press a [`row`](Element::row) or [`column`](Element::column) with [`Element::on_press`], for
/// [`Element::press_keys`].
///
/// The struct is `#[non_exhaustive]`: start from [`PressKeys::NONE`] or [`PressKeys::ALL`] and change it with the `with_*`,
/// for example `PressKeys::NONE.with_enter(true)` for Enter only.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct PressKeys {
    /// Enter.
    pub enter: bool,
    /// Space.
    pub space: bool,
}

impl PressKeys {
    /// Experimental: No key. The element is still pressed with the pointer and by a screen reader.
    pub const NONE: Self = Self {
        enter: false,
        space: false,
    };

    /// Experimental: Enter and Space.
    pub const ALL: Self = Self {
        enter: true,
        space: true,
    };

    /// Experimental: Sets Enter.
    #[must_use]
    pub const fn with_enter(mut self, yes: bool) -> Self {
        self.enter = yes;
        self
    }

    /// Experimental: Sets Space.
    #[must_use]
    pub const fn with_space(mut self, yes: bool) -> Self {
        self.space = yes;
        self
    }
}

/// Experimental: Element-level interaction properties (set with [`Element::focusable`], [`Element::key_capture`],
/// [`Element::cursor_icon`], [`Element::focus_ring`]); `dispatch` reads them when hit-testing and routing keys, `paint`
/// reads `focus_ring_hidden`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct InteractionProps {
    /// `Some` is the user's intent; `None` uses the default of the widget kind (button: focusable; others: not).
    pub focusable: Option<bool>,
    /// The key groups the widget keeps while focused.
    pub key_capture: KeyCapture,
    /// Cursor shape on hover; `None` uses the default of the widget kind (button: hand; others: arrow).
    pub cursor: Option<CursorIcon>,
    /// Never draw the focus ring of this element (see [`Element::focus_ring`]).
    pub focus_ring_hidden: bool,
}

/// Experimental: A node of the interface description tree: conceptually immutable (rebuilt on every `view`), generic
/// over the message `Msg` that widgets can emit.
///
/// Children are allowed on every kind at this layer; what children mean for `Label`/`Button` is decided by layout.
#[derive(Debug, Clone, PartialEq)]
pub struct Element<Msg> {
    key: Option<Key>,
    kind: ElementKind<Msg>,
    children: Vec<Element<Msg>>,
    layout: LayoutProps,
    style: StyleProps,
    /// `padding` đã được gọi tường minh (kể cả với `Insets::ZERO`): chặn padding mặc định của loại widget.
    padding_set: bool,
    interaction: InteractionProps,
    /// Ngoài `InteractionProps` vì kiểu đó không generic theo `Msg` (và là `Copy`).
    on_context_menu: Option<Callback<Point, Msg>>,
    /// Nút: ↓ kích hoạt như Enter (`Select::button`).
    down_activates: bool,
    tooltip: Option<Arc<str>>,
    /// Chỉ trình đọc màn hình dùng; đa số phần tử không có.
    accessible: Option<Box<Accessible>>,
    /// Vùng cuộn: báo cho app khi vị trí "đang ở cuối" đổi.
    on_end_change: Option<Callback<bool, Msg>>,
    /// `row`, `column`: thông điệp khi bấm cả khung. `Box`: đa số phần tử không có, `Msg` có thể lớn.
    on_press: Option<Box<Msg>>,
    /// Phím bấm khung có `on_press`; `None`: app không chọn (Enter và Space, phím khác bị nuốt).
    press_keys: Option<PressKeys>,
    /// `row`, `column`: `None` là app không nói gì về trạng thái chọn (trình đọc không báo).
    selected: Option<bool>,
    on_drag: Option<DragReport<Msg>>,
    drop_target: bool,
    window_drag: bool,
}

impl<Msg> Element<Msg> {
    /// Experimental: Creates an element with no key and no children.
    pub fn new(kind: ElementKind<Msg>) -> Self {
        Self {
            key: None,
            kind,
            children: Vec::new(),
            layout: LayoutProps::default(),
            style: StyleProps::default(),
            padding_set: false,
            interaction: InteractionProps::default(),
            on_context_menu: None,
            down_activates: false,
            tooltip: None,
            accessible: None,
            on_end_change: None,
            on_press: None,
            press_keys: None,
            selected: None,
            on_drag: None,
            drop_target: false,
            window_drag: false,
        }
    }

    fn container(kind: ElementKind<Msg>, children: Vec<Self>) -> Self {
        Self {
            children,
            ..Self::new(kind)
        }
    }

    /// Experimental: Text label.
    pub fn label(text: impl Into<String>) -> Self {
        Self::new(ElementKind::Label { text: text.into() })
    }

    /// Experimental: Push button that emits `on_press` when pressed.
    pub fn button(label: impl Into<String>, on_press: Msg) -> Self {
        Self::new(ElementKind::Button {
            label: label.into(),
            on_press: Some(on_press),
        })
    }

    /// Experimental: Frame containing `children`.
    ///
    /// Default style: `surface` background (set `.surface(SurfaceRole::None)` to make it transparent).
    pub fn panel(children: Vec<Self>) -> Self {
        let mut panel = Self::container(ElementKind::Panel, children);
        panel.style.surface = SurfaceRole::Surface;
        panel
    }

    /// Experimental: Horizontal row.
    pub fn row(children: Vec<Self>) -> Self {
        Self::container(ElementKind::Row, children)
    }

    /// Experimental: Vertical column.
    pub fn column(children: Vec<Self>) -> Self {
        Self::container(ElementKind::Column, children)
    }

    /// Experimental: Layer stack.
    pub fn stack(children: Vec<Self>) -> Self {
        Self::container(ElementKind::Stack, children)
    }

    /// Experimental: Vertical scroll area. Clips children to its rect and shifts them by the widget's scroll
    /// offset (runtime state, [`UiRuntime::scroll_offset`](crate::runtime::UiRuntime::scroll_offset)), clamped to
    /// `[0, content - viewport]`; it has a 6 dp scrollbar thumb when the content is longer than the viewport **and**
    /// the thumb still has at least one physical pixel of travel in the track (a track only about `controls.min_target`
    /// tall has none: only the wheel and keys scroll, see [`ScrollInfo::thumb`](crate::layouts::ScrollInfo::thumb)).
    /// **The height must be constrained** (`.height(Length::Fixed(..))`, `Fill` in a parent that has a height, or
    /// `.max_size(..)`): with `Hug` it is as tall as its content and there is nothing to scroll.
    ///
    /// Scrolls with the wheel/touchpad (goes to the innermost `ScrollView` under the pointer that can still scroll), by
    /// dragging the scrollbar, and, while focused, with PageUp/PageDown/Home/End/arrows. Tab reaches every widget
    /// inside it, including widgets outside the viewport, and scrolls that widget into view. A `ScrollView` **is not
    /// focusable by default**: set [`Element::focusable`]`(true)` when the content has no focusable widget (text only)
    /// so it can be scrolled with the keyboard. `UiCx::scroll_into_view` scrolls to a widget at the app's request.
    pub fn scroll_view(children: Vec<Self>) -> Self {
        Self::container(ElementKind::ScrollView, children)
    }

    /// Experimental: Horizontal scroll area: arranges children like [`Element::row`], clips them to its rect
    /// and shifts them left by the scroll offset. Everything said at [`Element::scroll_view`] holds for it along the
    /// horizontal axis: the scrollbar sits against the bottom edge, the **width** must be constrained, and it is not
    /// focusable by default. A `Fill` child fills the viewport but is no narrower than its natural width, so an
    /// [`Element::table`] placed in here scrolls horizontally instead of shrinking columns when space is short.
    ///
    /// Scrolls with a horizontal wheel, touchpad, or Shift plus a vertical wheel; while focused, ←/→, PageUp/PageDown,
    /// Home/End.
    ///
    /// **Two axes:** put a `scroll_view` with its own width inside as a child. A diagonal touchpad event scrolls both,
    /// and the vertical scrollbar of the `scroll_view` always stays within the viewport of the `scroll_row`.
    ///
    /// ```
    /// use pavo_ui::components::Element;
    /// use pavo_ui::layouts::Length;
    /// let sheet: Element<()> = Element::label("...").width(Length::Fixed(2000.0));
    /// let body = Element::scroll_view(vec![sheet])
    ///     .width(Length::Fixed(2000.0))
    ///     .height(Length::Fill(1.0));
    /// let both = Element::scroll_row(vec![body]).fill();
    /// assert_eq!(both.tag(), "scroll_row");
    /// ```
    pub fn scroll_row(children: Vec<Self>) -> Self {
        Self::container(ElementKind::ScrollRow, children)
    }

    /// Experimental: Sets an explicit key (see the rules at `crate::runtime`).
    #[must_use]
    pub fn with_key(mut self, key: impl Into<Key>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Experimental: Appends a child at the end.
    #[must_use]
    pub fn with_child(mut self, child: Self) -> Self {
        self.children.push(child);
        self
    }

    /// Experimental: The explicit key, if any.
    pub fn key(&self) -> Option<&Key> {
        self.key.as_ref()
    }

    /// Experimental: The kind and data of the element.
    pub fn kind(&self) -> &ElementKind<Msg> {
        &self.kind
    }

    /// Experimental: Stable kind name, see [`ElementKind::tag`].
    pub fn tag(&self) -> &'static str {
        self.kind.tag()
    }

    /// Experimental: The children in order.
    pub fn children(&self) -> &[Self] {
        &self.children
    }

    /// Các con, để `UiApp` thay hàng của danh sách ảo (`widgets::virtual_list::fill`).
    pub(crate) fn children_mut(&mut self) -> &mut Vec<Self> {
        &mut self.children
    }

    /// Experimental: Sets the width.
    #[must_use]
    pub fn width(mut self, w: Length) -> Self {
        self.layout.width = w;
        self
    }

    /// Experimental: Sets the height.
    #[must_use]
    pub fn height(mut self, h: Length) -> Self {
        self.layout.height = h;
        self
    }

    /// Experimental: Sets `Length::Fill(1.0)` for both width and height.
    ///
    /// On the parent's main axis the element shares the remaining space with other `Fill` siblings with weight 1; on
    /// the cross axis the element fills the parent's content area (see [`layout`](crate::layouts::layout)).
    #[must_use]
    pub fn fill(mut self) -> Self {
        self.layout.width = Length::Fill(1.0);
        self.layout.height = Length::Fill(1.0);
        self
    }

    /// Experimental: Sets the padding. Calling this (even with `Insets::ZERO`) replaces the default padding of the
    /// widget kind (`Panel`, `Button`).
    #[must_use]
    pub fn padding(mut self, p: Insets) -> Self {
        self.layout.padding = p;
        self.padding_set = true;
        self
    }

    /// Experimental: Sets the spacing between children (dp).
    #[must_use]
    pub fn gap(mut self, g: f32) -> Self {
        self.layout.gap = g;
        self
    }

    /// Experimental: Aligns children on the cross axis.
    #[must_use]
    pub fn align(mut self, a: Align) -> Self {
        self.layout.align = a;
        self
    }

    /// Experimental: Distributes children along the main axis.
    #[must_use]
    pub fn justify(mut self, j: Justify) -> Self {
        self.layout.justify = j;
        self
    }

    /// Experimental: Sets the minimum size (dp).
    #[must_use]
    pub fn min_size(mut self, s: Size) -> Self {
        self.layout.min = s;
        self
    }

    /// Experimental: Sets the maximum size (dp).
    #[must_use]
    pub fn max_size(mut self, s: Size) -> Self {
        self.layout.max = s;
        self
    }

    /// Experimental: Makes a [`scroll_view`](Self::scroll_view) or [`scroll_row`](Self::scroll_row) stay at its end while
    /// its content grows, for a chat or a log; default `false`. Other kinds ignore it. A list, a virtual list or a table
    /// scrolls in the scroll area around it, so set it there.
    ///
    /// - The area starts at the end, and stays there when the content grows or shrinks or the area changes size.
    /// - It stops as soon as the user scrolls back, by any distance: wheel, touchpad, scroll bar or keys. The content they
    ///   are reading then does not move when more is added after it.
    /// - In a `scroll_view` it does not move either when content is added, removed or resized **before** it, such as older
    ///   messages. This needs keys: the first visible widget with a key, or row of a virtual list, keeps its place. In a
    ///   `scroll_row` such a change still moves it.
    /// - It resumes when the user returns to the end, when everything fits, or on
    ///   [`UiCx::scroll_to_end`](crate::app::UiCx::scroll_to_end).
    /// - Scrolling back to show a widget (Tab, `UiCx::focus`, `UiCx::scroll_into_view`, typing in a text input) stops it
    ///   too.
    ///
    /// Turning it on while the area is not at the end does not move it, so an application may set it only while a reply
    /// is being written. Use [`on_end_change`](Self::on_end_change) to show a "jump to latest" button.
    ///
    /// ```
    /// use pavo_ui::components::Element;
    /// use pavo_ui::layouts::Length;
    /// #[derive(Clone)]
    /// enum Msg {
    ///     AtEnd(bool),
    /// }
    /// let lines = vec![Element::label("Hello")];
    /// let chat = Element::scroll_view(lines)
    ///     .with_key("chat")
    ///     .height(Length::Fill(1.0))
    ///     .follow_end(true)
    ///     .on_end_change(Msg::AtEnd);
    /// assert!(chat.layout_props().follow_end);
    /// ```
    #[must_use]
    pub fn follow_end(mut self, yes: bool) -> Self {
        self.layout.follow_end = yes;
        self
    }

    /// Experimental: Cuts the children at the edge of this element, following its rounded corners
    /// ([`radius`](Self::radius), or the default of its kind) and staying inside its border; default `false`. Use it for a
    /// card with a picture or a colored header that reaches its edge.
    ///
    /// - What is cut cannot be clicked either, but the corners count as square for the pointer.
    /// - Scroll areas always cut their children, at a square edge; with `true` that edge follows their radius.
    /// - Children may still draw a focus ring over a rounded corner, so that the ring stays whole.
    /// - The engine follows at most four rounded cuts inside each other, those of a canvas included. Beyond that the
    ///   outermost ones cut a square edge.
    /// - A color of the element can show as a thin line, up to one pixel wide, along a rounded edge that a child covers.
    /// - Modals, popups and elements without children ignore it. An image follows its own radius without this.
    ///
    /// ```
    /// use pavo_ui::components::Element;
    /// use pavo_ui::layouts::Insets;
    /// let banner: Element<()> = Element::label("Banner");
    /// let card = Element::panel(vec![banner]).padding(Insets::ZERO).radius(12.0).clip_children(true);
    /// assert!(card.layout_props().clip_children);
    /// ```
    #[must_use]
    pub fn clip_children(mut self, yes: bool) -> Self {
        self.layout.clip_children = yes;
        self
    }

    /// Experimental: Message for when a scroll area reaches or leaves its end, whether or not it
    /// [follows the end](Self::follow_end). `f` receives `true` at the end (also when everything fits), `false` when there
    /// is more to see after the visible part.
    ///
    /// It is sent once after the first frame of the area, then after each frame in which the value changed. Keep the value
    /// in the application and show a "jump to latest" button while it is `false`; that button calls
    /// [`UiCx::scroll_to_end`](crate::app::UiCx::scroll_to_end).
    #[must_use]
    pub fn on_end_change(mut self, f: impl Fn(bool) -> Msg + Send + Sync + 'static) -> Self {
        self.on_end_change = Some(Callback::new(f));
        self
    }

    /// Đăng ký của [`Element::on_end_change`], nếu có.
    pub(crate) fn end_change(&self) -> Option<&Callback<bool, Msg>> {
        self.on_end_change.as_ref()
    }

    /// Padding đã được đặt tường minh bằng [`Element::padding`] (layout dùng để biết khi nào thay padding
    /// mặc định của loại widget).
    pub(crate) fn has_explicit_padding(&self) -> bool {
        self.padding_set
    }

    /// Experimental: The layout properties set by builders. `padding` here is the value that was set, **not** including
    /// the default padding of the widget kind (`Panel`, `Button`); the effective content area is `LayoutNode::content`.
    pub fn layout_props(&self) -> &LayoutProps {
        &self.layout
    }

    /// Experimental: Allows (or forbids) the widget to take keyboard focus. By default only buttons, rows and
    /// columns with [`on_press`](Self::on_press), tab bars, text inputs and canvases with an event handler (see
    /// [`Canvas::focusable`](crate::widgets::canvas::Canvas::focusable)) can take focus; the value set here wins over the canvas default. A disabled widget (a button with no message)
    /// never receives focus, whatever this value is. `modal` ([`Element::modal`]) and `popup` ([`Element::popup`])
    /// nodes never receive focus either, not even with `.focusable(true)`: they are focus scopes rather than a stop;
    /// focus goes to a widget inside the content (see [`Modal`](crate::widgets::modal::Modal)).
    ///
    /// # Focus ring
    /// The ring is drawn when the focus comes from the keyboard, not after a mouse click or a touch:
    /// - focus that moves (Tab, a click, [`UiCx::focus`](crate::app::UiCx::focus), a modal or menu that opens or closes)
    ///   shows the ring if the last input was a key press, and before any input (focus set at startup keeps its ring until
    ///   the first press of a mouse button or a touch);
    /// - pressing a mouse button hides it; Tab, the arrow keys, Home, End, PageUp and PageDown, and any key the widget
    ///   itself acts on, show it again. Typing, shortcuts, Escape, modifier keys, and keys kept by
    ///   [`key_capture`](Self::key_capture) do not;
    /// - text inputs and text areas always show it while they have the focus;
    /// - moving the pointer onto an item of an open menu makes that item the active one, without a ring.
    ///
    /// [`ControlTokens::focus_ring_always`](crate::themes::ControlTokens::focus_ring_always) draws the ring for every
    /// focused widget, and [`focus_ring`](Self::focus_ring) turns it off for one. The ring disappears while the window does
    /// not have the focus.
    ///
    /// Focus follows the [`WidgetId`](crate::id::WidgetId): focusable widgets should have `with_key`. Without a key the
    /// id is the position in the parent, so inserting an unkeyed sibling before it makes the id slide and focus
    /// silently moves to another widget of the same kind.
    #[must_use]
    pub fn focusable(mut self, yes: bool) -> Self {
        self.interaction.focusable = Some(yes);
        self
    }

    /// Experimental: Whether this element may draw its focus ring; default `true`. `false` turns off only the ring: the
    /// element still takes the focus and gets its keys. It also wins over
    /// [`ControlTokens::focus_ring_always`](crate::themes::ControlTokens::focus_ring_always), and it does not apply to
    /// children. On a list or a radio group it removes the ring around the active row or option.
    ///
    /// Use it for an element that shows the focus in its own way, such as a terminal with a solid caret when it has the
    /// focus and a hollow one when not. **The application must then show where the focus is**: without any visible sign,
    /// keyboard users cannot tell which element gets their keys (WCAG 2.4.7). A canvas painter reads
    /// [`CanvasPaint::focused`](crate::widgets::canvas::CanvasPaint::focused) for this, or
    /// [`CanvasPaint::focus_visible`](crate::widgets::canvas::CanvasPaint::focus_visible) for a ring by the same rules.
    #[must_use]
    pub fn focus_ring(mut self, yes: bool) -> Self {
        self.interaction.focus_ring_hidden = !yes;
        self
    }

    /// Experimental: The key groups the widget keeps for itself while focused (see [`KeyCapture`]).
    #[must_use]
    pub fn key_capture(mut self, k: KeyCapture) -> Self {
        self.interaction.key_capture = k;
        self
    }

    /// Experimental: Cursor shape on hover over the widget. Set it on the clickable widget, not on its children (a
    /// child with its own `cursor_icon` is itself the pointer target). A [`row`](Self::row) or [`column`](Self::column) with
    /// [`on_press`](Self::on_press) is the exception: it keeps the click, and the child only changes the shape.
    #[must_use]
    pub fn cursor_icon(mut self, c: CursorIcon) -> Self {
        self.interaction.cursor = Some(c);
        self
    }

    /// Experimental: Message for when the user asks for a context menu on the element: a secondary-button press, or the
    /// ContextMenu key or Shift+F10 while the element (or a descendant of it) is focused. `f` receives a point of the
    /// window (dp) to feed straight into [`Anchor::Point`] of a [`Menu`](crate::widgets::menu::Menu); the app opens the
    /// menu in `update`.
    ///
    /// Usable on every element kind, including labels and panels, and does not make the element focusable or a pointer
    /// target. List and table rows have a function of the same name at
    /// [`ListItem`](crate::widgets::list::ListItem::on_context_menu) and
    /// [`TableRow`](crate::widgets::table::TableRow::on_context_menu).
    ///
    /// **Propagation:** goes from the topmost element under the pointer (or the focused element; for a list the active
    /// row) up through the ancestors; the **innermost** element that has registered and is not disabled receives it,
    /// the other ancestors do not. It does not leave the topmost modal or popup. If nobody registered, the event goes
    /// as before (`Ui::on_platform_event`).
    ///
    /// - The message is emitted right at the **press**; the matching release does not reach the app. Focus and the
    ///   selected item do not change.
    /// - While the primary button is held (dragging), pressing the secondary button does not open the menu.
    /// - Keys: the point is the bottom-left corner of the visible part of the focused element (list: of the active
    ///   row).
    /// - A [`Canvas`] with `on_event`: a registration on the canvas itself takes the secondary press, its release and
    ///   the keys, and the event handler does not see them. Without one, the handler receives them, and registrations
    ///   on the ancestors are not called. While the canvas holds the pointer (primary button down), the secondary
    ///   button always goes to the handler. A canvas that needs the button only at times (a terminal whose program
    ///   reads the mouse) registers only in the `view` calls where it wants the menu.
    #[must_use]
    pub fn on_context_menu(mut self, f: impl Fn(Point) -> Msg + Send + Sync + 'static) -> Self {
        self.on_context_menu = Some(Callback::new(f));
        self
    }

    /// Experimental: Makes a whole [`row`](Self::row) or [`column`](Self::column) act as one button that sends `message`:
    /// a row with two lines of text, a row of a file tree, the header of a panel. Other kinds ignore it.
    ///
    /// - **Input:** a click, Enter and Space, like [`button`](Self::button); [`press_keys`](Self::press_keys) chooses other
    ///   keys. Releasing the mouse button outside the element
    ///   sends nothing. It takes the focus unless [`focusable`](Self::focusable) is `false`.
    /// - **Children keep their own input.** A button, a checkbox or selectable text inside it gets the click, and the
    ///   element around it does not. While the pointer is on such a child, only the child is highlighted.
    /// - **Look:** a layer over the background while the pointer is on it or presses it, and a focus ring. Corners default
    ///   to `theme.radius.small`; use `.radius(0.0)` for a row that reaches the edges. There is no padding of its own.
    ///   [`selected`](Self::selected) shows the choice.
    /// - [`disabled`](Self::disabled) stops it and dims its background and border, not its children.
    /// - **Screen readers** find a button named after the labels inside it. When it has no labels, set
    ///   [`accessible_name`](Self::accessible_name).
    ///
    /// Give it a key (see [`focusable`](Self::focusable)). For many rows with arrow keys and one Tab stop, use
    /// [`list`](Self::list) or [`virtual_list`](Self::virtual_list) instead: every pressable row is a Tab stop.
    ///
    /// ```
    /// use pavo_ui::components::Element;
    /// #[derive(Clone)]
    /// enum Msg {
    ///     Open,
    ///     Remove,
    /// }
    /// let words = Element::column(vec![Element::label("notes.txt"), Element::label("Changed today")]);
    /// let row = Element::row(vec![words, Element::button("Remove", Msg::Remove).with_key("remove")])
    ///     .with_key("notes")
    ///     .on_press(Msg::Open)
    ///     .selected(true);
    /// assert_eq!(row.tag(), "row");
    /// ```
    #[must_use]
    pub fn on_press(mut self, message: Msg) -> Self {
        self.on_press = Some(Box::new(message));
        self
    }

    /// Experimental: The keys that press an element with [`on_press`](Self::on_press), instead of Enter and Space. Without
    /// `on_press`, and on other kinds than [`row`](Self::row) and [`column`](Self::column), it does nothing.
    ///
    /// **Every key that is not chosen goes on as if the element did nothing with keys**, like the keys of an element that only
    /// has [`focusable(true)`](Self::focusable): letters, Space with its text, pasted text and input methods reach
    /// [`Ui::on_platform_event`](crate::runtime::Ui::on_platform_event), where
    /// [`UiCx::event_target`](crate::app::UiCx::event_target) is this element. Tab, Escape, the arrows and an Enter that is not
    /// chosen reach it only with [`key_capture`](Self::key_capture). Without this call the element keeps all of them to
    /// itself, like a [`button`](Self::button).
    ///
    /// Use it for a button in the frame of a terminal: Enter presses the button, and the space goes to the terminal. A screen
    /// reader and the pointer press the element whatever the keys are. With [`PressKeys::NONE`], give keyboard users another
    /// way to do the same.
    ///
    /// ```
    /// use pavo_ui::components::{Element, PressKeys};
    /// let restart = Element::row(vec![Element::label("Restart")])
    ///     .with_key("restart")
    ///     .on_press(())
    ///     .press_keys(PressKeys::NONE.with_enter(true));
    /// assert_eq!(restart.tag(), "row");
    /// ```
    #[must_use]
    pub fn press_keys(mut self, keys: PressKeys) -> Self {
        self.press_keys = Some(keys);
        self
    }

    /// Experimental: Draws a [`row`](Self::row) or [`column`](Self::column) with the selection background when `yes`, in
    /// place of its [`surface`](Self::surface). Other kinds ignore it. The application keeps the state.
    ///
    /// Together with [`on_press`](Self::on_press), screen readers say whether it is selected; without a call to this method
    /// they say nothing about it.
    #[must_use]
    pub fn selected(mut self, yes: bool) -> Self {
        self.selected = Some(yes);
        self
    }

    /// Thông điệp của [`Element::on_press`]; `None` ở loại không nhận nó. Chỗ duy nhất quyết định loại nào nhận.
    pub(crate) fn press_message(&self) -> Option<&Msg> {
        self.on_press.as_deref().filter(|_| self.takes_press())
    }

    /// Xem [`Element::press_keys`]; `None` khi app không chọn.
    pub(crate) fn chosen_press_keys(&self) -> Option<PressKeys> {
        self.press_keys
    }

    /// Trạng thái của [`Element::selected`]; `None` khi app không đặt, hay ở loại không nhận nó.
    pub(crate) fn selection(&self) -> Option<bool> {
        self.selected.filter(|_| self.takes_press())
    }

    fn takes_press(&self) -> bool {
        matches!(self.kind, ElementKind::Row | ElementKind::Column)
    }

    /// Experimental: Lets the user drag the element with the mouse or a finger. `f` receives a [`DragEvent`] while the pointer
    /// moves, when the user lets go and when the drag is cancelled; the application shows and does the rest. A press that
    /// moves less than 6 dp is still a click. Give the element a key.
    ///
    /// Every message makes the view be built again; [`on_drag_filter_map`](Self::on_drag_filter_map) sends one only when
    /// the application wants it. Text fields, sliders, canvases, lists and scroll areas ignore it; the rows of a list have
    /// [`ListItem::on_drag`](crate::widgets::list::ListItem::on_drag) and
    /// [`TableRow::on_drag`](crate::widgets::table::TableRow::on_drag). The rules, with an example, are at
    /// [`widgets::drag`](crate::widgets::drag). **Offer the same change without dragging too**, for the keyboard and for screen
    /// readers.
    #[must_use]
    pub fn on_drag(mut self, f: impl Fn(DragEvent) -> Msg + Send + Sync + 'static) -> Self {
        self.on_drag = Some(DragReport::Always(Callback::new(f)));
        self
    }

    /// Experimental: Like [`on_drag`](Self::on_drag), but `f` can answer an event with `None`: no message, so neither
    /// [`Ui::on_message`](crate::runtime::Ui::on_message) runs nor is `view` built again for it. Return `None` while
    /// the place to drop stays the same, and a long drag then costs the application one message for each new place.
    /// Of this method and `on_drag`, the one called last counts. Everything else, such as which elements can be
    /// dragged and how a drag ends, is as for `on_drag`: `f` still receives every event, also the last one.
    ///
    /// `f` is the one of the view built last, so it can compare with what the application showed then. A message that
    /// is returned is followed by a new view at the next frame; events that arrive before that frame go to the same
    /// `f`, which can then send the same message again, so handling it twice must be harmless.
    ///
    /// ```
    /// use pavo_ui::components::Element;
    /// use pavo_ui::id::WidgetId;
    /// use pavo_ui::widgets::drag::DragEvent;
    ///
    /// enum Msg {
    ///     Over(Option<WidgetId>),
    ///     Drop,
    ///     Cancel,
    /// }
    ///
    /// fn file(over: Option<WidgetId>) -> Element<Msg> {
    ///     Element::row(vec![Element::label("notes.txt")])
    ///         .with_key("file")
    ///         .on_drag_filter_map(move |event| match event {
    ///             DragEvent::Moved { target, .. } => {
    ///                 let now = target.map(|target| target.id);
    ///                 (now != over).then(|| Msg::Over(now))
    ///             }
    ///             DragEvent::Dropped { .. } => Some(Msg::Drop),
    ///             _ => Some(Msg::Cancel),
    ///         })
    /// }
    /// ```
    #[must_use]
    pub fn on_drag_filter_map(
        mut self,
        f: impl Fn(DragEvent) -> Option<Msg> + Send + Sync + 'static,
    ) -> Self {
        self.on_drag = Some(DragReport::Filtered(Callback::new(f)));
        self
    }

    /// Experimental: Whether a [`DragEvent`] names this element when the pointer is over it; default `false`. Any kind can be
    /// a target, and it changes nothing else. Give it a key, to know it by
    /// [`DropTarget::key`](crate::widgets::drag::DropTarget::key).
    #[must_use]
    pub fn drop_target(mut self, yes: bool) -> Self {
        self.drop_target = yes;
        self
    }

    /// Experimental: Makes a [`row`](Self::row) or [`column`](Self::column) act as the title bar of the window when `yes`;
    /// default `false`. For a window without the title bar of the system (`WindowFrame::Custom`). Other kinds, and a row with
    /// [`on_press`](Self::on_press), ignore it.
    ///
    /// - **Dragging** it moves the window, once the pointer has moved more than 4 dp. Only a mouse can do this.
    /// - **A double click** maximizes the window, or restores it.
    /// - **The secondary (right) button** opens the system menu, where the system has one (Windows, Wayland).
    ///   [`on_context_menu`](Self::on_context_menu) on the element itself, or on something inside it, comes first.
    /// - **Buttons, text fields and everything else that takes a press keep it.** Labels and empty space belong to the bar.
    ///   Something inside with [`on_drag`](Self::on_drag) is dragged itself; `on_drag` on the bar, or around it, gets nothing
    ///   from a press on the bar.
    /// - **It works while a dialog is open** ([`Modal`](crate::widgets::modal::Modal)), where the dialog does not cover it, and
    ///   a press on it does not dismiss the dialog. An open menu or [`Popup`](crate::widgets::popup::Popup) takes the press
    ///   first.
    /// - It does not take the focus from the element that has it.
    ///
    /// For the buttons of the window see [`window_buttons`](Self::window_buttons). On Windows and Linux the 4 dp at the edge
    /// of the window resize it and do not reach the element.
    ///
    /// ```
    /// use pavo_ui::components::Element;
    /// use pavo_ui::layouts::Length;
    /// # fn view() -> Element<()> {
    /// Element::row(vec![Element::label("Notes")])
    ///     .with_key("title-bar")
    ///     .width(Length::Fill(1.0))
    ///     .window_drag(true)
    /// # }
    /// # let _ = view();
    /// ```
    #[must_use]
    pub fn window_drag(mut self, yes: bool) -> Self {
        self.window_drag = yes;
        self
    }

    /// Phần tử là vùng kéo cửa sổ ([`Element::window_drag`]). Khung bấm được thì không: lần nhấn là của nó.
    pub(crate) fn drags_window(&self) -> bool {
        self.window_drag && self.takes_press() && self.on_press.is_none()
    }

    /// Bộ nhận của [`Element::on_drag`] hay [`Element::on_drag_filter_map`], nếu có.
    pub(crate) fn drag_handler(&self) -> Option<&DragReport<Msg>> {
        self.on_drag.as_ref()
    }

    /// Xem [`Element::drop_target`].
    pub(crate) fn is_drop_target(&self) -> bool {
        self.drop_target
    }

    /// Như [`Element::on_context_menu`], với closure đã bọc (hàng danh sách chuyển đăng ký của nó sang phần tử).
    pub(crate) fn with_context_menu(mut self, f: Option<Callback<Point, Msg>>) -> Self {
        self.on_context_menu = f;
        self
    }

    /// Như [`Element::on_drag`], với closure đã bọc (hàng danh sách chuyển bộ nhận của nó sang phần tử).
    pub(crate) fn with_drag(mut self, f: Option<Callback<DragEvent, Msg>>) -> Self {
        self.on_drag = f.map(DragReport::Always);
        self
    }

    /// Đăng ký menu ngữ cảnh, nếu có.
    pub(crate) fn context_menu(&self) -> Option<&Callback<Point, Msg>> {
        self.on_context_menu.as_ref()
    }

    /// Nút: ↓ (không kèm Ctrl/Alt/Logo) cũng kích hoạt nó.
    pub(crate) fn activate_on_down(mut self) -> Self {
        self.down_activates = true;
        self
    }

    /// Xem [`Element::activate_on_down`].
    pub(crate) fn down_activates(&self) -> bool {
        self.down_activates
    }

    /// Experimental: Short hint shown next to the element when the pointer rests on it, or when it receives focus via
    /// Tab. An empty string means none. Behavior and limits are at [`widgets::tooltip`](crate::widgets::tooltip).
    #[must_use]
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        let text: String = text.into();
        self.tooltip = (!text.is_empty()).then(|| text.into());
        self
    }

    /// Experimental: What a screen reader calls the element, in place of the text it finds itself. Set it where the
    /// element shows no words, such as an image, a [`Canvas`] or a text field whose label is a separate element. A
    /// container that has a name becomes a group. An empty string means none. See [`crate::accessibility`].
    #[must_use]
    pub fn accessible_name(mut self, name: impl Into<String>) -> Self {
        let name: String = name.into();
        self.accessible_mut().name = (!name.is_empty()).then_some(name);
        self
    }

    /// Experimental: A longer explanation that a screen reader says after the name. Without it the
    /// [`tooltip`](Self::tooltip) is used. An empty string means none.
    #[must_use]
    pub fn accessible_description(mut self, text: impl Into<String>) -> Self {
        let text: String = text.into();
        self.accessible_mut().description = (!text.is_empty()).then_some(text);
        self
    }

    /// Vai khác với loại phần tử, khi một widget được ghép từ phần tử có sẵn.
    pub(crate) fn accessible_hint(mut self, hint: AccessibleHint) -> Self {
        self.accessible_mut().hint = Some(hint);
        self
    }

    fn accessible_mut(&mut self) -> &mut Accessible {
        self.accessible.get_or_insert_default()
    }

    /// Dữ liệu riêng cho trình đọc màn hình, nếu có.
    pub(crate) fn accessible(&self) -> Option<&Accessible> {
        self.accessible.as_deref()
    }

    /// Chữ của chú thích, nếu có.
    pub(crate) fn tooltip_text(&self) -> Option<&Arc<str>> {
        self.tooltip.as_ref()
    }

    /// Experimental: The current interaction properties.
    pub fn interaction_props(&self) -> &InteractionProps {
        &self.interaction
    }

    /// Widget vô hiệu: nút không có thông điệp (`on_press: None`) hoặc đã `.disabled(true)` (`StyleProps::disabled`).
    /// Vô hiệu thì không nhận focus, không hover, không bấm được.
    pub(crate) fn is_disabled(&self) -> bool {
        self.style.disabled || matches!(&self.kind, ElementKind::Button { on_press: None, .. })
    }

    /// Có nhận focus bàn phím không (đã tính mặc định theo loại và trạng thái vô hiệu). Nút `modal` và `popup` luôn là
    /// `false`, bất kể [`Element::focusable`]: chúng chỉ là phạm vi focus, không nằm trong thứ tự Tab và không phải đích focus ban
    /// đầu.
    pub(crate) fn is_focusable(&self) -> bool {
        let overlay = matches!(
            self.kind,
            ElementKind::Modal { .. } | ElementKind::Popup { .. }
        );
        if self.is_disabled() || overlay {
            return false;
        }
        self.interaction
            .focusable
            .unwrap_or_else(|| match &self.kind {
                ElementKind::Button { .. }
                | ElementKind::TabBar(_)
                | ElementKind::List
                | ElementKind::TextInput(_)
                | ElementKind::TextArea(_)
                | ElementKind::VirtualList(_)
                | ElementKind::Splitter(_)
                | ElementKind::Checkbox(_)
                | ElementKind::Switch(_)
                | ElementKind::Slider(_)
                | ElementKind::IconButton(_)
                | ElementKind::TextLink(_) => true,
                // Mặc định của canvas: `Canvas::focusable`, không đặt thì theo có bộ nhận sự kiện hay không.
                ElementKind::Canvas { canvas } => canvas.is_focusable(),
                // Nhóm rỗng không có gì để focus.
                ElementKind::RadioGroup(spec) => spec.count > 0,
                ElementKind::RichText(rich) => rich.can_select(),
                ElementKind::Row | ElementKind::Column => self.on_press.is_some(),
                ElementKind::Label { .. }
                | ElementKind::Panel
                | ElementKind::Stack
                | ElementKind::ScrollView
                | ElementKind::ScrollRow
                | ElementKind::ProgressBar(_)
                | ElementKind::Radio(_)
                | ElementKind::ListEntry(_)
                | ElementKind::SplitPane(_)
                | ElementKind::Image(_)
                | ElementKind::Dock(_)
                | ElementKind::Table
                | ElementKind::WindowButton(_)
                | ElementKind::Popup { .. }
                | ElementKind::Modal { .. } => false,
            })
    }

    /// Experimental: Sets the text role.
    #[must_use]
    pub fn text_role(mut self, r: TextRole) -> Self {
        self.style.text = r;
        self
    }

    /// Experimental: Sets the text weight, replacing the weight of the text role ([`Element::text_role`]); the order of
    /// the two calls does not matter. Measurement and painting use the same type style, so the element size follows the
    /// bold text correctly.
    ///
    /// Has an effect on exactly the kinds that read [`Element::text_role`]: labels, buttons, checkbox and switch
    /// labels, the text and placeholder of single-line and multi-line inputs. Other kinds ignore it, and child elements
    /// do **not** inherit it: set on a `column`, `table`, `list` or `tab_bar` it changes no text.
    ///
    /// If the font family has no bold face the text is painted as usual, with no error (see [`FontWeight`]).
    #[must_use]
    pub fn font_weight(mut self, w: FontWeight) -> Self {
        self.style.font_weight = Some(w);
        self
    }

    /// Experimental: Sets the text slant. Scope of effect and how it combines with the text role are as for
    /// [`Element::font_weight`]. If the font family has no italic face the engine shears the upright face when painting
    /// (see [`FontStyle`]).
    #[must_use]
    pub fn font_style(mut self, s: FontStyle) -> Self {
        self.style.font_style = Some(s);
        self
    }

    /// Experimental: Sets an explicit text color (instead of the color picked from the background).
    #[must_use]
    pub fn color(mut self, c: ColorRole) -> Self {
        self.style.color = Some(c);
        self
    }

    /// Experimental: Sets the background color.
    #[must_use]
    pub fn surface(mut self, s: SurfaceRole) -> Self {
        self.style.surface = s;
        self
    }

    /// Experimental: Sets the border.
    #[must_use]
    pub fn border(mut self, b: BorderRole) -> Self {
        self.style.border = b;
        self
    }

    /// Experimental: Sets the corner radius (dp).
    #[must_use]
    pub fn radius(mut self, r: f32) -> Self {
        self.style.radius = Some(r);
        self
    }

    /// Experimental: Raises the element with the shadows, background and border of a level of
    /// [`Theme::elevation`](crate::themes::Theme::elevation); default [`Elevation::None`], which changes nothing.
    ///
    /// - The level's background replaces no background or [`SurfaceRole::Surface`]; another
    ///   [`surface`](Self::surface) is kept. Its border is used when the element has none: the outline that a
    ///   [`Tone::Secondary`] button, a modal and a popup have by default is kept.
    /// - Works on containers (panel, row, column, stack, scroll areas, lists), labels, rich text, images, buttons, text
    ///   inputs and text areas; on a modal or a popup it raises the frame around the content. A button takes the shadows
    ///   and the border only (its background follows [`tone`](Self::tone)), a text field the shadows and the background.
    ///   Other kinds ignore it.
    /// - It changes no size: the shadow lies outside the element, over what was painted before it and under what comes
    ///   after it. Leave room for it (`padding`, `gap`) inside a scroll area or a pane, which cut it at their edge.
    ///
    /// ```
    /// use pavo_ui::components::{Element, Elevation};
    /// let card: Element<()> = Element::panel(vec![Element::label("Total")]).elevation(Elevation::Low);
    /// assert_eq!(card.style_props().elevation, Elevation::Low);
    /// ```
    #[must_use]
    pub fn elevation(mut self, e: Elevation) -> Self {
        self.style.elevation = e;
        self
    }

    /// Experimental: Sets the button tone.
    #[must_use]
    pub fn tone(mut self, t: Tone) -> Self {
        self.style.tone = t;
        self
    }

    /// Experimental: Turns text wrapping on/off.
    #[must_use]
    pub fn wrap(mut self, yes: bool) -> Self {
        self.style.wrap = yes;
        self
    }

    /// Experimental: Shortens a text that is wider than its place with "…", at the end or at the start; default
    /// [`TextOverflow::Plain`], which changes nothing.
    ///
    /// ```
    /// use pavo_ui::components::{Element, TextOverflow};
    /// use pavo_ui::layouts::Length;
    ///
    /// let path = "/home/an/projects/2026/report.pdf";
    /// let row: Element<()> = Element::row(vec![
    ///     Element::label(path)
    ///         .text_overflow(TextOverflow::EllipsisStart)
    ///         .width(Length::Fill(1.0))
    ///         .tooltip(path),
    ///     Element::label("2 MB"),
    /// ]);
    /// # let _ = row;
    /// ```
    ///
    /// - Works on labels, buttons, and the labels of a `tab_bar`. A cell of a table has
    ///   [`TableCell::text_overflow`](crate::widgets::table::TableCell::text_overflow). Other kinds ignore it, and child
    ///   elements do not inherit it.
    /// - The element has to be narrower than its text: a size (`width`, `max_size`), or a parent without room. With "…" a
    ///   label or a button also shrinks to the width of a column or a stack, which it does not do without.
    /// - Only what is drawn is shorter. A screen reader reads the whole text; for the other users add a
    ///   [`tooltip`](Self::tooltip) when the rest matters.
    /// - The cut never falls inside a character that is written with several code points, such as `ế` or a family emoji. Where
    ///   not even "…" fits, nothing is drawn.
    /// - A label with [`wrap`](Self::wrap) and a text with a line break are drawn as before.
    #[must_use]
    pub fn text_overflow(mut self, overflow: TextOverflow) -> Self {
        self.style.text_overflow = overflow;
        self
    }

    /// Experimental: Sets the direction in which the text is read; default [`TextDirection::Auto`], which follows the first
    /// letter of each line of the text and changes nothing.
    ///
    /// Use it when the letters do not tell the direction: in a right-to-left interface, a label that starts with a number, a
    /// file name or a brand still has to be read from the right.
    ///
    /// ```
    /// use pavo_ui::components::Element;
    /// use pavo_ui::engine::text::TextDirection;
    ///
    /// let label: Element<()> = Element::label("Pavo 2.0 יצא!").text_direction(TextDirection::Rtl);
    /// assert_eq!(label.style_props().text_direction, TextDirection::Rtl);
    /// ```
    ///
    /// - Works on labels, buttons, the labels of check boxes and switches, text inputs, text areas and [`RichText`]. Other kinds
    ///   ignore it, and child elements do not inherit it.
    /// - In a text input or a text area the placeholder, the caret, the selection and the arrow keys follow it too, see
    ///   [`text_input`](crate::widgets::text_input).
    /// - With [`TextDirection::Rtl`] a label that is wider than its text shows it at its right edge. Where a label or a button is
    ///   too narrow, the start of the text stands at the right and the rest runs out at the left. With `Auto` a label without
    ///   [`wrap`](Self::wrap) starts at its left edge, whatever its letters are.
    /// - It moves no element: the order of the children of a row stays as it is.
    /// - [`TextOverflow::Ellipsis`] still cuts the end of the text, which is at the left in right-to-left text.
    /// - For text in a canvas, use [`TextStyle::with_direction`].
    #[must_use]
    pub fn text_direction(mut self, direction: TextDirection) -> Self {
        self.style.text_direction = direction;
        self
    }

    /// Experimental: Turns disabled on/off. On a `list` node (see [`Element::list`]) it sets disabled on all the
    /// **existing** rows of the list (rows are separate widgets and do not inherit disabled from the parent); rows
    /// added later with `with_child` are not set. On a `radio_group` node ([`Element::radio_group`]) it disables every
    /// item the same way. On a `split_pane` node ([`Element::split_pane`]) it disables every divider the same way, not
    /// the pane contents. On a `dock` node ([`Element::dock`]) it disables every tab bar and divider, not the panel
    /// contents. On a `table` node ([`Element::table`]) it disables the header, dividers and all rows; the body still
    /// scrolls.
    #[must_use]
    pub fn disabled(mut self, yes: bool) -> Self {
        self.style.disabled = yes;
        for child in &mut self.children {
            match (&self.kind, &child.kind) {
                (ElementKind::List, ElementKind::ListEntry(_))
                | (ElementKind::RadioGroup(_), ElementKind::Radio(_))
                | (ElementKind::SplitPane(_), ElementKind::Splitter(_))
                | (ElementKind::Dock(_), ElementKind::Splitter(_) | ElementKind::TabBar(_)) => {
                    child.style.disabled = yes;
                }
                // Tiêu đề: các ô cùng nhãn của chúng, và các vạch.
                (ElementKind::Table, ElementKind::SplitPane(_)) => {
                    child.style.disabled = yes;
                    for part in &mut child.children {
                        part.style.disabled = yes;
                        for label in &mut part.children {
                            label.style.disabled = yes;
                        }
                    }
                }
                // Danh sách hàng tự chép vô hiệu xuống các hàng nó dựng; vùng cuộn thì không, để còn cuộn được.
                (ElementKind::Table, ElementKind::ScrollView) => {
                    for rows in &mut child.children {
                        rows.style.disabled = yes;
                    }
                }
                _ => {}
            }
        }
        self
    }

    /// Experimental: The current style properties.
    pub fn style_props(&self) -> &StyleProps {
        &self.style
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::Key;

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Ok,
    }

    /// Người gác cho `invalidation::classify`: các trường riêng của `Element` không destructure được từ module
    /// khác. Thêm trường vào `Element` thì test này không biên dịch; khi đó phải quyết trường mới thuộc bit nào
    /// và sửa `classify` (và bảng QĐ-2 trong `invalidation.rs`) trong cùng PR.
    #[test]
    fn every_element_field_is_known_to_classify() {
        let Element {
            key: _,
            kind: _,
            children: _,
            layout: _,
            style: _,
            padding_set: _,
            interaction: _,
            on_context_menu: _,
            down_activates: _,
            tooltip: _,
            on_end_change: _,
            on_press: _,
            press_keys: _,
            selected: _,
            on_drag: _,
            drop_target: _,
            window_drag: _,
            accessible: _,
        } = Element::<Msg>::label("x");
    }

    #[test]
    fn constructors_set_kind_and_tag() {
        assert_eq!(Element::<Msg>::label("hi").tag(), "label");
        assert_eq!(Element::button("OK", Msg::Ok).tag(), "button");
        assert_eq!(Element::<Msg>::panel(vec![]).tag(), "panel");
        assert_eq!(Element::<Msg>::row(vec![]).tag(), "row");
        assert_eq!(Element::<Msg>::column(vec![]).tag(), "column");
        assert_eq!(Element::<Msg>::stack(vec![]).tag(), "stack");
        assert_eq!(Element::<Msg>::scroll_view(vec![]).tag(), "scroll_view");
        assert_eq!(Element::<Msg>::scroll_row(vec![]).tag(), "scroll_row");
        assert_eq!(
            Element::<Msg>::modal(crate::widgets::modal::Modal::new(Element::label("x"))).tag(),
            "modal"
        );
        assert_eq!(
            Element::<Msg>::tab_bar(TabBar::new(vec![])).tag(),
            "tab_bar"
        );
        let input = Element::<Msg>::text_input(TextInput::new("", |_| Msg::Ok));
        assert_eq!(input.tag(), "text_input");
        assert!(input.is_focusable(), "ô nhập focus mặc định");
        assert!(
            !input.disabled(true).is_focusable(),
            "ô vô hiệu không focus"
        );
        let checkbox = Element::checkbox(Checkbox::new("x", true, Msg::Ok));
        assert_eq!(checkbox.tag(), "checkbox");
    }

    #[test]
    fn a_checkbox_is_focusable_unless_disabled() {
        let checkbox = Element::checkbox(Checkbox::new("x", false, Msg::Ok));
        assert!(checkbox.is_focusable());
        assert!(!checkbox.disabled(true).is_focusable());
    }

    #[test]
    fn interaction_defaults_and_builders() {
        let plain = Element::<Msg>::label("a");
        assert_eq!(plain.interaction_props(), &InteractionProps::default());
        assert!(!plain.is_focusable(), "nhãn không focus mặc định");
        assert!(
            Element::button("b", Msg::Ok).is_focusable(),
            "nút focus mặc định"
        );
        let off = Element::button("b", Msg::Ok).focusable(false);
        assert!(!off.is_focusable());
        let on = Element::<Msg>::panel(vec![])
            .focusable(true)
            .key_capture(KeyCapture::ALL)
            .cursor_icon(CursorIcon::Text);
        assert!(on.is_focusable());
        assert_eq!(on.interaction_props().key_capture, KeyCapture::ALL);
        assert_eq!(on.interaction_props().cursor, Some(CursorIcon::Text));
    }

    #[test]
    fn a_modal_element_is_never_focusable_even_when_asked() {
        let m = Element::<Msg>::modal(crate::widgets::modal::Modal::new(Element::label("x")));
        assert!(!m.is_focusable());
        assert!(!m.focusable(true).is_focusable());
    }

    #[test]
    fn a_button_without_a_message_is_disabled_and_never_focusable() {
        let b = Element::<Msg>::new(ElementKind::Button {
            label: "x".into(),
            on_press: None,
        })
        .focusable(true);
        assert!(b.is_disabled());
        assert!(!b.is_focusable());
    }

    #[test]
    fn key_capture_groups() {
        let k = |n| InputKey::Named(n);
        assert_eq!(KeyCapture::default(), KeyCapture::NONE);
        assert!(!KeyCapture::NONE.holds(&k(NamedKey::Tab)));
        for n in [
            NamedKey::Tab,
            NamedKey::Escape,
            NamedKey::ArrowLeft,
            NamedKey::Enter,
            NamedKey::PageDown,
            NamedKey::End,
        ] {
            assert!(KeyCapture::ALL.holds(&k(n)), "{n:?}");
            assert!(KeyCapture::is_navigation(&k(n)));
        }
        let tab_only = KeyCapture::NONE.with_tab(true);
        assert!(tab_only.holds(&k(NamedKey::Tab)));
        assert!(!tab_only.holds(&k(NamedKey::Escape)));
        // Chữ, Space, phím chức năng: không bao giờ là phím điều hướng.
        for key in [
            InputKey::Character("a".into()),
            k(NamedKey::Space),
            k(NamedKey::F6),
            k(NamedKey::Backspace),
            InputKey::Unidentified,
        ] {
            assert!(!KeyCapture::ALL.holds(&key), "{key:?}");
            assert!(!KeyCapture::is_navigation(&key));
        }
    }

    #[test]
    fn button_carries_message_and_label() {
        let b = Element::button("Gửi", Msg::Ok);
        match b.kind() {
            ElementKind::Button { label, on_press } => {
                assert_eq!(label, "Gửi");
                assert_eq!(on_press.as_ref(), Some(&Msg::Ok));
            }
            other => panic!("không phải Button: {other:?}"),
        }
    }

    #[test]
    fn key_is_optional_and_builder_sets_it() {
        let plain = Element::<Msg>::label("a");
        assert_eq!(plain.key(), None);
        let keyed = plain.with_key("a");
        assert_eq!(keyed.key(), Some(&Key::new("a")));
    }

    #[test]
    fn children_keep_order_and_builder_appends() {
        let col = Element::<Msg>::column(vec![Element::label("1"), Element::label("2")])
            .with_child(Element::label("3"));
        let texts: Vec<_> = col
            .children()
            .iter()
            .map(|c| match c.kind() {
                ElementKind::Label { text } => text.as_str(),
                _ => unreachable!(),
            })
            .collect();
        assert_eq!(texts, ["1", "2", "3"]);
    }

    #[test]
    fn tree_is_cloneable_and_comparable() {
        let a = Element::row(vec![Element::button("x", Msg::Ok).with_key("k")]);
        let b = a.clone();
        assert_eq!(a, b);
        assert_ne!(a, Element::row(vec![Element::button("x", Msg::Ok)]));
    }
}
