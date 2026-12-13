use std::path::PathBuf;

use laravel::db;
use laravel::model::{create, update};

use crate::geospatial::{DatasetKind, DatasetSnapshot, FileFormat, GeospatialError, files, postgis};
use crate::models::{Dataset, Datastore, DatastoreKind};

/// Resolves a stored file to an absolute path so GDAL runs from any working
/// directory.
pub fn absolute_file_path(relative: &str) -> PathBuf {
    let path = laravel::config().app.storage_path("app/private").join(relative);
    std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(relative))
}

pub async fn sync_snapshots(datastore: &Datastore, snapshots: Vec<DatasetSnapshot>) -> laravel::Result<usize> {
    let mut synced = 0;

    for snapshot in snapshots {
        let existing = Dataset::query()
            .filter(Dataset::datastore_id.eq(datastore.id))
            .filter(Dataset::name.eq(&snapshot.name))
            .first()
            .await?;

        match existing {
            Some(mut dataset) => {
                update!(dataset {
                    kind: snapshot.kind,
                    source: db::Json(snapshot.source.clone()),
                    geometry_type: snapshot.geometry_type.clone(),
                    feature_count: snapshot.feature_count,
                    srid: snapshot.srid,
                    crs_wkt: snapshot.crs_wkt.clone(),
                    extent: snapshot.extent.map(db::Json),
                    attributes: db::Json(snapshot.attributes.clone()),
                    raster: snapshot.raster.clone().map(db::Json),
                })
                .await?;
            }
            None => {
                create!(Dataset {
                    datastore_id: datastore.id,
                    name: snapshot.name.clone(),
                    kind: snapshot.kind,
                    source: db::Json(snapshot.source.clone()),
                    geometry_type: snapshot.geometry_type.clone(),
                    feature_count: snapshot.feature_count,
                    srid: snapshot.srid,
                    crs_wkt: snapshot.crs_wkt.clone(),
                    extent: snapshot.extent.map(db::Json),
                    attributes: db::Json(snapshot.attributes.clone()),
                    raster: snapshot.raster.clone().map(db::Json),
                })
                .await?;
            }
        }

        synced += 1;
    }

    Ok(synced)
}

/// Reads metadata from a PostGIS datastore or a stored file without loading
/// features into memory.
pub async fn inspect(datastore: &Datastore) -> Result<Vec<DatasetSnapshot>, GeospatialError> {
    match datastore.kind {
        DatastoreKind::Postgis => {
            let credentials = datastore
                .postgis_credentials()
                .ok_or_else(|| GeospatialError::Configuration {
                    message: "the datastore has no PostGIS credentials".to_owned(),
                })?;

            postgis::discover(credentials).await
        }
        DatastoreKind::File => {
            let file_path = datastore.file_path.as_deref().ok_or(GeospatialError::MissingFile)?;
            let format = datastore.file_format.as_deref().and_then(FileFormat::from_key).ok_or(
                GeospatialError::InvalidDataset {
                    message: "the stored file format is not supported".to_owned(),
                },
            )?;

            let path = absolute_file_path(file_path);
            if !path.exists() {
                return Err(GeospatialError::MissingFile);
            }

            files::inspect(&path, format).await
        }
    }
}

pub fn kind_for_format(format: FileFormat) -> DatasetKind {
    format.kind()
}

/// Maps a validated upload extension to the name stored on disk.
pub fn storage_extension(format: FileFormat, client_name: &str) -> &'static str {
    match file_extension(client_name).as_deref() {
        Some("zip") => "zip",
        Some("json") => "json",
        _ => format.storage_extension(),
    }
}

pub fn file_format_from_name(name: &str) -> Option<FileFormat> {
    FileFormat::from_file_name(name)
}

pub fn file_extension(name: &str) -> Option<String> {
    std::path::Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
}
