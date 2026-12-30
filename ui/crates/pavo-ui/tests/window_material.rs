//! Vật liệu nền của cửa sổ: khi nó lộ ra được, nền gốc nhường chỗ (khung xoá bằng màu nền có alpha 0) và mọi thứ khác vẽ như
//! thường; không thì nền đặc như trước. Host giả; vật liệu thật chỉ thấy được trên màn hình Windows 11.

use pavo_ui::app::UiCx;
use pavo_ui::components::{Element, SurfaceRole};
use pavo_ui::engine::display_list::{DisplayList, Primitive};
use pavo_ui::engine::geometry::{Color, Size};
use pavo_ui::engine::platform::{PlatformEvent, SystemTheme, WindowMaterial};
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::Harness;
use pavo_ui::themes::Theme;

const VIEWPORT: Size = Size::new(300.0, 200.0);

struct App {
    theme: Theme,
    seen: Option<Option<WindowMaterial>>,
}

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if matches!(event, PlatformEvent::Resized { .. }) {
            self.seen = Some(cx.window_material());
        }
        EventFlow::Continue
    }

    fn theme(&self) -> Theme {
        self.theme
    }

    fn view(&self) -> Element<()> {
        Element::column(vec![
            Element::label("chữ"),
            Element::label("thẻ").surface(SurfaceRole::Surface),
        ])
    }
}

fn start(theme: Theme, material: Option<WindowMaterial>) -> Harness<App> {
    Harness::builder(App { theme, seen: None }, VIEWPORT)
        .window_material(material)
        .start()
}

/// Màu của các hình chữ nhật, theo thứ tự vẽ.
fn fills(list: &DisplayList) -> Vec<Color> {
    list.iter()
        .filter_map(|primitive| match primitive {
            Primitive::Rect(rect) => Some(rect.fill),
            _ => None,
        })
        .collect()
}

#[test]
fn the_material_shows_behind_the_view() {
    for theme in [Theme::light(), Theme::dark()] {
        let (background, surface) = (theme.colors.background, theme.colors.surface);
        let h = start(theme, Some(WindowMaterial::Mica));
        assert_eq!(h.app().seen, Some(Some(WindowMaterial::Mica)));
        assert_eq!(fills(h.presented().unwrap()), [surface], "chỉ còn thẻ");
        // Đỏ, lục, lam của nền: engine vẽ chúng, đặc, nếu GPU mới không cho nhìn xuyên.
        let clear = Color {
            a: 0.0,
            ..background
        };
        assert_eq!(h.host().cleared(), Some(clear));
    }
}

#[test]
fn a_plain_window_keeps_its_opaque_background() {
    let theme = Theme::light();
    let (background, surface) = (theme.colors.background, theme.colors.surface);
    let h = start(theme, None);
    assert_eq!(h.app().seen, Some(None));
    assert_eq!(fills(h.presented().unwrap()), [background, surface]);
    assert_eq!(h.host().cleared(), None);
}

/// GPU mất rồi có lại có thể mất hay có thêm khả năng nhìn xuyên: khung kế tiếp theo giá trị mới, không cần dựng lại `view`.
#[test]
fn the_next_frame_follows_a_material_that_changed() {
    let theme = Theme::light();
    let (background, surface) = (theme.colors.background, theme.colors.surface);
    let mut h = start(theme, Some(WindowMaterial::Acrylic));
    h.set_window_material(None);
    assert_eq!(fills(h.render()), [background, surface]);
    h.set_window_material(Some(WindowMaterial::Acrylic));
    assert_eq!(fills(h.render()), [surface]);
}

/// Vật liệu theo chế độ sáng/tối của hệ thống, còn chữ theo theme. Lệch nhau thì chữ tối nằm trên vật liệu tối, nên nền đặc ở lại.
#[test]
fn a_theme_against_the_system_mode_keeps_its_opaque_background() {
    let (light, dark) = (Theme::light(), Theme::dark());
    let mut h = start(light, Some(WindowMaterial::Mica));
    h.send(PlatformEvent::system_theme_changed(SystemTheme::Light));
    let see_through = Color {
        a: 0.0,
        ..light.colors.background
    };
    assert_eq!(fills(h.presented().unwrap()), [light.colors.surface]);
    assert_eq!(h.host().cleared(), Some(see_through));

    // App không làm gì với sự kiện: khung mới vẫn phải tới ngay, vì hệ thống đã đổi vật liệu.
    h.send(PlatformEvent::system_theme_changed(SystemTheme::Dark));
    let opaque = [light.colors.background, light.colors.surface];
    assert_eq!(fills(h.presented().unwrap()), opaque);
    assert_eq!(h.host().cleared(), None, "khung này không trong suốt");

    // Theme đổi trong chính khung đó: dùng theme mới, không phải theme của khung trước.
    h.app_mut().theme = dark;
    assert_eq!(fills(h.render()), [dark.colors.surface]);
    h.app_mut().theme = light;
    assert_eq!(fills(h.render()), opaque);
}
