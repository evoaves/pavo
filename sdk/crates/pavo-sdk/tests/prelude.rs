//! Every name of the prelude resolves and has a reason to be there. The names of upstream items are those items
//! themselves, not copies; the constructors can stand in for the upstream constructors. `Application`, `run` and
//! `Error` belong to the SDK, so their signatures are checked.

use pavo::prelude;
use pavo_ui::engine;

/// The smallest application, written against the prelude's `Ui`.
struct Probe;

impl prelude::Ui for Probe {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn view(&self) -> prelude::Element<()> {
        prelude::Element::label("probe")
    }
}

/// The names that `src/prelude.rs` exports, read from its `pub use` lines.
fn exported_names() -> Vec<&'static str> {
    let mut names: Vec<_> = include_str!("../src/prelude.rs")
        .lines()
        .filter_map(|line| line.strip_prefix("pub use "))
        .map(|path| {
            let name = path.trim_end_matches(';').rsplit("::").next().unwrap();
            assert!(
                name.chars().all(char::is_alphanumeric),
                "the prelude lists one name per line: `{path}`"
            );
            name
        })
        .collect();
    names.sort_unstable();
    names
}

#[test]
fn every_group_of_the_prelude_states_its_reason() {
    let mut above = "";
    for line in include_str!("../src/prelude.rs").lines() {
        if line.starts_with("pub use ") {
            let explained = above.starts_with("// ") || above.starts_with("pub use ");
            assert!(explained, "no reason above `{line}`");
        }
        above = line;
    }
}

#[test]
fn every_prelude_name_is_the_item_it_stands_for() {
    let mut checked = Vec::new();

    // `|x| x` only type-checks when both sides are the same type.
    macro_rules! same_type {
        ($name:ident, $upstream:ty) => {{
            let _: fn(prelude::$name) -> $upstream = |x| x;
            checked.push(stringify!($name));
        }};
    }
    same_type!(Align, pavo_ui::layouts::Align);
    same_type!(Insets, pavo_ui::layouts::Insets);
    same_type!(Justify, pavo_ui::layouts::Justify);
    same_type!(Length, pavo_ui::layouts::Length);
    same_type!(Size, engine::geometry::Size);
    same_type!(TextRole, pavo_ui::components::TextRole);
    same_type!(Theme, pavo_ui::themes::Theme);
    same_type!(Tone, pavo_ui::components::Tone);
    same_type!(WindowConfig, engine::platform::WindowConfig);

    let _: fn(prelude::Element<u8>) -> pavo_ui::components::Element<u8> = |x| x;
    checked.push("Element");

    // `Probe` implements the prelude's trait; this accepts only implementors of the upstream one.
    fn upstream_ui<A: pavo_ui::runtime::Ui>(_: &A) {}
    upstream_ui(&Probe);
    checked.push("Ui");

    let _: fn(engine::platform::WindowConfig, Probe) -> Result<(), pavo::Error> =
        prelude::run::<Probe>;
    checked.push("run");

    let _: fn(prelude::Application<Probe>) -> pavo::app::Application<Probe> = |x| x;
    let _: fn(&'static str, Probe) -> prelude::Application<Probe> = prelude::Application::new;
    let _: fn(prelude::Application<Probe>) -> Result<(), pavo::Error> = prelude::Application::run;
    checked.push("Application");

    // Both sides coerce to the same function pointer type, so the SDK accepts what upstream accepts.
    type Tree = prelude::Element<u8>;
    macro_rules! accepts_the_same {
        ($name:ident, $ty:ty) => {{
            let _: [$ty; 2] = [prelude::$name, pavo_ui::components::Element::$name];
            checked.push(stringify!($name));
        }};
    }
    accepts_the_same!(column, fn(Vec<Tree>) -> Tree);
    accepts_the_same!(row, fn(Vec<Tree>) -> Tree);
    accepts_the_same!(stack, fn(Vec<Tree>) -> Tree);
    accepts_the_same!(panel, fn(Vec<Tree>) -> Tree);
    accepts_the_same!(label, fn(String) -> Tree);
    accepts_the_same!(button, fn(String, u8) -> Tree);

    // Containers accept more than upstream: an array, or anything else with elements in it.
    let _: [fn([Tree; 2]) -> Tree; 4] = [
        prelude::column,
        prelude::row,
        prelude::stack,
        prelude::panel,
    ];

    // These two also wrap the description of the widget, so they take the arguments of its constructor.
    type Field = fn(&'static str, fn(String) -> u8) -> Tree;
    let _: Field = prelude::input;
    checked.push("input");
    let _: Field = prelude::textarea;
    checked.push("textarea");

    // No constructor of pavo-ui is behind this one. The key is what `Element::with_key` takes.
    let _: fn(&'static str, Tree) -> Tree = prelude::screen;
    let _: fn(String, Tree) -> Tree = prelude::screen;
    let _: fn(pavo_ui::id::Key, Tree) -> Tree = prelude::screen;
    checked.push("screen");

    // Accepts only implementors of the SDK trait.
    fn sdk_trait<E: pavo::fluent::ElementExt>() {}
    fn prelude_trait<E: prelude::ElementExt>() {
        sdk_trait::<E>();
    }
    prelude_trait::<Tree>();
    checked.push("ElementExt");

    checked.sort_unstable();
    assert_eq!(
        checked,
        exported_names(),
        "a prelude name has no check here, or a check has no name"
    );
}

#[test]
fn names_outside_the_prelude_are_the_upstream_items() {
    let _: for<'a, 'b> fn(&'a mut pavo::app::UiCx<'b>) -> &'a mut pavo_ui::app::UiCx<'b> = |x| x;
    let _: fn(pavo::widgets::TextInput<u8>) -> pavo_ui::widgets::text_input::TextInput<u8> = |x| x;
    let _: fn(pavo::widgets::TextArea<u8>) -> pavo_ui::widgets::text_area::TextArea<u8> = |x| x;
    let _: fn(pavo::widgets::Modal<u8>) -> pavo_ui::widgets::modal::Modal<u8> = |x| x;
    let _: fn(pavo::widgets::TabBar<u8>) -> pavo_ui::widgets::tabs::TabBar<u8> = |x| x;
    let _: fn(pavo::widgets::Tab<u8>) -> pavo_ui::widgets::tabs::Tab<u8> = |x| x;
    let _: fn(pavo::widgets::IconButton<u8>) -> pavo_ui::widgets::icon_button::IconButton<u8> =
        |x| x;
    let _: fn(pavo::widgets::PathIcon) -> pavo_ui::icons::PathIcon = |x| x;
    let _: fn(pavo::widgets::WindowButtons) -> pavo_ui::widgets::window_buttons::WindowButtons =
        |x| x;
    let _: fn(pavo::widgets::DragEvent) -> pavo_ui::widgets::drag::DragEvent = |x| x;
    let _: fn(pavo::widgets::DropTarget) -> pavo_ui::widgets::drag::DropTarget = |x| x;
    let _: fn(pavo::widgets::ListItem<u8>) -> pavo_ui::widgets::list::ListItem<u8> = |x| x;
    let _: fn(pavo::widgets::ListSection<u8>) -> pavo_ui::widgets::list::ListSection<u8> = |x| x;
    let _: fn(pavo::widgets::ListView<u8>) -> pavo_ui::widgets::list::ListView<u8> = |x| x;

    let _: fn(pavo::app::KeyPress) -> pavo_ui::runtime::KeyPress = |x| x;
    let _: fn(pavo::app::EventFlow) -> pavo_ui::runtime::EventFlow = |x| x;
    let _: fn(pavo::app::Shortcuts<u8>) -> pavo_ui::shortcuts::Shortcuts<u8> = |x| x;
    let _: fn(pavo::app::KeyChord) -> pavo_ui::shortcuts::KeyChord = |x| x;
    let _: fn(pavo::app::ChordParseError) -> pavo_ui::shortcuts::ChordParseError = |x| x;
    let _: fn(pavo::app::PlatformEvent) -> engine::platform::PlatformEvent = |x| x;
    let _: fn(pavo::app::Key) -> engine::input::Key = |x| x;
    let _: fn(pavo::app::NamedKey) -> engine::input::NamedKey = |x| x;
    let _: fn(pavo::app::PhysicalKey) -> engine::input::PhysicalKey = |x| x;
    let _: fn(pavo::app::MemoryPressure) -> engine::memory::MemoryPressure = |x| x;
    let _: fn(pavo::testing::FakeClipboardWrite) -> pavo_ui::testing::FakeClipboardWrite = |x| x;
    let _: fn(pavo::app::Modifiers) -> engine::input::Modifiers = |x| x;
    let _: fn(pavo::app::WidgetId) -> pavo_ui::id::WidgetId = |x| x;
    let _: fn(pavo::app::TimerId) -> engine::scheduler::TimerId = |x| x;
}

/// The names for a title bar that the application draws, for tables and for split panes.
#[test]
fn window_table_and_split_names_are_the_upstream_items() {
    use pavo::{app, widgets};
    use pavo_ui::widgets::{canvas, split, table, virtual_list};

    let _: fn(app::WindowCommand) -> engine::platform::WindowCommand = |x| x;
    let _: fn(app::WindowFrame) -> engine::platform::WindowFrame = |x| x;
    let _: fn(app::Msaa) -> engine::graphics::msaa::Msaa = |x| x;
    let _: fn(app::SystemTheme) -> engine::platform::SystemTheme = |x| x;
    let _: fn(app::PointerButton) -> engine::input::PointerButton = |x| x;
    let _: fn(app::ButtonState) -> engine::input::ButtonState = |x| x;
    let _: fn(app::ScrollDelta) -> engine::input::ScrollDelta = |x| x;
    let _: fn(widgets::Canvas<u8>) -> canvas::Canvas<u8> = |x| x;
    let _: fn(widgets::CanvasEvent) -> canvas::CanvasEvent = |x| x;

    let _: fn(widgets::Pane<u8>) -> split::Pane<u8> = |x| x;
    let _: fn(widgets::SplitPane<u8>) -> split::SplitPane<u8> = |x| x;
    assert_eq!(widgets::splitter_key(1), split::splitter_key(1));

    let _: fn(widgets::SortOrder) -> table::SortOrder = |x| x;
    let _: fn(widgets::Table<u8>) -> table::Table<u8> = |x| x;
    let _: fn(widgets::TableCell) -> table::TableCell = |x| x;
    let _: fn(widgets::TableColumn) -> table::TableColumn = |x| x;
    let _: fn(widgets::TableRow<u8>) -> table::TableRow<u8> = |x| x;
    let files = app::WidgetId::from_keys(["files"]);
    assert_eq!(widgets::table_rows_id(&files), table::table_rows_id(&files));
    let _: fn(widgets::VirtualList<u8>) -> virtual_list::VirtualList<u8> = |x| x;
    let _: fn(widgets::VirtualRow<u8>) -> virtual_list::VirtualRow<u8> = |x| x;
    let _: fn(widgets::RowHeight) -> virtual_list::RowHeight = |x| x;
}

/// The names for `Element::dock`.
#[test]
fn dock_names_are_the_upstream_items() {
    use pavo::widgets;
    use pavo_ui::widgets::dock;

    let _: fn(widgets::Dock<u8>) -> dock::Dock<u8> = |x| x;
    let _: fn(widgets::DockAction) -> dock::DockAction = |x| x;
    let _: fn(widgets::DockError) -> dock::DockError = |x| x;
    let _: fn(widgets::DockSide) -> dock::DockSide = |x| x;
    let _: fn(widgets::DockSpec) -> dock::DockSpec = |x| x;
    let _: fn(widgets::DockTab) -> dock::DockTab = |x| x;
    let _: fn(widgets::DockTarget) -> dock::DockTarget = |x| x;
    let _: fn(widgets::DockTree) -> dock::DockTree = |x| x;
    let _: fn(widgets::GroupId) -> dock::GroupId = |x| x;
    let _: fn(widgets::SplitId) -> dock::SplitId = |x| x;
    let _: fn(widgets::SplitAxis) -> dock::SplitAxis = |x| x;
    let _: fn(widgets::WidgetKey) -> pavo_ui::id::Key = |x| x;
    let panel = widgets::WidgetKey::new("log");
    assert_eq!(
        widgets::dock_panel_key(&panel),
        dock::dock_panel_key(&panel)
    );
    let tree = widgets::DockTree::new([panel.clone()]).expect("a layout");
    let group = tree.group_of(&panel).expect("a group");
    assert_eq!(widgets::dock_tabs_key(group), dock::dock_tabs_key(group));
}

/// The names to draw in a canvas with.
#[test]
fn drawing_names_are_the_upstream_items() {
    use pavo::drawing;

    let _: fn(drawing::DisplayList) -> engine::display_list::DisplayList = |x| x;
    let _: fn(drawing::RectPrimitive) -> engine::display_list::RectPrimitive = |x| x;
    let _: fn(drawing::TextPrimitive) -> engine::display_list::TextPrimitive = |x| x;
    let _: fn(drawing::PathPrimitive) -> engine::display_list::PathPrimitive = |x| x;
    let _: fn(drawing::PathBuilder) -> engine::graphics::path::PathBuilder = |x| x;
    let _: fn(drawing::StrokeStyle) -> engine::graphics::path::StrokeStyle = |x| x;
    let _: fn(drawing::FillRule) -> engine::graphics::path::FillRule = |x| x;
    let _: fn(drawing::LineCap) -> engine::graphics::path::LineCap = |x| x;
    let round =
        |width| drawing::StrokeStyle::new(width).map(|s| s.with_cap(drawing::LineCap::Round));
    assert!(round(2.0).is_ok());
    let _: fn(drawing::LineJoin) -> engine::graphics::path::LineJoin = |x| x;
    let joined = drawing::StrokeStyle::new(2.0).map(|s| s.with_join(drawing::LineJoin::Round));
    assert_eq!(joined.expect("a width").join, drawing::LineJoin::Round);
    let _: fn(drawing::Point) -> engine::geometry::Point = |x| x;
    let _: fn(drawing::Rect) -> engine::geometry::Rect = |x| x;
    let _: for<'a> fn(pavo::widgets::CanvasPaint<'a>) -> pavo_ui::widgets::canvas::CanvasPaint<'a> =
        |x| x;
}

/// The names to fill a shape of a canvas with a gradient, used the way an application would.
#[test]
fn gradient_names_are_the_upstream_items() {
    use engine::graphics::gradient;
    use pavo::{drawing, theme};

    let _: fn(drawing::LinearGradient) -> gradient::LinearGradient = |x| x;
    let _: fn(drawing::RadialGradient) -> gradient::RadialGradient = |x| x;
    let _: fn(drawing::GradientStop) -> gradient::GradientStop = |x| x;
    let _: fn(drawing::Spread) -> gradient::Spread = |x| x;

    let (start, end) = (
        drawing::Point::new(0.0, 0.0),
        drawing::Point::new(40.0, 0.0),
    );
    let red = theme::Color::rgb(1.0, 0.0, 0.0);
    let stops = vec![
        drawing::GradientStop::new(0.0, red),
        drawing::GradientStop::new(1.0, theme::Color::rgb(0.0, 0.0, 1.0)),
    ];
    let linear =
        drawing::LinearGradient::new(start, end, stops.clone(), drawing::Spread::Clamp).unwrap();
    let radial = drawing::RadialGradient::new(start, 20.0, stops, drawing::Spread::Repeat).unwrap();
    let rect = drawing::Rect::new(start, prelude::Size::new(40.0, 20.0));
    let plain = drawing::RectPrimitive::new(rect, red);
    assert!(plain.clone().with_paint(linear.clone()).paint.is_some());
    assert!(plain.with_paint(radial).paint.is_some());

    let path = drawing::PathBuilder::new()
        .move_to(start)
        .line_to(end)
        .line_to(drawing::Point::new(20.0, 20.0))
        .finish()
        .unwrap();
    let path = drawing::PathPrimitive::fill(path, drawing::FillRule::NonZero, red);
    assert!(path.with_paint(linear).paint.is_some());
}

/// The names for dashes, a kept path, a text in several styles, its alignment and the zoom, used the way an application would.
#[test]
fn text_and_path_detail_names_are_the_upstream_items() {
    use pavo::{drawing, theme};

    let _: fn(drawing::Dash) -> engine::graphics::path::Dash = |x| x;
    let _: fn(drawing::Path) -> engine::graphics::path::Path = |x| x;
    let _: fn(drawing::Span) -> engine::text::Span = |x| x;
    let _: fn(drawing::Zoom) -> engine::geometry::Zoom = |x| x;
    let _: fn(theme::TextAlign) -> engine::text::TextAlign = |x| x;
    let _: fn(theme::TextDirection) -> engine::text::TextDirection = |x| x;
    let _: fn(theme::Density) -> pavo_ui::themes::Density = |x| x;

    /// A path that an application keeps in its state.
    struct Route {
        line: drawing::Path,
    }
    let route = Route {
        line: drawing::PathBuilder::new()
            .move_to(drawing::Point::new(0.0, 0.0))
            .line_to(drawing::Point::new(40.0, 20.0))
            .finish()
            .unwrap(),
    };
    let dash = drawing::Dash::new(4.0, 2.0).unwrap();
    let style = drawing::StrokeStyle::new(1.0).unwrap().with_dash(dash);
    let red = theme::Color::rgb(1.0, 0.0, 0.0);
    let zoom = drawing::Zoom::new(2.0);
    let path = drawing::PathPrimitive::stroke(route.line.clone(), style, red).with_zoom(zoom);
    assert_eq!(path.path, route.line);
    assert_eq!(path.zoom, zoom);

    let centred = theme::TextStyle::new(14.0)
        .with_max_width(200.0)
        .with_align(theme::TextAlign::Center)
        .with_direction(theme::TextDirection::Ltr);
    let text = drawing::TextPrimitive::new(drawing::Point::new(0.0, 0.0), "12 km", red, centred)
        .with_spans(vec![drawing::Span::new(0..2).with_size(20.0)])
        .unwrap()
        .with_zoom(zoom);
    let mut list = drawing::DisplayList::new();
    list.push_path(path);
    list.push_text(text);
    let picture = pavo::testing::dump_display_list(&list);
    assert!(picture.contains("align=Center"), "{picture}");
    assert!(picture.contains("span 0..2 size=20.00"), "{picture}");

    let compact = theme::Theme::light().with_density(theme::Density::Compact);
    assert!(compact.controls.list_row_height < theme::Theme::light().controls.list_row_height);
}

/// The names to show a 3D model with.
#[test]
fn scene_names_are_the_upstream_items() {
    use engine::graphics;
    use pavo::drawing;

    let _: fn(drawing::MeshData) -> graphics::MeshData = |x| x;
    let _: fn(drawing::MeshHandle) -> graphics::MeshHandle = |x| x;
    let _: fn(drawing::MeshStatus) -> graphics::MeshStatus = |x| x;
    let _: fn(drawing::MeshFailure) -> graphics::MeshFailure = |x| x;
    let _: fn(drawing::Camera3d) -> graphics::Camera3d = |x| x;
    let _: fn(drawing::Light3d) -> graphics::Light3d = |x| x;
    let _: fn(drawing::Object3d) -> graphics::Object3d = |x| x;
    let _: fn(drawing::ObjectTexture) -> graphics::ObjectTexture = |x| x;
    let _: fn(drawing::TextureWrap) -> graphics::TextureWrap = |x| x;
    let _: fn(drawing::Scene3dPrimitive) -> graphics::Scene3dPrimitive = |x| x;
    let _: fn(&mut drawing::DisplayList, drawing::Scene3dPrimitive) =
        drawing::DisplayList::push_scene3d;
}

/// The names for `Element::rich_text`.
#[test]
fn rich_text_names_are_the_upstream_items() {
    use pavo::widgets;
    use pavo_ui::widgets::rich_text;

    let _: fn(widgets::RichText) -> rich_text::RichText = |x| x;
    let _: fn(widgets::TextRun) -> rich_text::TextRun = |x| x;
    let text = widgets::RichText::new([widgets::TextRun::new("cargo "), "test".into()]);
    assert_eq!(text.text(), "cargo test");
    let _ = widgets::Element::<u8>::rich_text(text);
}

/// The name for `Element::markdown`.
#[test]
fn markdown_is_the_upstream_item() {
    use pavo::widgets;

    let _: fn(widgets::Markdown) -> pavo_ui::widgets::markdown::Markdown = |x| x;
    let mut text = widgets::Markdown::new("See [the guide]").with_copy_label("Copy this");
    text.push_str("(docs/GUIDE.md)");
    assert_eq!(text.text(), "See [the guide](docs/GUIDE.md)");
    let _ = widgets::Element::<String>::markdown(&text, |target| target);
}

/// The names for `Element::menu`.
#[test]
fn menu_names_are_the_upstream_items() {
    use pavo::widgets;
    use pavo_ui::widgets::{menu, popup};

    let _: fn(widgets::Menu<u8>) -> menu::Menu<u8> = |x| x;
    let _: fn(widgets::MenuItem<u8>) -> menu::MenuItem<u8> = |x| x;
    let _: fn(widgets::Anchor) -> popup::Anchor = |x| x;
    let anchor = widgets::Anchor::Widget(widgets::WidgetKey::from("more"));
    let item = widgets::MenuItem::new("copy", "Copy", 1_u8).enabled(false);
    let menu = widgets::Menu::new(anchor, 0_u8)
        .item(item)
        .match_width(true);
    let _ = widgets::Element::menu(menu);
}

/// The name for `Element::switch`.
#[test]
fn the_switch_name_is_the_upstream_item() {
    let _: fn(pavo::widgets::Switch<u8>) -> pavo_ui::widgets::switch::Switch<u8> = |x| x;
}

/// The name for `Element::slider`.
#[test]
fn the_slider_name_is_the_upstream_item() {
    let _: fn(pavo::widgets::Slider<u8>) -> pavo_ui::widgets::slider::Slider<u8> = |x| x;
}

/// The name for `Element::radio_group`.
#[test]
fn the_radio_group_name_is_the_upstream_item() {
    let _: fn(pavo::widgets::RadioGroup<u8>) -> pavo_ui::widgets::radio::RadioGroup<u8> = |x| x;
}

/// The name for `Element::progress_bar`.
#[test]
fn the_progress_bar_name_is_the_upstream_item() {
    let _: fn(pavo::widgets::ProgressBar) -> pavo_ui::widgets::progress::ProgressBar = |x| x;
}

/// The name for a select box, which makes its button and its menu itself.
#[test]
fn the_select_name_is_the_upstream_item() {
    let _: fn(pavo::widgets::Select<u8>) -> pavo_ui::widgets::select::Select<u8> = |x| x;
}

/// The names for the fonts of a theme, and for `Element::elevation` and the levels of a theme.
#[test]
fn font_and_elevation_names_are_the_upstream_items() {
    use pavo::{app, theme};

    let _: fn(theme::FontFamily) -> engine::text::FontFamily = |x| x;
    let _: fn(theme::FontId) -> engine::text::FontId = |x| x;
    let _: fn(theme::FontFamilyInfo) -> engine::text::FontFamilyInfo = |x| x;
    let _: fn(theme::FontFace) -> engine::text::FontFace = |x| x;
    let _: fn(theme::FontWeight) -> engine::text::FontWeight = |x| x;
    let _: fn(theme::FontStyle) -> engine::text::FontStyle = |x| x;
    let _: fn(theme::TextStyle) -> engine::text::TextStyle = |x| x;
    let _: fn(theme::Elevation) -> pavo_ui::components::Elevation = |x| x;
    let _: fn(theme::ElevationLevel) -> pavo_ui::themes::ElevationLevel = |x| x;
    let _: fn(theme::BoxShadow) -> engine::graphics::effect::BoxShadow = |x| x;

    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>) -> Result<theme::FontId, app::EngineError> =
        |cx| cx.load_font(Vec::new());
    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>) -> Vec<theme::FontFamilyInfo> =
        |cx| cx.font_families();
    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>) -> Option<theme::FontId> = |cx| cx.find_font("");
    let _: prelude::Element<u8> = prelude::label("").font_weight(theme::FontWeight::BOLD);
    let _: prelude::Element<u8> = prelude::label("").font_style(theme::FontStyle::Italic);
    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>, &theme::TextStyle) -> prelude::Size =
        |cx, style| cx.cell_size(style);
}

/// The name for `Element::popup`.
#[test]
fn the_popup_name_is_the_upstream_item() {
    let _: fn(pavo::widgets::Popup<u8>) -> pavo_ui::widgets::popup::Popup<u8> = |x| x;
}

/// The names for the status badge of a tab.
#[test]
fn status_badge_names_are_the_upstream_items() {
    let _: fn(pavo::widgets::StatusBadge) -> pavo_ui::widgets::tabs::StatusBadge = |x| x;
    let _: fn(pavo::widgets::Icon) -> pavo_ui::icons::Icon = |x| x;
    let _: fn(pavo::theme::ColorRole) -> pavo_ui::themes::ColorRole = |x| x;
}

/// The names for arguments of builders that the SDK exported without a name for the argument, and for what an application
/// keeps or matches. Each is used the way an application would, because a name that no builder takes has no reason.
#[test]
fn argument_names_are_the_upstream_items() {
    use pavo::{app, theme, widgets};
    use pavo_ui::widgets::{list, modal, text_area};

    let _: fn(widgets::Placement) -> modal::Placement = |x| x;
    let _: fn(widgets::TextOverflow) -> pavo_ui::components::TextOverflow = |x| x;
    let _: fn(widgets::Wrap) -> text_area::Wrap = |x| x;
    let _: fn(widgets::ListHeader<u8>) -> list::ListHeader<u8> = |x| x;
    let _: fn(widgets::KeyCapture) -> pavo_ui::components::KeyCapture = |x| x;
    let _: fn(widgets::PressKeys) -> pavo_ui::components::PressKeys = |x| x;
    let _: fn(widgets::CursorIcon) -> engine::input::CursorIcon = |x| x;
    let _: fn(theme::SurfaceRole) -> pavo_ui::components::SurfaceRole = |x| x;
    let _: fn(theme::BorderRole) -> pavo_ui::components::BorderRole = |x| x;
    let _: fn(theme::ThemeMode) -> pavo_ui::themes::ThemeMode = |x| x;
    let _: fn(theme::Color) -> engine::geometry::Color = |x| x;
    assert_eq!(theme::hex(0x0B6E4F), pavo_ui::styles::hex(0x0B6E4F));
    let _: fn(app::Proxy) -> engine::scheduler::Proxy = |x| x;
    let _: fn(app::ClipboardError) -> engine::clipboard::ClipboardError = |x| x;
    let _: fn(app::WindowMaterial) -> engine::platform::WindowMaterial = |x| x;

    let _: prelude::Element<u8> = prelude::label("")
        .surface(theme::SurfaceRole::Surface)
        .border(theme::BorderRole::Outline)
        .cursor_icon(widgets::CursorIcon::Pointer)
        .key_capture(widgets::KeyCapture::NONE.with_tab(true))
        .press_keys(widgets::PressKeys::NONE.with_enter(true));
    let _: prelude::Element<u8> = prelude::label("").text_overflow(widgets::TextOverflow::Ellipsis);
    let _: prelude::Element<u8> = prelude::label("").text_direction(theme::TextDirection::Rtl);
    let _ = widgets::TableCell::new("").text_overflow(widgets::TextOverflow::EllipsisStart);
    let _ = widgets::Modal::<u8>::new(prelude::label(""))
        .placement(widgets::Placement::TopCenter { offset: 48.0 });
    let _ = widgets::TextArea::new("", |_| 0u8).wrap(widgets::Wrap::None);
    let _ = widgets::VirtualRow::<u8>::Header(widgets::ListHeader::new("group", "Group"));
    assert_eq!(prelude::Theme::dark().mode, theme::ThemeMode::Dark);
    let _: for<'a, 'b> fn(&'a app::UiCx<'b>) -> Option<app::Proxy> = |cx| cx.proxy();
    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>) -> Result<(), app::ClipboardError> =
        |cx| cx.set_clipboard_text("");
}

/// The names behind the feature `single-instance`.
#[cfg(feature = "single-instance")]
#[test]
fn single_instance_names_are_the_upstream_items() {
    use engine::platform::instance;
    use pavo::app;

    let _: fn(app::Launch) -> instance::Launch = |x| x;
    let _: fn(app::InstanceError) -> instance::InstanceError = |x| x;
    let _: fn(instance::InstanceError) -> pavo::Error = pavo::Error::SingleInstance;
}

/// The names behind the feature `file-dialog`.
#[cfg(feature = "file-dialog")]
#[test]
fn file_dialog_names_are_the_upstream_items() {
    use pavo::app;

    let _: fn(app::FileDialog) -> engine::file_dialog::FileDialog = |x| x;
    let _: fn(app::FileDialogError) -> engine::file_dialog::FileDialogError = |x| x;
}

/// The names behind the feature `open-file`.
#[cfg(feature = "open-file")]
#[test]
fn open_file_names_are_the_upstream_items() {
    use pavo::app;

    let _: fn(app::OpenFileError) -> engine::open_file::OpenFileError = |x| x;
    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>) -> Result<(), app::OpenFileError> =
        |cx| cx.open_with_default_app("film.mp4");
    let _: fn(app::OpenLinkError) -> engine::open_file::OpenLinkError = |x| x;
    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>) -> Result<(), app::OpenLinkError> =
        |cx| cx.open_in_browser("https://example.com");
}

/// The names behind the feature `notifications`.
#[cfg(feature = "notifications")]
#[test]
fn notification_names_are_the_upstream_items() {
    use engine::platform::notification as upstream;
    use pavo::{app, notifications};

    let _: fn(notifications::Notification) -> upstream::Notification = |x| x;
    let _: fn(notifications::NotificationEvent) -> upstream::NotificationEvent = |x| x;
    let _: fn(notifications::NotificationError) -> upstream::NotificationError = |x| x;
    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>, notifications::Notification) =
        |cx, notification| cx.notify("key", notification);
}

/// The names behind the feature `tray`.
#[cfg(feature = "tray")]
#[test]
fn tray_names_are_the_upstream_items() {
    use pavo::{app, tray};
    use pavo_ui::tray as upstream;

    let _: fn(tray::TrayIcon<u8>) -> upstream::TrayIcon<u8> = |x| x;
    let _: fn(tray::TrayMenu<u8>) -> upstream::TrayMenu<u8> = |x| x;
    let _: fn(tray::TrayStatus) -> upstream::TrayStatus = |x| x;
    let _: fn(tray::TrayError) -> engine::platform::tray::TrayError = |x| x;
    let _: fn(tray::TrayError) -> pavo::Error = pavo::Error::Tray;
    let _: for<'a, 'b> fn(&'a mut app::UiCx<'b>) -> bool = |cx| cx.hide_to_tray();
}

/// The names for checkboxes, images and the textures in them.
#[test]
fn checkbox_and_image_names_are_the_upstream_items() {
    use pavo::{app, widgets};
    use pavo_ui::widgets::{checkbox, image};

    let _: fn(widgets::Checkbox<u8>) -> checkbox::Checkbox<u8> = |x| x;
    let _: fn(widgets::CheckState) -> checkbox::CheckState = |x| x;
    let _: fn(widgets::Image) -> image::Image = |x| x;
    let _: fn(widgets::ImageFit) -> image::ImageFit = |x| x;
    let _: fn(widgets::ImageSource) -> image::ImageSource = |x| x;
    let _: fn(widgets::ImageSampling) -> engine::display_list::ImageSampling = |x| x;
    let _: fn(widgets::PixelRegion) -> engine::graphics::texture::PixelRegion = |x| x;

    let _: fn(app::DecodedImage) -> engine::graphics::image::DecodedImage = |x| x;
    let _: fn(app::DecodeLimits) -> engine::graphics::image::DecodeLimits = |x| x;
    let _: fn(&[u8], &app::DecodeLimits) -> Result<app::DecodedImage, engine::Error> =
        app::decode_png;
    let _: fn(&[u8], &app::DecodeLimits) -> Result<app::DecodedImage, engine::Error> =
        app::decode_jpeg;
    let _: fn(&[u8], &app::DecodeLimits) -> Result<app::DecodedImage, engine::Error> =
        app::decode_jpeg_upright;
    let _: fn(app::TextureHandle) -> engine::graphics::texture::TextureHandle = |x| x;
    let _: fn(app::TextureStatus) -> engine::graphics::texture::TextureStatus = |x| x;
    let _: fn(app::TextureFailure) -> engine::graphics::texture::TextureFailure = |x| x;
}

/// What an application relies on when it returns the error from `main`, sends it to a thread or looks inside.
#[test]
fn the_error_of_the_sdk_holds_the_upstream_errors() {
    fn usable<E: std::error::Error + Clone + PartialEq + Send + Sync + 'static>() {}
    usable::<pavo::Error>();
    let _: fn(pavo::Error) -> pavo::app::Error = |x| x;
    let _: fn(engine::Error) -> pavo::Error = pavo::Error::Platform;
    let _: fn(pavo::app::UiError) -> pavo::Error = pavo::Error::View;
    let _: fn(pavo::app::UiError) -> pavo_ui::app::UiError = |x| x;
    let _: fn(pavo::app::ReconcileError) -> pavo_ui::runtime::ReconcileError = |x| x;
    let _: fn(pavo::app::LayoutError) -> pavo_ui::layouts::LayoutError = |x| x;
    let _: fn(pavo::app::VirtualListError) -> pavo_ui::widgets::virtual_list::VirtualListError =
        |x| x;
}

/// The error of the texture calls has a name, so that an application can tell their failures apart.
#[test]
fn an_application_can_tell_texture_failures_apart() {
    use pavo::app::{DecodeLimits, DecodedImage, EngineError, UiCx, decode_jpeg, decode_png};

    fn explain(error: &EngineError) -> &'static str {
        match error {
            EngineError::InvalidSize(_) => "size",
            EngineError::Image(_) => "file",
            EngineError::Budget(_) => "memory",
            _ => "other",
        }
    }
    // Every texture call of `UiCx` answers with this type. It only has to compile.
    fn textures(cx: &mut UiCx<'_>, image: &DecodedImage) -> Result<(), EngineError> {
        let texture = cx.create_texture(image)?;
        cx.update_texture(texture, (0, 0), image)?;
        cx.destroy_texture(texture)
    }
    let _ = textures;
    let _: fn(EngineError) -> engine::Error = |x| x;
    let _: fn(EngineError) -> pavo::Error = pavo::Error::Platform;

    let not_a_png = decode_png(b"not a PNG", &DecodeLimits::default()).unwrap_err();
    assert_eq!(explain(&not_a_png), "file");
    let not_a_jpeg = decode_jpeg(b"not a JPEG", &DecodeLimits::default()).unwrap_err();
    assert_eq!(explain(&not_a_jpeg), "file");
    let too_few_pixels = DecodedImage::from_rgba8(2, 2, vec![0; 4]).unwrap_err();
    assert_eq!(explain(&too_few_pixels), "size");
}

/// The names for the tests of an application.
#[test]
fn testing_names_are_the_upstream_items() {
    use pavo::testing;

    let _: fn(testing::Harness<Probe>) -> pavo_ui::testing::Harness<Probe> = |x| x;
    let empty = engine::display_list::DisplayList::new();
    assert_eq!(
        testing::dump_display_list(&empty),
        pavo_ui::testing::dump_display_list(&empty)
    );
}

#[test]
fn list_descriptors_build_a_tree_using_sdk_names() {
    use pavo::widgets::{Element, ListItem, ListSection, ListView};

    let _: Element<u8> = Element::list(ListView::new(vec![ListSection::new(
        "section",
        vec![ListItem::new("item", "Item", 1_u8).selected(true)],
    )]));
}
