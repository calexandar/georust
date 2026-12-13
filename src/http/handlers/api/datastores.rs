use laravel::http::{Created, Json, NoContent};
use laravel::model::create;
use laravel::prelude::*;
use laravel::storage;

use crate::domain::{audit, datasets};
use crate::geospatial::{PostgisCredentials, postgis};
use crate::http::api::Data;
use crate::http::guards;
use crate::http::handlers::datastores::ensure_datastore_belongs;
use crate::models::{Dataset, Datastore, DatastoreKind, DatastorePolicy, Organization, OrganizationPolicy, User};

use super::ensure_token_organization;

pub async fn index(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Json<Data<Vec<Datastore>>>> {
    guards::require_scope("datastores:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(OrganizationPolicy::view, &organization).await?;

    let datastores = Datastore::query()
        .filter(Datastore::organization_id.eq(organization.id))
        .order_by(Datastore::name)
        .get()
        .await?;

    Ok(Json(Data::new(datastores)))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
    datastore: Datastore,
) -> laravel::Result<Json<Data<Datastore>>> {
    guards::require_scope("datastores:read")?;
    ensure_token_organization(organization.id)?;
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::view, &datastore).await?;

    Ok(Json(Data::new(datastore)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreDatastore {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub host: String,
    #[validate(min_value(1), max_value(65535))]
    pub port: Option<u16>,
    #[validate(required, max_length(255))]
    pub database: String,
    #[validate(required, max_length(255))]
    pub username: String,
    #[validate(required, max_length(1024))]
    pub password: String,
    #[validate(max_length(20))]
    pub ssl_mode: Option<String>,
}

/// The API verifies the connection before it stores credentials, so a bad
/// request cannot leave a half-configured datastore behind.
pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreDatastore>,
) -> laravel::Result<Created<Data<Datastore>>> {
    guards::require_scope("datastores:write")?;
    ensure_token_organization(organization.id)?;
    user.authorize(DatastorePolicy::create, &organization).await?;

    let credentials = PostgisCredentials {
        host: form.host.trim().to_owned(),
        port: form.port.unwrap_or(5432),
        database: form.database.trim().to_owned(),
        username: form.username.trim().to_owned(),
        password: form.password,
        ssl_mode: form.ssl_mode.filter(|mode| !mode.trim().is_empty()),
    };

    let version = postgis::test(&credentials)
        .await
        .map_err(|error| laravel::abort_with(422, error.to_string()))?;

    let snapshots = postgis::discover(&credentials)
        .await
        .map_err(|error| laravel::abort_with(422, error.to_string()))?;

    let datastore = create!(Datastore {
        organization_id: organization.id,
        name: form.name.trim().to_owned(),
        kind: DatastoreKind::Postgis,
        credentials,
        last_tested_at: Some(laravel::now()),
    })
    .await?;

    datasets::sync_snapshots(&datastore, snapshots).await?;

    audit::record(
        user.id,
        Some(organization.id),
        "datastore.created",
        "datastore",
        Some(datastore.id.to_string()),
        serde_json::json!({
            "name": datastore.name,
            "kind": "postgis",
            "postgis_version": version,
            "via": "api",
        }),
    )
    .await?;

    Ok(Created(Data::new(datastore)))
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    datastore: Datastore,
) -> laravel::Result<NoContent> {
    guards::require_scope("datastores:write")?;
    ensure_token_organization(organization.id)?;
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::delete, &datastore).await?;

    audit::record(
        user.id,
        Some(organization.id),
        "datastore.deleted",
        "datastore",
        Some(datastore.id.to_string()),
        serde_json::json!({ "name": datastore.name, "kind": datastore.kind, "via": "api" }),
    )
    .await?;

    if let Some(file_path) = &datastore.file_path {
        storage::delete(file_path).await?;
    }

    datastore.delete().await?;

    Ok(NoContent)
}

pub async fn test(
    user: Authenticated<User>,
    organization: Organization,
    datastore: Datastore,
) -> laravel::Result<Json<serde_json::Value>> {
    guards::require_scope("datastores:write")?;
    ensure_token_organization(organization.id)?;
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::manage, &datastore).await?;

    let message = match datastore.kind {
        DatastoreKind::Postgis => match datastore.postgis_credentials() {
            Some(credentials) => postgis::test(credentials)
                .await
                .map(|version| format!("Connected to PostGIS {version}.")),
            None => Err(crate::geospatial::GeospatialError::Configuration {
                message: "the datastore has no PostGIS credentials".to_owned(),
            }),
        },
        DatastoreKind::File => match (&datastore.file_path, &datastore.file_format) {
            (Some(file_path), Some(file_format)) => {
                let path = datasets::absolute_file_path(file_path);

                match crate::geospatial::FileFormat::from_key(file_format) {
                    Some(format) => crate::geospatial::files::inspect(&path, format)
                        .await
                        .map(|layers| format!("File is readable ({} layers).", layers.len())),
                    None => Err(crate::geospatial::GeospatialError::InvalidDataset {
                        message: "the stored file format is not supported".to_owned(),
                    }),
                }
            }
            _ => Err(crate::geospatial::GeospatialError::MissingFile),
        },
    };

    match message {
        Ok(message) => Ok(Json(serde_json::json!({ "ok": true, "message": message }))),
        Err(error) => Ok(Json(serde_json::json!({ "ok": false, "message": error.to_string() }))),
    }
}

pub async fn discover(
    user: Authenticated<User>,
    organization: Organization,
    datastore: Datastore,
) -> laravel::Result<Json<Data<Vec<Dataset>>>> {
    guards::require_scope("datastores:write")?;
    ensure_token_organization(organization.id)?;
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::manage, &datastore).await?;

    let snapshots = datasets::inspect(&datastore)
        .await
        .map_err(|error| laravel::abort_with(422, error.to_string()))?;

    let found = datasets::sync_snapshots(&datastore, snapshots).await?;

    audit::record(
        user.id,
        Some(organization.id),
        "datastore.discovered",
        "datastore",
        Some(datastore.id.to_string()),
        serde_json::json!({ "datasets": found, "via": "api" }),
    )
    .await?;

    let datasets = Dataset::query()
        .filter(Dataset::datastore_id.eq(datastore.id))
        .order_by(Dataset::name)
        .get()
        .await?;

    Ok(Json(Data::new(datasets)))
}
