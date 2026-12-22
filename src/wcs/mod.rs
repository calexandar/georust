//! WCS 2.0.1 KVP request parsing, coverage descriptions, and OWS exceptions.

mod document;
mod error;
mod query;

pub use document::{capabilities_xml, describe_xml};
pub use error::WcsError;
pub use query::{CoverageFormat, DescribeCoverageRequest, GetCoverageRequest, Operation, RawWcsQuery, parse};
