pub mod collections;
pub mod items;
pub mod landing;
pub mod tiles;

use std::path::PathBuf;

use georust_geometry::{Crs, Transformer, validate};
use georust_postgis::{CRS84_SRID, FeatureRecord, FeatureSource};
use georust_raster::{RasterLayout, Resampling};
use laravel::http::Json;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::domain::datasets as dataset_domain;
use crate::domain::layers as layer_domain;
use crate::domain::styles as style_domain;
use crate::geospatial::{DatasetKind, DatasetSource, PostgisCredentials, RasterInfo};
use crate::models::{Dataset, Datastore, DatastoreKind, Layer, Style};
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

/// A published raster layer together with the bounded grid metadata and the
/// file path the raster data plane reads.
pub struct PublishedRaster {
    pub layer: Layer,
    pub dataset: Dataset,
    pub path: PathBuf,
    pub raster: RasterInfo,
    pub layout: RasterLayout,
    pub crs: Crs,
}

impl PublishedRaster {
    /// The native raster extent derived from the geotransform.
    pub fn grid_extent(&self) -> Option<[f64; 4]> {
        self.layout.extent().ok()
    }

    /// The layer's advertised extent, falling back to the grid extent. The
    /// bounds are in the raster's native CRS x/y order.
    pub fn display_extent(&self) -> Option<[f64; 4]> {
        self.layer
            .bounds
            .as_ref()
            .map(|bounds| bounds.0)
            .or_else(|| self.grid_extent())
    }

    /// Express the raster extent in another supported CRS, e.g. CRS84 for
    /// capabilities documents.
    pub fn extent_in(&self, target: Crs) -> Option<[f64; 4]> {
        let extent = self.grid_extent()?;

        if self.crs.srid() == target.srid() {
            return Some(extent);
        }

        let bbox = georust_geometry::BoundingBox::new(extent[0], extent[1], extent[2], extent[3]).ok()?;
        let transformed = Transformer::new(self.crs, target)
            .ok()?
            .transform_bounding_box(&bbox)
            .ok()?;
        Some([
            transformed.min_x,
            transformed.min_y,
            transformed.max_x,
            transformed.max_y,
        ])
    }

    pub fn default_band(&self) -> Option<u32> {
        self.raster.bands.first().map(|band| band.index)
    }

    pub fn band_nodata(&self, band: u32) -> Option<f64> {
        self.raster
            .bands
            .iter()
            .find(|candidate| candidate.index == band)
            .and_then(|candidate| candidate.nodata)
    }

    /// Nearest-neighbor resampling preserves categorical integer bands;
    /// continuous floating-point bands default to bilinear.
    pub fn default_resampling(&self, band: u32) -> Resampling {
        let floating = self
            .raster
            .bands
            .iter()
            .find(|candidate| candidate.index == band)
            .is_some_and(|candidate| candidate.data_type.to_ascii_lowercase().contains("float"));

        if floating {
            Resampling::Bilinear
        } else {
            Resampling::Nearest
        }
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

pub async fn published_rasters() -> laravel::Result<Vec<PublishedRaster>> {
    let layers = layer_domain::public_layers().await?;
    let mut rasters = Vec::with_capacity(layers.len());

    for layer in layers {
        if let Some(raster) = resolve_raster(layer).await? {
            rasters.push(raster);
        }
    }

    Ok(rasters)
}

pub async fn published_raster(public_id: laravel::str::Uuid) -> laravel::Result<Option<PublishedRaster>> {
    let Some(layer) = layer_domain::public_by_public_id(public_id).await? else {
        return Ok(None);
    };

    resolve_raster(layer).await
}

async fn resolve_raster(layer: Layer) -> laravel::Result<Option<PublishedRaster>> {
    let Some(dataset) = Dataset::find(layer.dataset_id).await? else {
        return Ok(None);
    };

    if dataset.kind != DatasetKind::Raster {
        return Ok(None);
    }

    if !matches!(dataset.source.0, DatasetSource::File { .. }) {
        return Ok(None);
    }

    let Some(raster) = dataset.raster.as_ref().map(|raster| raster.0.clone()) else {
        return Ok(None);
    };

    if raster.bands.is_empty() {
        return Ok(None);
    }

    let Some(geo_transform) = raster.geo_transform else {
        return Ok(None);
    };

    let layout = RasterLayout::new(raster.width, raster.height, geo_transform);

    if layout.validate_north_up().is_err() {
        return Ok(None);
    }

    let Some(srid) = dataset.srid.or(layer.native_srid) else {
        return Ok(None);
    };

    let Ok(crs) = Crs::parse(&format!("EPSG:{srid}")) else {
        return Ok(None);
    };

    let Some(datastore) = Datastore::find(dataset.datastore_id).await? else {
        return Ok(None);
    };

    if datastore.kind != DatastoreKind::File {
        return Ok(None);
    }

    let Some(file_path) = datastore.file_path.as_deref() else {
        return Ok(None);
    };

    let path = dataset_domain::absolute_file_path(file_path);

    Ok(Some(PublishedRaster {
        layer,
        dataset,
        path,
        raster,
        layout,
        crs,
    }))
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
