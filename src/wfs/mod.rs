//! WFS 2.0.0 request parsing, GML output, filters, and bounded transactions.

mod document;
mod error;
mod filter;
mod gml;
mod query;
mod transaction;
mod xml;

pub use document::{
    FeatureCollectionOptions, capabilities_xml, describe_feature_type_xml, feature_collection_xml,
    transaction_response_xml,
};
pub use error::WfsError;
pub use filter::{FilterInput, compile_filter};
pub use gml::{
    GML_NS, GEORUST_NS, OWS_NS, WFS_NS, feature_type_local, feature_type_qname, matches_feature_type_name,
    parse_gml_geometry, write_geometry,
};
pub use query::{
    DescribeFeatureTypeRequest, GetFeatureRequest, Operation, OutputFormat, RawWfsQuery, ResultType, WfsRequest,
    parse_get, parse_post,
};
pub use transaction::{
    DeleteOperation, InsertFeature, InsertOperation, MAX_TRANSACTION_AFFECTED_ROWS, MAX_TRANSACTION_INSERT_FEATURES,
    MAX_TRANSACTION_OPERATIONS, TransactionOperation, TransactionOutcome, UpdateOperation, UpdateProperty,
    execute_transaction, parse_transaction, transaction_type_names,
};
