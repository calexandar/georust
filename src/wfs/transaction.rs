//! WFS 2.0 transaction parsing and bounded execution.
//!
//! The supported subset is deliberately narrow: one feature type per
//! transaction, a bounded number of operations and rows, and attribute/geometry
//! inserts, filter-addressed updates, and filter-addressed deletes. Every
//! operation runs on one PostGIS connection inside one database transaction;
//! any failure rolls the whole transaction back.

use std::fmt::Write;

use georust_geometry::Crs;
use georust_postgis::{
    FeatureSource, PostgisError, WriteColumn, WriteGeometry, WriteValue, delete_feature, insert_feature,
    lock_feature_ids, update_feature,
};
use sqlx::{Connection, PgConnection};

use crate::geospatial::DatasetAttribute;
use crate::models::Layer;

use super::error::WfsError;
use super::filter::FilterInput;
use super::gml::{matches_feature_type_name, parse_gml_geometry};
use super::xml::XmlElement;

pub const MAX_TRANSACTION_OPERATIONS: usize = 100;
pub const MAX_TRANSACTION_INSERT_FEATURES: usize = 100;
pub const MAX_TRANSACTION_AFFECTED_ROWS: usize = 500;
const MAX_PROPERTIES_PER_OPERATION: usize = 256;

/// A feature supplied to an Insert operation.
#[derive(Clone, Debug, PartialEq)]
pub struct InsertFeature {
    pub type_name: String,
    pub properties: Vec<XmlElement>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct InsertOperation {
    pub features: Vec<InsertFeature>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateProperty {
    pub name: String,
    pub value: XmlElement,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UpdateOperation {
    pub type_name: String,
    pub properties: Vec<UpdateProperty>,
    pub filter: FilterInput,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DeleteOperation {
    pub type_name: String,
    pub filter: FilterInput,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransactionOperation {
    Insert(InsertOperation),
    Update(UpdateOperation),
    Delete(DeleteOperation),
}

/// The feature types referenced by a transaction, in first-seen order.
pub fn transaction_type_names(operations: &[TransactionOperation]) -> Vec<String> {
    let mut names = Vec::new();

    for operation in operations {
        match operation {
            TransactionOperation::Insert(insert) => {
                for feature in &insert.features {
                    push_unique(&mut names, &feature.type_name);
                }
            }
            TransactionOperation::Update(update) => push_unique(&mut names, &update.type_name),
            TransactionOperation::Delete(delete) => push_unique(&mut names, &delete.type_name),
        }
    }

    names
}

fn push_unique(names: &mut Vec<String>, name: &str) {
    if !names.iter().any(|existing| existing == name) {
        names.push(name.to_owned());
    }
}

/// Parse the bounded WFS Transaction subset from a `<wfs:Transaction>` element.
pub fn parse_transaction(root: &XmlElement) -> Result<Vec<TransactionOperation>, WfsError> {
    if root.name != "Transaction" {
        return Err(WfsError::invalid(
            "REQUEST",
            format!("Expected a `<Transaction>` element, found `<{}>`.", root.name),
        ));
    }

    let mut operations = Vec::new();
    let mut insert_features = 0usize;

    for child in &root.children {
        if operations.len() >= MAX_TRANSACTION_OPERATIONS {
            return Err(WfsError::invalid(
                "Transaction",
                format!("A transaction may contain at most {MAX_TRANSACTION_OPERATIONS} operations."),
            ));
        }

        match child.name.as_str() {
            "Insert" => {
                let insert = parse_insert(child)?;
                insert_features = insert_features.saturating_add(insert.features.len());
                if insert_features > MAX_TRANSACTION_INSERT_FEATURES {
                    return Err(WfsError::invalid(
                        "Insert",
                        format!(
                            "A transaction may insert at most {MAX_TRANSACTION_INSERT_FEATURES} features."
                        ),
                    ));
                }
                operations.push(TransactionOperation::Insert(insert));
            }
            "Update" => operations.push(TransactionOperation::Update(parse_update(child)?)),
            "Delete" => operations.push(TransactionOperation::Delete(parse_delete(child)?)),
            other => {
                return Err(WfsError::invalid(
                    "Transaction",
                    format!("The transaction operation `{other}` is not supported."),
                ));
            }
        }
    }

    if operations.is_empty() {
        return Err(WfsError::invalid(
            "Transaction",
            "A transaction must contain at least one Insert, Update, or Delete operation.",
        ));
    }

    Ok(operations)
}

fn parse_insert(element: &XmlElement) -> Result<InsertOperation, WfsError> {
    if element.children.is_empty() {
        return Err(WfsError::invalid(
            "Insert",
            "An Insert operation must contain at least one feature element.",
        ));
    }

    let mut features = Vec::with_capacity(element.children.len());

    for feature in &element.children {
        if feature.name.is_empty() {
            return Err(WfsError::invalid("Insert", "An inserted feature has no type name."));
        }

        if feature.children.len() > MAX_PROPERTIES_PER_OPERATION {
            return Err(WfsError::invalid(
                "Insert",
                format!("An inserted feature may contain at most {MAX_PROPERTIES_PER_OPERATION} properties."),
            ));
        }

        features.push(InsertFeature {
            type_name: feature.name.clone(),
            properties: feature.children.clone(),
        });
    }

    Ok(InsertOperation { features })
}

fn parse_update(element: &XmlElement) -> Result<UpdateOperation, WfsError> {
    let type_name = required_type_name(element, "Update")?;
    let mut properties = Vec::new();
    let mut filter = None;

    for child in &element.children {
        match child.name.as_str() {
            "Property" => {
                if properties.len() >= MAX_PROPERTIES_PER_OPERATION {
                    return Err(WfsError::invalid(
                        "Update",
                        format!("An Update operation may set at most {MAX_PROPERTIES_PER_OPERATION} properties."),
                    ));
                }
                properties.push(parse_update_property(child)?);
            }
            "Filter" => {
                if filter.is_some() {
                    return Err(WfsError::invalid(
                        "Update",
                        "An Update operation may contain only one Filter.",
                    ));
                }
                filter = Some(FilterInput::OgcElement(child.clone()));
            }
            other => {
                return Err(WfsError::invalid(
                    "Update",
                    format!("The Update child `<{other}>` is not supported."),
                ));
            }
        }
    }

    if properties.is_empty() {
        return Err(WfsError::invalid(
            "Update",
            "An Update operation must set at least one property.",
        ));
    }

    let filter = filter.ok_or_else(|| {
        WfsError::invalid(
            "Update",
            "An Update operation requires a Filter; unfiltered updates are not allowed.",
        )
    })?;

    Ok(UpdateOperation {
        type_name,
        properties,
        filter,
    })
}

fn parse_update_property(element: &XmlElement) -> Result<UpdateProperty, WfsError> {
    let mut reference = None;
    let mut value = None;

    for child in &element.children {
        match child.name.as_str() {
            "ValueReference" => {
                if reference.is_some() {
                    return Err(WfsError::invalid(
                        "Update",
                        "A Property may contain only one ValueReference.",
                    ));
                }
                if !child.children.is_empty() {
                    return Err(WfsError::invalid(
                        "Update",
                        "A ValueReference must contain only text.",
                    ));
                }
                reference = Some(normalize_property_reference(child.text_trimmed())?);
            }
            "Value" => {
                if value.is_some() {
                    return Err(WfsError::invalid("Update", "A Property may contain only one Value."));
                }
                value = Some(child.clone());
            }
            other => {
                return Err(WfsError::invalid(
                    "Update",
                    format!("The Property child `<{other}>` is not supported."),
                ));
            }
        }
    }

    let name = reference.ok_or_else(|| WfsError::invalid("Update", "A Property requires a ValueReference."))?;
    let value = value.ok_or_else(|| WfsError::invalid("Update", "A Property requires a Value."))?;

    Ok(UpdateProperty { name, value })
}

fn parse_delete(element: &XmlElement) -> Result<DeleteOperation, WfsError> {
    let type_name = required_type_name(element, "Delete")?;
    let mut filter = None;

    for child in &element.children {
        match child.name.as_str() {
            "Filter" => {
                if filter.is_some() {
                    return Err(WfsError::invalid(
                        "Delete",
                        "A Delete operation may contain only one Filter.",
                    ));
                }
                filter = Some(FilterInput::OgcElement(child.clone()));
            }
            other => {
                return Err(WfsError::invalid(
                    "Delete",
                    format!("The Delete child `<{other}>` is not supported."),
                ));
            }
        }
    }

    let filter = filter.ok_or_else(|| {
        WfsError::invalid(
            "Delete",
            "A Delete operation requires a Filter; unfiltered deletes are not allowed.",
        )
    })?;

    Ok(DeleteOperation { type_name, filter })
}

fn required_type_name(element: &XmlElement, operation: &str) -> Result<String, WfsError> {
    let raw = element
        .attribute("typeNames")
        .or_else(|| element.attribute("typeName"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| {
            WfsError::invalid(
                operation,
                format!("A WFS {operation} operation requires a `typeNames` attribute."),
            )
        })?;

    let mut parts = raw.split(',').map(str::trim).filter(|part| !part.is_empty());
    let Some(name) = parts.next() else {
        return Err(WfsError::invalid(
            operation,
            format!("The {operation} `typeNames` value is empty."),
        ));
    };

    if parts.next().is_some() {
        return Err(WfsError::invalid(
            operation,
            format!("The {operation} operation must reference exactly one feature type."),
        ));
    }

    Ok(name.to_owned())
}

fn normalize_property_reference(raw: &str) -> Result<String, WfsError> {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_prefix("./").unwrap_or(trimmed);

    if trimmed.is_empty() || trimmed.contains('/') {
        return Err(WfsError::invalid(
            "Update",
            format!("The property reference `{raw}` is not supported; use a simple property name."),
        ));
    }

    let name = trimmed
        .rsplit_once(':')
        .map_or(trimmed, |(_, local)| local)
        .trim();

    if name.is_empty() {
        return Err(WfsError::invalid("Update", "The property reference is empty."));
    }

    Ok(name.to_owned())
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TransactionOutcome {
    pub inserted_ids: Vec<String>,
    pub total_updated: u64,
    pub total_deleted: u64,
}

impl TransactionOutcome {
    pub fn total_inserted(&self) -> usize {
        self.inserted_ids.len()
    }
}

/// Execute parsed operations on one connection inside one database transaction.
pub async fn execute_transaction(
    connection: &mut PgConnection,
    layer: &Layer,
    source: &FeatureSource,
    attributes: &[DatasetAttribute],
    operations: &[TransactionOperation],
) -> Result<TransactionOutcome, WfsError> {
    let mut transaction = connection.begin().await.map_err(|error| {
        tracing::error!(error = %error, "WFS transaction could not begin");
        WfsError::no_applicable_code("The transaction could not be started.")
    })?;

    match execute_operations(&mut transaction, layer, source, attributes, operations).await {
        Ok(outcome) => {
            transaction.commit().await.map_err(|error| {
                tracing::error!(error = %error, "WFS transaction commit failed");
                WfsError::no_applicable_code("The transaction could not be committed.")
            })?;
            Ok(outcome)
        }
        Err(error) => {
            if let Err(rollback_error) = transaction.rollback().await {
                tracing::error!(error = %rollback_error, "WFS transaction rollback failed");
            }
            Err(error)
        }
    }
}

async fn execute_operations(
    connection: &mut PgConnection,
    layer: &Layer,
    source: &FeatureSource,
    attributes: &[DatasetAttribute],
    operations: &[TransactionOperation],
) -> Result<TransactionOutcome, WfsError> {
    let mut outcome = TransactionOutcome::default();
    let mut affected_rows = 0usize;

    for operation in operations {
        match operation {
            TransactionOperation::Insert(insert) => {
                for feature in &insert.features {
                    ensure_target(layer, &feature.type_name)?;
                    let columns = convert_properties(&feature.properties, source, attributes)?;
                    let id = insert_feature(connection, source, &columns)
                        .await
                        .map_err(write_error)?;
                    outcome.inserted_ids.push(id);
                }
            }
            TransactionOperation::Update(update) => {
                ensure_target(layer, &update.type_name)?;
                let columns = update
                    .properties
                    .iter()
                    .map(|property| convert_property_value(&property.name, &property.value, source, attributes))
                    .collect::<Result<Vec<_>, _>>()?;
                if columns.is_empty() {
                    return Err(WfsError::invalid(
                        "Update",
                        "An Update operation must set at least one property.",
                    ));
                }
                let filter = update.filter.compile(layer, source)?;
                let remaining = MAX_TRANSACTION_AFFECTED_ROWS.saturating_sub(affected_rows);
                let ids = lock_feature_ids(connection, source, &filter, remaining.max(1))
                    .await
                    .map_err(write_error)?;
                if ids.len() > remaining {
                    return Err(WfsError::processing_failed(format!(
                        "A transaction may affect at most {MAX_TRANSACTION_AFFECTED_ROWS} features."
                    )));
                }
                for id in &ids {
                    let rows = update_feature(connection, source, id, &columns)
                        .await
                        .map_err(write_error)?;
                    outcome.total_updated += rows;
                    affected_rows += rows as usize;
                }
            }
            TransactionOperation::Delete(delete) => {
                ensure_target(layer, &delete.type_name)?;
                let filter = delete.filter.compile(layer, source)?;
                let remaining = MAX_TRANSACTION_AFFECTED_ROWS.saturating_sub(affected_rows);
                let ids = lock_feature_ids(connection, source, &filter, remaining.max(1))
                    .await
                    .map_err(write_error)?;
                if ids.len() > remaining {
                    return Err(WfsError::processing_failed(format!(
                        "A transaction may affect at most {MAX_TRANSACTION_AFFECTED_ROWS} features."
                    )));
                }
                for id in &ids {
                    let rows = delete_feature(connection, source, id)
                        .await
                        .map_err(write_error)?;
                    outcome.total_deleted += rows;
                    affected_rows += rows as usize;
                }
            }
        }
    }

    Ok(outcome)
}

fn ensure_target(layer: &Layer, type_name: &str) -> Result<(), WfsError> {
    if matches_feature_type_name(type_name, layer) {
        Ok(())
    } else {
        Err(WfsError::feature_type_not_found(type_name))
    }
}

fn convert_properties(
    properties: &[XmlElement],
    source: &FeatureSource,
    attributes: &[DatasetAttribute],
) -> Result<Vec<WriteColumn>, WfsError> {
    let mut columns = Vec::with_capacity(properties.len());

    for property in properties {
        columns.push(convert_property_value(&property.name, property, source, attributes)?);
    }

    if let Some(duplicate) = duplicate_column(&columns) {
        return Err(WfsError::invalid(
            "Insert",
            format!("The property `{duplicate}` is set more than once."),
        ));
    }

    Ok(columns)
}

fn duplicate_column(columns: &[WriteColumn]) -> Option<String> {
    for (index, column) in columns.iter().enumerate() {
        if columns[..index].iter().any(|other| other.name == column.name) {
            return Some(column.name.clone());
        }
    }
    None
}

fn convert_property_value(
    name: &str,
    element: &XmlElement,
    source: &FeatureSource,
    attributes: &[DatasetAttribute],
) -> Result<WriteColumn, WfsError> {
    if name.is_empty() {
        return Err(WfsError::invalid("Insert", "A property has no name."));
    }

    if name != source.geometry_column() && !source.has_attribute(name) {
        return Err(WfsError::invalid(
            "Insert",
            format!("The property `{name}` is not exposed for writes on this feature type."),
        ));
    }

    let value = if is_nil(element) {
        WriteValue::Null
    } else if name == source.geometry_column() {
        convert_geometry_value(element)?
    } else {
        if !element.children.is_empty() {
            return Err(WfsError::invalid(
                "Insert",
                format!("The attribute property `{name}` cannot contain child elements."),
            ));
        }
        let field_type = attributes
            .iter()
            .find(|attribute| attribute.name == name)
            .map(|attribute| attribute.field_type.as_str())
            .unwrap_or("text");
        convert_scalar(element.text.as_str(), field_type, name)?
    };

    Ok(WriteColumn {
        name: name.to_owned(),
        value,
    })
}

fn convert_geometry_value(element: &XmlElement) -> Result<WriteValue, WfsError> {
    if element.children.len() != 1 {
        return Err(WfsError::invalid(
            "Insert",
            "A geometry property must contain exactly one GML geometry element.",
        ));
    }
    if !element.text_trimmed().is_empty() {
        return Err(WfsError::invalid(
            "Insert",
            "A geometry property cannot contain text alongside its geometry.",
        ));
    }

    let parsed = parse_gml_geometry(&element.children[0], Crs::Crs84)?;

    Ok(WriteValue::Geometry(WriteGeometry {
        geometry: parsed.geometry,
        srid: parsed.crs.srid(),
    }))
}

#[derive(Clone, Copy)]
enum FieldKind {
    Bool,
    Int,
    Float,
    Text { preserve: bool },
}

fn classify_field(field_type: &str) -> FieldKind {
    let normalized = field_type.trim().to_ascii_lowercase();
    let normalized = normalized.rsplit(':').next().unwrap_or(normalized.as_str());

    match normalized {
        "boolean" | "bool" => FieldKind::Bool,
        "smallint" | "integer" | "int" | "bigint" | "int2" | "int4" | "int8" | "serial" | "bigserial"
        | "smallserial" | "long" | "short" => FieldKind::Int,
        "real" | "double precision" | "double" | "float" | "float4" | "float8" | "numeric" | "decimal"
        | "number" => FieldKind::Float,
        "text" | "character varying" | "varchar" | "character" | "char" | "string" | "citext" => {
            FieldKind::Text { preserve: true }
        }
        _ => FieldKind::Text { preserve: false },
    }
}

fn convert_scalar(raw: &str, field_type: &str, property: &str) -> Result<WriteValue, WfsError> {
    let trimmed = raw.trim();

    match classify_field(field_type) {
        FieldKind::Bool => {
            let value = match trimmed.to_ascii_lowercase().as_str() {
                "true" | "t" | "1" => true,
                "false" | "f" | "0" => false,
                _ => {
                    return Err(WfsError::invalid(
                        "Insert",
                        format!("The property `{property}` must be a boolean."),
                    ));
                }
            };
            Ok(WriteValue::Bool(value))
        }
        FieldKind::Int => trimmed.parse::<i64>().map(WriteValue::Int).map_err(|_| {
            WfsError::invalid("Insert", format!("The property `{property}` must be an integer."))
        }),
        FieldKind::Float => trimmed
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite())
            .map(WriteValue::Float)
            .ok_or_else(|| {
                WfsError::invalid(
                    "Insert",
                    format!("The property `{property}` must be a finite number."),
                )
            }),
        FieldKind::Text { preserve } => Ok(WriteValue::Text(if preserve {
            raw.to_owned()
        } else {
            trimmed.to_owned()
        })),
    }
}

fn is_nil(element: &XmlElement) -> bool {
    element
        .attribute("nil")
        .is_some_and(|value| matches!(value.trim().to_ascii_lowercase().as_str(), "true" | "1"))
}

fn write_error(error: PostgisError) -> WfsError {
    if error.is_request_error() {
        WfsError::processing_failed(error.to_string())
    } else {
        tracing::error!(error = %error, "WFS transaction write failed");
        WfsError::no_applicable_code("The transaction could not be completed.")
    }
}

/// Format an inserted feature id for a TransactionResponse `fid` attribute.
pub fn feature_fid(layer: &Layer, id: &str) -> String {
    let local = super::gml::feature_type_local(layer);
    let mut encoded = String::with_capacity(id.len());

    for byte in id.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.') {
            encoded.push(byte as char);
        } else {
            let _ = write!(encoded, "_{byte:02X}");
        }
    }

    format!("{local}.{encoded}")
}
