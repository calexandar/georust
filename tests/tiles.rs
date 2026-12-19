use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use app::domain::{layers as layer_domain, styles as style_domain, tiles as tile_domain};
use app::geospatial::{DatasetAttribute, DatasetKind, DatasetSource, PostgisCredentials};
use app::jobs::RunTileSeed;
use app::models::{
    Dataset, Datastore, DatastoreKind, Layer, Organization, Role, TileCache, TileSeed, TileSeedStatus, User,
};
use georust_render::StyleDefinition;
use laravel::db;
use laravel::model::create;
use laravel::queue;
use laravel::testing::prelude::*;
use serde_json::json;
use sqlx::Connection;

mod support;

static NEXT_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// These tests run the real tile routes against real PostGIS tables. Set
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
        let _ = tile_domain::invalidate_layer(self.layer.id).await;

        let mut connection = self.connection;

        sqlx::query(&format!("DROP SCHEMA IF EXISTS \"{}\" CASCADE", self.schema))
            .execute(&mut connection)
            .await
            .expect("the test schema should drop");
    }
}

async fn setup(ddl: &str, attributes: &[(&str, &str, bool)], inserts: &[&str]) -> laravel::Result<Option<Fixture>> {
    let Some(url) = postgis_url() else {
        eprintln!("skipping: set GEORUST_TEST_DATABASE_URL to run the tile tests");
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
    let schema = format!("georust_tiles_{unique}");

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

    let admin = support::make_user("Tile Admin", &format!("tiles-{unique}@example.com")).await?;
    let organization = support::make_organization("Tiles", &format!("tiles-{unique}")).await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let datastore = create!(Datastore {
        organization_id: organization.id,
        name: "Tile warehouse",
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

const POINT_DDL: &str = "name TEXT, population INTEGER, geom geometry(Geometry, 4326)";
const POINT_ATTRIBUTES: &[(&str, &str, bool)] = &[("name", "String", false), ("population", "Integer", true)];
const PARIS: &str = "(name, population, geom)
     VALUES ('Paris', 2148000, ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326))";

fn named_filter_style(name: &str) -> StyleDefinition {
    serde_json::from_value(json!({
        "rules": [{
            "name": "Named places",
            "filters": [{
                "property": "name",
                "operator": "eq",
                "value": name
            }],
            "symbolizers": [{
                "type": "point",
                "size": 5.0,
                "shape": "circle",
                "fill": { "color": "#112233", "opacity": 1.0 }
            }]
        }]
    }))
    .expect("the test style should parse")
}

fn tile_url(collection_id: &str, matrix_set: &str, zoom: u32, row: u32, col: u32) -> String {
    format!("/collections/{collection_id}/tiles/{matrix_set}/{zoom}/{row}/{col}")
}

async fn cached_tiles(layer_id: u64) -> laravel::Result<Vec<TileCache>> {
    TileCache::query()
        .filter(TileCache::layer_id.eq(layer_id))
        .order_by(TileCache::id)
        .get()
        .await
}

#[laravel::test]
async fn serves_tile_matrix_sets_and_tileset_metadata(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    app.get("/tileMatrixSets")
        .await
        .assert_ok()
        .assert_header_contains("content-type", "application/json")
        .assert_json_count_at("tileMatrixSets", 2)
        .assert_json_path("tileMatrixSets.0.id", "WebMercatorQuad")
        .assert_json_path("tileMatrixSets.0.crs", "http://www.opengis.net/def/crs/EPSG/0/3857")
        .assert_json_path("tileMatrixSets.1.id", "WorldCRS84Quad")
        .assert_json_path("tileMatrixSets.1.crs", "http://www.opengis.net/def/crs/OGC/1.3/CRS84");

    let set = app.get("/tileMatrixSets/WorldCRS84Quad").await;
    set.assert_ok()
        .assert_json_path("id", "WorldCRS84Quad")
        .assert_json_path("tileMatrices.0.id", "0")
        .assert_json_path("tileMatrices.0.matrixWidth", 2)
        .assert_json_path("tileMatrices.0.matrixHeight", 1)
        .assert_json_path("tileMatrices.0.tileWidth", 256)
        .assert_json_path("tileMatrices.0.tileHeight", 256)
        .assert_json_path("tileMatrices.0.pointOfOrigin.0", -180.0)
        .assert_json_path("tileMatrices.0.pointOfOrigin.1", 90.0)
        .assert_json_count_at("tileMatrices", 23);

    app.get("/tileMatrixSets/Unknown").await.assert_not_found();

    let collection_id = fixture.layer.public_id.to_string();
    app.get(format!("/collections/{collection_id}/tiles"))
        .await
        .assert_ok()
        .assert_json_count_at("tilesets", 2)
        .assert_json_path("tilesets.0.dataType", "vector");

    app.get(format!("/collections/{collection_id}/tiles/WebMercatorQuad"))
        .await
        .assert_ok()
        .assert_json_path("dataType", "vector")
        .assert_json_path(
            "tileMatrixSetURI",
            "http://www.opengis.net/def/tilematrixset/OGC/1.0/WebMercatorQuad",
        )
        .assert_json_path("links.2.rel", "item")
        .assert_json_path("links.2.type", "application/vnd.mapbox-vector-tile")
        .assert_json_path(
            "links.2.href",
            format!(
                "/collections/{collection_id}/tiles/WebMercatorQuad/{{tileMatrix}}/{{tileRow}}/{{tileCol}}{{?style}}"
            ),
        );

    app.get(format!("/collections/{collection_id}/tiles/Other"))
        .await
        .assert_not_found();
    app.get(format!("/collections/{}/tiles", laravel::str::uuid7()))
        .await
        .assert_not_found();
    app.get("/collections/not-a-uuid/tiles").await.assert_not_found();

    let landing = app.get("/").await.json();
    assert!(
        landing["links"]
            .as_array()
            .expect("landing links should be an array")
            .iter()
            .any(|link| link["rel"] == "http://www.opengis.net/def/rel/ogc/1.0/tiling-schemes")
    );

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn serves_vector_tiles_with_cache_headers_and_revalidation(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();
    let url = tile_url(&collection_id, "WorldCRS84Quad", 2, 0, 4);
    let tile = app.get(&url).await;
    tile.assert_ok()
        .assert_header("content-type", "application/vnd.mapbox-vector-tile")
        .assert_header("cache-control", "public, max-age=0, must-revalidate")
        .assert_header_present("etag");

    let etag = tile.header("etag").expect("the tile should carry an ETag").to_owned();
    let cached = cached_tiles(fixture.layer.id).await?;
    assert_eq!(cached.len(), 1);
    assert!(
        !cached[0].body.is_empty(),
        "the tile containing Paris should have features"
    );
    assert_eq!(cached[0].etag, etag);
    assert_eq!(tile_domain::etag_for(&cached[0].body), etag);

    app.get(&url)
        .header("if-none-match", &etag)
        .await
        .assert_status(304)
        .assert_header("etag", &etag)
        .assert_header("cache-control", "public, max-age=0, must-revalidate");

    let cached_again = cached_tiles(fixture.layer.id).await?;
    assert_eq!(cached_again.len(), 1, "a repeated request should reuse the cache");
    assert_eq!(cached_again[0].body, cached[0].body);

    app.get(&url)
        .header("if-none-match", format!("W/{etag}"))
        .await
        .assert_status(304);

    app.get(tile_url(&collection_id, "WebMercatorQuad", 2, 1, 2))
        .await
        .assert_ok()
        .assert_header("content-type", "application/vnd.mapbox-vector-tile")
        .assert_header_present("etag");

    let empty = app.get(tile_url(&collection_id, "WorldCRS84Quad", 2, 0, 0)).await;
    empty
        .assert_ok()
        .assert_header("content-type", "application/vnd.mapbox-vector-tile")
        .assert_header_present("etag");
    assert_eq!(empty.text().len(), 0, "a tile without features should be empty");

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn rejects_invalid_tile_requests(app: Application) -> laravel::Result<()> {
    let Some(fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    let collection_id = fixture.layer.public_id.to_string();

    app.get(tile_url(&collection_id, "Unknown", 0, 0, 0))
        .await
        .assert_not_found();
    app.get(format!("/collections/{}/tiles", laravel::str::uuid7()))
        .await
        .assert_not_found();

    for url in [
        tile_url(&collection_id, "WorldCRS84Quad", 23, 0, 0),
        tile_url(&collection_id, "WorldCRS84Quad", 0, 1, 0),
        tile_url(&collection_id, "WorldCRS84Quad", 0, 0, 2),
        format!("/collections/{collection_id}/tiles/WorldCRS84Quad/not-a-zoom/0/0"),
        format!("{}?style=missing", tile_url(&collection_id, "WorldCRS84Quad", 0, 0, 0)),
    ] {
        app.get(&url)
            .await
            .assert_bad_request()
            .assert_json_path("code", "InvalidParameterValue");
    }

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn caches_tiles_and_invalidates_on_style_and_layer_changes(app: Application) -> laravel::Result<()> {
    let Some(mut fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    let mut red = support::make_style(
        &fixture.organization,
        &fixture.admin,
        "red",
        named_filter_style("Paris"),
    )
    .await?;
    let blue = support::make_style(
        &fixture.organization,
        &fixture.admin,
        "blue",
        named_filter_style("Lyon"),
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
    let default_url = tile_url(&collection_id, "WorldCRS84Quad", 2, 0, 4);
    let blue_url = format!("{default_url}?style=blue");

    let default_tile = app.get(&default_url).await;
    default_tile.assert_ok();
    let red_etag = default_tile
        .header("etag")
        .expect("red tile should have an ETag")
        .to_owned();
    let red_cache = cached_tiles(fixture.layer.id).await?;
    assert_eq!(red_cache.len(), 1);
    assert_eq!(red_cache[0].style_key, red.public_id.to_string());
    assert!(!red_cache[0].body.is_empty());

    let blue_tile = app.get(&blue_url).await;
    blue_tile.assert_ok();
    let blue_etag = blue_tile
        .header("etag")
        .expect("blue tile should have an ETag")
        .to_owned();
    assert_ne!(red_etag, blue_etag, "the styles should produce different tiles");
    assert_eq!(cached_tiles(fixture.layer.id).await?.len(), 2);

    style_domain::update(
        fixture.admin.id,
        &mut red,
        style_domain::StyleDraft {
            name: "red".to_owned(),
            title: "Red".to_owned(),
            description: None,
            definition: named_filter_style("Nobody"),
        },
    )
    .await?;

    let remaining = cached_tiles(fixture.layer.id).await?;
    assert_eq!(remaining.len(), 1, "updating a style should remove its cached tiles");
    assert_eq!(remaining[0].style_key, blue.public_id.to_string());

    let updated = app.get(&default_url).await;
    updated.assert_ok();
    let updated_etag = updated
        .header("etag")
        .expect("the regenerated tile should have an ETag")
        .to_owned();
    assert_ne!(updated_etag, red_etag, "the updated style should change the tile");
    assert_eq!(updated.text().len(), 0, "the updated style filters out Paris");
    assert_eq!(cached_tiles(fixture.layer.id).await?.len(), 2);

    let before_layer_change = cached_tiles(fixture.layer.id).await?;
    let latest_before = before_layer_change
        .iter()
        .find(|tile| tile.style_key == red.public_id.to_string())
        .expect("the style tile should be cached")
        .configuration_version
        .clone();

    let current = fixture.layer.clone();
    layer_domain::update(
        fixture.admin.id,
        &mut fixture.layer,
        &fixture.dataset,
        layer_domain::LayerDraft {
            name: current.name,
            title: "Renamed features".to_owned(),
            abstract_text: current.abstract_text,
            keywords: current.keywords.0,
            attribution: current.attribution,
            bounds: current.bounds.map(|bounds| bounds.0),
            output_srids: current.output_srids.0,
            exposed_attributes: current.exposed_attributes.0,
            default_limit: current.default_limit,
            max_limit: current.max_limit,
            default_style: current.default_style,
        },
    )
    .await?;

    assert!(
        cached_tiles(fixture.layer.id).await?.is_empty(),
        "updating layer configuration should remove cached tiles"
    );

    app.get(&default_url).await.assert_ok();
    let after_layer_change = cached_tiles(fixture.layer.id).await?;
    let latest_after = after_layer_change
        .iter()
        .find(|tile| tile.style_key == red.public_id.to_string())
        .expect("the tile should be regenerated")
        .configuration_version
        .clone();
    assert_ne!(latest_before, latest_after);

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn rejects_tiles_that_exceed_the_feature_limit(app: Application) -> laravel::Result<()> {
    let Some(mut fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[]).await? else {
        return Ok(());
    };

    let rows = tile_domain::MAX_TILE_FEATURES + 1;
    sqlx::query(&format!(
        "INSERT INTO \"{}\".features (name, geom)
         SELECT 'Feature ' || g, ST_SetSRID(ST_MakePoint(10.0, 10.0), 4326)
         FROM generate_series(1, {rows}) AS g",
        fixture.schema
    ))
    .execute(&mut fixture.connection)
    .await?;

    let collection_id = fixture.layer.public_id.to_string();
    app.get(tile_url(&collection_id, "WorldCRS84Quad", 0, 0, 1))
        .await
        .assert_bad_request()
        .assert_json_path("code", "InvalidParameterValue");

    assert!(
        cached_tiles(fixture.layer.id).await?.is_empty(),
        "a rejected tile should not be cached"
    );

    fixture.cleanup().await;

    Ok(())
}

#[laravel::test]
async fn tile_seeding_jobs_warm_the_cache_and_can_be_cancelled(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let Some(fixture) = setup(POINT_DDL, POINT_ATTRIBUTES, &[PARIS]).await? else {
        return Ok(());
    };

    let (_, reader) = support::make_token(&fixture.organization, &fixture.admin, &["tiles:read"]).await?;
    let (_, writer) =
        support::make_token(&fixture.organization, &fixture.admin, &["tiles:read", "tiles:write"]).await?;

    let base = format!("/api/v1/organizations/{}", fixture.organization.id);
    let seeds_path = format!("{base}/layers/{}/tile-seeds", fixture.layer.public_id);

    app.post(&seeds_path)
        .token(&reader)
        .json(json!({
            "matrix_set": "WorldCRS84Quad",
            "min_zoom": 0,
            "max_zoom": 0
        }))
        .await
        .assert_forbidden();

    let created = app
        .post(&seeds_path)
        .token(&writer)
        .json(json!({
            "matrix_set": "WorldCRS84Quad",
            "min_zoom": 0,
            "max_zoom": 0
        }))
        .await;
    created
        .assert_created()
        .assert_json_path("data.layer_id", fixture.layer.id)
        .assert_json_path("data.matrix_set", "WorldCRS84Quad")
        .assert_json_path("data.status", "pending")
        .assert_json_path("data.total_tiles", 2)
        .assert_json_path("data.completed_tiles", 0);

    let seed = TileSeed::query()
        .filter(TileSeed::layer_id.eq(fixture.layer.id))
        .first()
        .await?
        .expect("the tile seed should be stored");
    assert_eq!(seed.status, TileSeedStatus::Pending);
    queue.assert_pushed_where::<RunTileSeed>(|job| job.seed_id == seed.id);

    app.get(format!("{base}/tile-seeds/{}", seed.id))
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_path("data.id", seed.id)
        .assert_json_path("data.status", "pending");

    app.get(format!("{base}/tile-seeds"))
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_count_at("data", 1)
        .assert_json_path("data.0.id", seed.id);

    app.job(RunTileSeed { seed_id: seed.id }).await.assert_succeeded();

    let seed = TileSeed::find_or_fail(seed.id).await?;
    assert_eq!(seed.status, TileSeedStatus::Succeeded);
    assert_eq!(seed.completed_tiles, 2);
    assert!(seed.started_at.is_some());
    assert!(seed.finished_at.is_some());
    assert_eq!(cached_tiles(fixture.layer.id).await?.len(), 2);

    let second = app
        .post(&seeds_path)
        .token(&writer)
        .json(json!({
            "matrix_set": "WebMercatorQuad",
            "min_zoom": 0,
            "max_zoom": 1
        }))
        .await
        .assert_created()
        .json();
    let second_id = second["data"]["id"].as_u64().expect("the seed id should be numeric");

    app.post(format!("{base}/tile-seeds/{second_id}/cancellations"))
        .token(&reader)
        .json(json!({}))
        .await
        .assert_forbidden();

    app.post(format!("{base}/tile-seeds/{second_id}/cancellations"))
        .token(&writer)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_json_path("data.status", "cancelled");

    app.job(RunTileSeed { seed_id: second_id }).await.assert_succeeded();
    let second = TileSeed::find_or_fail(second_id).await?;
    assert_eq!(second.status, TileSeedStatus::Cancelled);
    assert_eq!(
        cached_tiles(fixture.layer.id).await?.len(),
        2,
        "a cancelled seeding job should not generate more tiles"
    );

    app.post(format!("{base}/tile-seeds/{second_id}/cancellations"))
        .token(&writer)
        .json(json!({}))
        .await
        .assert_unprocessable();

    app.post(&seeds_path)
        .token(&writer)
        .json(json!({
            "matrix_set": "WorldCRS84Quad",
            "min_zoom": 0,
            "max_zoom": 14
        }))
        .await
        .assert_unprocessable();

    app.post(&seeds_path)
        .token(&writer)
        .json(json!({
            "matrix_set": "Unknown",
            "min_zoom": 0,
            "max_zoom": 0
        }))
        .await
        .assert_unprocessable();

    fixture.cleanup().await;

    Ok(())
}
