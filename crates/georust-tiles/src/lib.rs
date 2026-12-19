//! Tile matrix sets and Mapbox Vector Tile encoding for GeoRust.
//!
//! The crate is framework-independent. It defines the supported tile matrix
//! sets in native CRS x/y order and encodes features into deterministic MVT
//! (protobuf) bytes. The application layer resolves published layers, reads
//! bounded feature pages from PostGIS, and transforms coordinates into the
//! matrix set CRS before calling [`encode_tile`].

mod mvt;
mod tms;

pub use mvt::{DEFAULT_EXTENT, TileFeature, TileLayer, encode_tile};
pub use tms::{MAX_ZOOM, TILE_SIZE, TileCoord, TileMatrixSet};
