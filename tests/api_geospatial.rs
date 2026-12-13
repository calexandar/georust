use app::geospatial::FileFormat;
use app::models::{Import, ImportStatus, Role};
use laravel::queue;
use laravel::testing::prelude::*;

mod support;

#[laravel::test]
async fn the_api_lists_datastores_and_datasets_without_credentials(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "api-geo-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-api-geo").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let datastore = support::make_file_datastore(
        &organization,
        "City parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        "datastores/parcels.geojson",
    )
    .await?;
    let dataset = support::make_vector_dataset(&datastore, "parcels", "parcels").await?;
    support::make_postgis_datastore(&organization, "Warehouse").await?;

    let (_, token) = support::make_token(
        &organization,
        &admin,
        &["datastores:read", "datasets:read", "imports:read"],
    )
    .await?;

    let base = format!("/api/v1/organizations/{}", organization.id);

    let response = app.get(format!("{base}/datastores")).token(&token).await;
    response
        .assert_ok()
        .assert_json_path("data.0.name", "City parcels")
        .assert_json_path("data.0.file_name", "parcels.geojson")
        .assert_json_missing_path("data.0.credentials")
        .assert_json_missing_path("data.1.credentials");

    assert!(!response.text().contains("postgres-secret"));
    assert!(!response.text().contains("credentials"));

    app.get(format!("{base}/datasets"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.0.id", dataset.id)
        .assert_json_path("data.0.geometry_type", "Point")
        .assert_json_path("data.0.srid", 4326);

    app.get(format!("{base}/datasets/{}", dataset.id))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data.id", dataset.id)
        .assert_json_path("data.source.type", "file");

    app.get(format!("{base}/imports"))
        .token(&token)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));

    Ok(())
}

#[laravel::test]
async fn the_api_queues_imports_with_the_imports_write_scope(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = support::make_user("Admin", "api-import-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-api-imports").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let source = support::make_file_datastore(
        &organization,
        "City parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        "datastores/parcels.geojson",
    )
    .await?;
    let dataset = support::make_vector_dataset(&source, "parcels", "parcels").await?;
    let target = support::make_postgis_datastore(&organization, "Warehouse").await?;

    let (_, read_only) = support::make_token(&organization, &admin, &["imports:read", "datasets:read"]).await?;
    let (_, writer) = support::make_token(&organization, &admin, &["imports:write", "datasets:read"]).await?;

    let path = format!(
        "/api/v1/organizations/{}/datasets/{}/imports",
        organization.id, dataset.id
    );

    app.post(&path)
        .token(&read_only)
        .json(json!({ "target_datastore_id": target.id }))
        .await
        .assert_forbidden();

    app.post(&path)
        .token(&writer)
        .json(json!({
            "target_datastore_id": target.id,
            "target_schema": "Data Warehouse",
            "target_table": "City Parcels",
        }))
        .await
        .assert_created()
        .assert_json_path("data.target_schema", "data_warehouse")
        .assert_json_path("data.target_table", "city_parcels")
        .assert_json_path("data.status", "pending");

    let import = Import::query()
        .filter(Import::dataset_id.eq(dataset.id))
        .first()
        .await?
        .expect("the import should be stored");
    assert_eq!(import.status, ImportStatus::Pending);

    app.get(format!(
        "/api/v1/organizations/{}/imports/{}",
        organization.id, import.id
    ))
    .token(&writer)
    .await
    .assert_forbidden();

    let (_, reader) = support::make_token(&organization, &admin, &["imports:read"]).await?;

    app.get(format!(
        "/api/v1/organizations/{}/imports/{}",
        organization.id, import.id
    ))
    .token(&reader)
    .await
    .assert_ok()
    .assert_json_path("data.id", import.id)
    .assert_json_path("data.status", "pending");

    let cancellation = format!(
        "/api/v1/organizations/{}/imports/{}/cancellations",
        organization.id, import.id
    );

    app.post(&cancellation)
        .token(&read_only)
        .json(json!({}))
        .await
        .assert_forbidden();

    app.post(&cancellation)
        .token(&writer)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_json_path("data.status", "cancelled");

    app.post(&cancellation)
        .token(&writer)
        .json(json!({}))
        .await
        .assert_unprocessable();

    let import = Import::find_or_fail(import.id).await?;
    assert_eq!(import.status, ImportStatus::Cancelled);

    Ok(())
}

#[laravel::test]
async fn the_api_requires_the_datastore_scope(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "api-scope-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-api-scope").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;
    support::make_file_datastore(
        &organization,
        "City parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        "datastores/parcels.geojson",
    )
    .await?;

    let (_, token) = support::make_token(&organization, &admin, &["organizations:read"]).await?;

    app.get(format!("/api/v1/organizations/{}/datastores", organization.id))
        .token(&token)
        .await
        .assert_forbidden();

    Ok(())
}
