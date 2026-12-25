//! Geometry and coordinate reference system operations for GeoRust.
//!
//! The crate is framework-independent. It is shared by the PostGIS data plane,
//! the OGC API layer, and later rendering work.
//!
//! # Coordinate order
//!
//! Functions in this crate use **x/y coordinate order**: longitude/latitude in
//! decimal degrees for geographic CRSs, and easting/northing in CRS units for
//! projected CRSs. This is the order GeoJSON and PostGIS use.
//!
//! Authority axis order is a protocol concern. [`Crs::to_xy`] and
//! [`Crs::to_authority`] are the explicit conversion boundary. For example,
//! CRS84 is longitude/latitude, while EPSG:4326 is latitude/longitude even
//! though both describe the same coordinates.
//!
//! # Precision
//!
//! Transforms use `f64` through the pure-Rust `proj4rs` implementation of the
//! PROJ pipeline. Results are expected to agree with PROJ 9.x within `1e-6`
//! metres for the supported CRSs. The unit tests pin a control point and a
//! round trip so a projection regression is visible.
//!
//! # Invalid geometry
//!
//! [`validate`] reports OGC Simple Feature validity problems as a typed
//! [`GeometryError`]. [`normalize`] performs lossless normalization only:
//! consecutive duplicate coordinates are removed, polygon rings are closed,
//! and rings are oriented per RFC 7946. It does not repair self-intersections
//! or other topological defects; callers must treat those as invalid data.
//!
//! # Memory
//!
//! Geometry transforms and coordinate mapping happen in place with
//! [`Transformer::transform_geometry_in_place`]. Bounding boxes are computed
//! from coordinate iterators, so large geometries do not require a second
//! geometry-sized allocation.

mod bounds;
mod crs;
mod filter;
mod geometry;
mod transform;

pub use bounds::BoundingBox;
pub use crs::{AxisOrder, Crs, CrsError};
pub use filter::{AttributeFilter, FilterOperator, FilterValue};
pub use geometry::{GeometryError, bounding_box, centroid, normalize, simplify, validate};
pub use transform::{TransformError, Transformer};
