//! Pavo UI: public API and component library. Applications only need `cargo add pavo-ui`.
//!
//! Depends on `pavo-engine`; the engine knows nothing about this crate. The module [`engine`] holds the engine items that an
//! application needs, and only those:
//!
//! ```compile_fail,E0432
//! use pavo_ui::engine::scheduler::MAX_TIMERS;
//! ```

pub mod accessibility;
pub mod app;
pub mod callback;
#[doc(hidden)]
pub mod capture;
pub mod components;
mod dispatch;
mod dock_model;
pub mod engine;
mod host;
pub mod icons;
pub mod id;
#[doc(hidden)]
pub mod invalidation;
#[cfg(test)]
mod invalidation_model;
mod keyboard;
mod layout_types;
pub mod layouts;
#[cfg(feature = "notifications")]
pub mod notifications;
#[doc(hidden)]
pub mod paint;
mod painter;
mod retained;
#[cfg(test)]
mod retained_model;
pub mod runtime;
pub mod shortcuts;
#[cfg(test)]
mod split_model;
pub mod styles;
pub mod testing;
pub mod text_edit;
pub mod themes;
#[cfg(feature = "tray")]
pub mod tray;
mod widget_state;
pub mod widgets;
