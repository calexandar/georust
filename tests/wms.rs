use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use app::domain::{layers as layer_domain, styles as style_domain};
use app::geospatial::{DatasetAttribute, DatasetKind, DatasetSource, PostgisCredentials};
use app::models::{Dataset, Datastore, DatastoreKind, Layer, Organization, Role, User};
use georust_geometry::{BoundingBox, Crs, Transformer};
use georust_render::StyleDefinition;
use laravel::db;
use laravel::model::create;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::json;
use sqlx::Connection;

mod support;

static NEXT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// These tests run the real WMS route against real PostGIS tables. Set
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
    organization: Organization,
    dataset: Dataset,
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

async fn setup(ddl: &str, attributes: &[(&str, &str, bool)], inserts: &[&str]) -> laravel::Result<Option<Fixture>> {
    let Some(url) = postgis_url() else {
        eprintln!("skipping: set GEORUST_TEST_DATABASE_URL to run the WMS tests");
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
    let schema = format!("georust_wms_{unique}");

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

    let admin = support::make_user("WMS Admin", &format!("wms-{unique}@example.com")).await?;
    let organization = support::make_organization("WMS", &format!("wms-{unique}")).await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let datastore = create!(Datastore {
        organization_id: organization.id,
        name: "WMS warehouse",
        kind: DatastoreKind::Postgis,
        credentials,
        last_tested_at: Some(laravel::now().timestamp()),
    })
    .await?;

    let dataset = create!(Dataset {
        datastore_id: datastore.id,
        name: format!("{schema}.features"),
        kind: DatasetKind::Vector,
        source: db::Json(DatasetSource::Postgis {
            schema: schema.clone(),
            table: "features".to_owned(),
            geometry_column: "geom".to_owned(),
            id_column: Some("id".to_owned()),
        }),
        geometry_type: Some("Geometry".to_owned()),
        feature_count: Some(inserts.len() as i64),
        srid: Some(4326),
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
    .await?;

    let mut layer = layer_domain::create(
        admin.id,
        organization.id,
        &dataset,
        layer_domain::LayerDraft {
            name: "features".to_owned(),
            title: "Published features".to_owned(),
            default_limit: 50,
            max_limit: 500,
            ..Default::default()
        },
    )
    .await?;
    layer_domain::publish(admin.id, &mut layer).await?;

    Ok(Some(Fixture {
        schema,
        organization,
        dataset,
        layer,
        admin,
        connection,
    }))
}

struct RasterFixture {
    dataset: Dataset,
    layer: Layer,
    admin: User,
    path: std::path::PathBuf,
}

impl RasterFixture {
    async fn cleanup(self) {
        let _ = std::fs::remove_file(self.path);
    }
}

async fn setup_raster() -> laravel::Result<Option<RasterFixture>> {
    if !support::gdal_tool_available("gdal_translate") {
        eprintln!("skipping: GDAL gdal_translate is not available");
        return Ok(None);
    }

    let unique = laravel::str::uuid7();
    let admin = support::make_user("WMS Raster Admin", &format!("wms-raster-{unique}@example.com")).await?;
    let organization = support::make_organization("WMS raster", &format!("wms-raster-{unique}")).await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let (_, dataset, path) = support::make_elevation_dataset(&organization, "Elevation raster").await?;

    let mut layer = layer_domain::create(
        admin.id,
        organization.id,
        &dataset,
        layer_domain::LayerDraft {
            name: "elevation".to_owned(),
            title: "Elevation".to_owned(),
            default_limit: 50,
            max_limit: 500,
            ..Default::default()
        },
    )
    .await?;
    layer_domain::publish(admin.id, &mut layer).await?;

    Ok(Some(RasterFixture {
        dataset,
        layer,
        admin,
        path,
    }))
}

fn assert_png(response: &TestResponse) {
    response.assert_ok().assert_header_contains("content-type", "image/png");

    let body = response.text();

    assert!(body.len() > 64, "the PNG should not be empty");
    assert!(body.contains("IHDR"), "the PNG should carry an IHDR chunk");
    assert!(body.contains("IDAT"), "the PNG should carry image data");
}

const POINT_DDL: &str = "name TEXT, population INTEGER, geom geometry(Geometry, 4326)";
const POINT_ATTRIBUTES: &[(&str, &str, bool)] = &[("name", "String", false), ("population", "Integer", true)];
const PARIS: &str = "(name, population, geom)
     VALUES ('Paris', 2148000, ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326))";

fn map_url(collection_id: &str, crs: &str, bbox: &str) -> String {
    map_url_with_style(collection_id, "default", crs, bbox)
}

fn map_url_with_style(collection_id: &str, style: &str, crs: &str, bbox: &str) -> String {
    format!(
        "/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS={collection_id}\
         &STYLES={style}&CRS={crs}&BBOX={bbox}&WIDTH=256&HEIGHT=256&FORMAT=image/png"
    )
}

fn point_style(fill_color: &str, stroke_color: &str) -> StyleDefinition {
    serde_json::from_value(json!({
        "rules": [{
            "name": "Points",
            "symbolizers": [{
                "type": "point",
                "size": 20,
                "shape": "square",
                "fill": { "color": fill_color, "opacity": 1.0 },
                "stroke": { "color": stroke_color, "opacity": 1.0, "width": 2.0 }
            }]
        }]
    }))
    .expect("the point style should parse")
}

#[laravel::test]
async fn serves_capabilities_for_published_layers(app: Application) -> laravel::Result<()> {
    let Some(mut fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();
    let response = app.get("/wms?SERVICE=WMS&REQUEST=GetCapabilities&VERSION=1.3.0").await;
    response.assert_ok().assert_header_contains("content-type", "text/xml");

    let xml = response.text();

    assert!(xml.contains("<WMS_Capabilities version=\"1.3.0\""));
    assert!(xml.contains("<Name>WMS</Name>"));
    assert!(xml.contains("<GetMap>"));
    assert!(xml.contains("<GetFeatureInfo>"));
    assert!(xml.contains("<Format>image/png</Format>"));
    assert!(xml.contains("<Format>application/json</Format>"));
    assert!(xml.contains(&format!("<Name>{collection_id}</Name>")));
    assert!(xml.contains("<Title>Published features</Title>"));
    assert!(xml.contains("<CRS>CRS:84</CRS>"));
    assert!(xml.contains("<CRS>EPSG:4326</CRS>"));
    assert!(xml.contains("<CRS>EPSG:3857</CRS>"));
    assert!(xml.contains("<Style>"));
    assert!(xml.contains("<Name>default</Name>"));

    layer_domain::unpublish(fixture.admin.id, &mut fixture.layer).await?;

    let xml = app.get("/wms?SERVICE=WMS&REQUEST=GetCapabilities").await.text();

    assert!(!xml.contains(&collection_id));
    assert!(xml.contains("<WMS_Capabilities"));

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn serves_registered_styles_and_rejects_unknown_names(app: Application) -> laravel::Result<()> {
    let Some(mut fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    let red = support::make_style(
        &fixture.organization,
        &fixture.admin,
        "red",
        point_style("#FF0000", "#880000"),
    )
    .await?;
    let blue = support::make_style(
        &fixture.organization,
        &fixture.admin,
        "blue",
        point_style("#0000FF", "#000088"),
    )
    .await?;
    style_domain::set_layer_styles(
        fixture.admin.id,
        &mut fixture.layer,
        &fixture.dataset,
        vec![red.id, blue.id],
        Some("red".to_owned()),
    )
    .await?;

    let collection_id = fixture.layer.public_id.to_string();
    let capabilities = app.get("/wms?SERVICE=WMS&REQUEST=GetCapabilities&VERSION=1.3.0").await;
    let xml = capabilities.text();

    assert!(xml.contains("<Name>default</Name>"));
    assert!(xml.contains("<Name>red</Name>"));
    assert!(xml.contains("<Name>blue</Name>"));
    assert!(xml.contains("<Title>red</Title>"));
    assert!(xml.contains("<Title>blue</Title>"));

    let default_map = app
        .get(map_url_with_style(&collection_id, "default", "CRS:84", "2,48,3,49"))
        .await;
    assert_png(&default_map);
    let red_map = app
        .get(map_url_with_style(&collection_id, "red", "CRS:84", "2,48,3,49"))
        .await;
    assert_png(&red_map);
    assert_eq!(
        default_map.text(),
        red_map.text(),
        "the default style should resolve to the layer's configured default"
    );
    let blue_map = app
        .get(map_url_with_style(&collection_id, "blue", "CRS:84", "2,48,3,49"))
        .await;
    assert_png(&blue_map);
    assert_ne!(
        red_map.text(),
        blue_map.text(),
        "selecting a style should change the rendered map"
    );

    let unknown = app
        .get(map_url_with_style(&collection_id, "missing", "CRS:84", "2,48,3,49"))
        .await;
    unknown
        .assert_client_error()
        .assert_header_contains("content-type", "text/xml");
    assert!(unknown.text().contains("code=\"StyleNotDefined\""));

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn renders_maps_in_supported_crs_with_axis_order(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();

    assert_png(&app.get(map_url(&collection_id, "CRS:84", "2,48,3,49")).await);
    assert_png(&app.get(map_url(&collection_id, "EPSG:4326", "48,2,49,3")).await);

    // In EPSG:4326 the first bbox value is latitude. 99 is not a latitude, so
    // the request must fail instead of silently rendering the wrong extent.
    app.get(map_url(&collection_id, "EPSG:4326", "2,48,99,49"))
        .await
        .assert_client_error()
        .assert_header_contains("content-type", "text/xml");

    let bbox = Transformer::new(Crs::Crs84, Crs::Epsg3857)
        .expect("the transformer should build")
        .transform_bounding_box(&BoundingBox::new(2.0, 48.0, 3.0, 49.0).expect("the bbox is valid"))
        .expect("the bbox should transform");
    let mercator = format!("{},{},{},{}", bbox.min_x, bbox.min_y, bbox.max_x, bbox.max_y);

    assert_png(&app.get(map_url(&collection_id, "EPSG:3857", &mercator)).await);
    assert_png(
        &app.get(format!(
            "{}&TRANSPARENT=TRUE",
            map_url(&collection_id, "CRS:84", "2,48,3,49")
        ))
        .await,
    );

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn renders_polygons_and_lines_together(app: Application) -> laravel::Result<()> {
    let Some(polygons) = setup(
        "geom geometry(Geometry, 4326)",
        &[],
        &["(geom) VALUES (ST_GeomFromText(
            'POLYGON((2 48, 3 48, 3 49, 2 49, 2 48))', 4326))"],
    )
    .await?
    else {
        return Ok(());
    };
    let Some(lines) = setup(
        "geom geometry(Geometry, 4326)",
        &[],
        &["(geom) VALUES (ST_GeomFromText(
            'LINESTRING(2 48.5, 3 48.5)', 4326))"],
    )
    .await?
    else {
        polygons.cleanup().await;
        return Ok(());
    };

    let layers = format!("{},{}", polygons.layer.public_id, lines.layer.public_id);
    let url = format!(
        "/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS={layers}\
         &STYLES=default,default&CRS=CRS:84&BBOX=2,48,3,49&WIDTH=200&HEIGHT=200&FORMAT=image/png"
    );

    assert_png(&app.get(url).await);

    polygons.cleanup().await;
    lines.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn serves_feature_info_at_a_pixel(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();
    let base = format!(
        "/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetFeatureInfo&LAYERS={collection_id}\
         &QUERY_LAYERS={collection_id}&STYLES=default&CRS=CRS:84&BBOX=2,48,3,49\
         &WIDTH=100&HEIGHT=100&FORMAT=image/png&INFO_FORMAT=application/json"
    );

    let response = app.get(format!("{base}&I=35&J=14")).await;
    response
        .assert_ok()
        .assert_header_contains("content-type", "application/json")
        .assert_json_path("type", "FeatureCollection")
        .assert_json_path("numberReturned", 1)
        .assert_json_path("features.0.id", "1")
        .assert_json_path("features.0.properties.name", "Paris");

    let empty = app.get(format!("{base}&I=0&J=0")).await;
    empty
        .assert_ok()
        .assert_json_path("numberReturned", 0)
        .assert_json_count_at("features", 0);

    app.get(format!("{base}&I=35&J=14&FEATURE_COUNT=0"))
        .await
        .assert_client_error();

    app.get(format!("{base}&I=100&J=14")).await.assert_client_error();

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn rejects_invalid_wms_parameters(app: Application) -> laravel::Result<()> {
    let cases = [
        ("/wms", "MissingParameterValue"),
        ("/wms?REQUEST=GetLegendGraphic", "OperationNotSupported"),
        ("/wms?SERVICE=WFS&REQUEST=GetCapabilities", "InvalidParameterValue"),
        (
            "/wms?SERVICE=WMS&REQUEST=GetCapabilities&VERSION=1.1.1",
            "InvalidParameterValue",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=layer&CRS=EPSG:4326&BBOX=48,2,49,3&WIDTH=1&HEIGHT=1&FORMAT=image/png",
            "LayerNotDefined",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=00000000-0000-0000-0000-000000000000&CRS=EPSG:4326&BBOX=48,2,49,3&WIDTH=1&HEIGHT=1&FORMAT=image/png",
            "LayerNotDefined",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=00000000-0000-0000-0000-000000000000&STYLES=pretty&CRS=EPSG:4326&BBOX=48,2,49,3&WIDTH=1&HEIGHT=1&FORMAT=image/png",
            "LayerNotDefined",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=00000000-0000-0000-0000-000000000000&CRS=EPSG:2154&BBOX=2,48,3,49&WIDTH=1&HEIGHT=1&FORMAT=image/png",
            "InvalidCRS",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=00000000-0000-0000-0000-000000000000&CRS=EPSG:4326&BBOX=48,2,49,3&WIDTH=1&HEIGHT=1&FORMAT=image/jpeg",
            "InvalidFormat",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=00000000-0000-0000-0000-000000000000&CRS=EPSG:4326&BBOX=48,2,49,3&WIDTH=0&HEIGHT=1&FORMAT=image/png",
            "InvalidParameterValue",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=00000000-0000-0000-0000-000000000000&CRS=EPSG:4326&BBOX=48,2,49,3&WIDTH=2049&HEIGHT=1&FORMAT=image/png",
            "InvalidParameterValue",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetMap&LAYERS=00000000-0000-0000-0000-000000000000&CRS=EPSG:4326&BBOX=48,2,48,3&WIDTH=1&HEIGHT=1&FORMAT=image/png",
            "InvalidParameterValue",
        ),
        (
            "/wms?SERVICE=WMS&REQUEST=GetFeatureInfo&LAYERS=one&QUERY_LAYERS=two&CRS=CRS:84&BBOX=2,48,3,49&WIDTH=10&HEIGHT=10&I=1&J=1&FORMAT=image/png&INFO_FORMAT=application/json",
            "LayerNotQueryable",
        ),
    ];

    for (url, code) in cases {
        let response = app.get(url).await;
        response
            .assert_client_error()
            .assert_header_contains("content-type", "text/xml");
        assert!(
            response.text().contains(&format!("code=\"{code}\"")),
            "expected `{code}` for {url}, got:\n{}",
            response.text()
        );
    }

    Ok(())
}

#[laravel::test]
async fn serves_capabilities_for_published_raster_layers(app: Application) -> laravel::Result<()> {
    let Some(mut fixture) = setup_raster().await? else {
        return Ok(());
    };
    let raster_id = fixture.layer.public_id.to_string();

    let response = app.get("/wms?SERVICE=WMS&REQUEST=GetCapabilities&VERSION=1.3.0").await;
    response.assert_ok().assert_header_contains("content-type", "text/xml");
    let xml = response.text();

    assert!(xml.contains("<Layer queryable=\"0\">"));
    assert!(xml.contains(&format!("<Name>{raster_id}</Name>")));
    assert!(xml.contains("<Title>Elevation</Title>"));
    assert!(xml.contains("<westBoundLongitude>-180</westBoundLongitude>"));
    assert!(xml.contains("<eastBoundLongitude>180</eastBoundLongitude>"));
    assert!(xml.contains("<southBoundLatitude>-90</southBoundLatitude>"));
    assert!(xml.contains("<northBoundLatitude>90</northBoundLatitude>"));
    assert!(xml.contains("<Name>default</Name>"));
    assert!(xml.contains("<Name>grayscale</Name>"));
    assert!(xml.contains("<Name>viridis</Name>"));
    assert!(xml.contains("<Name>terrain</Name>"));

    layer_domain::unpublish(fixture.admin.id, &mut fixture.layer).await?;
    let xml = app.get("/wms?SERVICE=WMS&REQUEST=GetCapabilities").await.text();
    assert!(!xml.contains(&raster_id));

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn renders_raster_layers_with_builtin_color_maps(app: Application) -> laravel::Result<()> {
    let Some(mut fixture) = setup_raster().await? else {
        return Ok(());
    };
    let raster_id = fixture.layer.public_id.to_string();
    let bbox = "-180,-90,180,90";

    let default_map = app.get(map_url_with_style(&raster_id, "default", "CRS:84", bbox)).await;
    assert_png(&default_map);
    let grayscale = app
        .get(map_url_with_style(&raster_id, "grayscale", "CRS:84", bbox))
        .await;
    assert_png(&grayscale);
    assert_eq!(
        default_map.bytes(),
        grayscale.bytes(),
        "a raster layer defaults to the grayscale color map"
    );

    let viridis = app.get(map_url_with_style(&raster_id, "viridis", "CRS:84", bbox)).await;
    assert_png(&viridis);
    let terrain = app.get(map_url_with_style(&raster_id, "terrain", "CRS:84", bbox)).await;
    assert_png(&terrain);
    assert_ne!(grayscale.bytes(), viridis.bytes());
    assert_ne!(viridis.bytes(), terrain.bytes());

    layer_domain::set_default_style(
        fixture.admin.id,
        &mut fixture.layer,
        &fixture.dataset,
        Some("terrain".to_owned()),
    )
    .await?;
    let configured_default = app.get(map_url_with_style(&raster_id, "default", "CRS:84", bbox)).await;
    assert_png(&configured_default);
    assert_eq!(
        configured_default.bytes(),
        terrain.bytes(),
        "the default style should resolve to a built-in color map"
    );

    let unknown = app.get(map_url_with_style(&raster_id, "missing", "CRS:84", bbox)).await;
    unknown
        .assert_client_error()
        .assert_header_contains("content-type", "text/xml");
    assert!(unknown.text().contains("code=\"StyleNotDefined\""));

    let feature_info = app
        .get(format!(
            "/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetFeatureInfo&LAYERS={raster_id}\
             &QUERY_LAYERS={raster_id}&STYLES=default&CRS=CRS:84&BBOX={bbox}\
             &WIDTH=10&HEIGHT=10&FORMAT=image/png&INFO_FORMAT=application/json&I=5&J=5"
        ))
        .await;
    feature_info
        .assert_client_error()
        .assert_header_contains("content-type", "text/xml");
    assert!(feature_info.text().contains("code=\"LayerNotQueryable\""));

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn composites_vector_and_raster_layers_in_map_order(app: Application) -> laravel::Result<()> {
    let Some(vector) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };
    let Some(raster) = setup_raster().await? else {
        vector.cleanup().await;
        return Ok(());
    };

    let vector_id = vector.layer.public_id.to_string();
    let raster_id = raster.layer.public_id.to_string();
    let mixed = app
        .get(format!(
            "/wms?SERVICE=WMS&VERSION=1.3.0&REQUEST=GetMap&LAYERS={raster_id},{vector_id}\
             &STYLES=viridis,default&CRS=CRS:84&BBOX=2,48,3,49&WIDTH=200&HEIGHT=200&FORMAT=image/png"
        ))
        .await;
    assert_png(&mixed);
    let vector_only = app
        .get(map_url_with_style(&vector_id, "default", "CRS:84", "2,48,3,49"))
        .await;
    let raster_only = app
        .get(map_url_with_style(&raster_id, "viridis", "CRS:84", "2,48,3,49"))
        .await;
    assert_png(&vector_only);
    assert_png(&raster_only);
    assert_ne!(mixed.bytes(), vector_only.bytes());
    assert_ne!(mixed.bytes(), raster_only.bytes());

    raster.cleanup().await;
    vector.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn enforces_the_render_feature_budget(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(
        "geom geometry(Geometry, 4326)",
        &[],
        &["(geom) SELECT ST_SetSRID(ST_MakePoint(2.5, 48.5), 4326)
           FROM generate_series(1, 50001)"],
    )
    .await?
    else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();
    let response = app.get(map_url(&collection_id, "CRS:84", "2,48,3,49")).await;

    response
        .assert_client_error()
        .assert_header_contains("content-type", "text/xml");
    assert!(response.text().contains("code=\"InvalidParameterValue\""));
    assert!(response.text().contains("more features"));

    fixture.cleanup().await;

    Ok(())
}
