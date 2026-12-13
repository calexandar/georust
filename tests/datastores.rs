use app::geospatial::{DatasetKind, DatasetSource, PostgisCredentials};
use app::models::{Dataset, Datastore, DatastoreKind, Role};
use laravel::http::client::Attachment;
use laravel::process;
use laravel::storage;
use laravel::testing::prelude::*;

mod support;

#[test]
fn credentials_debug_output_redacts_the_password() {
    let credentials = PostgisCredentials {
        host: "127.0.0.1".to_owned(),
        port: 5432,
        database: "laravel".to_owned(),
        username: "postgres".to_owned(),
        password: "unforgettable-secret".to_owned(),
        ssl_mode: None,
    };

    let rendered = format!("{credentials:?}");
    assert!(rendered.contains("[redacted]"));
    assert!(!rendered.contains("unforgettable-secret"));
}

const PLACES_JSON: &str = r#"{
    "driverShortName": "GeoJSON",
    "layers": [
        {
            "name": "places",
            "featureCount": 12,
            "geometryFields": [
                {
                    "type": "Point",
                    "extent": [-123.0, 45.0, -122.0, 46.0],
                    "coordinateSystem": {
                        "wkt": "GEOGCRS[\"WGS 84\"]",
                        "projjson": { "id": { "authority": "EPSG", "code": 4326 } }
                    }
                }
            ],
            "fields": [
                { "name": "name", "type": "String", "nullable": true },
                { "name": "population", "type": "Integer", "nullable": false }
            ]
        }
    ]
}"#;

#[laravel::test]
async fn failed_postgis_connections_are_reported_without_leaking_credentials(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "datastore-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-datastores").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let path = format!("/organizations/{}/datastores", organization.id);
    let response = app
        .post(&path)
        .acting_as(&admin)
        .from(&path)
        .form([
            ("name", "Unreachable"),
            ("host", "127.0.0.1"),
            ("port", "1"),
            ("database", "laravel"),
            ("username", "postgres"),
            ("password", "very-secret-password"),
            ("ssl_mode", "disable"),
        ])
        .await;

    response.assert_redirect_contains("/datastores/");

    let datastore = Datastore::query()
        .filter(Datastore::organization_id.eq(organization.id))
        .filter(Datastore::name.eq("Unreachable"))
        .first()
        .await?
        .expect("the datastore should be stored even when the connection fails");

    assert_eq!(datastore.kind, DatastoreKind::Postgis);
    assert!(datastore.credentials.is_some());

    let error = datastore
        .last_error
        .as_deref()
        .expect("a failed connection should be recorded");
    assert!(error.contains("Could not reach PostGIS"), "unexpected error: {error}");
    assert!(!error.contains("very-secret-password"));

    let serialized = serde_json::to_string(&datastore)?;
    assert!(!serialized.contains("very-secret-password"));
    assert!(!serialized.contains("credentials"));

    app.assert_database_missing("datastores", json!({ "credentials": "very-secret-password" }))
        .await;

    Ok(())
}

#[laravel::test]
async fn uploaded_files_are_inspected_into_datasets(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let processes = process::fake().with("*ogrinfo*", PLACES_JSON);

    let admin = support::make_user("Admin", "upload-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-uploads").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let path = format!("/organizations/{}/datastores/files", organization.id);
    app.post(&path)
        .acting_as(&admin)
        .from(&path)
        .attach(
            "file",
            Attachment::from_data(
                br#"{"type":"FeatureCollection","features":[]}"#.to_vec(),
                "places.geojson",
            ),
        )
        .form([("name", "Uploaded places")])
        .await
        .assert_redirect_contains("/datastores/");

    let datastore = Datastore::query()
        .filter(Datastore::organization_id.eq(organization.id))
        .filter(Datastore::name.eq("Uploaded places"))
        .first()
        .await?
        .expect("the file datastore should be stored");

    assert_eq!(datastore.kind, DatastoreKind::File);
    assert_eq!(datastore.file_name.as_deref(), Some("places.geojson"));
    assert_eq!(datastore.file_format.as_deref(), Some("geojson"));
    assert!(datastore.file_path.is_some());
    assert_eq!(datastore.last_error, None);

    let dataset = Dataset::query()
        .filter(Dataset::datastore_id.eq(datastore.id))
        .first()
        .await?
        .expect("the uploaded layer should be discovered");

    assert_eq!(dataset.name, "places");
    assert_eq!(dataset.kind, DatasetKind::Vector);
    assert_eq!(
        dataset.source.0,
        DatasetSource::File {
            layer: Some("places".to_owned())
        }
    );
    assert_eq!(dataset.geometry_type.as_deref(), Some("Point"));
    assert_eq!(dataset.feature_count, Some(12));
    assert_eq!(dataset.srid, Some(4326));
    assert_eq!(dataset.crs_wkt.as_deref(), Some("GEOGCRS[\"WGS 84\"]"));
    assert_eq!(
        dataset.extent.as_ref().map(|extent| extent.0),
        Some([-123.0, 45.0, -122.0, 46.0])
    );
    assert_eq!(dataset.attributes.0.len(), 2);
    assert_eq!(dataset.attributes.0[0].name, "name");
    assert_eq!(dataset.attributes.0[1].nullable, Some(false));

    processes.assert_ran_where(|process| {
        process.program() == "ogrinfo"
            && process
                .arguments()
                .iter()
                .any(|argument| argument.to_string_lossy() == "-json")
    });

    Ok(())
}

#[laravel::test]
async fn failed_inspection_keeps_the_file_and_records_the_error(app: Application) -> laravel::Result<()> {
    let _disk = storage::fake("local")?;
    let _processes = process::fake().with(
        "*ogrinfo*",
        process::result()
            .error_output("Unable to open datasource places.geojson")
            .exit_code(1),
    );

    let admin = support::make_user("Admin", "broken-upload@example.com").await?;
    let organization = support::make_organization("Alpha", "broken-uploads").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let path = format!("/organizations/{}/datastores/files", organization.id);
    app.post(&path)
        .acting_as(&admin)
        .from(&path)
        .attach("file", Attachment::from_data(b"not geojson".to_vec(), "places.geojson"))
        .form([("name", "Broken places")])
        .await
        .assert_redirect_contains("/datastores/");

    let datastore = Datastore::query()
        .filter(Datastore::organization_id.eq(organization.id))
        .filter(Datastore::name.eq("Broken places"))
        .first()
        .await?
        .expect("the datastore should be kept so the user can retry");

    assert!(datastore.file_path.is_some());
    let error = datastore
        .last_error
        .as_deref()
        .expect("the inspection failure should be recorded");
    assert!(error.contains("Unable to open datasource"));

    let datasets = Dataset::query()
        .filter(Dataset::datastore_id.eq(datastore.id))
        .count()
        .await?;
    assert_eq!(datasets, 0);

    Ok(())
}

#[laravel::test]
async fn members_can_view_but_not_manage_datastores(app: Application) -> laravel::Result<()> {
    let member = support::make_user("Member", "datastore-member@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-members").await?;
    support::add_member(&organization, &member, Role::Member).await?;

    let base = format!("/organizations/{}", organization.id);

    app.get(format!("{base}/datastores"))
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("datastores/Index")
        .equals("can_manage", false);

    app.post(format!("{base}/datastores"))
        .acting_as(&member)
        .form([
            ("name", "Forbidden"),
            ("host", "127.0.0.1"),
            ("database", "laravel"),
            ("username", "postgres"),
            ("password", "secret"),
        ])
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn datastores_must_belong_to_the_organization_in_the_url(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "datastore-owner@example.com").await?;
    let own_organization = support::make_organization("Alpha", "alpha-own").await?;
    support::add_member(&own_organization, &owner, Role::Owner).await?;

    let other_organization = support::make_organization("Beta", "beta-other").await?;
    let other_datastore = support::make_file_datastore(
        &other_organization,
        "Other parcels",
        "parcels.geojson",
        app::geospatial::FileFormat::GeoJson,
        "datastores/other.geojson",
    )
    .await?;

    let path = format!(
        "/organizations/{}/datastores/{}",
        own_organization.id, other_datastore.id
    );

    app.get(&path).acting_as(&owner).await.assert_not_found();
    app.delete(&path).acting_as(&owner).await.assert_not_found();

    Ok(())
}
