use laravel::http::Json;
use laravel::prelude::*;
use serde_json::Value;

use crate::ogc::{collection_value, collections_value};

use super::{json_response, not_found, published_collection, published_collections};

pub async fn index() -> laravel::Result<Json<Value>> {
    let collections = published_collections().await?;
    let metadata = collections
        .iter()
        .map(|collection| collection.metadata())
        .collect::<Vec<_>>();

    Ok(Json(collections_value(&metadata)))
}

pub async fn show(Params(collection): Params<String>) -> laravel::Result<Response> {
    let Ok(public_id) = laravel::str::Uuid::parse_str(&collection) else {
        return Ok(not_found("The collection does not exist or is not public."));
    };

    match published_collection(public_id).await? {
        Some(collection) => Ok(json_response(collection_value(&collection.metadata()))),
        None => Ok(not_found("The collection does not exist or is not public.")),
    }
}
