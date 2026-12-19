use georust_geometry::{BoundingBox, Crs, Transformer, validate};
use georust_postgis::{FeatureQuery, read_features};
use georust_tiles::{DEFAULT_EXTENT, TileCoord, TileFeature, TileLayer, TileMatrixSet, encode_tile};
use laravel::model::row;
use sha2::{Digest, Sha256};

use crate::domain::styles::ResolvedStyle;
use crate::geospatial::postgis as postgis_driver;
use crate::http::handlers::ogc::PublishedCollection;
use crate::models::{LayerVersion, Style, TileCache};

/// Upper bound on features read for a single tile. A tile that would need more
/// is rejected rather than allowing unbounded encoding work.
pub const MAX_TILE_FEATURES: usize = 10_000;

/// Upper bound on the encoded tile size.
pub const MAX_TILE_BYTES: usize = 4 * 1024 * 1024;

/// Feature reads for one tile stop after this long.
pub const TILE_READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// A generated or cached vector tile body and its strong ETag.
pub struct TileAsset {
    pub body: Vec<u8>,
    pub etag: String,
    pub cache_hit: bool,
}

/// Why a tile could not be served. Request errors and generation limits are
/// kept separate so the HTTP layer can pick the right OGC error response.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TileFailure {
    InvalidParameter(String),
    TooManyFeatures,
    TooLarge,
    Timeout,
    SourceData,
    Cache(String),
}

impl TileFailure {
    pub fn message(&self) -> String {
        match self {
            Self::InvalidParameter(message) => message.clone(),
            Self::TooManyFeatures => "The tile contains more features than the tile service may generate.".to_owned(),
            Self::TooLarge => "The generated tile exceeds the maximum tile size.".to_owned(),
            Self::Timeout => "Reading the features for this tile timed out.".to_owned(),
            Self::SourceData => "The tile data could not be generated.".to_owned(),
            Self::Cache(message) => message.clone(),
        }
    }
}

/// Configuration version key for a tile: the latest append-only layer version
/// combined with the resolved style version (`0` for the built-in style).
pub async fn configuration_version(layer_id: u64, style_version: Option<i32>) -> laravel::Result<String> {
    let latest = LayerVersion::query()
        .filter(LayerVersion::layer_id.eq(layer_id))
        .order_by(LayerVersion::version.desc())
        .first()
        .await?;

    let layer_version = latest.map(|version| version.version).unwrap_or(0);

    Ok(format!("{layer_version}:{}", style_version.unwrap_or(0)))
}

pub async fn find(
    layer_id: u64,
    style_key: &str,
    matrix_set: &str,
    coord: TileCoord,
    configuration_version: &str,
) -> laravel::Result<Option<TileCache>> {
    TileCache::query()
        .filter(TileCache::layer_id.eq(layer_id))
        .filter(TileCache::style_key.eq(style_key))
        .filter(TileCache::matrix_set.eq(matrix_set))
        .filter(TileCache::zoom.eq(coord.zoom as i32))
        .filter(TileCache::tile_row.eq(coord.row as i32))
        .filter(TileCache::tile_col.eq(coord.col as i32))
        .filter(TileCache::configuration_version.eq(configuration_version))
        .first()
        .await
}

/// The quoted strong ETag for a tile body.
pub fn etag_for(body: &[u8]) -> String {
    format!("\"{}\"", hex::encode(Sha256::digest(body)))
}

pub async fn store(
    layer_id: u64,
    style_key: &str,
    matrix_set: &str,
    coord: TileCoord,
    configuration_version: &str,
    body: &[u8],
) -> laravel::Result<TileCache> {
    let etag = etag_for(body);

    TileCache::upsert(
        [row!(TileCache {
            layer_id: layer_id,
            style_key: style_key,
            matrix_set: matrix_set,
            zoom: coord.zoom as i32,
            tile_row: coord.row as i32,
            tile_col: coord.col as i32,
            configuration_version: configuration_version,
            body: body,
            etag: etag.clone(),
        })],
        (
            TileCache::layer_id,
            TileCache::style_key,
            TileCache::matrix_set,
            TileCache::zoom,
            TileCache::tile_row,
            TileCache::tile_col,
        ),
        (TileCache::configuration_version, TileCache::body, TileCache::etag),
    )
    .await?;

    find(layer_id, style_key, matrix_set, coord, configuration_version)
        .await?
        .ok_or_else(|| laravel::abort_with(500, "The generated tile could not be cached."))
}

/// Drop every cached tile generated for a layer. Called when the layer
/// configuration or its visibility changes.
pub async fn invalidate_layer(layer_id: u64) -> laravel::Result<()> {
    TileCache::query()
        .filter(TileCache::layer_id.eq(layer_id))
        .delete()
        .await?;
    Ok(())
}

/// Drop cached tiles rendered with a style. The style's `public_id` is the
/// cache's stable style key, so a rename or definition update invalidates all
/// layers that use it.
pub async fn invalidate_style(style_public_id: &str) -> laravel::Result<()> {
    TileCache::query()
        .filter(TileCache::style_key.eq(style_public_id))
        .delete()
        .await?;
    Ok(())
}

/// Remove all cache entries for a style performed as a direct update helper.
pub async fn invalidate_style_record(style: &Style) -> laravel::Result<()> {
    invalidate_style(&style.public_id.to_string()).await
}

/// Load a cached tile or generate, cache, and return a new one.
///
/// The caller supplies the configuration version computed from the same
/// layer/style snapshot it passes in. That keeps a concurrent configuration
/// update from labelling an older snapshot with a newer version.
pub async fn load_or_generate(
    collection: &PublishedCollection,
    style: &ResolvedStyle,
    matrix_set: TileMatrixSet,
    coord: TileCoord,
    configuration_version: &str,
) -> Result<TileAsset, TileFailure> {
    let layer = &collection.layer;

    match find(
        layer.id,
        &style.style_key,
        matrix_set.id(),
        coord,
        configuration_version,
    )
    .await
    {
        Ok(Some(cached)) => {
            tracing::debug!(
                layer = %layer.public_id,
                matrix_set = matrix_set.id(),
                zoom = coord.zoom,
                row = coord.row,
                col = coord.col,
                style_key = %style.style_key,
                configuration_version,
                "vector tile cache hit"
            );
            return Ok(TileAsset {
                body: cached.body,
                etag: cached.etag,
                cache_hit: true,
            });
        }
        Ok(None) => {}
        Err(error) => {
            tracing::error!(error = %error, "tile cache lookup failed");
            return Err(TileFailure::Cache("The tile cache could not be read.".to_owned()));
        }
    }

    let body = generate(collection, style, matrix_set, coord).await?;

    if body.len() > MAX_TILE_BYTES {
        tracing::warn!(
            layer = %layer.public_id,
            bytes = body.len(),
            limit = MAX_TILE_BYTES,
            "vector tile exceeds the maximum encoded size"
        );
        return Err(TileFailure::TooLarge);
    }

    let stored = match store(
        layer.id,
        &style.style_key,
        matrix_set.id(),
        coord,
        configuration_version,
        &body,
    )
    .await
    {
        Ok(stored) => stored,
        Err(error) => {
            tracing::error!(error = %error, "tile cache write failed");
            return Err(TileFailure::Cache("The generated tile could not be cached.".to_owned()));
        }
    };

    tracing::info!(
        layer = %layer.public_id,
        matrix_set = matrix_set.id(),
        zoom = coord.zoom,
        row = coord.row,
        col = coord.col,
        style_key = %style.style_key,
        configuration_version,
        bytes = stored.body.len(),
        "vector tile generated"
    );

    Ok(TileAsset {
        body: stored.body,
        etag: stored.etag,
        cache_hit: false,
    })
}

async fn generate(
    collection: &PublishedCollection,
    style: &ResolvedStyle,
    matrix_set: TileMatrixSet,
    coord: TileCoord,
) -> Result<Vec<u8>, TileFailure> {
    let bounds = matrix_set
        .tile_bounds(coord)
        .ok_or_else(|| TileFailure::InvalidParameter("The tile coordinate is outside the tile matrix.".to_owned()))?;

    let query_bbox = to_crs84_bbox(matrix_set, bounds)?;
    let mut connection = postgis_driver::connect(&collection.credentials)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "tile feature source connection failed");
            TileFailure::SourceData
        })?;

    let page_size = i64::try_from(MAX_TILE_FEATURES + 1).map_err(|_| TileFailure::SourceData)?;
    let query = FeatureQuery::new(page_size, 0, Some(query_bbox)).map_err(|error| {
        tracing::error!(error = %error, "tile feature query could not be built");
        TileFailure::SourceData
    })?;

    let records = match tokio::time::timeout(
        TILE_READ_TIMEOUT,
        read_features(&mut connection, &collection.feature_source, &query),
    )
    .await
    {
        Ok(Ok(records)) => records,
        Ok(Err(error)) => {
            tracing::error!(error = %error, "tile feature source query failed");
            return Err(TileFailure::SourceData);
        }
        Err(_) => {
            tracing::warn!(layer = %collection.layer.public_id, "tile feature read timed out");
            return Err(TileFailure::Timeout);
        }
    };

    if records.len() > MAX_TILE_FEATURES {
        tracing::warn!(
            layer = %collection.layer.public_id,
            limit = MAX_TILE_FEATURES,
            "vector tile exceeds the maximum feature count"
        );
        return Err(TileFailure::TooManyFeatures);
    }

    let to_tile_crs = Transformer::new(Crs::Crs84, matrix_set.crs()).map_err(|error| {
        tracing::error!(error = %error, "tile CRS transform could not be initialized");
        TileFailure::SourceData
    })?;
    let scale_denominator = matrix_set.scale_denominator(coord).ok_or(TileFailure::SourceData)?;

    let mut features = Vec::new();

    for record in records {
        let Some(mut geometry) = record.geometry else {
            continue;
        };

        if !style.definition.matches_feature(scale_denominator, &record.properties) {
            continue;
        }

        if let Err(error) = validate(&geometry) {
            tracing::error!(feature = %record.id, error = %error, "tile feature geometry is invalid");
            return Err(TileFailure::SourceData);
        }

        if let Err(error) = to_tile_crs.transform_geometry_in_place(&mut geometry) {
            tracing::error!(feature = %record.id, error = %error, "tile feature geometry transform failed");
            return Err(TileFailure::SourceData);
        }

        features.push(TileFeature {
            id: record.id.parse::<u64>().ok(),
            geometry,
            properties: record.properties,
        });
    }

    let layer = TileLayer {
        name: collection.layer.name.as_str(),
        features: &features,
    };

    Ok(encode_tile(&[layer], bounds, DEFAULT_EXTENT))
}

fn to_crs84_bbox(matrix_set: TileMatrixSet, bounds: BoundingBox) -> Result<BoundingBox, TileFailure> {
    if matrix_set.crs() == Crs::Crs84 {
        return Ok(bounds);
    }

    let transformer = Transformer::new(matrix_set.crs(), Crs::Crs84).map_err(|error| {
        tracing::error!(error = %error, "tile query CRS transform could not be initialized");
        TileFailure::SourceData
    })?;

    transformer.transform_bounding_box(&bounds).map_err(|error| {
        tracing::error!(error = %error, "tile query bounding box transform failed");
        TileFailure::SourceData
    })
}
