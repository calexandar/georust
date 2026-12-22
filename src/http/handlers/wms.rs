use georust_geometry::{BoundingBox, Crs, Transformer, validate};
use georust_postgis::{FeatureQuery, FeatureRecord, read_features};
use georust_raster::{BandRenderOptions, ColorMap, RasterError, RgbaImage, plan_map_window, render_band};
use georust_render::{MapRenderer, RenderFeature, StyleDefinition, StyledLayer};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::json;

use crate::domain::styles;
use crate::geospatial::postgis;
use crate::geospatial::raster::{self as raster_access, RasterAccessError};
use crate::ogc::feature_value;
use crate::wms::{
    GetFeatureInfoRequest, GetMapRequest, MAX_RENDER_FEATURES, Operation, RawWmsQuery, WmsError, capabilities_xml,
    ensure_pixel_budget, parse,
};

use super::ogc::{
    PublishedCollection, PublishedRaster, published_collection, published_collections, published_raster,
    published_rasters,
};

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
    let collections = match published_collections().await {
        Ok(collections) => collections,
        Err(error) => {
            tracing::error!(error = %error, "WMS capabilities lookup failed");
            return exception(WmsError::no_applicable_code(
                "The capabilities document could not be built.",
            ));
        }
    };
    let rasters = match published_rasters().await {
        Ok(rasters) => rasters,
        Err(error) => {
            tracing::error!(error = %error, "WMS capabilities raster lookup failed");
            return exception(WmsError::no_applicable_code(
                "The capabilities document could not be built.",
            ));
        }
    };

    Response::new(capabilities_xml(&collections, &rasters)).with_header("content-type", "text/xml; charset=utf-8")
}

enum ResolvedPublished {
    Vector(PublishedCollection),
    Raster(PublishedRaster),
}

enum MapLayer {
    Vector {
        collection: PublishedCollection,
        style: StyleDefinition,
    },
    Raster {
        raster: PublishedRaster,
        color_map: ColorMap,
    },
}

async fn get_map(map: GetMapRequest) -> Response {
    if let Err(error) = ensure_pixel_budget(map.width, map.height) {
        return exception(error);
    }

    let mut resolved = Vec::with_capacity(map.layers.len());

    for (index, name) in map.layers.iter().enumerate() {
        let published = match resolve_layer(name).await {
            Ok(published) => published,
            Err(error) => return exception(error),
        };
        let requested_style = map.styles.get(index).map(String::as_str).unwrap_or("default");

        match published {
            ResolvedPublished::Vector(collection) => {
                let Some(style) = styles::resolve_style(
                    &collection.styles,
                    collection.layer.default_style.as_deref(),
                    requested_style,
                ) else {
                    return exception(WmsError::style_not_defined(requested_style));
                };

                resolved.push(MapLayer::Vector { collection, style });
            }
            ResolvedPublished::Raster(raster) => {
                let Some(color_map) = resolve_raster_color_map(&raster, requested_style) else {
                    return exception(WmsError::style_not_defined(requested_style));
                };

                resolved.push(MapLayer::Raster { raster, color_map });
            }
        }
    }

    let has_vector = resolved.iter().any(|layer| matches!(layer, MapLayer::Vector { .. }));

    let query_context = if has_vector {
        let query_bbox = match transform_bbox(map.crs, Crs::Crs84, map.bbox) {
            Ok(bbox) => bbox,
            Err(error) => return exception(error),
        };
        let to_map_crs = match Transformer::new(Crs::Crs84, map.crs) {
            Ok(transformer) => transformer,
            Err(error) => {
                tracing::error!(error = %error, "WMS render CRS could not be initialized");
                return exception(WmsError::no_applicable_code("The map CRS could not be prepared."));
            }
        };

        Some((query_bbox, to_map_crs))
    } else {
        None
    };

    let scale_denominator = if has_vector {
        match map_scale_denominator(map.crs, map.bbox, map.width) {
            Ok(denominator) => Some(denominator),
            Err(error) => return exception(error),
        }
    } else {
        None
    };

    let background = if map.transparent {
        [0, 0, 0, 0]
    } else {
        [255, 255, 255, 255]
    };
    let mut canvas = match RgbaImage::filled(map.width, map.height, background) {
        Ok(canvas) => canvas,
        Err(error) => return exception(map_raster_error(RasterAccessError::from(error))),
    };

    let mut remaining = MAX_RENDER_FEATURES;

    for layer in resolved {
        match layer {
            MapLayer::Vector { collection, style } => {
                let Some((query_bbox, to_map_crs)) = query_context.as_ref() else {
                    continue;
                };
                let Some(scale_denominator) = scale_denominator else {
                    continue;
                };
                let records = match read_bounded(&collection, *query_bbox, remaining).await {
                    Ok(records) => records,
                    Err(error) => return exception(error),
                };

                remaining -= records.len();
                let mut features = Vec::with_capacity(records.len());

                for record in records {
                    let Some(mut geometry) = record.geometry else {
                        continue;
                    };

                    if let Err(error) = validate(&geometry) {
                        tracing::error!(feature = %record.id, error = %error, "WMS feature geometry is invalid");
                        return exception(WmsError::no_applicable_code("A feature geometry is invalid."));
                    }

                    if let Err(error) = to_map_crs.transform_geometry_in_place(&mut geometry) {
                        tracing::error!(error = %error, "WMS feature geometry transform failed");
                        return exception(WmsError::no_applicable_code(
                            "A feature geometry could not be transformed.",
                        ));
                    }

                    features.push(RenderFeature {
                        geometry,
                        attributes: record.properties,
                    });
                }

                let renderer = match MapRenderer::new(map.bbox, map.width, map.height, [0, 0, 0, 0], scale_denominator)
                {
                    Ok(renderer) => renderer,
                    Err(error) => return exception(WmsError::invalid("BBOX", error.to_string())),
                };
                let pixels = match renderer.render_layers_rgba(&[StyledLayer {
                    style: &style,
                    features: &features,
                }]) {
                    Ok(pixels) => pixels,
                    Err(error) => {
                        tracing::error!(error = %error, "WMS vector layer render failed");
                        return exception(WmsError::no_applicable_code("The map could not be rendered."));
                    }
                };
                let image = match RgbaImage::new(map.width, map.height, pixels) {
                    Ok(image) => image,
                    Err(error) => return exception(map_raster_error(RasterAccessError::from(error))),
                };

                if let Err(error) = canvas.overlay(&image, 0, 0) {
                    tracing::error!(error = %error, "WMS vector layer composition failed");
                    return exception(WmsError::no_applicable_code("The map could not be rendered."));
                }
            }
            MapLayer::Raster { raster, color_map } => {
                match render_raster_layer(&raster, color_map, map.crs, map.bbox, map.width, map.height).await {
                    Ok(Some((image, offset_x, offset_y))) => {
                        if let Err(error) = canvas.overlay(&image, offset_x, offset_y) {
                            tracing::error!(error = %error, "WMS raster layer composition failed");
                            return exception(WmsError::no_applicable_code("The map could not be rendered."));
                        }
                    }
                    Ok(None) => {}
                    Err(error) => return exception(error),
                }
            }
        }
    }

    let png = match canvas.encode_png() {
        Ok(png) => png,
        Err(error) => {
            tracing::error!(error = %error, "WMS map encoding failed");
            return exception(WmsError::no_applicable_code("The map could not be rendered."));
        }
    };

    Response::new(png)
        .with_header("content-type", "image/png")
        .with_header("cache-control", "no-store")
}

fn resolve_raster_color_map(raster: &PublishedRaster, requested: &str) -> Option<ColorMap> {
    if requested.eq_ignore_ascii_case("default") {
        raster
            .layer
            .default_style
            .as_deref()
            .and_then(ColorMap::parse)
            .or(Some(ColorMap::Grayscale))
    } else {
        ColorMap::parse(requested)
    }
}

async fn render_raster_layer(
    raster: &PublishedRaster,
    color_map: ColorMap,
    map_crs: Crs,
    map_bbox: BoundingBox,
    map_width: u32,
    map_height: u32,
) -> Result<Option<(RgbaImage, u32, u32)>, WmsError> {
    let viewport = if raster.crs.srid() == map_crs.srid() {
        [map_bbox.min_x, map_bbox.min_y, map_bbox.max_x, map_bbox.max_y]
    } else {
        let transformer = Transformer::new(map_crs, raster.crs).map_err(|error| {
            tracing::error!(error = %error, "WMS raster viewport transform could not be initialized");
            WmsError::no_applicable_code("The map CRS could not be prepared.")
        })?;
        let transformed = transformer.transform_bounding_box(&map_bbox).map_err(|error| {
            tracing::error!(error = %error, "WMS raster viewport transform failed");
            WmsError::invalid("BBOX", "The BBOX could not be transformed to the layer CRS.")
        })?;
        [
            transformed.min_x,
            transformed.min_y,
            transformed.max_x,
            transformed.max_y,
        ]
    };

    let plan = match plan_map_window(&raster.layout, viewport, map_width, map_height) {
        Ok(plan) => plan,
        Err(RasterError::EmptyWindow) => return Ok(None),
        Err(error) => return Err(map_raster_error(error.into())),
    };

    let Some(band) = raster.default_band() else {
        return Err(WmsError::no_applicable_code("The raster layer has no bands."));
    };
    let resampling = raster.default_resampling(band);
    let window = raster_access::read_window_float32(
        &raster.path,
        plan.source,
        plan.output_width,
        plan.output_height,
        resampling,
        band,
        raster_access::RASTER_TIMEOUT,
    )
    .await
    .map_err(map_raster_error)?;
    let options = BandRenderOptions {
        color_map,
        min: None,
        max: None,
        nodata: raster.band_nodata(band),
    };
    let image = render_band(window.width, window.height, &window.samples, &options)
        .map_err(|error| map_raster_error(error.into()))?;

    Ok(Some((image, plan.offset_x, plan.offset_y)))
}

fn map_raster_error(error: RasterAccessError) -> WmsError {
    match error {
        error if error.is_request_error() => WmsError::invalid("BBOX", error.to_string()),
        RasterAccessError::Timeout => WmsError::timeout(),
        error => {
            tracing::error!(error = %error, "WMS raster access failed");
            WmsError::no_applicable_code("The raster data could not be read.")
        }
    }
}

fn map_scale_denominator(crs: Crs, bbox: BoundingBox, width: u32) -> Result<f64, WmsError> {
    let ground_width = match crs {
        Crs::Epsg3857 => bbox.max_x - bbox.min_x,
        Crs::Crs84 | Crs::Epsg4326 => {
            const EARTH_RADIUS_METERS: f64 = 6_378_137.0;

            let center_latitude = ((bbox.min_y + bbox.max_y) / 2.0).to_radians();
            let longitude_span = (bbox.max_x - bbox.min_x).to_radians();

            longitude_span * center_latitude.cos().abs() * EARTH_RADIUS_METERS
        }
    };

    let denominator = ground_width / (f64::from(width) * 0.00028);

    if !denominator.is_finite() || denominator <= 0.0 {
        return Err(WmsError::invalid(
            "BBOX",
            "The map scale could not be determined from the BBOX.",
        ));
    }

    Ok(denominator)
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
            Ok(ResolvedPublished::Vector(collection)) => collection,
            Ok(ResolvedPublished::Raster(_)) => return exception(WmsError::raster_not_queryable(name)),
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

async fn resolve_layer(name: &str) -> Result<ResolvedPublished, WmsError> {
    let Ok(public_id) = laravel::str::Uuid::parse_str(name) else {
        return Err(WmsError::layer_not_defined(name));
    };

    match published_collection(public_id).await {
        Ok(Some(collection)) => return Ok(ResolvedPublished::Vector(collection)),
        Ok(None) => {}
        Err(error) => {
            tracing::error!(error = %error, layer = name, "WMS layer lookup failed");
            return Err(WmsError::no_applicable_code("The requested layer could not be loaded."));
        }
    }

    match published_raster(public_id).await {
        Ok(Some(raster)) => Ok(ResolvedPublished::Raster(raster)),
        Ok(None) => Err(WmsError::layer_not_defined(name)),
        Err(error) => {
            tracing::error!(error = %error, layer = name, "WMS raster layer lookup failed");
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
