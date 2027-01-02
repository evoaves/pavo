//! Themes, and the roles an element picks from the current theme.
//!
//! An application loads a font of its own with [`UiCx::load_font`](crate::app::UiCx::load_font), or finds one of the system
//! with [`UiCx::system_font`](crate::app::UiCx::system_font). It keeps the [`FontId`] in its state, and
//! [`Ui::theme`](crate::app::Ui::theme) names it: `theme.typography.family = FontFamily::Font(id)`. For a list to pick from, see
//! [`UiCx::font_families`](crate::app::UiCx::font_families). The message of
//! [`Application::on_start`](crate::app::Application::on_start) is the place to load it, because it comes before the first
//! view.
//!
//! [`Elevation`] is how far an element is raised, and an [`ElevationLevel`] in `Theme::elevation` is what that looks like.

// The return type of `Ui::theme`.
#[doc(inline)]
pub use pavo_ui::themes::Theme;

// `Element::text_role`: caption, body, title, headline, mono.
#[doc(inline)]
pub use pavo_ui::components::TextRole;

// `Element::tone`: the four button tones.
#[doc(inline)]
pub use pavo_ui::components::Tone;

// `Element::surface` and `Element::border`: the background and the border of an element, by their roles in the theme.
#[doc(inline)]
pub use pavo_ui::components::BorderRole;
#[doc(inline)]
pub use pavo_ui::components::SurfaceRole;

// `Theme::mode`: whether a theme is the light or the dark one.
#[doc(inline)]
pub use pavo_ui::themes::ThemeMode;

/// **Experimental.** How much room the controls and the spacing of a theme take: the argument of [`Theme::with_density`].
#[doc(inline)]
pub use pavo_ui::themes::Density;

// The type of the fields of `Theme::colors`, and the short way to write one: `hex(0x0B6E4F)`. The channels are sRGB, like
// the colours of a design tool. `Color` is defined by the engine. Experimental.
#[doc(inline)]
pub use pavo_ui::engine::geometry::Color;
#[doc(inline)]
pub use pavo_ui::styles::hex;

// `StatusBadge::new`: the colour of a status badge, by its role in the theme. Experimental.
#[doc(inline)]
pub use pavo_ui::themes::ColorRole;

/// **Experimental.** The family of a text, for `family` and `mono` of `Theme::typography`: one of the three generic families,
/// or `Font` with the [`FontId`] of a certain font. [`UiCx::set_generic`](crate::app::UiCx::set_generic) takes one too.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::FontFamily;

/// **Experimental.** A font that [`UiCx::load_font`](crate::app::UiCx::load_font) loaded or
/// [`UiCx::system_font`](crate::app::UiCx::system_font) found. It is valid until the application ends, and only there: do
/// not save it.
// An application keeps it in its state, so it has to name the type. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::FontId;

/// **Experimental.** A family in the list of [`UiCx::font_families`](crate::app::UiCx::font_families), for a font picker: its
/// name, whether it is monospaced, and its faces. Give the name to [`UiCx::find_font`](crate::app::UiCx::find_font) to get
/// the [`FontId`]; save the name, not the id.
// An application keeps the list in its state, so it has to name the type. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::FontFamilyInfo;

/// **Experimental.** The weight and the slant of one face of a [`FontFamilyInfo`].
// What `FontFamilyInfo::faces` holds and `FontFamilyInfo::new` takes. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::FontFace;

/// **Experimental.** How bold a text is: `title_weight` and its neighbours in `Theme::typography`,
/// [`Element::font_weight`](crate::widgets::Element::font_weight) and [`TextRun::weight`](crate::widgets::TextRun::weight)
/// take it. It chooses among the fonts of one family. A family without a bold font draws bold text as regular.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::FontWeight;

/// **Experimental.** Whether a text is upright or italic: the argument of
/// [`Element::font_style`](crate::widgets::Element::font_style) and [`TextStyle::with_style`]. A family without an italic
/// font draws the upright one slanted.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::FontStyle;

/// **Experimental.** The size, the family, the weight and the slant of a text together. `Theme::typography` makes the one of
/// a [`TextRole`] with `style_for`; `with_size` and its neighbours change it.
/// [`UiCx::measure_text`](crate::app::UiCx::measure_text), [`CanvasPaint`](crate::widgets::CanvasPaint) and
/// [`TextPrimitive`](crate::drawing::TextPrimitive) take it.
// An application writes functions that take one, so it has to name the type. Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::TextStyle;

/// **Experimental.** Where the lines of a text are, left, in the middle or right: the argument of [`TextStyle::with_align`],
/// for a [`TextPrimitive`](crate::drawing::TextPrimitive) in a canvas. Not to be confused with
/// [`Align`](crate::layout::Align), the place of the children of an element.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::TextAlign;

/// **Experimental.** The direction in which a text is read: the argument of `Element::text_direction`, for a label or a button,
/// and of [`TextStyle::with_direction`], for a [`TextPrimitive`](crate::drawing::TextPrimitive) in a canvas.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::text::TextDirection;

// `Element::elevation`: how far an element is raised. Experimental.
#[doc(inline)]
pub use pavo_ui::components::Elevation;

// The fields of `Theme::elevation`, which an application sets for a look of its own. Experimental.
#[doc(inline)]
pub use pavo_ui::themes::ElevationLevel;

/// **Experimental.** A shadow outside or inside an element: what [`ElevationLevel::new`] takes. `BoxShadow::css` has the
/// numbers of `box-shadow` in CSS: right, down, blur and spread.
// Defined by the engine, reached through pavo-ui.
#[doc(inline)]
pub use pavo_ui::engine::graphics::effect::BoxShadow;
