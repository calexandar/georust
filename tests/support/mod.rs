#![allow(dead_code)]

use app::domain::{styles as style_domain, tokens};
use app::geospatial::{
    DatasetAttribute, DatasetKind, DatasetSource, FileFormat, PostgisCredentials, RasterBandInfo, RasterInfo,
};
use app::models::{
    ApiToken, Dataset, Datastore, DatastoreKind, Import, ImportStatus, Organization, OrganizationMember, Role, Style,
    User, Workspace,
};
use georust_render::StyleDefinition;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::Dates;
use laravel::time::{Timestamp, ToSpan};

pub async fn make_user(name: &str, email: &str) -> laravel::Result<User> {
    create!(User {
        name,
        email,
        password: "password",
    })
    .await
}

pub async fn make_organization(name: &str, slug: &str) -> laravel::Result<Organization> {
    create!(Organization { name, slug }).await
}

pub async fn add_member(organization: &Organization, user: &User, role: Role) -> laravel::Result<OrganizationMember> {
    create!(OrganizationMember {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await
}

pub async fn make_workspace(organization: &Organization, name: &str, slug: &str) -> laravel::Result<Workspace> {
    create!(Workspace {
        organization_id: organization.id,
        name,
        slug,
    })
    .await
}

pub async fn make_token(
    organization: &Organization,
    user: &User,
    scopes: &[&str],
) -> laravel::Result<(ApiToken, String)> {
    let (plain_text, token_hash) = tokens::generate();
    let scopes = db::Json(scopes.iter().map(|scope| scope.to_string()).collect());

    let token = create!(ApiToken {
        organization_id: organization.id,
        user_id: user.id,
        name: "Test token",
        token_hash,
        scopes,
    })
    .await?;

    Ok((token, plain_text))
}

pub async fn make_expired_token(
    organization: &Organization,
    user: &User,
    scopes: &[&str],
) -> laravel::Result<(ApiToken, String)> {
    let (mut token, plain_text) = make_token(organization, user, scopes).await?;
    let expires_at = Some(timestamp_in_the_past());

    update!(token { expires_at: expires_at }).await?;

    Ok((token, plain_text))
}

pub async fn revoke_token(token: &mut ApiToken) -> laravel::Result<()> {
    let revoked_at = Some(laravel::now().timestamp());

    update!(token { revoked_at: revoked_at }).await?;

    Ok(())
}

pub async fn audit_actions(organization_id: u64) -> laravel::Result<Vec<String>> {
    use app::models::AuditLog;

    Ok(AuditLog::query()
        .filter(AuditLog::organization_id.eq(organization_id))
        .order_by(AuditLog::id)
        .get()
        .await?
        .into_iter()
        .map(|log| log.action)
        .collect())
}

pub fn timestamp_in_the_past() -> Timestamp {
    laravel::now().minus(1.hours()).timestamp()
}

pub async fn make_postgis_datastore(organization: &Organization, name: &str) -> laravel::Result<Datastore> {
    create!(Datastore {
        organization_id: organization.id,
        name,
        kind: DatastoreKind::Postgis,
        credentials: (PostgisCredentials {
            host: "127.0.0.1".to_owned(),
            port: 5432,
            database: "laravel".to_owned(),
            username: "postgres".to_owned(),
            password: "postgres-secret".to_owned(),
            ssl_mode: None,
        }),
        last_tested_at: Some(laravel::now().timestamp()),
    })
    .await
}

pub async fn make_file_datastore(
    organization: &Organization,
    name: &str,
    file_name: &str,
    format: FileFormat,
    file_path: &str,
) -> laravel::Result<Datastore> {
    create!(Datastore {
        organization_id: organization.id,
        name,
        kind: DatastoreKind::File,
        file_path: file_path.to_owned(),
        file_name: file_name.to_owned(),
        file_format: Some(format.as_str().to_owned()),
        last_tested_at: Some(laravel::now().timestamp()),
    })
    .await
}

pub async fn make_vector_dataset(datastore: &Datastore, name: &str, layer: &str) -> laravel::Result<Dataset> {
    create!(Dataset {
        datastore_id: datastore.id,
        name,
        kind: DatasetKind::Vector,
        source: db::Json(DatasetSource::File {
            layer: Some(layer.to_owned()),
        }),
        geometry_type: Some("Point".to_owned()),
        feature_count: Some(12),
        srid: Some(4326),
        extent: Some(db::Json([-123.0, 45.0, -122.0, 46.0])),
        attributes: db::Json(vec![DatasetAttribute {
            name: "name".to_owned(),
            field_type: "String".to_owned(),
            nullable: Some(true),
        }]),
    })
    .await
}

pub async fn make_raster_dataset(datastore: &Datastore, name: &str) -> laravel::Result<Dataset> {
    create!(Dataset {
        datastore_id: datastore.id,
        name,
        kind: DatasetKind::Raster,
        source: db::Json(DatasetSource::File { layer: None }),
        srid: Some(4326),
        extent: Some(db::Json([-123.0, 45.0, -122.0, 46.0])),
        raster: Some(db::Json(RasterInfo {
            width: 512,
            height: 256,
            bands: vec![RasterBandInfo {
                index: 1,
                data_type: "Byte".to_owned(),
                nodata: Some(255.0),
            }],
            driver: "GTiff".to_owned(),
            cloud_optimized: false,
            geo_transform: Some([-123.0, 1.0 / 512.0, 0.0, 46.0, 0.0, -1.0 / 256.0]),
        })),
    })
    .await
}

/// Copy the 4x3 EPSG:4326 elevation fixture into private storage and store
/// matching raster metadata. Returns the copied absolute path for cleanup.
pub async fn make_elevation_dataset(
    organization: &Organization,
    datastore_name: &str,
) -> laravel::Result<(Datastore, Dataset, std::path::PathBuf)> {
    let fixture = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("crates/georust-formats/tests/fixtures/elevation.tif");
    let storage = laravel::config().app.storage_path("app/private");
    std::fs::create_dir_all(storage.join("datastores"))?;
    let relative = format!("datastores/elevation-{}.tif", laravel::str::uuid7());
    let absolute = storage.join(&relative);
    std::fs::copy(fixture, &absolute)?;

    let datastore = make_file_datastore(
        organization,
        datastore_name,
        "elevation.tif",
        FileFormat::GeoTiff,
        &relative,
    )
    .await?;
    let dataset = create!(Dataset {
        datastore_id: datastore.id,
        name: "elevation",
        kind: DatasetKind::Raster,
        source: db::Json(DatasetSource::File { layer: None }),
        srid: Some(4326),
        extent: Some(db::Json([-180.0, -90.0, 180.0, 90.0])),
        raster: Some(db::Json(RasterInfo {
            width: 4,
            height: 3,
            bands: vec![RasterBandInfo {
                index: 1,
                data_type: "Byte".to_owned(),
                nodata: Some(255.0),
            }],
            driver: "GTiff".to_owned(),
            cloud_optimized: false,
            geo_transform: Some([-180.0, 90.0, 0.0, 90.0, 0.0, -60.0]),
        })),
    })
    .await?;

    Ok((datastore, dataset, absolute))
}

/// Whether a GDAL command-line tool can be started in this environment.
pub fn gdal_tool_available(tool: &str) -> bool {
    std::process::Command::new(georust_formats::tool_path(tool))
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

pub async fn make_pending_import(dataset: &Dataset, target: &Datastore) -> laravel::Result<Import> {
    create!(Import {
        dataset_id: dataset.id,
        target_datastore_id: target.id,
        status: ImportStatus::Pending,
        target_schema: "public",
        target_table: "places",
    })
    .await
}

pub async fn make_style(
    organization: &Organization,
    author: &User,
    name: &str,
    definition: StyleDefinition,
) -> laravel::Result<Style> {
    style_domain::create(
        author.id,
        organization.id,
        style_domain::StyleDraft {
            name: name.to_owned(),
            title: name.to_owned(),
            description: None,
            definition,
        },
    )
    .await
}

pub async fn make_layer(
    organization: &Organization,
    dataset: &Dataset,
    author: &User,
    name: &str,
) -> laravel::Result<app::models::Layer> {
    app::domain::layers::create(
        author.id,
        organization.id,
        dataset,
        app::domain::layers::LayerDraft {
            name: name.to_owned(),
            title: name.to_owned(),
            default_limit: 100,
            max_limit: 1_000,
            ..Default::default()
        },
    )
    .await
}
