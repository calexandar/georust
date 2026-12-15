use laravel::http::Json;
use laravel::prelude::*;
use serde_json::Value;

use crate::ogc::{conformance_value, landing_value, openapi};

pub async fn show() -> Json<Value> {
    Json(landing_value())
}

pub async fn conformance() -> Json<Value> {
    Json(conformance_value())
}

pub async fn api() -> Response {
    openapi::document()
        .into_response()
        .with_header("content-type", "application/vnd.oai.openapi+json;version=3.0")
}
