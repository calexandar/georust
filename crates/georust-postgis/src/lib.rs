//! PostGIS feature reads, filtering, GeoJSON serialization, and bounded writes.
//!
//! The storage crate reads `geometry` columns through GeoZero's SQLx adapter,
//! keeps the native SRID alongside the geometry, and serializes features as
//! GeoJSON. Output geometries are transformed to CRS84 (EPSG:4326) so callers
//! do not have to know the source storage SRID.
//!
//! Filters and write values are always compiled with bound parameters. SQL
//! identifiers come from a validated [`FeatureSource`] and are quoted before
//! they are placed in a statement.

use std::collections::HashSet;

use geo_types::Geometry;
use geojson::Feature;
use georust_geometry::{FilterOperator, FilterValue};
use geozero::wkb;
use geozero::{CoordDimensions, ToWkb};
use serde_json::{Map, Value};
use sqlx::{PgConnection, Postgres, QueryBuilder};

pub use georust_geometry::BoundingBox;

/// The SRID used for feature output. OGC API - Features Core defaults to
/// CRS84, whose longitude/latitude axis order matches EPSG:4326 coordinates in
/// PostGIS.
pub const CRS84_SRID: i32 = 4326;

#[derive(Debug, Clone, PartialEq)]
pub struct FeatureRecord {
    pub id: String,
    pub srid: i32,
    pub geometry: Option<Geometry<f64>>,
    pub properties: Map<String, Value>,
}

impl FeatureRecord {
    /// Convert the stored record into a GeoJSON feature.
    ///
    /// The SRID is intentionally not embedded in the GeoJSON. Callers that need
    /// CRS information must carry [`FeatureRecord::srid`] explicitly; the OGC
    /// response layer advertises it with a `Content-Crs` header.
    pub fn to_geojson(&self) -> Feature {
        Feature {
            geometry: self
                .geometry
                .as_ref()
                .map(|geometry| geojson::Geometry::from(geojson::GeometryValue::from(geometry))),
            id: Some(geojson::feature::Id::String(self.id.clone())),
            properties: Some(self.properties.clone()),
            ..Default::default()
        }
    }
}

/// A filter tree shared by OGC API, WFS, and transactional operations.
///
/// Bounding boxes are expressed in CRS84 x/y order; compilation transforms
/// them into the source storage SRID when they differ.
#[derive(Debug, Clone, PartialEq)]
pub enum FeatureFilter {
    Include,
    Exclude,
    Compare {
        property: String,
        operator: FilterOperator,
        value: FilterValue,
    },
    IsNull {
        property: String,
    },
    IsNotNull {
        property: String,
    },
    Bbox(BoundingBox),
    And(Vec<FeatureFilter>),
    Or(Vec<FeatureFilter>),
    Not(Box<FeatureFilter>),
}

/// A geometry value supplied to a write operation.
///
/// The geometry coordinates are stored in the CRS identified by `srid`; the
/// write compiler encodes EWKB with that SRID and lets PostGIS transform to the
/// source storage SRID when needed.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteGeometry {
    pub geometry: Geometry<f64>,
    pub srid: i32,
}

/// A typed value supplied to an insert or update.
#[derive(Debug, Clone, PartialEq)]
pub enum WriteValue {
    Null,
    Bool(bool),
    Int(i64),
    Float(f64),
    Text(String),
    Geometry(WriteGeometry),
}

#[derive(Debug, Clone, PartialEq)]
pub struct WriteColumn {
    pub name: String,
    pub value: WriteValue,
}

/// A validated description of a table that can be served as features.
///
/// SQL identifiers cannot be bound as parameters, so every identifier is
/// validated once here and quoted when the query is assembled. Feature ids,
/// page sizes, filter values, and bounding boxes are always bound.
#[derive(Debug, Clone)]
pub struct FeatureSource {
    schema: String,
    table: String,
    geometry_column: String,
    id_column: String,
    attribute_columns: Vec<String>,
    storage_srid: i32,
}

impl FeatureSource {
    pub fn new(
        schema: &str,
        table: &str,
        geometry_column: &str,
        id_column: &str,
        attribute_columns: &[String],
        storage_srid: i32,
    ) -> Result<Self, PostgisError> {
        for identifier in [schema, table, geometry_column, id_column]
            .into_iter()
            .chain(attribute_columns.iter().map(String::as_str))
        {
            validate_identifier(identifier)?;
        }

        if !(1..=999_999).contains(&storage_srid) {
            return Err(PostgisError::InvalidSrid(storage_srid));
        }

        Ok(Self {
            schema: schema.to_owned(),
            table: table.to_owned(),
            geometry_column: geometry_column.to_owned(),
            id_column: id_column.to_owned(),
            attribute_columns: attribute_columns.to_vec(),
            storage_srid,
        })
    }

    pub fn schema(&self) -> &str {
        &self.schema
    }

    pub fn table(&self) -> &str {
        &self.table
    }

    pub fn geometry_column(&self) -> &str {
        &self.geometry_column
    }

    pub fn id_column(&self) -> &str {
        &self.id_column
    }

    pub fn attribute_columns(&self) -> &[String] {
        &self.attribute_columns
    }

    pub fn storage_srid(&self) -> i32 {
        self.storage_srid
    }

    /// Whether a property can be used in an attribute filter or as a property
    /// column in a write.
    pub fn has_property(&self, property: &str) -> bool {
        property == self.id_column || self.attribute_columns.iter().any(|column| column == property)
    }

    pub fn has_attribute(&self, property: &str) -> bool {
        self.attribute_columns.iter().any(|column| column == property)
    }

    fn table_path(&self) -> String {
        format!("{}.{}", quote_identifier(&self.schema), quote_identifier(&self.table))
    }

    fn output_geometry(&self) -> String {
        let geometry = quote_identifier(&self.geometry_column);

        if self.storage_srid == CRS84_SRID {
            geometry
        } else {
            format!("ST_Transform({geometry}, {CRS84_SRID})")
        }
    }

    fn properties_text(&self) -> String {
        if self.attribute_columns.is_empty() {
            return "'{}'::text".to_owned();
        }

        let pairs = self
            .attribute_columns
            .iter()
            .map(|column| format!("'{}', {}", column.replace('\'', "''"), quote_identifier(column)))
            .collect::<Vec<_>>()
            .join(", ");

        format!("jsonb_build_object({pairs})::text")
    }

    fn validate_filter_property(&self, property: &str) -> Result<String, PostgisError> {
        if self.has_property(property) {
            Ok(quote_identifier(property))
        } else {
            Err(PostgisError::UnknownProperty(property.to_owned()))
        }
    }
}

/// A page of features ordered by their stable feature id.
#[derive(Clone, Debug, PartialEq)]
pub struct FeatureQuery {
    pub limit: i64,
    pub offset: i64,
    pub bbox: Option<BoundingBox>,
    pub filter: Option<FeatureFilter>,
}

impl FeatureQuery {
    pub fn new(limit: i64, offset: i64, bbox: Option<BoundingBox>) -> Result<Self, PostgisError> {
        if limit < 1 {
            return Err(PostgisError::InvalidPage("limit must be at least 1".to_owned()));
        }

        if offset < 0 {
            return Err(PostgisError::InvalidPage("offset must not be negative".to_owned()));
        }

        Ok(Self {
            limit,
            offset,
            bbox,
            filter: None,
        })
    }

    pub fn with_filter(mut self, filter: Option<FeatureFilter>) -> Self {
        self.filter = filter;
        self
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PostgisError {
    #[error("invalid SQL identifier `{0}`")]
    InvalidIdentifier(String),
    #[error("invalid storage SRID {0}")]
    InvalidSrid(i32),
    #[error("invalid page: {0}")]
    InvalidPage(String),
    #[error("unknown filter property `{0}`")]
    UnknownProperty(String),
    #[error("invalid filter: {0}")]
    InvalidFilter(String),
    #[error("invalid write: {0}")]
    InvalidWrite(String),
    #[error("geometry encoding failed: {0}")]
    Geometry(String),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("property JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

impl PostgisError {
    /// Whether a failure is caused by the request or source data rather than
    /// connectivity or a server-side database failure. Integrity constraint and
    /// data exception SQLSTATE classes map to request errors.
    pub fn is_request_error(&self) -> bool {
        match self {
            Self::InvalidIdentifier(_)
            | Self::InvalidSrid(_)
            | Self::InvalidPage(_)
            | Self::UnknownProperty(_)
            | Self::InvalidFilter(_)
            | Self::InvalidWrite(_)
            | Self::Geometry(_)
            | Self::Json(_) => true,
            Self::Database(error) => error.as_database_error().is_some_and(|error| {
                error
                    .code()
                    .is_some_and(|code| code.starts_with("22") || code.starts_with("23"))
            }),
        }
    }
}

type FeatureRow = (String, Option<wkb::Decode<Geometry<f64>>>, i32, String);

/// Read a page of features ordered by their stable feature id.
pub async fn read_features(
    connection: &mut PgConnection,
    source: &FeatureSource,
    query: &FeatureQuery,
) -> Result<Vec<FeatureRecord>, PostgisError> {
    let geometry = source.output_geometry();
    let id = quote_identifier(&source.id_column);
    let mut builder = QueryBuilder::<Postgres>::new(format!(
        "SELECT {id}::text AS feature_id,
                {geometry} AS geom,
                COALESCE(ST_SRID({geometry}), {CRS84_SRID}) AS srid,
                {} AS properties
         FROM {}",
        source.properties_text(),
        source.table_path(),
    ));

    if query.bbox.is_some() || query.filter.is_some() {
        builder.push(" WHERE ");
        write_query_filter(&mut builder, source, query.bbox, query.filter.as_ref())?;
    }

    builder
        .push(format!(" ORDER BY {id} LIMIT "))
        .push_bind(query.limit)
        .push(" OFFSET ")
        .push_bind(query.offset);

    let rows = builder
        .build_query_as::<FeatureRow>()
        .fetch_all(connection)
        .await?;

    rows.into_iter().map(FeatureRecord::try_from).collect()
}

/// Count every feature matching an optional bounding box.
pub async fn count_features(
    connection: &mut PgConnection,
    source: &FeatureSource,
    bbox: Option<BoundingBox>,
) -> Result<i64, PostgisError> {
    let filter = bbox.map(FeatureFilter::Bbox);

    count_matching(connection, source, filter.as_ref()).await
}

/// Count every feature matching a filter tree.
pub async fn count_matching(
    connection: &mut PgConnection,
    source: &FeatureSource,
    filter: Option<&FeatureFilter>,
) -> Result<i64, PostgisError> {
    let mut builder = QueryBuilder::<Postgres>::new(format!(
        "SELECT count(*)::bigint FROM {}",
        source.table_path()
    ));

    if let Some(filter) = filter {
        builder.push(" WHERE ");
        write_feature_filter(&mut builder, source, filter)?;
    }

    Ok(builder
        .build_query_scalar::<i64>()
        .fetch_one(connection)
        .await?)
}

/// Read one feature by its external id.
pub async fn read_feature_by_id(
    connection: &mut PgConnection,
    source: &FeatureSource,
    id: &str,
) -> Result<Option<FeatureRecord>, PostgisError> {
    let geometry = source.output_geometry();
    let id_column = quote_identifier(&source.id_column);

    let sql = format!(
        "SELECT {id_column}::text AS feature_id,
                {geometry} AS geom,
                COALESCE(ST_SRID({geometry}), {CRS84_SRID}) AS srid,
                {} AS properties
         FROM {}
         WHERE {id_column}::text = $1
         LIMIT 1",
        source.properties_text(),
        source.table_path(),
    );

    let row: Option<FeatureRow> = sqlx::query_as(&sql).bind(id).fetch_optional(connection).await?;

    row.map(FeatureRecord::try_from).transpose()
}

/// Lock up to `limit` feature ids matching a filter for update. More matching
/// rows than the limit is an error so a transaction cannot fan out without a
/// caller-controlled bound.
pub async fn lock_feature_ids(
    connection: &mut PgConnection,
    source: &FeatureSource,
    filter: &FeatureFilter,
    limit: usize,
) -> Result<Vec<String>, PostgisError> {
    if limit == 0 {
        return Err(PostgisError::InvalidWrite(
            "row limit must be at least 1".to_owned(),
        ));
    }

    let id = quote_identifier(&source.id_column);
    let mut builder = QueryBuilder::<Postgres>::new(format!(
        "SELECT {id}::text FROM {} WHERE ",
        source.table_path()
    ));
    write_feature_filter(&mut builder, source, filter)?;
    builder
        .push(format!(" ORDER BY {id} LIMIT "))
        .push_bind(i64::try_from(limit).unwrap_or(i64::MAX).saturating_add(1))
        .push(" FOR UPDATE");

    let ids: Vec<String> = builder
        .build_query_scalar::<String>()
        .fetch_all(connection)
        .await?;

    if ids.len() > limit {
        return Err(PostgisError::InvalidWrite(format!(
            "the operation matches more than {limit} features"
        )));
    }

    Ok(ids)
}

/// Insert one feature and return its generated id.
pub async fn insert_feature(
    connection: &mut PgConnection,
    source: &FeatureSource,
    columns: &[WriteColumn],
) -> Result<String, PostgisError> {
    if columns.is_empty() {
        let sql = format!(
            "INSERT INTO {} DEFAULT VALUES RETURNING {}::text",
            source.table_path(),
            quote_identifier(&source.id_column)
        );
        return Ok(sqlx::query_scalar::<_, String>(&sql)
            .fetch_one(connection)
            .await?);
    }

    validate_write_columns(source, columns)?;

    let mut builder = QueryBuilder::<Postgres>::new(format!("INSERT INTO {} (", source.table_path()));

    for (index, column) in columns.iter().enumerate() {
        if index > 0 {
            builder.push(", ");
        }
        builder.push(quote_identifier(&column.name));
    }

    builder.push(") VALUES (");

    for (index, column) in columns.iter().enumerate() {
        if index > 0 {
            builder.push(", ");
        }
        write_column_value(&mut builder, source, column)?;
    }

    builder.push(format!(
        ") RETURNING {}::text",
        quote_identifier(&source.id_column)
    ));

    Ok(builder
        .build_query_scalar::<String>()
        .fetch_one(connection)
        .await?)
}

/// Update one feature by its external id.
pub async fn update_feature(
    connection: &mut PgConnection,
    source: &FeatureSource,
    id: &str,
    columns: &[WriteColumn],
) -> Result<u64, PostgisError> {
    if columns.is_empty() {
        return Err(PostgisError::InvalidWrite(
            "an update must set at least one property".to_owned(),
        ));
    }

    validate_write_columns(source, columns)?;

    let mut builder = QueryBuilder::<Postgres>::new(format!("UPDATE {} SET ", source.table_path()));

    for (index, column) in columns.iter().enumerate() {
        if index > 0 {
            builder.push(", ");
        }
        builder.push(quote_identifier(&column.name)).push(" = ");
        write_column_value(&mut builder, source, column)?;
    }

    builder
        .push(format!(
            " WHERE {}::text = ",
            quote_identifier(&source.id_column)
        ))
        .push_bind(id.to_owned());

    let result = builder.build().execute(connection).await?;
    Ok(result.rows_affected())
}

/// Delete one feature by its external id.
pub async fn delete_feature(
    connection: &mut PgConnection,
    source: &FeatureSource,
    id: &str,
) -> Result<u64, PostgisError> {
    let sql = format!(
        "DELETE FROM {} WHERE {}::text = $1",
        source.table_path(),
        quote_identifier(&source.id_column)
    );

    let result = sqlx::query(&sql).bind(id).execute(connection).await?;
    Ok(result.rows_affected())
}

/// Read a single feature from a simple PostGIS table with `id`, `geom`, and
/// `name` columns. This is the original Phase 0 spike used by the storage
/// crate's own test; the OGC service uses [`read_feature_by_id`].
pub async fn read_feature(
    connection: &mut PgConnection,
    table: &str,
    id: i64,
) -> Result<Option<FeatureRecord>, PostgisError> {
    validate_identifier(table)?;

    let sql = format!(
        "SELECT id::text AS feature_id,
                geom AS geom,
                COALESCE(ST_SRID(geom), {CRS84_SRID}) AS srid,
                jsonb_build_object('name', name)::text AS properties
         FROM {table}
         WHERE id = $1"
    );

    let row: Option<FeatureRow> = sqlx::query_as(&sql).bind(id).fetch_optional(connection).await?;

    row.map(FeatureRecord::try_from).transpose()
}

fn write_query_filter(
    builder: &mut QueryBuilder<'_, Postgres>,
    source: &FeatureSource,
    bbox: Option<BoundingBox>,
    filter: Option<&FeatureFilter>,
) -> Result<(), PostgisError> {
    let mut wrote = false;

    if let Some(bbox) = bbox {
        write_bbox(builder, source, bbox);
        wrote = true;
    }

    if let Some(filter) = filter {
        if wrote {
            builder.push(" AND ");
        }
        write_feature_filter(builder, source, filter)?;
        wrote = true;
    }

    if !wrote {
        builder.push("TRUE");
    }

    Ok(())
}

fn write_feature_filter(
    builder: &mut QueryBuilder<'_, Postgres>,
    source: &FeatureSource,
    filter: &FeatureFilter,
) -> Result<(), PostgisError> {
    match filter {
        FeatureFilter::Include => {
            builder.push("TRUE");
        }
        FeatureFilter::Exclude => {
            builder.push("FALSE");
        }
        FeatureFilter::Compare {
            property,
            operator,
            value,
        } => {
            let column = source.validate_filter_property(property)?;
            let operator = match operator {
                FilterOperator::Eq => "=",
                FilterOperator::Ne => "<>",
                FilterOperator::Lt => "<",
                FilterOperator::Lte => "<=",
                FilterOperator::Gt => ">",
                FilterOperator::Gte => ">=",
            };

            match value {
                FilterValue::Bool(value) => {
                    builder
                        .push(format!("({column})::boolean {operator} "))
                        .push_bind(*value);
                }
                FilterValue::Number(value) => {
                    if !value.is_finite() {
                        return Err(PostgisError::InvalidFilter(
                            "filter numbers must be finite".to_owned(),
                        ));
                    }
                    builder
                        .push(format!("({column})::double precision {operator} "))
                        .push_bind(*value);
                }
                FilterValue::String(value) => {
                    builder
                        .push(format!("({column})::text {operator} "))
                        .push_bind(value.clone());
                }
            }
        }
        FeatureFilter::IsNull { property } => {
            let column = source.validate_filter_property(property)?;
            builder.push(format!("({column} IS NULL)"));
        }
        FeatureFilter::IsNotNull { property } => {
            let column = source.validate_filter_property(property)?;
            builder.push(format!("({column} IS NOT NULL)"));
        }
        FeatureFilter::Bbox(bbox) => write_bbox(builder, source, *bbox),
        FeatureFilter::And(filters) => {
            if filters.is_empty() {
                builder.push("TRUE");
                return Ok(());
            }
            builder.push("(");
            for (index, filter) in filters.iter().enumerate() {
                if index > 0 {
                    builder.push(" AND ");
                }
                write_feature_filter(builder, source, filter)?;
            }
            builder.push(")");
        }
        FeatureFilter::Or(filters) => {
            if filters.is_empty() {
                builder.push("FALSE");
                return Ok(());
            }
            builder.push("(");
            for (index, filter) in filters.iter().enumerate() {
                if index > 0 {
                    builder.push(" OR ");
                }
                write_feature_filter(builder, source, filter)?;
            }
            builder.push(")");
        }
        FeatureFilter::Not(filter) => {
            builder.push("NOT (");
            write_feature_filter(builder, source, filter)?;
            builder.push(")");
        }
    }

    Ok(())
}

fn write_bbox(builder: &mut QueryBuilder<'_, Postgres>, source: &FeatureSource, bbox: BoundingBox) {
    let geometry = quote_identifier(&source.geometry_column);

    builder.push(format!("({geometry} && "));
    write_bbox_envelope(builder, source, bbox);
    builder.push(format!(" AND ST_Intersects({geometry}, "));
    write_bbox_envelope(builder, source, bbox);
    builder.push("))");
}

fn write_bbox_envelope(builder: &mut QueryBuilder<'_, Postgres>, source: &FeatureSource, bbox: BoundingBox) {
    if source.storage_srid == CRS84_SRID {
        builder.push("ST_MakeEnvelope(");
    } else {
        builder.push("ST_Transform(ST_MakeEnvelope(");
    }

    builder
        .push_bind(bbox.min_x)
        .push(", ")
        .push_bind(bbox.min_y)
        .push(", ")
        .push_bind(bbox.max_x)
        .push(", ")
        .push_bind(bbox.max_y);

    if source.storage_srid == CRS84_SRID {
        builder.push(format!(", {CRS84_SRID})"));
    } else {
        builder.push(format!(", {CRS84_SRID}), {})", source.storage_srid));
    }
}

fn validate_write_columns(source: &FeatureSource, columns: &[WriteColumn]) -> Result<(), PostgisError> {
    let mut seen = HashSet::new();

    for column in columns {
        let name = column.name.as_str();
        let known = name == source.geometry_column || source.has_property(name);
        if !known {
            return Err(PostgisError::InvalidWrite(format!(
                "unknown or unwritable column `{name}`"
            )));
        }

        if !seen.insert(name) {
            return Err(PostgisError::InvalidWrite(format!(
                "column `{name}` is set more than once"
            )));
        }

        match &column.value {
            WriteValue::Geometry(geometry) if name != source.geometry_column => {
                return Err(PostgisError::InvalidWrite(format!(
                    "geometry value supplied for non-geometry column `{name}`"
                )));
            }
            WriteValue::Geometry(geometry) => {
                if !(1..=999_999).contains(&geometry.srid) {
                    return Err(PostgisError::InvalidWrite(format!(
                        "invalid geometry SRID {} for column `{name}`",
                        geometry.srid
                    )));
                }
            }
            WriteValue::Float(value) if !value.is_finite() => {
                return Err(PostgisError::InvalidWrite(format!(
                    "column `{name}` must be a finite number"
                )));
            }
            value if name == source.geometry_column && !matches!(value, WriteValue::Null) => {
                return Err(PostgisError::InvalidWrite(format!(
                    "column `{name}` requires a GML geometry or null value"
                )));
            }
            _ => {}
        }
    }

    Ok(())
}

fn write_column_value(
    builder: &mut QueryBuilder<'_, Postgres>,
    source: &FeatureSource,
    column: &WriteColumn,
) -> Result<(), PostgisError> {
    match &column.value {
        WriteValue::Null => {
            builder.push("NULL");
        }
        WriteValue::Bool(value) => {
            builder.push_bind(*value);
        }
        WriteValue::Int(value) => {
            builder.push_bind(*value);
        }
        WriteValue::Float(value) => {
            if !value.is_finite() {
                return Err(PostgisError::InvalidWrite(format!(
                    "column `{}` must be a finite number",
                    column.name
                )));
            }
            builder.push_bind(*value);
        }
        WriteValue::Text(value) => {
            builder.push_bind(value.clone());
        }
        WriteValue::Geometry(geometry) => {
            if column.name != source.geometry_column {
                return Err(PostgisError::InvalidWrite(format!(
                    "geometry value supplied for non-geometry column `{}`",
                    column.name
                )));
            }

            let ewkb = geometry
                .geometry
                .to_ewkb(CoordDimensions::xy(), Some(geometry.srid))
                .map_err(|error| PostgisError::Geometry(error.to_string()))?;

            if geometry.srid == source.storage_srid {
                builder.push("ST_GeomFromEWKB(");
                builder.push_bind(ewkb);
                builder.push(")");
            } else {
                builder.push("ST_Transform(ST_GeomFromEWKB(");
                builder.push_bind(ewkb);
                builder.push(format!("), {})", source.storage_srid));
            }
        }
    }

    Ok(())
}

impl TryFrom<FeatureRow> for FeatureRecord {
    type Error = PostgisError;

    fn try_from((id, decoded, srid, properties): FeatureRow) -> Result<Self, Self::Error> {
        let geometry = decoded.and_then(|decoded| decoded.geometry);
        let properties = serde_json::from_str(&properties)?;

        Ok(Self {
            id,
            srid,
            geometry,
            properties,
        })
    }
}

fn validate_identifier(identifier: &str) -> Result<(), PostgisError> {
    let valid = !identifier.is_empty()
        && identifier.len() <= 63
        && identifier
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        && !identifier.as_bytes()[0].is_ascii_digit();

    if valid {
        Ok(())
    } else {
        Err(PostgisError::InvalidIdentifier(identifier.to_owned()))
    }
}

fn quote_identifier(identifier: &str) -> String {
    format!("\"{}\"", identifier.replace('"', "\"\""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use geo_types::point;
    use serde_json::json;

    #[test]
    fn serializes_a_point_feature_as_geojson() {
        let record = FeatureRecord {
            id: "1".to_owned(),
            srid: 4326,
            geometry: Some(Geometry::Point(point!(x: 2.3522, y: 48.8566))),
            properties: Map::from_iter([("name".to_owned(), json!("Paris"))]),
        };

        let value = serde_json::to_value(record.to_geojson()).expect("GeoJSON should serialize");

        assert_eq!(value["type"], "Feature");
        assert_eq!(value["id"], "1");
        assert_eq!(value["geometry"]["type"], "Point");
        assert_eq!(value["geometry"]["coordinates"], json!([2.3522, 48.8566]));
        assert_eq!(value["properties"]["name"], "Paris");
    }

    #[test]
    fn serializes_a_null_geometry() {
        let record = FeatureRecord {
            id: "2".to_owned(),
            srid: 4326,
            geometry: None,
            properties: Map::new(),
        };

        let value = serde_json::to_value(record.to_geojson()).expect("GeoJSON should serialize");

        assert_eq!(value["geometry"], Value::Null);
    }

    #[test]
    fn rejects_unsafe_table_identifiers() {
        assert!(matches!(
            validate_identifier("features; DROP TABLE users"),
            Err(PostgisError::InvalidIdentifier(_))
        ));
        assert!(validate_identifier("spike_features_2").is_ok());
    }

    #[test]
    fn rejects_invalid_bounding_boxes() {
        assert!(BoundingBox::new(1.0, 2.0, 0.0, 4.0).is_err());
        assert!(BoundingBox::new(f64::NAN, 2.0, 3.0, 4.0).is_err());
    }

    #[test]
    fn rejects_invalid_pages() {
        assert!(FeatureQuery::new(0, 0, None).is_err());
        assert!(FeatureQuery::new(1, -1, None).is_err());
    }

    #[test]
    fn rejects_unsafe_feature_source_identifiers() {
        assert!(FeatureSource::new("public", "places; DROP TABLE users", "geom", "id", &[], 4326).is_err());
        assert!(FeatureSource::new("public", "places", "geom", "id", &[], 9_999_999).is_err());
    }

    #[test]
    fn compiles_filters_with_bound_parameters_and_quoted_identifiers() {
        let source = FeatureSource::new("public", "places", "geom", "id", &["name".to_owned()], 4326).unwrap();
        let filter = FeatureFilter::And(vec![
            FeatureFilter::Compare {
                property: "name".to_owned(),
                operator: FilterOperator::Eq,
                value: FilterValue::String("Paris' OR '1'='1".to_owned()),
            },
            FeatureFilter::IsNotNull {
                property: "id".to_owned(),
            },
        ]);
        let mut builder = QueryBuilder::<Postgres>::new("SELECT 1 FROM public.places WHERE ");
        write_feature_filter(&mut builder, &source, &filter).unwrap();
        let sql = builder.sql();

        assert!(sql.contains("(\"name\")::text = $1"));
        assert!(sql.contains("(\"id\" IS NOT NULL)"));
        assert!(!sql.contains("Paris"));
        assert!(builder.sql().contains('$'));
    }

    #[test]
    fn rejects_unknown_filter_properties() {
        let source = FeatureSource::new("public", "places", "geom", "id", &["name".to_owned()], 4326).unwrap();
        let filter = FeatureFilter::Compare {
            property: "name); DROP TABLE places; --".to_owned(),
            operator: FilterOperator::Eq,
            value: FilterValue::String("x".to_owned()),
        };
        let mut builder = QueryBuilder::<Postgres>::new("SELECT 1 WHERE ");
        assert!(matches!(
            write_feature_filter(&mut builder, &source, &filter),
            Err(PostgisError::UnknownProperty(_))
        ));
    }
}
