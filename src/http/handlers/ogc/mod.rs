pub mod collections;
pub mod items;
pub mod landing;
pub mod tiles;

use georust_geometry::{Crs, Transformer, validate};
use georust_postgis::{CRS84_SRID, FeatureRecord, FeatureSource};
use laravel::http::Json;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::domain::layers as layer_domain;
use crate::domain::styles as style_domain;
use crate::geospatial::{DatasetKind, DatasetSource, PostgisCredentials};
use crate::models::{Dataset, Datastore, Layer, Style};
use crate::ogc::CollectionMetadata;

/// A published layer together with the source details the data plane needs
/// and the reusable styles bound to it.
pub struct PublishedCollection {
    pub layer: Layer,
    pub dataset: Dataset,
    pub credentials: PostgisCredentials,
    pub feature_source: FeatureSource,
    pub styles: Vec<Style>,
}

impl PublishedCollection {
    pub fn metadata(&self) -> CollectionMetadata {
        let native_srid = self.dataset.srid.or(self.layer.native_srid);
        let extent = if native_srid.unwrap_or(CRS84_SRID) == CRS84_SRID {
            self.layer
                .bounds
                .as_ref()
                .map(|bounds| bounds.0)
                .or_else(|| self.dataset.extent.as_ref().map(|extent| extent.0))
        } else {
            None
        };

        CollectionMetadata {
            id: self.layer.public_id.to_string(),
            title: self.layer.title.clone(),
            description: self.layer.abstract_text.clone(),
            keywords: self.layer.keywords.0.clone(),
            extent,
            storage_srid: native_srid,
        }
    }

    pub fn default_limit(&self) -> i32 {
        self.layer.default_limit.max(1)
    }

    pub fn max_limit(&self) -> i32 {
        self.layer.max_limit.max(self.default_limit())
    }
}

pub async fn published_collections() -> laravel::Result<Vec<PublishedCollection>> {
    let layers = layer_domain::public_layers().await?;
    let mut collections = Vec::with_capacity(layers.len());

    for layer in layers {
        if let Some(collection) = resolve(layer).await? {
            collections.push(collection);
        }
    }

    Ok(collections)
}

pub async fn published_collection(public_id: laravel::str::Uuid) -> laravel::Result<Option<PublishedCollection>> {
    let Some(layer) = layer_domain::public_by_public_id(public_id).await? else {
        return Ok(None);
    };

    resolve(layer).await
}

async fn resolve(layer: Layer) -> laravel::Result<Option<PublishedCollection>> {
    let Some(dataset) = Dataset::find(layer.dataset_id).await? else {
        return Ok(None);
    };

    if dataset.kind != DatasetKind::Vector {
        return Ok(None);
    }

    let DatasetSource::Postgis {
        schema,
        table,
        geometry_column,
        id_column,
    } = &dataset.source.0
    else {
        return Ok(None);
    };

    let Some(id_column) = id_column else {
        return Ok(None);
    };

    let Some(datastore) = Datastore::find(dataset.datastore_id).await? else {
        return Ok(None);
    };

    let Some(credentials) = datastore.postgis_credentials().cloned() else {
        return Ok(None);
    };

    let storage_srid = dataset.srid.or(layer.native_srid).unwrap_or(CRS84_SRID);
    let Ok(feature_source) = FeatureSource::new(
        schema,
        table,
        geometry_column,
        id_column,
        &layer.exposed_attributes.0,
        storage_srid,
    ) else {
        return Ok(None);
    };

    let styles = style_domain::layer_styles(&layer).await?;

    Ok(Some(PublishedCollection {
        layer,
        dataset,
        credentials,
        feature_source,
        styles,
    }))
}

pub fn json_response(value: Value) -> Response {
    Json(value).into_response()
}

pub fn geojson_response(value: Value, crs: Crs) -> Response {
    Json(value)
        .into_response()
        .with_header("content-type", "application/geo+json")
        .with_header("content-crs", format!("<{}>", crs.uri()))
}

/// Validate stored geometry and express page records in the requested CRS.
///
/// Invalid geometry is a source-data defect, not a request error: it is logged
/// with the feature id and answered with a `NoApplicableCode` response. This
/// keeps invalid coordinates from being serialized silently.
pub fn prepare_records(records: &mut [FeatureRecord], crs: Crs) -> Result<(), Response> {
    for record in records.iter() {
        let Some(geometry) = record.geometry.as_ref() else {
            continue;
        };

        if let Err(error) = validate(geometry) {
            tracing::error!(feature = %record.id, error = %error, "OGC feature geometry is invalid");
            return Err(server_error());
        }
    }

    if crs == Crs::Crs84 {
        return Ok(());
    }

    let transformer = match Transformer::new(Crs::Crs84, crs) {
        Ok(transformer) => transformer,
        Err(error) => {
            tracing::error!(error = %error, "OGC output CRS could not be initialized");
            return Err(server_error());
        }
    };

    for record in records.iter_mut() {
        let Some(geometry) = record.geometry.as_mut() else {
            continue;
        };

        if let Err(error) = transformer.transform_geometry_to_authority_in_place(geometry) {
            tracing::error!(feature = %record.id, error = %error, "OGC feature geometry transform failed");
            return Err(server_error());
        }
    }

    Ok(())
}

pub fn invalid_parameter(description: impl Into<String>) -> Response {
    error_response(StatusCode::BAD_REQUEST, "InvalidParameterValue", description.into())
}

pub fn not_found(description: impl Into<String>) -> Response {
    error_response(StatusCode::NOT_FOUND, "NotFound", description.into())
}

pub fn server_error() -> Response {
    error_response(
        StatusCode::INTERNAL_SERVER_ERROR,
        "NoApplicableCode",
        "The feature data could not be served.".to_owned(),
    )
}

fn error_response(status: StatusCode, code: &str, description: String) -> Response {
    Json(json!({ "code": code, "description": description }))
        .into_response()
        .with_status(status)
}
