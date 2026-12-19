use georust_tiles::{TileCoord, TileMatrixSet};
use laravel::http::Json;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::domain::styles as style_domain;
use crate::domain::tiles as tile_domain;
use crate::domain::tiles::TileFailure;
use crate::ogc::{RawTileQuery, tiles as metadata};

use super::{PublishedCollection, invalid_parameter, json_response, not_found, published_collection};

/// Clients may cache tiles but must revalidate with the strong ETag so a
/// configuration change is visible immediately.
const CACHE_CONTROL: &str = "public, max-age=0, must-revalidate";

pub async fn matrix_sets() -> Json<Value> {
    Json(metadata::tile_matrix_sets_value())
}

pub async fn matrix_set(Params(tile_matrix_set): Params<String>) -> Response {
    let Some(set) = TileMatrixSet::parse(&tile_matrix_set) else {
        return not_found("The tile matrix set does not exist.");
    };

    json_response(metadata::tile_matrix_set_value(set))
}

pub async fn tilesets(Params(collection_id): Params<String>) -> Response {
    let collection = match resolve_collection(&collection_id).await {
        Ok(collection) => collection,
        Err(response) => return response,
    };
    let id = collection.layer.public_id.to_string();

    json_response(metadata::tilesets_value(&id, &collection.layer.title))
}

pub async fn tileset(Params((collection_id, tile_matrix_set)): Params<(String, String)>) -> Response {
    let collection = match resolve_collection(&collection_id).await {
        Ok(collection) => collection,
        Err(response) => return response,
    };
    let Some(set) = TileMatrixSet::parse(&tile_matrix_set) else {
        return not_found("The tile matrix set does not exist.");
    };

    let id = collection.layer.public_id.to_string();
    json_response(metadata::tileset_value(&id, &collection.layer.title, set))
}

pub async fn tile(
    Params((collection_id, tile_matrix_set, tile_matrix, tile_row, tile_col)): Params<(
        String,
        String,
        String,
        String,
        String,
    )>,
    Query(raw): Query<RawTileQuery>,
    request: Request,
) -> Response {
    let collection = match resolve_collection(&collection_id).await {
        Ok(collection) => collection,
        Err(response) => return response,
    };
    let Some(set) = TileMatrixSet::parse(&tile_matrix_set) else {
        return not_found("The tile matrix set does not exist.");
    };

    let zoom = match parse_index("tileMatrix", &tile_matrix) {
        Ok(zoom) => zoom,
        Err(response) => return response,
    };
    let row = match parse_index("tileRow", &tile_row) {
        Ok(row) => row,
        Err(response) => return response,
    };
    let col = match parse_index("tileCol", &tile_col) {
        Ok(col) => col,
        Err(response) => return response,
    };

    if zoom > set.max_zoom() {
        return invalid_parameter(format!(
            "The tile matrix `{zoom}` is outside the supported range {}..={}.",
            set.min_zoom(),
            set.max_zoom()
        ));
    }

    let coord = TileCoord::new(zoom, col, row);
    if !set.validate(coord) {
        return invalid_parameter("The tile coordinate is outside the tile matrix bounds.");
    }

    let requested_style = raw.style.as_deref().map(str::trim).unwrap_or("default");
    let Some(style) = style_domain::resolve_style_identity(
        &collection.styles,
        collection.layer.default_style.as_deref(),
        requested_style,
    ) else {
        return invalid_parameter(format!(
            "The style `{requested_style}` is not available for this layer."
        ));
    };

    let configuration_version = match tile_domain::configuration_version(collection.layer.id, style.style_version).await
    {
        Ok(version) => version,
        Err(error) => {
            tracing::error!(error = %error, "tile configuration version lookup failed");
            return tile_server_error("The tile configuration could not be read.");
        }
    };

    let asset = match tile_domain::load_or_generate(&collection, &style, set, coord, &configuration_version).await {
        Ok(asset) => asset,
        Err(TileFailure::InvalidParameter(message)) => return invalid_parameter(message),
        Err(TileFailure::TooManyFeatures) => {
            return invalid_parameter(TileFailure::TooManyFeatures.message());
        }
        Err(failure) => {
            tracing::error!(
                layer = %collection.layer.public_id,
                failure = ?failure,
                "vector tile generation failed"
            );
            return tile_server_error(failure.message());
        }
    };

    if matches_etag(request.header("if-none-match"), &asset.etag) {
        return Response::new("")
            .with_status(StatusCode::NOT_MODIFIED)
            .with_header("etag", asset.etag)
            .with_header("cache-control", CACHE_CONTROL);
    }

    Response::new(asset.body)
        .with_header("content-type", metadata::MVT_MEDIA_TYPE)
        .with_header("cache-control", CACHE_CONTROL)
        .with_header("etag", asset.etag)
}

async fn resolve_collection(collection_id: &str) -> Result<PublishedCollection, Response> {
    let Ok(public_id) = laravel::str::Uuid::parse_str(collection_id) else {
        return Err(not_found("The collection does not exist or is not public."));
    };

    match published_collection(public_id).await {
        Ok(Some(collection)) => Ok(collection),
        Ok(None) => Err(not_found("The collection does not exist or is not public.")),
        Err(error) => {
            tracing::error!(error = %error, collection = collection_id, "tile collection lookup failed");
            Err(tile_server_error("The collection could not be loaded."))
        }
    }
}

fn parse_index(name: &str, value: &str) -> Result<u32, Response> {
    value
        .parse::<u32>()
        .map_err(|_| invalid_parameter(format!("The `{name}` path parameter must be a non-negative integer.")))
}

fn matches_etag(header: Option<&str>, etag: &str) -> bool {
    header.is_some_and(|value| {
        value.split(',').any(|candidate| {
            let candidate = candidate.trim();
            candidate == "*" || candidate.trim_start_matches("W/").trim() == etag
        })
    })
}

fn tile_server_error(description: impl Into<String>) -> Response {
    Json(json!({
        "code": "NoApplicableCode",
        "description": description.into(),
    }))
    .into_response()
    .with_status(StatusCode::INTERNAL_SERVER_ERROR)
}
