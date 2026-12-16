use georust_geometry::{BoundingBox, Crs, Transformer, validate};
use georust_postgis::{FeatureQuery, FeatureRecord, read_features};
use georust_render::{MapRenderer, RenderStyle};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::json;

use crate::geospatial::postgis;
use crate::ogc::feature_value;
use crate::wms::{
    GetFeatureInfoRequest, GetMapRequest, MAX_RENDER_FEATURES, Operation, RawWmsQuery, WmsError, capabilities_xml,
    ensure_pixel_budget, parse,
};

use super::ogc::{PublishedCollection, published_collection, published_collections};

/// Database reads stop after this long so one slow extent cannot hold a
/// rendering worker indefinitely.
const READ_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

pub async fn service(request: Request) -> Response {
    let raw = RawWmsQuery::from_query_string(request.uri().query().unwrap_or_default());

    match parse(&raw) {
        Ok(Operation::GetCapabilities) => capabilities().await,
        Ok(Operation::GetMap(map)) => get_map(map).await,
        Ok(Operation::GetFeatureInfo(info)) => get_feature_info(info).await,
        Err(error) => exception(error),
    }
}

async fn capabilities() -> Response {
    match published_collections().await {
        Ok(collections) => {
            Response::new(capabilities_xml(&collections)).with_header("content-type", "text/xml; charset=utf-8")
        }
        Err(error) => {
            tracing::error!(error = %error, "WMS capabilities lookup failed");
            exception(WmsError::no_applicable_code(
                "The capabilities document could not be built.",
            ))
        }
    }
}

async fn get_map(map: GetMapRequest) -> Response {
    if let Err(error) = ensure_pixel_budget(map.width, map.height) {
        return exception(error);
    }

    let mut collections = Vec::with_capacity(map.layers.len());

    for name in &map.layers {
        match resolve_layer(name).await {
            Ok(collection) => collections.push(collection),
            Err(error) => return exception(error),
        }
    }

    let query_bbox = match transform_bbox(map.crs, Crs::Crs84, map.bbox) {
        Ok(bbox) => bbox,
        Err(error) => return exception(error),
    };

    let mut geometries = Vec::new();
    let mut remaining = MAX_RENDER_FEATURES;

    for collection in &collections {
        let records = match read_bounded(collection, query_bbox, remaining).await {
            Ok(records) => records,
            Err(error) => return exception(error),
        };

        remaining -= records.len();

        for record in &records {
            let Some(geometry) = record.geometry.as_ref() else {
                continue;
            };

            if let Err(error) = validate(geometry) {
                tracing::error!(feature = %record.id, error = %error, "WMS feature geometry is invalid");
                return exception(WmsError::no_applicable_code("A feature geometry is invalid."));
            }

            geometries.push(geometry.clone());
        }
    }

    let to_map_crs = match Transformer::new(Crs::Crs84, map.crs) {
        Ok(transformer) => transformer,
        Err(error) => {
            tracing::error!(error = %error, "WMS render CRS could not be initialized");
            return exception(WmsError::no_applicable_code("The map CRS could not be prepared."));
        }
    };

    for geometry in &mut geometries {
        if let Err(error) = to_map_crs.transform_geometry_in_place(geometry) {
            tracing::error!(error = %error, "WMS feature geometry transform failed");
            return exception(WmsError::no_applicable_code(
                "A feature geometry could not be transformed.",
            ));
        }
    }

    let style = if map.transparent {
        RenderStyle::transparent()
    } else {
        RenderStyle::default()
    };
    let renderer = match MapRenderer::new(map.bbox, map.width, map.height, style) {
        Ok(renderer) => renderer,
        Err(error) => return exception(WmsError::invalid("BBOX", error.to_string())),
    };
    let png = match renderer.render(&geometries) {
        Ok(png) => png,
        Err(error) => {
            tracing::error!(error = %error, "WMS map render failed");
            return exception(WmsError::no_applicable_code("The map could not be rendered."));
        }
    };

    Response::new(png)
        .with_header("content-type", "image/png")
        .with_header("cache-control", "no-store")
}

async fn get_feature_info(info: GetFeatureInfoRequest) -> Response {
    if let Err(error) = ensure_pixel_budget(info.width, info.height) {
        return exception(error);
    }

    let query_bbox = match transform_bbox(
        info.crs,
        Crs::Crs84,
        pixel_bbox(info.bbox, info.width, info.height, info.i, info.j),
    ) {
        Ok(bbox) => bbox,
        Err(error) => return exception(error),
    };

    let mut features = Vec::new();

    for name in &info.query_layers {
        let collection = match resolve_layer(name).await {
            Ok(collection) => collection,
            Err(error) => return exception(error),
        };
        let records = match read_page(&collection, query_bbox, info.feature_count).await {
            Ok(records) => records,
            Err(error) => return exception(error),
        };
        let collection_id = collection.layer.public_id.to_string();

        for record in &records {
            if let Err(error) = validate_optional(record) {
                return exception(error);
            }

            features.push(feature_value(record, &collection_id));
        }
    }

    Json(json!({
        "type": "FeatureCollection",
        "features": features,
        "numberReturned": features.len(),
    }))
    .into_response()
    .with_header("content-type", "application/json")
}

async fn resolve_layer(name: &str) -> Result<PublishedCollection, WmsError> {
    let Ok(public_id) = laravel::str::Uuid::parse_str(name) else {
        return Err(WmsError::layer_not_defined(name));
    };

    match published_collection(public_id).await {
        Ok(Some(collection)) => Ok(collection),
        Ok(None) => Err(WmsError::layer_not_defined(name)),
        Err(error) => {
            tracing::error!(error = %error, layer = name, "WMS layer lookup failed");
            Err(WmsError::no_applicable_code("The requested layer could not be loaded."))
        }
    }
}

async fn read_bounded(
    collection: &PublishedCollection,
    bbox: BoundingBox,
    limit: usize,
) -> Result<Vec<FeatureRecord>, WmsError> {
    read(collection, bbox, limit, true).await
}

async fn read_page(
    collection: &PublishedCollection,
    bbox: BoundingBox,
    limit: usize,
) -> Result<Vec<FeatureRecord>, WmsError> {
    read(collection, bbox, limit, false).await
}

async fn read(
    collection: &PublishedCollection,
    bbox: BoundingBox,
    limit: usize,
    strict: bool,
) -> Result<Vec<FeatureRecord>, WmsError> {
    let mut connection = match postgis::connect(&collection.credentials).await {
        Ok(connection) => connection,
        Err(error) => {
            tracing::error!(error = %error, "WMS feature source connection failed");
            return Err(WmsError::no_applicable_code("The feature source is unavailable."));
        }
    };

    let page_size = if strict { limit.saturating_add(1) } else { limit.max(1) };
    let query = FeatureQuery::new(page_size as i64, 0, Some(bbox))
        .map_err(|_| WmsError::no_applicable_code("The feature query could not be built."))?;

    let records = match tokio::time::timeout(
        READ_TIMEOUT,
        read_features(&mut connection, &collection.feature_source, &query),
    )
    .await
    {
        Ok(Ok(records)) => records,
        Ok(Err(error)) => {
            tracing::error!(error = %error, "WMS feature source query failed");
            return Err(WmsError::no_applicable_code("The feature data could not be read."));
        }
        Err(_) => return Err(WmsError::timeout()),
    };

    if strict && records.len() > limit {
        return Err(WmsError::too_many_features());
    }

    Ok(records)
}

fn validate_optional(record: &FeatureRecord) -> Result<(), WmsError> {
    let Some(geometry) = record.geometry.as_ref() else {
        return Ok(());
    };

    validate(geometry).map_err(|error| {
        tracing::error!(feature = %record.id, error = %error, "WMS feature geometry is invalid");
        WmsError::no_applicable_code("A feature geometry is invalid.")
    })
}

fn transform_bbox(source: Crs, target: Crs, bbox: BoundingBox) -> Result<BoundingBox, WmsError> {
    let transformer = Transformer::new(source, target).map_err(|error| {
        tracing::error!(error = %error, "WMS bounding box transform could not be initialized");
        WmsError::no_applicable_code("The map CRS could not be prepared.")
    })?;

    transformer.transform_bounding_box(&bbox).map_err(|error| {
        tracing::error!(error = %error, "WMS bounding box transform failed");
        WmsError::invalid("BBOX", "The BBOX could not be transformed to the layer CRS.")
    })
}

fn pixel_bbox(bbox: BoundingBox, width: u32, height: u32, i: u32, j: u32) -> BoundingBox {
    let pixel_width = (bbox.max_x - bbox.min_x) / f64::from(width);
    let pixel_height = (bbox.max_y - bbox.min_y) / f64::from(height);
    let min_x = bbox.min_x + f64::from(i) * pixel_width;
    let max_y = bbox.max_y - f64::from(j) * pixel_height;

    BoundingBox::new(min_x, max_y - pixel_height, min_x + pixel_width, max_y)
        .expect("a pixel inside the map extent has a positive area")
}

fn exception(error: WmsError) -> Response {
    let status = if error.is_server_error() {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::BAD_REQUEST
    };

    Response::new(error.exception_xml())
        .with_status(status)
        .with_header("content-type", "text/xml; charset=utf-8")
}
