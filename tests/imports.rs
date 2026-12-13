use std::time::{SystemTime, UNIX_EPOCH};

use app::geospatial::FileFormat;
use app::jobs::RunImport;
use app::models::{Import, ImportStatus, Role};
use laravel::process;
use laravel::queue;
use laravel::testing::prelude::*;

mod support;

#[laravel::test]
async fn creating_an_import_normalizes_the_target_and_queues_the_job(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let admin = support::make_user("Admin", "import-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-imports").await?;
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

    let path = format!("/organizations/{}/datasets/{}/imports", organization.id, dataset.id);

    let response = app
        .post(&path)
        .acting_as(&admin)
        .from(&path)
        .form([
            ("target_datastore_id", target.id.to_string()),
            ("target_schema", "Data Warehouse".to_string()),
            ("target_table", "City Parcels 2026".to_string()),
        ])
        .await;

    response.assert_redirect_contains(&format!("/datasets/{}", dataset.id));

    let import = Import::query()
        .filter(Import::dataset_id.eq(dataset.id))
        .first()
        .await?
        .expect("the import should be stored");

    assert_eq!(import.status, ImportStatus::Pending);
    assert_eq!(import.target_datastore_id, target.id);
    assert_eq!(import.target_schema, "data_warehouse");
    assert_eq!(import.target_table, "city_parcels_2026");
    assert_eq!(import.progress, 0);

    queue.assert_pushed_where::<RunImport>(|job| job.import_id == import.id);

    app.post(&path)
        .acting_as(&admin)
        .from(&path)
        .form([
            ("target_datastore_id", target.id.to_string()),
            ("target_schema", "data_warehouse".to_string()),
            ("target_table", "city_parcels_2026".to_string()),
        ])
        .await
        .assert_invalid(&["target_datastore_id"]);

    queue.assert_pushed_times::<RunImport>(1);

    Ok(())
}

#[laravel::test]
async fn raster_datasets_cannot_be_imported(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let admin = support::make_user("Admin", "import-raster@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-raster-imports").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let source = support::make_file_datastore(
        &organization,
        "Elevation",
        "elevation.tif",
        FileFormat::GeoTiff,
        "datastores/elevation.tif",
    )
    .await?;
    let dataset = support::make_raster_dataset(&source, "elevation").await?;
    let target = support::make_postgis_datastore(&organization, "Warehouse").await?;

    let path = format!("/organizations/{}/datasets/{}/imports", organization.id, dataset.id);

    app.post(&path)
        .acting_as(&admin)
        .from(&path)
        .form([
            ("target_datastore_id", target.id.to_string()),
            ("target_schema", "public".to_string()),
            ("target_table", "elevation".to_string()),
        ])
        .await
        .assert_invalid(&["target_datastore_id"]);

    Ok(())
}

#[laravel::test]
async fn active_imports_can_be_cancelled(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "import-cancel@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-cancel").await?;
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
    let import = support::make_pending_import(&dataset, &target).await?;

    app.post(format!(
        "/organizations/{}/imports/{}/cancellations",
        organization.id, import.id
    ))
    .acting_as(&admin)
    .await
    .assert_redirect_contains(&format!("/datasets/{}", dataset.id));

    let import = Import::find_or_fail(import.id).await?;
    assert_eq!(import.status, ImportStatus::Cancelled);
    assert!(import.finished_at.is_some());

    app.post(format!(
        "/organizations/{}/imports/{}/cancellations",
        organization.id, import.id
    ))
    .acting_as(&admin)
    .await
    .assert_invalid(&["import"]);

    Ok(())
}

#[laravel::test]
async fn cancelled_imports_are_not_run_again(app: Application) -> laravel::Result<()> {
    let processes = process::fake().prevent_stray_processes();

    let admin = support::make_user("Admin", "import-guard@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-guard").await?;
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
    let import = support::make_pending_import(&dataset, &target).await?;

    app.post(format!(
        "/organizations/{}/imports/{}/cancellations",
        organization.id, import.id
    ))
    .acting_as(&admin)
    .await
    .assert_redirect();

    app.job(RunImport { import_id: import.id }).await.assert_succeeded();

    processes.assert_nothing_ran();

    let import = Import::find_or_fail(import.id).await?;
    assert_eq!(import.status, ImportStatus::Cancelled);
    assert_eq!(import.progress, 0);

    Ok(())
}

#[laravel::test]
async fn importing_a_file_runs_ogr2ogr_and_records_success(app: Application) -> laravel::Result<()> {
    let processes = process::fake().with("*ogr2ogr*", process::result().output("0...10...50...100\n"));

    let admin = support::make_user("Admin", "import-run@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-run").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let storage = laravel::config().app.storage_path("app/private");
    std::fs::create_dir_all(storage.join("datastores"))?;
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let relative = format!("datastores/import-{unique}.geojson");
    let absolute = storage.join(&relative);
    std::fs::write(&absolute, br#"{"type":"FeatureCollection","features":[]}"#)?;

    let source = support::make_file_datastore(
        &organization,
        "City parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        &relative,
    )
    .await?;
    let dataset = support::make_vector_dataset(&source, "parcels", "parcels").await?;
    let target = support::make_postgis_datastore(&organization, "Warehouse").await?;
    let import = support::make_pending_import(&dataset, &target).await?;

    app.job(RunImport { import_id: import.id }).await.assert_succeeded();

    let _ = std::fs::remove_file(&absolute);

    let import = Import::find_or_fail(import.id).await?;
    assert_eq!(import.status, ImportStatus::Succeeded);
    assert_eq!(import.progress, 100);
    assert_eq!(import.error, None);
    assert!(import.started_at.is_some());
    assert!(import.finished_at.is_some());

    processes.assert_ran_where(|process| {
        process.program() == "ogr2ogr"
            && process.env("PGPASSWORD") == Some(std::ffi::OsStr::new("postgres-secret"))
            && process
                .arguments()
                .iter()
                .any(|argument| argument.to_string_lossy() == "-overwrite")
            && process
                .arguments()
                .iter()
                .any(|argument| argument.to_string_lossy() == "-progress")
    });

    Ok(())
}

#[laravel::test]
async fn failed_imports_record_the_tool_error(app: Application) -> laravel::Result<()> {
    let _processes = process::fake().with(
        "*ogr2ogr*",
        process::result()
            .error_output("ERROR 1: Unable to open datasource")
            .exit_code(1),
    );

    let admin = support::make_user("Admin", "import-fail@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-fail").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let storage = laravel::config().app.storage_path("app/private");
    std::fs::create_dir_all(storage.join("datastores"))?;
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let relative = format!("datastores/fail-{unique}.geojson");
    let absolute = storage.join(&relative);
    std::fs::write(&absolute, br#"{"type":"FeatureCollection","features":[]}"#)?;

    let source = support::make_file_datastore(
        &organization,
        "Broken parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        &relative,
    )
    .await?;
    let dataset = support::make_vector_dataset(&source, "parcels", "parcels").await?;
    let target = support::make_postgis_datastore(&organization, "Warehouse").await?;
    let import = support::make_pending_import(&dataset, &target).await?;

    app.job(RunImport { import_id: import.id }).await.assert_succeeded();

    let _ = std::fs::remove_file(&absolute);

    let import = Import::find_or_fail(import.id).await?;
    assert_eq!(import.status, ImportStatus::Failed);
    let error = import.error.as_deref().expect("the failure should be kept");
    assert!(error.contains("Unable to open datasource"));
    assert!(!error.contains("postgres-secret"));

    Ok(())
}

#[laravel::test]
async fn source_files_are_required_for_imports(app: Application) -> laravel::Result<()> {
    let processes = process::fake().prevent_stray_processes();

    let organization = support::make_organization("Alpha", "alpha-missing").await?;
    let source = support::make_file_datastore(
        &organization,
        "Missing parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        "datastores/does-not-exist.geojson",
    )
    .await?;
    let dataset = support::make_vector_dataset(&source, "parcels", "parcels").await?;
    let target = support::make_postgis_datastore(&organization, "Warehouse").await?;
    let import = support::make_pending_import(&dataset, &target).await?;

    app.job(RunImport { import_id: import.id }).await.assert_succeeded();

    processes.assert_nothing_ran();

    let import = Import::find_or_fail(import.id).await?;
    assert_eq!(import.status, ImportStatus::Failed);
    assert_eq!(import.error.as_deref(), Some("The source file is no longer available."));

    Ok(())
}
