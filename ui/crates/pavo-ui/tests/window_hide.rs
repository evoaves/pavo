//! `UiCx::can_hide_window`: an application asks before it offers to hide its window.

use pavo_ui::app::{UiApp, UiCx};
use pavo_ui::components::Element;
use pavo_ui::engine::geometry::Size;
use pavo_ui::engine::platform::PlatformEvent;
use pavo_ui::runtime::{EventFlow, Ui};
use pavo_ui::testing::FakeHost;

#[derive(Default)]
struct App {
    asked: Vec<bool>,
}

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_platform_event(&mut self, event: &PlatformEvent, cx: &mut UiCx<'_>) -> EventFlow {
        if *event == PlatformEvent::CloseRequested {
            self.asked.push(cx.can_hide_window());
        }
        EventFlow::Handled
    }

    fn view(&self) -> Element<()> {
        Element::label("app")
    }
}

#[test]
fn the_context_tells_whether_the_window_can_be_hidden() {
    for can_hide in [true, false] {
        let mut host = FakeHost::new();
        host.set_can_hide_window(can_hide);
        let mut app = UiApp::new(App::default());
        app.handle(
            PlatformEvent::resized(Size::new(200.0, 100.0), 1.0),
            &mut host,
        );
        app.handle(PlatformEvent::CloseRequested, &mut host);
        assert_eq!(app.app().asked, [can_hide]);
    }
}
