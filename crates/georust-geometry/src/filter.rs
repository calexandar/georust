use serde::{Deserialize, Serialize};

/// A typed attribute comparison shared by style rules, filters, and protocol
/// adapters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AttributeFilter {
    pub property: String,
    pub operator: FilterOperator,
    pub value: FilterValue,
}

/// Comparison operators understood by attribute filters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterOperator {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
}

/// A literal value in an attribute filter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FilterValue {
    Bool(bool),
    Number(f64),
    String(String),
}
