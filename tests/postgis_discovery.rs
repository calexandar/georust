use std::time::{SystemTime, UNIX_EPOCH};

use app::geospatial::{DatasetKind, DatasetSource, PostgisCredentials, postgis};
use laravel::testing::prelude::*;
use sqlx::Connection;

/// Runs against a real PostGIS database. Set `GEORUST_TEST_DATABASE_URL` to a
/// database with PostGIS installed; the test skips when the variable is unset.
#[laravel::test]
async fn discovers_postgis_tables_with_accurate_metadata(_app: Application) -> laravel::Result<()> {
    let Ok(database_url) = std::env::var("GEORUST_TEST_DATABASE_URL") else {
        eprintln!("skipping: set GEORUST_TEST_DATABASE_URL to run the PostGIS discovery test");
        return Ok(());
    };

    if database_url.trim().is_empty() {
        return Ok(());
    }

    let Some(credentials) = credentials_from_url(&database_url) else {
        eprintln!("skipping: GEORUST_TEST_DATABASE_URL is not a postgres:// URL");
        return Ok(());
    };

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let schema = format!("georust_phase2_{unique}");

    let mut connection = sqlx::PgConnection::connect(&database_url)
        .await
        .expect("the PostGIS test database should be reachable");

    sqlx::query(&format!("CREATE SCHEMA \"{schema}\""))
        .execute(&mut connection)
        .await
        .expect("the test SQL should run");

    sqlx::query(&format!(
        "CREATE TABLE \"{schema}\".places (
            id BIGSERIAL PRIMARY KEY,
            name TEXT NOT NULL,
            population INTEGER,
            geom geometry(Point, 4326) NOT NULL
        )"
    ))
    .execute(&mut connection)
    .await
    .expect("the test SQL should run");

    sqlx::query(&format!(
        "INSERT INTO \"{schema}\".places (name, population, geom)
         VALUES ('Paris', 2148000, ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326))"
    ))
    .execute(&mut connection)
    .await
    .expect("the test SQL should run");

    let version = postgis::test(&credentials)
        .await
        .expect("the test database should accept the credentials");
    assert!(!version.is_empty());

    let snapshots = postgis::discover(&credentials).await.expect("discovery should succeed");

    let snapshot = snapshots
        .into_iter()
        .find(|snapshot| {
            matches!(
                &snapshot.source,
                DatasetSource::Postgis {
                    schema: found_schema,
                    table,
                    ..
                } if found_schema == &schema && table == "places"
            )
        })
        .expect("the created table should be discovered");

    assert_eq!(snapshot.name, format!("{schema}.places"));
    assert_eq!(snapshot.kind, DatasetKind::Vector);
    assert_eq!(snapshot.geometry_type.as_deref(), Some("Point"));
    assert_eq!(snapshot.feature_count, Some(1));
    assert_eq!(snapshot.srid, Some(4326));
    assert!(snapshot.crs_wkt.as_deref().is_some_and(|wkt| wkt.contains("4326")));

    let extent = snapshot.extent.expect("the extent should be read");
    assert!((extent[0] - 2.3522).abs() < 1e-9, "min x: {}", extent[0]);
    assert!((extent[1] - 48.8566).abs() < 1e-9, "min y: {}", extent[1]);
    assert!((extent[2] - 2.3522).abs() < 1e-9, "max x: {}", extent[2]);
    assert!((extent[3] - 48.8566).abs() < 1e-9, "max y: {}", extent[3]);

    assert!(snapshot.attributes.iter().any(|attribute| attribute.name == "name"));
    assert!(snapshot.attributes.iter().all(|attribute| attribute.name != "geom"));

    sqlx::query(&format!("DROP SCHEMA \"{schema}\" CASCADE"))
        .execute(&mut connection)
        .await
        .expect("the test SQL should run");

    Ok(())
}

fn credentials_from_url(url: &str) -> Option<PostgisCredentials> {
    let rest = url
        .strip_prefix("postgres://")
        .or_else(|| url.strip_prefix("postgresql://"))?;
    let (authority, database) = rest.split_once('/')?;
    let (userinfo, host_and_port) = authority.rsplit_once('@')?;
    let (username, password) = match userinfo.split_once(':') {
        Some((username, password)) => (username, password),
        None => (userinfo, ""),
    };
    let (host, port) = match host_and_port.rsplit_once(':') {
        Some((host, port)) => (host, port.parse().ok()?),
        None => (host_and_port, 5432),
    };
    let database = database.split('?').next()?.to_owned();

    Some(PostgisCredentials {
        host: host.to_owned(),
        port,
        database,
        username: username.to_owned(),
        password: password.to_owned(),
        ssl_mode: None,
    })
}
