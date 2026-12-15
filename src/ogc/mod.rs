//! Response models for the OGC API - Features service.
//!
//! The builders in this module keep protocol details (link relations, media
//! types, collection metadata, CRS headers) out of the HTTP handlers.

pub mod openapi;
pub mod query;
pub mod resource;

pub use query::ItemsQuery;
pub use resource::{
    CRS84, CollectionMetadata, Link, collection_value, collections_value, conformance_value, feature_value,
    items_value, landing_value,
};

/// Conformance classes that this service actually implements and tests.
/// CRS (Part 2) is intentionally absent until the Phase 5 CRS engine defines
/// axis-order behavior.
pub const CONFORMANCE: [&str; 3] = [
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/core",
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/geojson",
    "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/oas30",
];
