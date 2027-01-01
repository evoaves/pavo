//! 2D paths, the CPU-only part: building paths with checks, and tessellation with `lyon_tessellation`. The renderer
//! (`gpu/path.rs`) keeps the meshes across frames and draws the path of `Primitive::Path`.
//!
//! The types of `lyon` are completely hidden behind [`Path`]; the public API has only Pavo types. A path uses dp units.
//! Tessellation is a step of the renderer: it takes `scale` (dp → physical pixels, converted once here) and a `tolerance`
//! in **physical pixels**; the result is a triangle mesh in physical pixels. The tolerance only controls how fine curves
//! are, it is **not** anti-aliasing (that is the job of MSAA, `Msaa::X4`).
//!
//! Wrong data is rejected as soon as it is built ([`PathBuilder::finish`], [`StrokeStyle::new`]) with
//! [`Error::InvalidPath`](crate::error::Error::InvalidPath), so there is no invalid `Path`; tessellation does not panic:
//! errors of lyon and meshes that are too large both become `Err`.
//!
//! # Bounding the computing cost of tessellation
//! The limits of the output mesh (vertices, indices) do not bound the INTERNAL cost of lyon (curve flattening, edge
//! sweeping). So before calling lyon, a [`Path`] must pass three input checks (each one gives `Err`, never a hang): (1)
//! `tolerance` is in `[MIN_TOLERANCE, MAX_TOLERANCE]` pixels; (2) `tolerance` is not smaller than
//! `MIN_RELATIVE_TOLERANCE` times the path size (`f32` precision cannot resolve a smaller error than that); (3) the
//! estimated number of flattening steps, `sum(ceil(sqrt(control polygon length / tolerance)))` (+ the part for round
//! joins/caps of a stroke), does not exceed `MAX_FLATTEN_STEPS`, otherwise it is `Error::Budget`. Timing measurements are
//! in the `stress_*` tests of this module.
//!
//! There is a work model (unit ≈ 1 ns in a release build on the measuring machine): the work of one path does not exceed
//! `U_PATH` (16,000,000), the number of far pairs when filling does not exceed `MAX_CROSSING_PAIRS` (4,096), and above
//! that it is `Error::Budget`. A filled path with two or more convex polygons is split into parts with disjoint interiors,
//! filled separately (`Prepared::check_parts`); other filled paths are split only when they exceed one of those two limits,
//! and then T-junction vertices are inserted into the edge on the other side (`tees`). Only a path that does not fit the
//! limits in any way is an error: the last attempt counts the real flattening steps instead of the estimate and then
//! flattens the curves more coarsely, up to `MAX_COARSER` times the tolerance (`Prepared::fit_steps`). Before filling, vertices of subpaths that differ only because of `f32` rounding are
//! welded into one (`Path::weld`). Each `Path` has its own identifier (the cache of the renderer uses it as a key) and a
//! bounding box of control points computed when it is built.
//!
//! In a stroke with round joins, lyon joins the flattening steps inside a curve with a miter, which sticks out where the
//! curve turns sharply. Such a curve is given to lyon as its chords, with real round joins (`Prepared::round_turns`).

mod builder;
mod dash;
mod fill;
mod mesh;
mod prepare;
mod split;
mod style;
mod tees;
mod work;

#[cfg(test)]
pub(crate) use self::builder::content_compares;
pub use self::builder::{Path, PathBuilder};
pub use self::dash::Dash;
pub(crate) use self::fill::stroke_pixel_width;
pub(crate) use self::mesh::{Mesh, check_resolution};
pub(crate) use self::style::MeshStyle;
pub use self::style::{FillRule, LineCap, LineJoin, PathStyle, StrokeStyle};
#[cfg(test)]
pub(crate) use self::work::{MAX_CROSSING_PAIRS, U_PATH, WorkSplit, fill_front_units};
pub use self::work::{MAX_PATH_COORD, MAX_PATH_SEGMENTS};
pub(crate) use self::work::{
    MAX_PIXEL_COORD, MAX_TOLERANCE, MIN_RELATIVE_TOLERANCE, Stop, WorkMeter, offset_pixels,
};

#[cfg(test)]
mod dash_tests;
#[cfg(test)]
mod split_tests;

#[cfg(test)]
mod tests;
