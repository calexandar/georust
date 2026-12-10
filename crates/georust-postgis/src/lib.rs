//! PostGIS geometry reads and GeoJSON serialization spike.
//!
//! The storage crate reads `geometry` columns through GeoZero's SQLx adapter,
//! keeps the native SRID alongside the geometry, and serializes a feature as
//! GeoJSON for the future OGC API - Features response layer.

use geo_types::Geometry;
use geojson::Feature;
use geozero::wkb;
use serde_json::{Map, Value};
use sqlx::PgConnection;

#[derive(Debug, Clone, PartialEq)]
pub struct FeatureRecord {
    pub id: i64,
    pub srid: i32,
    pub geometry: Geometry<f64>,
    pub properties: Map<String, Value>,
}

impl FeatureRecord {
    /// Convert the stored record into a GeoJSON feature.
    ///
    /// The SRID is intentionally not embedded in the GeoJSON. Callers that need
    /// CRS information must carry [`FeatureRecord::srid`] explicitly until the
    /// OGC API CRS extension is implemented.
    pub fn to_geojson(&self) -> Feature {
        Feature {
            geometry: Some(geojson::Geometry::from(geojson::GeometryValue::from(&self.geometry))),
            properties: Some(self.properties.clone()),
            ..Default::default()
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PostgisError {
    #[error("invalid SQL identifier `{0}`")]
    InvalidIdentifier(String),
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("feature has a NULL geometry")]
    NullGeometry,
}

/// Row shape returned by the feature query: id, encoded geometry, SRID, name.
type FeatureRow = (i64, wkb::Decode<Geometry<f64>>, i32, Option<String>);

/// Read a single feature from a PostGIS table.
///
/// The table name cannot be a bound SQL parameter, so it is validated as a
/// plain SQL identifier before being interpolated. The feature id is bound.
pub async fn read_feature(
    connection: &mut PgConnection,
    table: &str,
    id: i64,
) -> Result<Option<FeatureRecord>, PostgisError> {
    validate_identifier(table)?;

    let sql = format!("SELECT id, geom, ST_SRID(geom), name FROM {table} WHERE id = $1");
    let row: Option<FeatureRow> = sqlx::query_as(&sql).bind(id).fetch_optional(connection).await?;

    row.map(|(id, decoded, srid, name)| {
        let geometry = decoded.geometry.ok_or(PostgisError::NullGeometry)?;
        let mut properties = Map::new();
        if let Some(name) = name {
            properties.insert("name".to_owned(), Value::String(name));
        }

        Ok(FeatureRecord {
            id,
            srid,
            geometry,
            properties,
        })
    })
    .transpose()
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

#[cfg(test)]
mod tests {
    use super::*;
    use geo_types::point;
    use serde_json::json;

    #[test]
    fn serializes_a_point_feature_as_geojson() {
        let record = FeatureRecord {
            id: 1,
            srid: 4326,
            geometry: Geometry::Point(point!(x: 2.3522, y: 48.8566)),
            properties: Map::from_iter([("name".to_owned(), json!("Paris"))]),
        };

        let value = serde_json::to_value(record.to_geojson()).expect("GeoJSON should serialize");

        assert_eq!(value["type"], "Feature");
        assert_eq!(value["geometry"]["type"], "Point");
        assert_eq!(value["geometry"]["coordinates"], json!([2.3522, 48.8566]));
        assert_eq!(value["properties"]["name"], "Paris");
    }

    #[test]
    fn rejects_unsafe_table_identifiers() {
        assert!(matches!(
            validate_identifier("features; DROP TABLE users"),
            Err(PostgisError::InvalidIdentifier(_))
        ));
        assert!(validate_identifier("spike_features_2").is_ok());
    }
}
