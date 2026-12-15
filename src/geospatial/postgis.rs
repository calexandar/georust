use laravel::prelude::*;
use sqlx::postgres::{PgConnectOptions, PgConnection, PgSslMode};
use sqlx::{Connection, Row};

use crate::geospatial::{
    DatasetAttribute, DatasetKind, DatasetSnapshot, DatasetSource, GeospatialError, PostgisCredentials,
};

/// Verifies a connection and returns the PostGIS library version.
pub async fn test(credentials: &PostgisCredentials) -> Result<String, GeospatialError> {
    let mut connection = connect(credentials).await?;

    let row = sqlx::query("SELECT postgis_lib_version() AS version")
        .fetch_one(&mut connection)
        .await
        .map_err(|error| GeospatialError::from_sqlx(error, credentials))?;

    row.try_get("version")
        .map_err(|error| GeospatialError::from_sqlx(error, credentials))
}

/// Lists every spatial table and its metadata. Each query returns summaries or
/// catalog data; feature rows are never read into the application.
pub async fn discover(credentials: &PostgisCredentials) -> Result<Vec<DatasetSnapshot>, GeospatialError> {
    let mut connection = connect(credentials).await?;

    let tables = sqlx::query(
        "SELECT f_table_schema AS table_schema,
                f_table_name AS table_name,
                f_geometry_column AS geometry_column,
                srid,
                type AS geometry_type
         FROM geometry_columns
         WHERE f_table_schema NOT IN ('pg_catalog', 'information_schema')
         ORDER BY f_table_schema, f_table_name",
    )
    .fetch_all(&mut connection)
    .await
    .map_err(|error| GeospatialError::from_sqlx(error, credentials))?;

    let mut datasets = Vec::with_capacity(tables.len());

    for table in tables {
        let schema: String = table
            .try_get("table_schema")
            .map_err(|error| GeospatialError::from_sqlx(error, credentials))?;
        let name: String = table
            .try_get("table_name")
            .map_err(|error| GeospatialError::from_sqlx(error, credentials))?;
        let geometry_column: String = table
            .try_get("geometry_column")
            .map_err(|error| GeospatialError::from_sqlx(error, credentials))?;
        let srid: i32 = table
            .try_get("srid")
            .map_err(|error| GeospatialError::from_sqlx(error, credentials))?;
        let geometry_type: String = table
            .try_get("geometry_type")
            .map_err(|error| GeospatialError::from_sqlx(error, credentials))?;

        let (Some(schema_name), Some(table_name), Some(geometry_sql)) = (
            quote_identifier(&schema),
            quote_identifier(&name),
            quote_identifier(&geometry_column),
        ) else {
            continue;
        };

        let table_path = format!("{schema_name}.{table_name}");
        let attributes = attributes(&mut connection, &schema, &name, &geometry_column).await;
        let feature_count = feature_count(&mut connection, &table_path).await;
        let extent = extent(&mut connection, &table_path, &geometry_sql).await;
        let crs_wkt = crs_wkt(&mut connection, srid).await;
        let id_column = primary_key(&mut connection, &schema, &name).await;

        datasets.push(DatasetSnapshot {
            name: format!("{schema}.{name}"),
            kind: DatasetKind::Vector,
            source: DatasetSource::Postgis {
                schema,
                table: name,
                geometry_column,
                id_column,
            },
            geometry_type: geometry_label(&geometry_type),
            feature_count,
            srid: if srid > 0 { Some(srid) } else { None },
            crs_wkt,
            extent,
            attributes,
            raster: None,
        });
    }

    Ok(datasets)
}

pub(crate) async fn connect(credentials: &PostgisCredentials) -> Result<PgConnection, GeospatialError> {
    let options = connect_options(credentials);

    laravel::task::timeout(10.seconds(), PgConnection::connect_with(&options))
        .await
        .map_err(|_| GeospatialError::Timeout)?
        .map_err(|error| GeospatialError::from_sqlx(error, credentials))
}

fn connect_options(credentials: &PostgisCredentials) -> PgConnectOptions {
    let ssl_mode = match credentials.ssl_mode.as_deref() {
        Some("disable") => PgSslMode::Disable,
        Some("allow") => PgSslMode::Allow,
        Some("require") => PgSslMode::Require,
        Some("verify_ca") => PgSslMode::VerifyCa,
        Some("verify_full") => PgSslMode::VerifyFull,
        _ => PgSslMode::Prefer,
    };

    PgConnectOptions::new()
        .host(&credentials.host)
        .port(credentials.port)
        .username(&credentials.username)
        .password(&credentials.password)
        .database(&credentials.database)
        .ssl_mode(ssl_mode)
        .application_name("georust")
        .options([("statement_timeout", "15000"), ("lock_timeout", "5000")])
}

async fn attributes(
    connection: &mut PgConnection,
    schema: &str,
    table: &str,
    geometry_column: &str,
) -> Vec<DatasetAttribute> {
    let rows = sqlx::query(
        "SELECT column_name, data_type, is_nullable
         FROM information_schema.columns
         WHERE table_schema = $1 AND table_name = $2 AND column_name <> $3
           AND udt_name NOT IN ('geometry', 'geography')
         ORDER BY ordinal_position",
    )
    .bind(schema)
    .bind(table)
    .bind(geometry_column)
    .fetch_all(&mut *connection)
    .await;

    let Ok(rows) = rows else {
        return Vec::new();
    };

    rows.into_iter()
        .filter_map(|row| {
            let name = row.try_get::<String, _>("column_name").ok()?;
            let field_type = row.try_get::<String, _>("data_type").ok()?;
            let nullable = row
                .try_get::<String, _>("is_nullable")
                .ok()
                .map(|nullable| nullable.eq_ignore_ascii_case("yes"));

            Some(DatasetAttribute {
                name,
                field_type,
                nullable,
            })
        })
        .collect()
}

/// A single-column primary key gives feature pages a stable identifier and a
/// deterministic order. Tables without one are still discovered, but the OGC
/// service does not expose them until they have a stable key.
async fn primary_key(connection: &mut PgConnection, schema: &str, table: &str) -> Option<String> {
    sqlx::query_scalar::<_, String>(
        "SELECT attribute.attname
         FROM pg_index AS index
         JOIN pg_attribute AS attribute
           ON attribute.attrelid = index.indrelid
          AND attribute.attnum = ANY(index.indkey)
         WHERE index.indrelid = format('%I.%I', $1, $2)::regclass
           AND index.indisprimary
           AND index.indnkeyatts = 1",
    )
    .bind(schema)
    .bind(table)
    .fetch_optional(connection)
    .await
    .ok()
    .flatten()
}

async fn feature_count(connection: &mut PgConnection, table_path: &str) -> Option<i64> {
    let statement = format!("SELECT count(*)::bigint AS feature_count FROM {table_path}");

    sqlx::query(&statement)
        .fetch_one(&mut *connection)
        .await
        .ok()
        .and_then(|row| row.try_get::<i64, _>("feature_count").ok())
}

async fn extent(connection: &mut PgConnection, table_path: &str, geometry_column: &str) -> Option<[f64; 4]> {
    let statement = format!(
        "SELECT ST_XMin(bounds.extent)::float8 AS min_x,
                ST_YMin(bounds.extent)::float8 AS min_y,
                ST_XMax(bounds.extent)::float8 AS max_x,
                ST_YMax(bounds.extent)::float8 AS max_y
         FROM (SELECT ST_Extent({geometry_column}) AS extent FROM {table_path}) AS bounds"
    );

    let row = sqlx::query(&statement).fetch_one(&mut *connection).await.ok()?;
    let min_x = row.try_get::<Option<f64>, _>("min_x").ok().flatten();
    let min_y = row.try_get::<Option<f64>, _>("min_y").ok().flatten();
    let max_x = row.try_get::<Option<f64>, _>("max_x").ok().flatten();
    let max_y = row.try_get::<Option<f64>, _>("max_y").ok().flatten();

    Some([min_x?, min_y?, max_x?, max_y?])
}

async fn crs_wkt(connection: &mut PgConnection, srid: i32) -> Option<String> {
    if srid <= 0 {
        return None;
    }

    let row = sqlx::query("SELECT srtext FROM spatial_ref_sys WHERE srid = $1")
        .bind(srid)
        .fetch_optional(&mut *connection)
        .await
        .ok()??;

    row.try_get::<Option<String>, _>("srtext").ok().flatten()
}

/// `geometry_columns` returns upper-case type names; label them the way GDAL
/// labels file layers so the same geometry does not look different per source.
fn geometry_label(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let label = match trimmed.to_ascii_uppercase().as_str() {
        "POINT" => "Point",
        "LINESTRING" => "LineString",
        "POLYGON" => "Polygon",
        "MULTIPOINT" => "MultiPoint",
        "MULTILINESTRING" => "MultiLineString",
        "MULTIPOLYGON" => "MultiPolygon",
        "GEOMETRYCOLLECTION" => "GeometryCollection",
        "CIRCULARSTRING" => "CircularString",
        "COMPOUNDCURVE" => "CompoundCurve",
        "CURVEPOLYGON" => "CurvePolygon",
        "MULTICURVE" => "MultiCurve",
        "MULTISURFACE" => "MultiSurface",
        "POLYHEDRALSURFACE" => "PolyhedralSurface",
        "TRIANGLE" => "Triangle",
        _ => return Some(trimmed.to_owned()),
    };

    Some(label.to_owned())
}

fn quote_identifier(identifier: &str) -> Option<String> {
    if !is_safe_identifier(identifier) {
        return None;
    }

    Some(format!("\"{}\"", identifier.replace('"', "\"\"")))
}

fn is_safe_identifier(identifier: &str) -> bool {
    let mut characters = identifier.chars();

    let Some(first) = characters.next() else {
        return false;
    };

    identifier.len() <= 63
        && (first.is_ascii_alphabetic() || first == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}
