use georust_geometry::{Crs, Transformer, validate};
use georust_postgis::{FeatureQuery, count_matching, read_features};
use laravel::http::{Method, Response, StatusCode};
use laravel::prelude::*;

use crate::geospatial::postgis;
use crate::http::guards;
use crate::models::LayerPolicy;
use crate::wfs::{
    FeatureCollectionOptions, GetFeatureRequest, OutputFormat, ResultType, TransactionOperation, WfsError,
    WfsRequest, capabilities_xml, describe_feature_type_xml, execute_transaction, feature_collection_xml,
    matches_feature_type_name, parse_get, parse_post, transaction_response_xml, transaction_type_names,
};

use super::ogc::{PublishedCollection, published_collections};

pub async fn service(request: Request) -> Response {
    let parsed = if request.method() == Method::POST {
        let Some(content) = request.content() else {
            return exception(WfsError::invalid_xml("A POST request requires an XML request body."));
        };
        let body = match std::str::from_utf8(content) {
            Ok(body) => body,
            Err(_) => return exception(WfsError::invalid_xml("The XML request body is not valid UTF-8.")),
        };
        parse_post(body)
    } else {
        parse_get(request.uri().query().unwrap_or_default())
    };

    match parsed {
        Ok(WfsRequest::GetCapabilities) => capabilities().await,
        Ok(WfsRequest::DescribeFeatureType(describe)) => describe_feature_type(describe.type_name).await,
        Ok(WfsRequest::GetFeature(get_feature)) => match build_feature_collection(&request, get_feature).await {
            Ok(xml) => Response::new(xml).with_header(
                "content-type",
                format!("{}; charset=utf-8", OutputFormat::MEDIA_TYPE),
            ),
            Err(error) => exception(error),
        },
        Ok(WfsRequest::Transaction(operations)) => transaction(&request, &operations).await,
        Err(error) => exception(error),
    }
}

async fn capabilities() -> Response {
    match published_collections().await {
        Ok(collections) => {
            Response::new(capabilities_xml(&collections)).with_header("content-type", "application/xml; charset=utf-8")
        }
        Err(error) => {
            tracing::error!(error = %error, "WFS capabilities lookup failed");
            exception(WfsError::no_applicable_code(
                "The capabilities document could not be built.",
            ))
        }
    }
}

async fn describe_feature_type(type_name: String) -> Response {
    match resolve_collection(&type_name).await {
        Ok(collection) => Response::new(describe_feature_type_xml(&collection))
            .with_header("content-type", "application/xml; charset=utf-8"),
        Err(error) => exception(error),
    }
}

async fn build_feature_collection(
    request: &Request,
    parsed: GetFeatureRequest,
) -> Result<String, WfsError> {
    let collection = resolve_collection(&parsed.type_name).await?;
    validate_property_names(&parsed, &collection)?;
    let filter = parsed.feature_filter(&collection.layer, &collection.feature_source)?;

    let mut connection = postgis::connect(&collection.credentials).await.map_err(|error| {
        tracing::error!(error = %error, "WFS feature source connection failed");
        WfsError::no_applicable_code("The feature source is unavailable.")
    })?;

    let number_matched = count_matching(&mut connection, &collection.feature_source, filter.as_ref())
        .await
        .map_err(|error| read_error("count", error))?;

    if parsed.result_type == ResultType::Hits {
        return Ok(feature_collection_xml(FeatureCollectionOptions {
            collection: &collection,
            records: &[],
            number_matched,
            next: None,
            srs_name: parsed.srs_name,
            property_names: parsed.property_names.as_deref(),
        }));
    }

    let default_limit = i64::from(collection.default_limit());
    let max_limit = i64::from(collection.max_limit());
    let limit = parsed.count.unwrap_or(default_limit);
    if limit > max_limit {
        return Err(WfsError::invalid(
            "COUNT",
            format!("The COUNT value must not exceed the layer maximum of {max_limit}."),
        ));
    }

    let page = FeatureQuery::new(limit, parsed.start_index, None)
        .map_err(|error| WfsError::invalid("COUNT", error.to_string()))?
        .with_filter(filter);
    let mut records = read_features(&mut connection, &collection.feature_source, &page)
        .await
        .map_err(|error| read_error("page", error))?;

    prepare_records(&mut records, parsed.srs_name)?;

    let next_index = parsed.start_index + records.len() as i64;
    let next_url = (next_index < number_matched).then(|| next_page_url(request, next_index, limit));

    Ok(feature_collection_xml(FeatureCollectionOptions {
        collection: &collection,
        records: &records,
        number_matched,
        next: next_url.as_deref(),
        srs_name: parsed.srs_name,
        property_names: parsed.property_names.as_deref(),
    }))
}

fn validate_property_names(parsed: &GetFeatureRequest, collection: &PublishedCollection) -> Result<(), WfsError> {
    let Some(names) = &parsed.property_names else {
        return Ok(());
    };
    let source = &collection.feature_source;

    for name in names {
        if name != source.geometry_column() && name != source.id_column() && !source.has_attribute(name) {
            return Err(WfsError::invalid(
                "PROPERTYNAME",
                format!("The property `{name}` is not exposed by this feature type."),
            ));
        }
    }

    Ok(())
}

fn prepare_records(records: &mut [georust_postgis::FeatureRecord], crs: Crs) -> Result<(), WfsError> {
    for record in records.iter() {
        let Some(geometry) = record.geometry.as_ref() else {
            continue;
        };
        if let Err(error) = validate(geometry) {
            tracing::error!(feature = %record.id, error = %error, "WFS feature geometry is invalid");
            return Err(WfsError::no_applicable_code("The feature data could not be served."));
        }
    }

    if crs == Crs::Crs84 {
        return Ok(());
    }

    let transformer = Transformer::new(Crs::Crs84, crs).map_err(|error| {
        tracing::error!(error = %error, "WFS output CRS could not be initialized");
        WfsError::no_applicable_code("The feature data could not be served.")
    })?;

    for record in records.iter_mut() {
        let Some(geometry) = record.geometry.as_mut() else {
            continue;
        };
        if let Err(error) = transformer.transform_geometry_to_authority_in_place(geometry) {
            tracing::error!(feature = %record.id, error = %error, "WFS feature geometry transform failed");
            return Err(WfsError::no_applicable_code("The feature data could not be served."));
        }
    }

    Ok(())
}

fn next_page_url(request: &Request, start_index: i64, limit: i64) -> String {
    let mut pairs: Vec<(String, String)> =
        serde_urlencoded::from_str(request.uri().query().unwrap_or_default()).unwrap_or_default();
    pairs.retain(|(key, _)| {
        !matches!(
            key.to_ascii_uppercase().as_str(),
            "STARTINDEX" | "START_INDEX" | "OFFSET" | "COUNT" | "MAX_FEATURES" | "MAXFEATURES"
        )
    });
    pairs.push(("COUNT".to_owned(), limit.to_string()));
    pairs.push(("STARTINDEX".to_owned(), start_index.to_string()));

    match serde_urlencoded::to_string(&pairs) {
        Ok(query) => format!("{}?{query}", request.url()),
        Err(_) => request.url(),
    }
}

async fn transaction(request: &Request, operations: &[TransactionOperation]) -> Response {
    match execute_transaction_request(request, operations).await {
        Ok(xml) => Response::new(xml).with_header("content-type", "application/xml; charset=utf-8"),
        Err(error) => exception(error),
    }
}

async fn execute_transaction_request(
    request: &Request,
    operations: &[TransactionOperation],
) -> Result<String, WfsError> {
    let user = match guards::authenticate_bearer(request).await {
        Ok(Some(user)) => user,
        Ok(None) => return Err(WfsError::not_authenticated()),
        Err(error) => {
            tracing::error!(error = %error, "WFS transaction authentication failed");
            return Err(WfsError::no_applicable_code(
                "The request could not be authenticated.",
            ));
        }
    };

    if !guards::token_has_scope("layers:write") {
        return Err(WfsError::permission_denied(
            "The bearer token does not have the `layers:write` scope.",
        ));
    }

    let token_organization_id = guards::token_organization_id().map_err(|error| {
        tracing::error!(error = %error, "WFS transaction token context is missing");
        WfsError::no_applicable_code("The request could not be authenticated.")
    })?;

    let names = transaction_type_names(operations);
    let Some(first_name) = names.first() else {
        return Err(WfsError::invalid(
            "Transaction",
            "A transaction must reference a feature type.",
        ));
    };
    let collection = resolve_collection(first_name).await?;

    if names
        .iter()
        .skip(1)
        .any(|name| !matches_feature_type_name(name, &collection.layer))
    {
        return Err(WfsError::invalid(
            "Transaction",
            "A transaction may reference only one feature type.",
        ));
    }

    if collection.layer.organization_id != token_organization_id {
        return Err(WfsError::permission_denied(
            "The feature type belongs to another organization.",
        ));
    }

    let allowed = user
        .can(LayerPolicy::update, &collection.layer)
        .await
        .map_err(|error| {
            tracing::error!(error = %error, "WFS transaction policy check failed");
            WfsError::no_applicable_code("The transaction could not be authorized.")
        })?;

    if !allowed {
        return Err(WfsError::permission_denied(
            "The authenticated user may not modify this feature type.",
        ));
    }

    let mut connection = postgis::connect(&collection.credentials).await.map_err(|error| {
        tracing::error!(error = %error, "WFS transaction connection failed");
        WfsError::no_applicable_code("The feature source is unavailable.")
    })?;

    let outcome = execute_transaction(
        &mut connection,
        &collection.layer,
        &collection.feature_source,
        &collection.dataset.attributes.0,
        operations,
    )
    .await?;

    Ok(transaction_response_xml(&collection.layer, &outcome))
}

async fn resolve_collection(name: &str) -> Result<PublishedCollection, WfsError> {
    let collections = published_collections().await.map_err(|error| {
        tracing::error!(error = %error, feature_type = name, "WFS feature type lookup failed");
        WfsError::no_applicable_code("The requested feature type could not be loaded.")
    })?;

    let mut matches = collections
        .into_iter()
        .filter(|collection| matches_feature_type_name(name, &collection.layer));
    let Some(collection) = matches.next() else {
        return Err(WfsError::feature_type_not_found(name));
    };

    if matches.next().is_some() {
        return Err(WfsError::invalid(
            "TYPENAMES",
            format!("The feature type name `{name}` is ambiguous; use its advertised QName."),
        ));
    }

    Ok(collection)
}

fn read_error(operation: &str, error: georust_postgis::PostgisError) -> WfsError {
    if error.is_request_error() {
        WfsError::invalid("FILTER", error.to_string())
    } else {
        tracing::error!(error = %error, operation, "WFS feature source query failed");
        WfsError::no_applicable_code("The feature data could not be served.")
    }
}

fn exception(error: WfsError) -> Response {
    let status = StatusCode::from_u16(error.status_code()).unwrap_or(StatusCode::BAD_REQUEST);
    Response::new(error.exception_xml())
        .with_status(status)
        .with_header("content-type", "application/xml; charset=utf-8")
}
