//! WMS 1.3.0 request parsing, capabilities, and service exceptions.

mod capabilities;
mod error;
mod query;

pub use capabilities::capabilities_xml;
pub use error::WmsError;
pub use query::{
    GetFeatureInfoRequest, GetMapRequest, MAX_FEATURE_INFO_COUNT, MAX_LAYERS, MAX_RENDER_FEATURES, Operation,
    RawWmsQuery, ensure_pixel_budget, parse,
};
