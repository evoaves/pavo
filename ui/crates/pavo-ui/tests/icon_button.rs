//! Test của `Element::icon_button`: input, cỡ, màu theo nền và theme, icon path của app theo tỉ lệ màn hình, trình đọc.

use pavo_ui::components::{Element, SurfaceRole};
use pavo_ui::engine::accessibility::{AccessAction, AccessActionKind, AccessRole};
use pavo_ui::engine::display_list::{DisplayList, PathPrimitive, Primitive, RectPrimitive};
use pavo_ui::engine::geometry::{Color, Point, Rect, Size};
use pavo_ui::engine::graphics::path::{FillRule, PathBuilder};
use pavo_ui::engine::input::NamedKey;
use pavo_ui::icons::{Icon, PathIcon};
use pavo_ui::id::WidgetId;
use pavo_ui::layouts::{Insets, Length};
use pavo_ui::runtime::Ui;
use pavo_ui::testing::{Harness, audit_targets};
use pavo_ui::themes::{ColorRole, Theme};
use pavo_ui::widgets::icon_button::IconButton;

type El = Element<()>;

struct Demo {
    view: Box<dyn Fn() -> El>,
    theme: Theme,
    presses: usize,
}

impl Ui for Demo {
    type Msg = ();

    fn update(&mut self, (): ()) {
        self.presses += 1;
    }

    fn view(&self) -> El {
        Element::column(vec![(self.view)()]).padding(Insets::all(20.0))
    }

    fn theme(&self) -> Theme {
        self.theme
    }
}

fn start_with(theme: Theme, scale: f32, view: impl Fn() -> El + 'static) -> Harness<Demo> {
    let demo = Demo {
        view: Box::new(view),
        theme,
        presses: 0,
    };
    Harness::builder(demo, Size::new(200.0, 200.0))
        .scale(scale)
        .accessibility(true)
        .start()
}

fn start(view: impl Fn() -> El + 'static) -> Harness<Demo> {
    start_with(Theme::light(), 1.0, view)
}

fn reload() -> El {
    Element::icon_button(IconButton::new(Icon::Reload, "Reload", ())).with_key("it")
}

/// Tam giác trong ô 24 × 24.
fn triangle() -> PathIcon {
    let path = PathBuilder::new()
        .move_to(Point::new(4.0, 4.0))
        .line_to(Point::new(20.0, 12.0))
        .line_to(Point::new(4.0, 20.0))
        .close()
        .finish()
        .expect("path hợp lệ");
    PathIcon::fill(path, FillRule::NonZero, 24.0)
}

fn own() -> El {
    Element::icon_button(IconButton::with_path(triangle(), "Run", ())).with_key("it")
}

fn it() -> WidgetId {
    WidgetId::from_keys(["it"])
}

fn rect(h: &Harness<Demo>) -> Rect {
    h.rect_of(&it()).expect("nút có trong layout")
}

fn flat(list: &DisplayList) -> Vec<Primitive> {
    let mut out = Vec::new();
    for p in list.iter() {
        match p {
            Primitive::Clip(group) => out.extend(flat(group.content())),
            _ => out.push(p.clone()),
        }
    }
    out
}

fn paths(h: &mut Harness<Demo>) -> Vec<PathPrimitive> {
    let all = flat(h.render()).into_iter();
    all.filter_map(|p| match p {
        Primitive::Path(path) => Some(path),
        _ => None,
    })
    .collect()
}

/// Hình chữ nhật vẽ đúng trên nút.
fn backgrounds(h: &mut Harness<Demo>) -> Vec<RectPrimitive> {
    let own = rect(h);
    let all = flat(h.render()).into_iter();
    all.filter_map(|p| match p {
        Primitive::Rect(r) if r.rect == own => Some(r),
        _ => None,
    })
    .collect()
}

fn faded(color: Color, alpha: f32) -> Color {
    Color::new(color.r, color.g, color.b, color.a * alpha)
}

#[test]
fn a_click_enter_and_space_press_it() {
    let mut h = start(reload);
    h.click(&it());
    assert_eq!(h.app().presses, 1);
    h.key(NamedKey::Tab);
    assert_eq!(h.focused(), Some(it()));
    h.key(NamedKey::Enter).key(NamedKey::Space);
    assert_eq!(h.app().presses, 3);
}

#[test]
fn it_is_a_square_as_high_as_other_controls_and_has_no_border() {
    let mut h = start(reload);
    let theme = Theme::light();
    let side = theme.controls.control_height;
    assert_eq!(rect(&h).size, Size::new(side, side));
    assert!(backgrounds(&mut h).is_empty());
    let ids = h.interactive_ids();
    let issues = audit_targets(h.ui_app(), &ids, theme.controls.min_target);
    assert!(issues.is_empty(), "{issues:?}");
}

#[test]
fn the_icon_takes_the_text_color_of_its_background_in_both_themes() {
    for theme in [Theme::light(), Theme::dark()] {
        let mut h = start_with(theme, 1.0, own);
        assert_eq!(paths(&mut h)[0].color, theme.colors.on_background);
        let on_primary = || Element::row(vec![own()]).surface(SurfaceRole::Primary);
        let mut h = start_with(theme, 1.0, on_primary);
        assert_eq!(paths(&mut h)[0].color, theme.colors.on_primary);
        let mut h = start_with(theme, 1.0, || own().color(ColorRole::Error));
        assert_eq!(paths(&mut h)[0].color, theme.colors.error);
    }
}

#[test]
fn an_icon_of_the_application_fills_the_icon_box_at_every_scale() {
    let icon = Theme::light().controls.icon_size;
    for scale in [1.0, 1.25, 1.5, 2.0] {
        let mut h = start_with(Theme::light(), scale, own);
        let button = rect(&h);
        let [path] = &paths(&mut h)[..] else {
            panic!("đúng một path");
        };
        assert!((path.zoom.factor() * 24.0 - icon).abs() < 1e-4);
        // Rõ nét: lưới dựng đúng cỡ vẽ.
        assert_eq!(path.zoom.detail(), path.zoom.factor());
        // Giữa nút, lệch không quá nửa pixel, và trên lưới pixel.
        let middle = (button.size.width - icon) / 2.0;
        let half = 0.5 / scale + 1e-3;
        assert!((path.offset.x - button.origin.x - middle).abs() <= half);
        assert!((path.offset.y - button.origin.y - middle).abs() <= half);
        let px = path.offset.x * scale;
        assert!((px - px.round()).abs() < 1e-3, "{px} ngoài lưới pixel");
    }
}

#[test]
fn a_smaller_button_keeps_the_icon_until_it_does_not_fit() {
    let sized = |side: f32| {
        let mut h = start(move || own().width(Length::Fixed(side)).height(Length::Fixed(side)));
        paths(&mut h)[0].zoom.factor() * 24.0
    };
    let icon = Theme::light().controls.icon_size;
    assert!((sized(icon + 4.0) - icon).abs() < 1e-4);
    assert!((sized(icon / 2.0) - icon / 2.0).abs() < 1e-4);
}

#[test]
fn hover_puts_a_layer_behind_the_icon() {
    let colors = Theme::light().colors;
    let mut h = start(own);
    let at = rect(&h).origin;
    h.hover(Point::new(at.x + 5.0, at.y + 5.0));
    let layers = backgrounds(&mut h);
    assert_eq!(layers.len(), 1);
    let hover = faded(colors.on_background, colors.state_layers.hover);
    assert_eq!(layers[0].fill, hover);
    assert_eq!(layers[0].corner_radius, Theme::light().radius.small);
    let list = flat(h.render());
    let place = |wanted: fn(&Primitive) -> bool| list.iter().rposition(wanted);
    let path = place(|p| matches!(p, Primitive::Path(_)));
    assert!(path > place(|p| matches!(p, Primitive::Rect(_))));
}

#[test]
fn a_disabled_one_is_dim_and_sends_nothing() {
    let colors = Theme::light().colors;
    let mut h = start(|| own().disabled(true));
    let at = rect(&h).origin;
    h.click_at(Point::new(at.x + 5.0, at.y + 5.0));
    assert_eq!(h.app().presses, 0);
    assert!(backgrounds(&mut h).is_empty());
    let dim = faded(colors.on_background, colors.state_layers.disabled);
    assert_eq!(paths(&mut h)[0].color, dim);
}

#[test]
fn a_screen_reader_finds_it_by_its_name_and_does_not_repeat_the_tooltip() {
    let mut h = start(|| reload().tooltip("Reload"));
    let (id, node) = h.accessible(AccessRole::Button, "Reload").expect("nút");
    assert_eq!(node.description(), None);
    assert!(node.supports(AccessActionKind::Press));
    h.accessibility_action(id, AccessAction::Press);
    assert_eq!(h.app().presses, 1);
    let h = start(|| reload().tooltip("Reads the folder again"));
    let (_, node) = h.accessible(AccessRole::Button, "Reload").expect("nút");
    assert_eq!(node.description(), Some("Reads the folder again"));
}

/// Nút chép: chữ vào clipboard nguyên vẹn bằng chuột, phím và trình đọc màn hình; app không nhận message nào.
#[test]
fn a_copying_one_copies_its_text_and_sends_nothing() {
    let text = "## Xong\n\n- `a`  \n";
    let copy = move || {
        let button = IconButton::copying(text, "Copy the answer");
        assert_eq!(button.name(), "Copy the answer");
        Element::icon_button(button).with_key("it")
    };
    let mut h = start(copy);
    assert_eq!(h.host().clipboard(), None, "chưa ai bấm");
    h.click(&it());
    assert_eq!(h.host().clipboard(), Some(text));
    assert_eq!(paths(&mut h).len(), 1, "có hình");

    let mut h = start(copy);
    h.key(NamedKey::Tab).key(NamedKey::Enter);
    assert_eq!(h.host().clipboard(), Some(text));

    let mut h = start(copy);
    let (id, _) = h
        .accessible(AccessRole::Button, "Copy the answer")
        .expect("nút");
    h.accessibility_action(id, AccessAction::Press);
    assert_eq!(h.host().clipboard(), Some(text));
    assert_eq!(h.app().presses, 0);

    let mut h = start(move || copy().disabled(true));
    let at = rect(&h).origin;
    h.click_at(Point::new(at.x + 5.0, at.y + 5.0));
    assert_eq!(h.host().clipboard(), None);
}

#[test]
fn a_path_icon_with_a_broken_box_draws_nothing() {
    for side in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let mut h = start(move || {
            let path = PathBuilder::new()
                .move_to(Point::new(0.0, 0.0))
                .line_to(Point::new(1.0, 1.0))
                .finish()
                .expect("path hợp lệ");
            let icon = PathIcon::fill(path, FillRule::NonZero, side);
            Element::icon_button(IconButton::with_path(icon, "Run", ()))
        });
        assert!(paths(&mut h).is_empty(), "cạnh {side}");
    }
}
