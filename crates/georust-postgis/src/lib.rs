//! PostGIS feature reads and GeoJSON serialization.
//!
//! The storage crate reads `geometry` columns through GeoZero's SQLx adapter,
//! keeps the native SRID alongside the geometry, and serializes features as
//! GeoJSON. Output geometries are transformed to CRS84 (EPSG:4326) so callers
//! do not have to know the source storage SRID.

use geo_types::Geometry;
use geojson::Feature;
use geozero::wkb;
use serde_json::{Map, Value};
use sqlx::PgConnection;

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

/// A validated description of a table that can be served as features.
///
/// SQL identifiers cannot be bound as parameters, so every identifier is
/// validated once here and quoted when the query is assembled. Feature ids,
/// page sizes, and bounding boxes are always bound.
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

    pub fn storage_srid(&self) -> i32 {
        self.storage_srid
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

    /// Build an indexed bounding-box predicate. The envelope is given in
    /// CRS84 and transformed into the storage CRS when they differ.
    fn bbox_filter(&self, bbox: Option<BoundingBox>) -> (String, usize) {
        let Some(_) = bbox else {
            return (String::new(), 1);
        };

        let envelope = if self.storage_srid == CRS84_SRID {
            format!("ST_MakeEnvelope($1, $2, $3, $4, {CRS84_SRID})")
        } else {
            format!(
                "ST_Transform(ST_MakeEnvelope($1, $2, $3, $4, {CRS84_SRID}), {})",
                self.storage_srid
            )
        };

        let geometry = quote_identifier(&self.geometry_column);

        (
            format!("WHERE {geometry} && {envelope} AND ST_Intersects({geometry}, {envelope})"),
            5,
        )
    }
}

/// A CRS84 bounding box: minimum longitude/latitude and maximum
/// longitude/latitude.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundingBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl BoundingBox {
    pub fn new(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<Self, PostgisError> {
        let values = [min_x, min_y, max_x, max_y];

        if !values.iter().all(|value| value.is_finite()) {
            return Err(PostgisError::InvalidBoundingBox(
                "bounding box values must be finite numbers".to_owned(),
            ));
        }

        if min_x > max_x || min_y > max_y {
            return Err(PostgisError::InvalidBoundingBox(
                "bounding box minimums must not exceed maximums".to_owned(),
            ));
        }

        Ok(Self {
            min_x,
            min_y,
            max_x,
            max_y,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FeatureQuery {
    pub limit: i64,
    pub offset: i64,
    pub bbox: Option<BoundingBox>,
}

impl FeatureQuery {
    pub fn new(limit: i64, offset: i64, bbox: Option<BoundingBox>) -> Result<Self, PostgisError> {
        if limit < 1 {
            return Err(PostgisError::InvalidPage("limit must be at least 1".to_owned()));
        }

        if offset < 0 {
            return Err(PostgisError::InvalidPage("offset must not be negative".to_owned()));
        }

        Ok(Self { limit, offset, bbox })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PostgisError {
    #[error("invalid SQL identifier `{0}`")]
    InvalidIdentifier(String),
    #[error("invalid storage SRID {0}")]
    InvalidSrid(i32),
    #[error("invalid bounding box: {0}")]
    InvalidBoundingBox(String),
    #[error("invalid page: {0}")]
    InvalidPage(String),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("property JSON error: {0}")]
    Json(#[from] serde_json::Error),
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
    let (filter, next) = source.bbox_filter(query.bbox);

    let sql = format!(
        "SELECT {id}::text AS feature_id,
                {geometry} AS geom,
                COALESCE(ST_SRID({geometry}), {CRS84_SRID}) AS srid,
                {} AS properties
         FROM {}
         {filter}
         ORDER BY {id}
         LIMIT ${next} OFFSET ${}",
        source.properties_text(),
        source.table_path(),
        next + 1,
    );

    let mut statement = sqlx::query_as::<_, FeatureRow>(&sql);

    if let Some(bbox) = query.bbox {
        statement = statement
            .bind(bbox.min_x)
            .bind(bbox.min_y)
            .bind(bbox.max_x)
            .bind(bbox.max_y);
    }

    let rows = statement
        .bind(query.limit)
        .bind(query.offset)
        .fetch_all(connection)
        .await?;

    rows.into_iter().map(FeatureRecord::try_from).collect()
}

/// Count every feature matching the optional bounding box.
pub async fn count_features(
    connection: &mut PgConnection,
    source: &FeatureSource,
    bbox: Option<BoundingBox>,
) -> Result<i64, PostgisError> {
    let (filter, _) = source.bbox_filter(bbox);
    let sql = format!("SELECT count(*)::bigint FROM {} {filter}", source.table_path());

    let mut statement = sqlx::query_scalar::<_, i64>(&sql);

    if let Some(bbox) = bbox {
        statement = statement
            .bind(bbox.min_x)
            .bind(bbox.min_y)
            .bind(bbox.max_x)
            .bind(bbox.max_y);
    }

    Ok(statement.fetch_one(connection).await?)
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
}
