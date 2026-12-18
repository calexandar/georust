//! Map rendering, symbolization, and SLD conversion for GeoRust.
//!
//! The crate is framework-independent and receives geometries already in the
//! map CRS's x/y order. Styles are plain serializable values so the registry,
//! editor, SLD converter, and WMS service can share one canonical definition.

mod renderer;
mod sld;
mod style;

pub use renderer::{
    MAX_DIMENSION, MAX_PIXELS, MapRenderer, RenderError, RenderFeature, StyledLayer,
};
pub use sld::{SldError, export_sld, import_sld};
pub use style::{
    AttributeFilter, FilterOperator, FilterValue, FillStyle, HaloStyle, LabelSource, PointShape,
    StrokeStyle, StyleDefinition, StyleRule, Symbolizer, builtin_style, parse_hex_color,
};
