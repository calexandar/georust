use georust_postgis::{FeatureQuery, count_features, read_feature_by_id, read_features};
use laravel::prelude::*;

use crate::geospatial::postgis;
use crate::ogc::query::{self, RawItemsQuery};
use crate::ogc::{Link, feature_value, items_value};

use super::{
    PublishedCollection, geojson_response, invalid_parameter, not_found, prepare_records, published_collection,
    server_error,
};

pub async fn index(
    Params(collection_id): Params<String>,
    Query(raw): Query<RawItemsQuery>,
    request: Request,
) -> Response {
    let collection = match published(&collection_id).await {
        Ok(Some(collection)) => collection,
        Ok(None) => return not_found("The collection does not exist or is not public."),
        Err(response) => return response,
    };

    let query = match query::parse(&raw, collection.default_limit(), collection.max_limit()) {
        Ok(query) => query,
        Err(message) => return invalid_parameter(message),
    };

    let mut connection = match postgis::connect(&collection.credentials).await {
        Ok(connection) => connection,
        Err(error) => return source_error(error),
    };

    let number_matched = match count_features(&mut connection, &collection.feature_source, query.bbox).await {
        Ok(number_matched) => number_matched,
        Err(error) => return source_error(error),
    };

    let page = match FeatureQuery::new(query.limit, query.offset, query.bbox) {
        Ok(page) => page,
        Err(error) => return source_error(error),
    };

    let mut records = match read_features(&mut connection, &collection.feature_source, &page).await {
        Ok(records) => records,
        Err(error) => return source_error(error),
    };

    if let Err(response) = prepare_records(&mut records, query.crs) {
        return response;
    }

    let collection_id = collection.layer.public_id.to_string();
    let number_returned = records.len();
    let features = records
        .iter()
        .map(|record| feature_value(record, &collection_id))
        .collect::<Vec<_>>();

    let mut links = vec![
        Link::new(request.full_url(), "self").media_type("application/geo+json"),
        Link::new(format!("/collections/{collection_id}"), "collection").media_type("application/json"),
    ];

    if query.offset > 0 {
        let previous = (query.offset - query.limit).max(0);
        links.push(
            Link::new(
                request.full_url_with_query([("limit", query.limit), ("offset", previous)]),
                "prev",
            )
            .media_type("application/geo+json"),
        );
    }

    if query.offset + (number_returned as i64) < number_matched {
        let next = query.offset + number_returned as i64;
        links.push(
            Link::new(
                request.full_url_with_query([("limit", query.limit), ("offset", next)]),
                "next",
            )
            .media_type("application/geo+json"),
        );
    }

    geojson_response(items_value(features, number_matched, links), query.crs)
}

pub async fn show(
    Params((collection_id, feature)): Params<(String, String)>,
    Query(raw): Query<RawItemsQuery>,
) -> Response {
    let crs = match query::parse_output_crs(raw.crs.as_deref()) {
        Ok(crs) => crs,
        Err(message) => return invalid_parameter(message),
    };

    let collection = match published(&collection_id).await {
        Ok(Some(collection)) => collection,
        Ok(None) => return not_found("The collection does not exist or is not public."),
        Err(response) => return response,
    };

    let mut connection = match postgis::connect(&collection.credentials).await {
        Ok(connection) => connection,
        Err(error) => return source_error(error),
    };

    match read_feature_by_id(&mut connection, &collection.feature_source, &feature).await {
        Ok(Some(mut record)) => {
            if let Err(response) = prepare_records(std::slice::from_mut(&mut record), crs) {
                return response;
            }

            geojson_response(feature_value(&record, &collection.layer.public_id.to_string()), crs)
        }
        Ok(None) => not_found("The feature does not exist."),
        Err(error) => source_error(error),
    }
}

async fn published(public_id: &str) -> Result<Option<PublishedCollection>, Response> {
    let Ok(public_id) = laravel::str::Uuid::parse_str(public_id) else {
        return Ok(None);
    };

    published_collection(public_id).await.map_err(|error| {
        tracing::error!(error = %error, "OGC collection lookup failed");
        server_error()
    })
}

fn source_error(error: impl std::fmt::Display) -> Response {
    tracing::error!(error = %error, "OGC feature source query failed");
    server_error()
}
