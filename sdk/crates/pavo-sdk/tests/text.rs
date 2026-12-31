//! Measuring and shortening a text with names of the SDK only.

use pavo::app::UiCx;
use pavo::prelude::*;
use pavo::testing::Harness;
use pavo::theme::TextStyle;
use pavo::widgets::TextOverflow;

const NAME: &str = "Annual report";

#[derive(Default)]
struct App {
    text: Option<Size>,
    cell: Option<Size>,
}

fn style() -> TextStyle {
    Theme::light().typography.style_for(TextRole::Body)
}

impl Ui for App {
    type Msg = ();

    fn update(&mut self, (): ()) {}

    fn on_message(&mut self, (): (), cx: &mut UiCx<'_>) {
        self.text = Some(cx.measure_text(NAME, &style()));
        self.cell = Some(cx.cell_size(&style()));
    }

    fn view(&self) -> Element<()> {
        // Before the measurement the label has all the room, and then that of eight characters.
        let short = label(NAME).text_overflow(TextOverflow::Ellipsis);
        let width = self.cell.map_or(400.0, |cell| cell.width * 8.0);
        row([short.width(Length::Fixed(width))])
    }

    fn theme(&self) -> Theme {
        Theme::light()
    }
}

#[test]
fn an_application_measures_a_text_and_shortens_it() {
    let mut ui = Harness::new(App::default(), Size::new(640.0, 200.0));
    let shown = pavo::testing::dump_display_list(ui.render());
    assert!(shown.contains(NAME), "{shown}");

    ui.post([()]);
    let (text, cell) = (ui.app().text.unwrap(), ui.app().cell.unwrap());
    assert!(cell.width > 0.0 && cell.height > 0.0);
    assert!((text.width - cell.width * NAME.len() as f32).abs() < 0.01);
    assert_eq!(text.height, cell.height);

    let shown = pavo::testing::dump_display_list(ui.render());
    assert!(
        shown.contains("Annual …") && !shown.contains(NAME),
        "{shown}"
    );
}
