use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;

use crate::domain::datasets;
use crate::geospatial::{GeospatialError, files, postgis};
use crate::http::handlers::datastores::ensure_datastore_belongs;
use crate::models::{Datastore, DatastoreKind, DatastorePolicy, Organization, User};

/// Re-checks a datastore's connection. For file datastores this reopens the
/// stored file with GDAL, which confirms it is still readable.
pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    mut datastore: Datastore,
) -> laravel::Result<Redirect> {
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::manage, &datastore).await?;

    let result = match datastore.kind {
        DatastoreKind::Postgis => match datastore.postgis_credentials() {
            Some(credentials) => postgis::test(credentials)
                .await
                .map(|version| format!("Connected to PostGIS {version}.")),
            None => Err(GeospatialError::Configuration {
                message: "the datastore has no PostGIS credentials".to_owned(),
            }),
        },
        DatastoreKind::File => match (&datastore.file_path, &datastore.file_format) {
            (Some(file_path), Some(file_format)) => {
                let path = datasets::absolute_file_path(file_path);

                match geospatial_file_format(file_format) {
                    Some(format) => files::inspect(&path, format)
                        .await
                        .map(|layers| format!("File is readable ({} layers).", layers.len())),
                    None => Err(GeospatialError::InvalidDataset {
                        message: "the stored file format is not supported".to_owned(),
                    }),
                }
            }
            _ => Err(GeospatialError::MissingFile),
        },
    };

    match result {
        Ok(message) => {
            update!(datastore {
                last_tested_at: Some(laravel::now()),
                last_error: None::<String>,
            })
            .await?;

            inertia::flash("toast", message)?;
        }
        Err(error) => {
            crate::http::handlers::datastores::record_failure(&mut datastore, &error.to_string()).await?;
        }
    }

    Ok(Redirect::back())
}

fn geospatial_file_format(format: &str) -> Option<crate::geospatial::FileFormat> {
    crate::geospatial::FileFormat::from_key(format)
}
