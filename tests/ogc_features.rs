use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use app::domain::layers as layer_domain;
use app::geospatial::{DatasetAttribute, DatasetKind, DatasetSource, FileFormat, PostgisCredentials};
use app::models::{Dataset, Datastore, DatastoreKind, Layer, Organization, Role, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use sqlx::Connection;

mod support;

static NEXT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// These tests run the real OGC routes against a real PostGIS table. Set
/// `GEORUST_TEST_DATABASE_URL` to a database with PostGIS installed; every test
/// skips when the variable is unset.
fn postgis_url() -> Option<String> {
    let url = std::env::var("GEORUST_TEST_DATABASE_URL").ok()?;

    if url.trim().is_empty() { None } else { Some(url) }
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

struct Fixture {
    schema: String,
    layer: Layer,
    admin: User,
    connection: sqlx::PgConnection,
}

impl Fixture {
    async fn cleanup(self) {
        let mut connection = self.connection;

        sqlx::query(&format!("DROP SCHEMA IF EXISTS \"{}\" CASCADE", self.schema))
            .execute(&mut connection)
            .await
            .expect("the test schema should drop");
    }
}

/// Creates a PostGIS table, a matching public layer, and returns everything the
/// test needs. The table always has an `id` primary key and a `geom` column.
async fn setup(
    ddl: &str,
    attributes: &[(&str, &str, bool)],
    inserts: &[&str],
    default_limit: i32,
    max_limit: i32,
) -> laravel::Result<Option<Fixture>> {
    setup_with_srid(4326, ddl, attributes, inserts, default_limit, max_limit).await
}

async fn setup_with_srid(
    srid: i32,
    ddl: &str,
    attributes: &[(&str, &str, bool)],
    inserts: &[&str],
    default_limit: i32,
    max_limit: i32,
) -> laravel::Result<Option<Fixture>> {
    let Some(url) = postgis_url() else {
        eprintln!("skipping: set GEORUST_TEST_DATABASE_URL to run the OGC feature tests");
        return Ok(None);
    };

    let Some(credentials) = credentials_from_url(&url) else {
        eprintln!("skipping: GEORUST_TEST_DATABASE_URL is not a postgres:// URL");
        return Ok(None);
    };

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let sequence = NEXT_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let unique = format!("{nanos}_{sequence}");
    let schema = format!("georust_ogc_{unique}");

    let mut connection = sqlx::PgConnection::connect(&url)
        .await
        .expect("the PostGIS test database should be reachable");

    sqlx::query(&format!("CREATE SCHEMA \"{schema}\""))
        .execute(&mut connection)
        .await
        .expect("the test schema should be created");

    sqlx::query(&format!(
        "CREATE TABLE \"{schema}\".features (id BIGSERIAL PRIMARY KEY, {ddl})"
    ))
    .execute(&mut connection)
    .await
    .expect("the test table should be created");

    for insert in inserts {
        sqlx::query(&format!("INSERT INTO \"{schema}\".features {insert}"))
            .execute(&mut connection)
            .await
            .expect("the test rows should insert");
    }

    let admin = support::make_user("OGC Admin", &format!("ogc-{unique}@example.com")).await?;
    let organization = support::make_organization("OGC", &format!("ogc-{unique}")).await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let datastore = make_postgis_datastore(&organization, credentials).await?;
    let dataset = make_postgis_dataset(&datastore, &schema, srid, attributes, inserts.len()).await?;
    let mut layer = layer_domain::create(
        admin.id,
        organization.id,
        &dataset,
        layer_domain::LayerDraft {
            name: "features".to_owned(),
            title: "Published features".to_owned(),
            default_limit,
            max_limit,
            ..Default::default()
        },
    )
    .await?;
    layer_domain::publish(admin.id, &mut layer).await?;

    Ok(Some(Fixture {
        schema,
        layer,
        admin,
        connection,
    }))
}

async fn make_postgis_datastore(
    organization: &Organization,
    credentials: PostgisCredentials,
) -> laravel::Result<Datastore> {
    create!(Datastore {
        organization_id: organization.id,
        name: "OGC warehouse",
        kind: DatastoreKind::Postgis,
        credentials,
        last_tested_at: Some(laravel::now().timestamp()),
    })
    .await
}

async fn make_postgis_dataset(
    datastore: &Datastore,
    schema: &str,
    srid: i32,
    attributes: &[(&str, &str, bool)],
    feature_count: usize,
) -> laravel::Result<Dataset> {
    create!(Dataset {
        datastore_id: datastore.id,
        name: format!("{schema}.features"),
        kind: DatasetKind::Vector,
        source: db::Json(DatasetSource::Postgis {
            schema: schema.to_owned(),
            table: "features".to_owned(),
            geometry_column: "geom".to_owned(),
            id_column: Some("id".to_owned()),
        }),
        geometry_type: Some("Geometry".to_owned()),
        feature_count: Some(feature_count as i64),
        srid: Some(srid),
        attributes: db::Json(
            attributes
                .iter()
                .map(|(name, field_type, nullable)| DatasetAttribute {
                    name: (*name).to_owned(),
                    field_type: (*field_type).to_owned(),
                    nullable: Some(*nullable),
                })
                .collect(),
        ),
    })
    .await
}

fn feature_ids(body: &serde_json::Value) -> Vec<String> {
    body["features"]
        .as_array()
        .expect("features should be an array")
        .iter()
        .map(|feature| {
            feature["id"]
                .as_str()
                .expect("feature ids should be strings")
                .to_owned()
        })
        .collect()
}

fn link_href<'a>(body: &'a serde_json::Value, rel: &str) -> Option<&'a str> {
    body["links"]
        .as_array()?
        .iter()
        .find(|link| link["rel"] == rel)?
        .get("href")?
        .as_str()
}

const POINT_DDL: &str = "name TEXT, population INTEGER, geom geometry(Geometry, 4326)";

#[laravel::test]
async fn serves_the_landing_page_conformance_and_api_definition(app: Application) {
    app.get("/")
        .await
        .assert_ok()
        .assert_header_contains("content-type", "application/json")
        .assert_json_path("title", "GeoRust OGC API - Features")
        .assert_json_path("links.0.rel", "self");

    app.get("/conformance")
        .await
        .assert_ok()
        .assert_json_path(
            "conformsTo.0",
            "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/core",
        )
        .assert_json_path(
            "conformsTo.1",
            "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/geojson",
        )
        .assert_json_path(
            "conformsTo.2",
            "http://www.opengis.net/spec/ogcapi-features-1/1.0/conf/oas30",
        )
        .assert_json_path(
            "conformsTo.3",
            "http://www.opengis.net/spec/ogcapi-features-2/1.0/conf/crs",
        )
        .assert_json_path(
            "conformsTo.4",
            "http://www.opengis.net/spec/ogcapi-tiles-1/1.0/conf/core",
        )
        .assert_json_path("conformsTo.5", "http://www.opengis.net/spec/WCS/2.0/conf/core")
        .assert_json_count_at("conformsTo", 6);

    let api = app.get("/api").await;
    api.assert_ok()
        .assert_header_contains("content-type", "application/vnd.oai.openapi+json");
    let document = api.json();

    assert_eq!(document["openapi"], "3.0.3");
    assert!(document["paths"]["/collections/{collectionId}/items"].is_object());
    assert!(document["paths"]["/collections/{collectionId}/items/{featureId}"].is_object());
    assert!(
        document["paths"]["/collections/{collectionId}/tiles/{tileMatrixSetId}/{tileMatrix}/{tileRow}/{tileCol}"]
            .is_object()
    );
    assert!(document["paths"]["/tileMatrixSets"].is_object());
    assert!(document["paths"]["/tileMatrixSets/{tileMatrixSetId}"].is_object());
    assert!(document["paths"]["/wms"].is_object());
    assert!(document["paths"]["/wcs"].is_object());
    assert!(document["components"]["parameters"]["BboxCrs"].is_object());
    assert_eq!(
        document["components"]["parameters"]["Crs"]["schema"]["enum"]
            .as_array()
            .expect("the CRS enum should be an array")
            .len(),
        3
    );
}

#[laravel::test]
async fn lists_describes_and_serves_features_from_published_layers(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(
        POINT_DDL,
        &[("name", "String", false), ("population", "Integer", true)],
        &[
            "(name, population, geom)
             VALUES ('Paris', 2148000, ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326))",
            "(name, population, geom)
             VALUES ('Lyon', NULL, ST_SetSRID(ST_MakePoint(4.8357, 45.7640), 4326))",
        ],
        50,
        500,
    )
    .await?
    else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();
    let collections = app.get("/collections").await;
    collections
        .assert_ok()
        .assert_json_count_at("collections", 1)
        .assert_json_path("collections.0.id", collection_id.clone())
        .assert_json_path("collections.0.title", "Published features")
        .assert_json_path("collections.0.itemType", "feature")
        .assert_json_path("collections.0.crs.0", "http://www.opengis.net/def/crs/OGC/1.3/CRS84")
        .assert_json_path("collections.0.crs.1", "http://www.opengis.net/def/crs/EPSG/0/4326")
        .assert_json_path("collections.0.crs.2", "http://www.opengis.net/def/crs/EPSG/0/3857")
        .assert_json_count_at("collections.0.crs", 3)
        .assert_json_path("collections.0.storageCrs", "http://www.opengis.net/def/crs/EPSG/0/4326");

    app.get(format!("/collections/{collection_id}"))
        .await
        .assert_ok()
        .assert_json_path("id", collection_id.clone())
        .assert_json_path("links.1.rel", "items");

    let items = app.get(format!("/collections/{collection_id}/items")).await;
    items
        .assert_ok()
        .assert_header_contains("content-type", "application/geo+json")
        .assert_header("content-crs", "<http://www.opengis.net/def/crs/OGC/1.3/CRS84>")
        .assert_json_path("type", "FeatureCollection")
        .assert_json_path("numberMatched", 2)
        .assert_json_path("numberReturned", 2)
        .assert_json_path("features.0.id", "1")
        .assert_json_path("features.0.properties.name", "Paris")
        .assert_json_path("features.0.properties.population", 2148000)
        .assert_json_path_where("features.0.geometry.coordinates.0", |x: f64| (x - 2.3522).abs() < 1e-9)
        .assert_json_path("features.1.id", "2")
        .assert_json_path("features.1.properties.population", serde_json::Value::Null);

    let feature = app.get(format!("/collections/{collection_id}/items/1")).await;
    feature
        .assert_ok()
        .assert_header_contains("content-type", "application/geo+json")
        .assert_header("content-crs", "<http://www.opengis.net/def/crs/OGC/1.3/CRS84>")
        .assert_json_path("type", "Feature")
        .assert_json_path("id", "1")
        .assert_json_path("links.0.rel", "self");

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn hides_unpublished_disabled_and_unknown_layers(app: Application) -> laravel::Result<()> {
    let Some(mut fixture) = setup(
        POINT_DDL,
        &[("name", "String", false), ("population", "Integer", true)],
        &["(name, geom)
           VALUES ('Paris', ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326))"],
        50,
        500,
    )
    .await?
    else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();

    layer_domain::unpublish(fixture.admin.id, &mut fixture.layer).await?;

    app.get("/collections").await.assert_json_count_at("collections", 0);
    app.get(format!("/collections/{collection_id}"))
        .await
        .assert_not_found();
    app.get(format!("/collections/{collection_id}/items"))
        .await
        .assert_not_found();
    app.get(format!("/collections/{collection_id}/items/1"))
        .await
        .assert_not_found();

    layer_domain::publish(fixture.admin.id, &mut fixture.layer).await?;
    layer_domain::set_enabled(fixture.admin.id, &mut fixture.layer, false).await?;

    app.get(format!("/collections/{collection_id}"))
        .await
        .assert_not_found();
    app.get(format!("/collections/{collection_id}/items"))
        .await
        .assert_not_found();

    app.get("/collections/not-a-uuid").await.assert_not_found();
    app.get(format!("/collections/{}", laravel::str::uuid7()))
        .await
        .assert_not_found();

    layer_domain::set_enabled(fixture.admin.id, &mut fixture.layer, true).await?;

    let feature = app.get(format!("/collections/{collection_id}/items/404")).await;
    feature.assert_not_found().assert_json_path("code", "NotFound");

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn serves_empty_collections_and_sparse_attributes(app: Application) -> laravel::Result<()> {
    let Some(empty) = setup(POINT_DDL, &[("name", "String", true)], &[], 50, 500).await? else {
        return Ok(());
    };

    let empty_id = empty.layer.public_id.to_string();
    app.get(format!("/collections/{empty_id}/items"))
        .await
        .assert_ok()
        .assert_json_path("numberMatched", 0)
        .assert_json_path("numberReturned", 0)
        .assert_json_path("features", serde_json::json!([]));

    let rows: Vec<String> = (1..=120)
        .map(|number| {
            format!(
                "(name, population, geom)
                 VALUES ('Feature {number}', {number}, ST_SetSRID(ST_MakePoint(0, 0), 4326))"
            )
        })
        .collect();
    let row_refs = rows.iter().map(String::as_str).collect::<Vec<_>>();

    let Some(large) = setup(POINT_DDL, &[("name", "String", true)], &row_refs, 100, 100).await? else {
        empty.cleanup().await;
        return Ok(());
    };

    let large_id = large.layer.public_id.to_string();
    let first_page = app.get(format!("/collections/{large_id}/items")).await;
    first_page
        .assert_ok()
        .assert_json_path("numberMatched", 120)
        .assert_json_path("numberReturned", 100)
        .assert_json_path("features.0.id", "1")
        .assert_json_path("features.99.id", "100");
    let first_body = first_page.json();
    assert_eq!(feature_ids(&first_body).len(), 100);
    assert!(link_href(&first_body, "next").is_some());
    assert!(link_href(&first_body, "prev").is_none());

    let second_page = app.get(format!("/collections/{large_id}/items?offset=100")).await;
    let second_body = second_page
        .assert_ok()
        .assert_json_path("numberReturned", 20)
        .assert_json_path("features.0.id", "101")
        .assert_json_path("features.19.id", "120")
        .json();
    assert!(link_href(&second_body, "prev").is_some());
    assert!(link_href(&second_body, "next").is_none());

    empty.cleanup().await;
    large.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn filters_features_by_bbox_and_validates_parameters(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(
        POINT_DDL,
        &[("name", "String", false)],
        &[
            "(name, geom)
             VALUES ('Paris', ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326))",
            "(name, geom)
             VALUES ('London', ST_SetSRID(ST_MakePoint(-0.1276, 51.5072), 4326))",
            "(name, geom)
             VALUES ('New York', ST_SetSRID(ST_MakePoint(-74.006, 40.7128), 4326))",
        ],
        50,
        500,
    )
    .await?
    else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();
    let response = app
        .get(format!("/collections/{collection_id}/items?bbox=-10,35,10,60"))
        .await;
    let body = response
        .assert_ok()
        .assert_json_path("numberMatched", 2)
        .assert_json_path("numberReturned", 2)
        .json();

    let mut names = body["features"]
        .as_array()
        .expect("features should be an array")
        .iter()
        .map(|feature| feature["properties"]["name"].as_str().unwrap().to_owned())
        .collect::<Vec<_>>();
    names.sort();
    assert_eq!(names, vec!["London".to_owned(), "Paris".to_owned()]);

    let epsg_4326 = "http://www.opengis.net/def/crs/EPSG/0/4326";
    let authority_order = app
        .get(format!(
            "/collections/{collection_id}/items?bbox=48,2,49,3&bbox-crs={epsg_4326}"
        ))
        .await
        .assert_ok()
        .assert_json_path("numberMatched", 1)
        .assert_json_path("features.0.properties.name", "Paris")
        .json();
    assert_eq!(feature_ids(&authority_order), vec!["1".to_owned()]);

    let epsg_3857 = "http://www.opengis.net/def/crs/EPSG/0/3857";
    app.get(format!(
        "/collections/{collection_id}/items?bbox=261000,6250000,262500,6252000&bbox-crs={epsg_3857}"
    ))
    .await
    .assert_ok()
    .assert_json_path("numberMatched", 1)
    .assert_json_path("features.0.properties.name", "Paris");

    for query in [
        "bbox=1,2,3",
        "bbox=a,b,c,d",
        "bbox=10,0,-10,20",
        "bbox=95,0,96,1&bbox-crs=http://www.opengis.net/def/crs/EPSG/0/4326",
        "bbox=-10,35,10,60&bbox-crs=http://www.opengis.net/def/crs/EPSG/0/2154",
        "limit=0",
        "limit=501",
        "limit=ten",
        "offset=-1",
    ] {
        app.get(format!("/collections/{collection_id}/items?{query}"))
            .await
            .assert_bad_request()
            .assert_json_path("code", "InvalidParameterValue");
    }

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn serves_mixed_geometry_types_and_null_geometries(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(
        POINT_DDL,
        &[("name", "String", false)],
        &[
            "(name, geom)
             VALUES ('A point', ST_SetSRID(ST_MakePoint(1, 2), 4326))",
            "(name, geom)
             VALUES ('A polygon', ST_GeomFromText('POLYGON((0 0,0 1,1 1,1 0,0 0))', 4326))",
            "(name, geom) VALUES ('No geometry', NULL)",
        ],
        50,
        500,
    )
    .await?
    else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();
    let body = app
        .get(format!("/collections/{collection_id}/items"))
        .await
        .assert_ok()
        .assert_json_path("numberMatched", 3)
        .assert_json_path("features.0.geometry.type", "Point")
        .assert_json_path("features.1.geometry.type", "Polygon")
        .assert_json_path("features.2.geometry", serde_json::Value::Null)
        .json();

    assert_eq!(body["features"][2]["properties"]["name"], "No geometry");

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn serves_supported_crs_values_in_authority_axis_order(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(
        POINT_DDL,
        &[("name", "String", false)],
        &["(name, geom)
           VALUES ('Paris', ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326))"],
        50,
        500,
    )
    .await?
    else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();
    let crs84 = "http://www.opengis.net/def/crs/OGC/1.3/CRS84";
    let epsg_4326 = "http://www.opengis.net/def/crs/EPSG/0/4326";
    let epsg_3857 = "http://www.opengis.net/def/crs/EPSG/0/3857";

    app.get(format!("/collections/{collection_id}/items"))
        .await
        .assert_ok()
        .assert_header("content-crs", &format!("<{crs84}>"))
        .assert_json_path_where("features.0.geometry.coordinates.0", |x: f64| (x - 2.3522).abs() < 1e-9)
        .assert_json_path_where("features.0.geometry.coordinates.1", |y: f64| (y - 48.8566).abs() < 1e-9);

    app.get(format!("/collections/{collection_id}/items?crs={epsg_4326}"))
        .await
        .assert_ok()
        .assert_header("content-crs", &format!("<{epsg_4326}>"))
        .assert_json_path_where("features.0.geometry.coordinates.0", |latitude: f64| {
            (latitude - 48.8566).abs() < 1e-9
        })
        .assert_json_path_where("features.0.geometry.coordinates.1", |longitude: f64| {
            (longitude - 2.3522).abs() < 1e-9
        });

    app.get(format!("/collections/{collection_id}/items?crs={epsg_3857}"))
        .await
        .assert_ok()
        .assert_header("content-crs", &format!("<{epsg_3857}>"))
        .assert_json_path_where("features.0.geometry.coordinates.0", |x: f64| {
            (x - 261_845.706_243_94).abs() < 0.01
        })
        .assert_json_path_where("features.0.geometry.coordinates.1", |y: f64| {
            (y - 6_250_564.349_543_13).abs() < 0.01
        });

    app.get(format!("/collections/{collection_id}/items/1?crs={epsg_4326}"))
        .await
        .assert_ok()
        .assert_header("content-crs", &format!("<{epsg_4326}>"))
        .assert_json_path_where("geometry.coordinates.0", |latitude: f64| {
            (latitude - 48.8566).abs() < 1e-9
        })
        .assert_json_path_where("geometry.coordinates.1", |longitude: f64| {
            (longitude - 2.3522).abs() < 1e-9
        });

    for path in [
        format!("/collections/{collection_id}/items?crs=http://www.opengis.net/def/crs/EPSG/0/2154"),
        format!("/collections/{collection_id}/items/1?crs=http://www.opengis.net/def/crs/EPSG/0/2154"),
        format!("/collections/{collection_id}/items?crs=not-a-crs"),
    ] {
        app.get(&path)
            .await
            .assert_bad_request()
            .assert_json_path("code", "InvalidParameterValue");
    }

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn transforms_stored_geometry_to_crs84(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup_with_srid(
        3857,
        "name TEXT, geom geometry(Point, 3857)",
        &[("name", "String", false)],
        &["(name, geom) VALUES ('Paris', ST_Transform(ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326), 3857))"],
        50,
        500,
    )
    .await?
    else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();

    app.get(format!("/collections/{collection_id}"))
        .await
        .assert_ok()
        .assert_json_path("crs.0", "http://www.opengis.net/def/crs/OGC/1.3/CRS84")
        .assert_json_path("storageCrs", "http://www.opengis.net/def/crs/EPSG/0/3857");

    app.get(format!("/collections/{collection_id}/items?bbox=2,48,3,49"))
        .await
        .assert_ok()
        .assert_json_path("numberMatched", 1)
        .assert_json_path("features.0.properties.name", "Paris")
        .assert_json_path_where("features.0.geometry.coordinates.0", |x: f64| (x - 2.3522).abs() < 1e-6)
        .assert_json_path_where("features.0.geometry.coordinates.1", |y: f64| (y - 48.8566).abs() < 1e-6);

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn rejects_invalid_stored_geometry_with_a_server_error(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(
        POINT_DDL,
        &[("name", "String", false)],
        &["(name, geom)
           VALUES ('Bow tie', ST_GeomFromText('POLYGON((0 0,1 1,1 0,0 1,0 0))', 4326))"],
        50,
        500,
    )
    .await?
    else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();

    app.get(format!("/collections/{collection_id}/items"))
        .await
        .assert_server_error()
        .assert_json_path("code", "NoApplicableCode");

    app.get(format!("/collections/{collection_id}/items/1"))
        .await
        .assert_server_error()
        .assert_json_path("code", "NoApplicableCode");

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn skips_layers_backed_by_file_datasets(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("File Admin", "ogc-file-admin@example.com").await?;
    let organization = support::make_organization("OGC files", "ogc-files").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let datastore = support::make_file_datastore(
        &organization,
        "Files",
        "parcels.geojson",
        FileFormat::GeoJson,
        "datastores/parcels.geojson",
    )
    .await?;
    let dataset = support::make_vector_dataset(&datastore, "parcels", "parcels").await?;
    let mut layer = support::make_layer(&organization, &dataset, &admin, "File parcels").await?;
    layer_domain::publish(admin.id, &mut layer).await?;

    app.get("/collections")
        .await
        .assert_ok()
        .assert_json_count_at("collections", 0);

    Ok(())
}
