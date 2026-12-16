//! Map rendering and symbolization for GeoRust.
//!
//! The crate is framework-independent and receives geometries already in the
//! map CRS's x/y order. It scales coordinates into pixel space and rasterizes
//! points, lines, and polygons with the defaults in [`RenderStyle`].
//!
//! Phase 7 will replace the built-in defaults with a style registry. Until
//! then the renderer deliberately exposes one small, deterministic style so
//! protocol tests can assert exact pixels.

mod renderer;
mod style;

pub use renderer::{MAX_DIMENSION, MAX_PIXELS, MapRenderer, RenderError};
pub use style::RenderStyle;
