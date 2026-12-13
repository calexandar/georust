use laravel::http::UploadedFile;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::storage;
use laravel::validation::invalid;

use crate::domain::{audit, datasets};
use crate::geospatial::{PostgisCredentials, files, postgis};
use crate::models::{
    Dataset, Datastore, DatastoreKind, DatastorePolicy, Import, Organization, OrganizationPolicy, User,
};

pub async fn index(user: Authenticated<User>, organization: Organization) -> laravel::Result<Page> {
    user.authorize(OrganizationPolicy::view, &organization).await?;

    let datastores = Datastore::query()
        .filter(Datastore::organization_id.eq(organization.id))
        .order_by(Datastore::name)
        .get()
        .await?;

    let can_manage = user.can(DatastorePolicy::create, &organization).await?;

    Ok(inertia::render(
        "datastores/Index",
        props! { organization, datastores, can_manage },
    ))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
    datastore: Datastore,
) -> laravel::Result<Page> {
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::view, &datastore).await?;

    let datasets = Dataset::query()
        .filter(Dataset::datastore_id.eq(datastore.id))
        .order_by(Dataset::name)
        .get()
        .await?;

    let imports = Import::query()
        .filter(Import::target_datastore_id.eq(datastore.id))
        .order_by(Import::id.desc())
        .get()
        .await?;

    let can_manage = user.can(DatastorePolicy::manage, &datastore).await?;

    Ok(inertia::render(
        "datastores/Show",
        props! { organization, datastore, datasets, imports, can_manage },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StorePostgisDatastore {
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

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StorePostgisDatastore>,
) -> laravel::Result<Redirect> {
    user.authorize(DatastorePolicy::create, &organization).await?;
    ensure_unique_name(organization.id, &form.name, None).await?;

    let credentials = PostgisCredentials {
        host: form.host.trim().to_owned(),
        port: form.port.unwrap_or(5432),
        database: form.database.trim().to_owned(),
        username: form.username.trim().to_owned(),
        password: form.password,
        ssl_mode: form.ssl_mode.filter(|mode| !mode.trim().is_empty()),
    };

    let mut datastore = create!(Datastore {
        organization_id: organization.id,
        name: form.name.trim().to_owned(),
        kind: DatastoreKind::Postgis,
        credentials: credentials.clone(),
    })
    .await?;

    audit::record(
        user.id,
        Some(organization.id),
        "datastore.created",
        "datastore",
        Some(datastore.id.to_string()),
        serde_json::json!({ "name": datastore.name, "kind": "postgis" }),
    )
    .await?;

    match postgis::test(&credentials).await {
        Ok(version) => match postgis::discover(&credentials).await {
            Ok(snapshots) => {
                let found = datasets::sync_snapshots(&datastore, snapshots).await?;
                update!(datastore {
                    last_tested_at: Some(laravel::now()),
                    last_error: None::<String>,
                })
                .await?;

                inertia::flash(
                    "toast",
                    format!("Connected to PostGIS {version} and discovered {found} datasets."),
                )?;
            }
            Err(error) => record_failure(&mut datastore, &error.to_string()).await?,
        },
        Err(error) => record_failure(&mut datastore, &error.to_string()).await?,
    }

    Ok(Redirect::to(datastore_path(&organization, &datastore)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreFileDatastore {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(
        required,
        extensions("geojson", "json", "gpkg", "shp", "zip", "tif", "tiff"),
        max_kilobytes(512_000)
    )]
    pub file: UploadedFile,
}

pub async fn store_file(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreFileDatastore>,
) -> laravel::Result<Redirect> {
    user.authorize(DatastorePolicy::create, &organization).await?;
    ensure_unique_name(organization.id, &form.name, None).await?;

    let client_name = form.file.client_name().to_owned();
    let Some(format) = datasets::file_format_from_name(&client_name) else {
        invalid!(file => "Upload a GeoJSON, GeoPackage, Shapefile, or GeoTIFF file.");
    };

    let mut datastore = create!(Datastore {
        organization_id: organization.id,
        name: form.name.trim().to_owned(),
        kind: DatastoreKind::File,
    })
    .await?;

    let extension = datasets::storage_extension(format, &client_name);
    let file_path = form
        .file
        .store_as("datastores", format!("{}.{}", datastore.id, extension))
        .await?;

    update!(datastore {
        file_path: Some(file_path.clone()),
        file_name: Some(client_name.clone()),
        file_format: Some(format.as_str().to_owned()),
    })
    .await?;

    audit::record(
        user.id,
        Some(organization.id),
        "datastore.created",
        "datastore",
        Some(datastore.id.to_string()),
        serde_json::json!({ "name": datastore.name, "kind": "file", "file_name": client_name, "format": format.as_str() }),
    )
    .await?;

    match files::inspect(&datasets::absolute_file_path(&file_path), format).await {
        Ok(snapshots) => {
            let found = datasets::sync_snapshots(&datastore, snapshots).await?;

            inertia::flash("toast", format!("Inspected {found} layers in {client_name}."))?;
        }
        Err(error) => record_failure(&mut datastore, &error.to_string()).await?,
    }

    Ok(Redirect::to(datastore_path(&organization, &datastore)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateDatastore {
    #[validate(required, max_length(120))]
    pub name: String,
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut datastore: Datastore,
    Valid(form): Valid<UpdateDatastore>,
) -> laravel::Result<Redirect> {
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::update, &datastore).await?;
    ensure_unique_name(organization.id, &form.name, Some(datastore.id)).await?;

    update!(datastore {
        name: form.name.trim().to_owned(),
    })
    .await?;

    audit::record(
        user.id,
        Some(organization.id),
        "datastore.updated",
        "datastore",
        Some(datastore.id.to_string()),
        serde_json::json!({ "name": datastore.name }),
    )
    .await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    datastore: Datastore,
) -> laravel::Result<Redirect> {
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::delete, &datastore).await?;

    audit::record(
        user.id,
        Some(organization.id),
        "datastore.deleted",
        "datastore",
        Some(datastore.id.to_string()),
        serde_json::json!({ "name": datastore.name, "kind": datastore.kind }),
    )
    .await?;

    if let Some(file_path) = &datastore.file_path {
        storage::delete(file_path).await?;
    }

    datastore.delete().await?;

    Ok(Redirect::to(format!("/organizations/{}/datastores", organization.id)))
}

pub async fn record_failure(datastore: &mut Datastore, message: &str) -> laravel::Result<()> {
    update!(datastore {
        last_error: Some(message.to_owned()),
    })
    .await?;

    inertia::flash("error", message)
}

async fn ensure_unique_name(organization_id: u64, name: &str, ignoring: Option<u64>) -> laravel::Result<()> {
    let mut query = Datastore::query()
        .filter(Datastore::organization_id.eq(organization_id))
        .filter(Datastore::name.eq(name.trim()));

    if let Some(ignoring) = ignoring {
        query = query.filter(Datastore::id.ne(ignoring));
    }

    if query.exists().await? {
        invalid!(name => "A datastore with this name already exists in this organization.");
    }

    Ok(())
}

pub fn datastore_path(organization: &Organization, datastore: &Datastore) -> String {
    format!("/organizations/{}/datastores/{}", organization.id, datastore.id)
}

pub fn ensure_datastore_belongs(organization: &Organization, datastore: &Datastore) -> laravel::Result<()> {
    if datastore.organization_id == organization.id {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}
