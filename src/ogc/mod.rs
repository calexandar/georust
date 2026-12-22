//! Response models for the OGC API - Features service.
//!
//! The builders in this module keep protocol details (link relations, media
//! types, collection metadata, CRS headers) out of the HTTP handlers.

pub mod openapi;
pub mod query;
pub mod resource;
pub mod tiles;

pub use query::ItemsQuery;
pub use resource::{
    CollectionMetadata, Link, collection_value, collections_value, conformance_value, feature_value, items_value,
    landing_value,
};
pub use tiles::RawTileQuery;

/// Conformance classes that this service actually implements and tests.
pub const CONFORMANCE: [&str; 6] = [
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/core",
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/geojson",
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/oas30",
    "http://www.opengis.net/spec/ogcapi-features-2/1.0/conf/crs",
    "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/core",
    "http://www.opengis.net/spec/WCS/2.0/conf/core",
];
