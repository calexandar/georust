use georust_postgis::read_feature;
use serde_json::Value;
use sqlx::Connection;

#[tokio::test]
async fn reads_a_geometry_and_its_srid_from_postgis() {
    let database_url = match std::env::var("GEORUST_TEST_DATABASE_URL") {
        Ok(value) if !value.trim().is_empty() => value,
        _ => {
            eprintln!("skipping: set GEORUST_TEST_DATABASE_URL to run the PostGIS spike");
            return;
        }
    };

    let mut connection = sqlx::PgConnection::connect(&database_url)
        .await
        .expect("the PostGIS test database should be reachable");

    let postgis_version: String = sqlx::query_scalar("SELECT postgis_version()")
        .fetch_one(&mut connection)
        .await
        .expect("the test database should have PostGIS installed");

    assert!(!postgis_version.is_empty());

    sqlx::query(
        "CREATE TEMP TABLE georust_spike_features (
            id BIGSERIAL PRIMARY KEY,
            name TEXT,
            geom geometry(Point, 4326)
        )",
    )
    .execute(&mut connection)
    .await
    .expect("the temporary feature table should be created");

    sqlx::query(
        "INSERT INTO georust_spike_features (name, geom)
         VALUES ('Paris', ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326))",
    )
    .execute(&mut connection)
    .await
    .expect("the control point should be inserted");

    let feature = read_feature(&mut connection, "georust_spike_features", 1)
        .await
        .expect("the feature should be read")
        .expect("the feature should exist");

    assert_eq!(feature.srid, 4326);
    assert_eq!(feature.properties["name"], "Paris");

    let geojson: Value = serde_json::to_value(feature.to_geojson()).expect("the feature should serialize as GeoJSON");

    assert_eq!(geojson["geometry"]["type"], "Point");
    let coordinates = geojson["geometry"]["coordinates"]
        .as_array()
        .expect("a Point geometry should have a coordinate array");

    let longitude = coordinates[0].as_f64().expect("longitude");
    let latitude = coordinates[1].as_f64().expect("latitude");

    assert!((longitude - 2.3522).abs() < 1e-9, "unexpected longitude: {longitude}");
    assert!((latitude - 48.8566).abs() < 1e-9, "unexpected latitude: {latitude}");
}
