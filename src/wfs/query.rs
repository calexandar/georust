//! WFS 2.0.0 GET KVP and POST XML request parsing.

use georust_geometry::{BoundingBox, Crs, Transformer};

use super::error::WfsError;
use super::filter::{FilterInput, compile_filter};
use super::transaction::{TransactionOperation, parse_transaction};
use super::xml::{XmlElement, parse_xml};
use crate::models::Layer;
use georust_postgis::FeatureFilter;

/// Raw WFS KVP query parameters. Names are matched case-insensitively and
/// scalar values keep their raw text so missing and malformed values remain
/// distinguishable.
#[derive(Default)]
pub struct RawWfsQuery {
    pub service: Option<String>,
    pub request: Option<String>,
    pub version: Option<String>,
    pub type_names: Option<String>,
    pub result_type: Option<String>,
    pub count: Option<String>,
    pub max_features: Option<String>,
    pub start_index: Option<String>,
    pub offset: Option<String>,
    pub output_format: Option<String>,
    pub srs_name: Option<String>,
    pub bbox: Option<String>,
    pub filter: Option<String>,
    pub cql_filter: Option<String>,
    pub cql2_filter: Option<String>,
    pub property_name: Option<String>,
}

impl RawWfsQuery {
    pub fn from_query_string(query: &str) -> Self {
        let mut raw = Self::default();
        let mut pairs = serde_urlencoded::from_str::<Vec<(String, String)>>(query).unwrap_or_default();

        for (key, value) in pairs.drain(..) {
            match key.to_ascii_uppercase().as_str() {
                "SERVICE" => raw.service = Some(value),
                "REQUEST" => raw.request = Some(value),
                "VERSION" => raw.version = Some(value),
                "TYPENAMES" | "TYPENAME" => raw.type_names = Some(value),
                "RESULT_TYPE" | "RESULTTYPE" => raw.result_type = Some(value),
                "COUNT" => raw.count = Some(value),
                "MAX_FEATURES" | "MAXFEATURES" => raw.max_features = Some(value),
                "START_INDEX" | "STARTINDEX" => raw.start_index = Some(value),
                "OFFSET" => raw.offset = Some(value),
                "OUTPUT_FORMAT" | "OUTPUTFORMAT" => raw.output_format = Some(value),
                "SRSNAME" | "SRS_NAME" => raw.srs_name = Some(value),
                "BBOX" => raw.bbox = Some(value),
                "FILTER" => raw.filter = Some(value),
                "CQL_FILTER" => raw.cql_filter = Some(value),
                "CQL2_FILTER" => raw.cql2_filter = Some(value),
                "PROPERTYNAME" | "PROPERTY_NAME" => raw.property_name = Some(value),
                _ => {}
            }
        }

        raw
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResultType {
    Results,
    Hits,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutputFormat {
    Gml32,
}

impl OutputFormat {
    pub const MEDIA_TYPE: &'static str = "application/gml+xml; version=3.2";
}

#[derive(Clone, Debug, PartialEq)]
pub struct DescribeFeatureTypeRequest {
    pub type_name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GetFeatureRequest {
    pub type_name: String,
    pub result_type: ResultType,
    pub count: Option<i64>,
    pub start_index: i64,
    pub output_format: OutputFormat,
    pub srs_name: Crs,
    pub property_names: Option<Vec<String>>,
    pub filter: Option<FilterInput>,
}

impl GetFeatureRequest {
    /// Resolve a filter against the exposed feature source. All property
    /// references and geometry filters are validated here, before the query is
    /// compiled with bound SQL parameters.
    pub fn feature_filter(&self, layer: &Layer, source: &georust_postgis::FeatureSource) -> Result<Option<FeatureFilter>, WfsError> {
        if let Some(filter) = &self.filter {
            return compile_filter(filter, layer, source).map(Some);
        }
        Ok(None)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    GetCapabilities,
    DescribeFeatureType(DescribeFeatureTypeRequest),
    GetFeature(GetFeatureRequest),
}

#[derive(Debug, PartialEq)]
pub enum WfsRequest {
    GetCapabilities,
    DescribeFeatureType(DescribeFeatureTypeRequest),
    GetFeature(GetFeatureRequest),
    Transaction(Vec<TransactionOperation>),
}

pub fn parse_get(query: &str) -> Result<WfsRequest, WfsError> {
    let raw = RawWfsQuery::from_query_string(query);

    if let Some(service) = non_empty(raw.service.as_deref())
        && !service.eq_ignore_ascii_case("WFS")
    {
        return Err(WfsError::invalid(
            "SERVICE",
            format!("The service `{service}` is not WFS."),
        ));
    }

    validate_version(raw.version.as_deref())?;

    let request = non_empty(raw.request.as_deref()).ok_or_else(|| WfsError::missing("REQUEST"))?;

    match request.to_ascii_uppercase().as_str() {
        "GETCAPABILITIES" => Ok(WfsRequest::GetCapabilities),
        "DESCRIBEFEATURETYPE" => parse_describe(&raw).map(WfsRequest::DescribeFeatureType),
        "GETFEATURE" => parse_get_feature(&raw).map(WfsRequest::GetFeature),
        other => Err(WfsError::operation_not_supported(other)),
    }
}

pub fn parse_post(body: &str) -> Result<WfsRequest, WfsError> {
    let root = parse_xml(body)?;

    match root.name.as_str() {
        "GetCapabilities" => {
            validate_service_version(&root)?;
            Ok(WfsRequest::GetCapabilities)
        }
        "DescribeFeatureType" => {
            validate_service_version(&root)?;
            let type_names = describe_type_names_from_xml(&root)?;
            Ok(WfsRequest::DescribeFeatureType(DescribeFeatureTypeRequest {
                type_name: single_type_name(&type_names)?,
            }))
        }
        "GetFeature" => {
            validate_service_version(&root)?;
            parse_post_get_feature(&root).map(WfsRequest::GetFeature)
        }
        "Transaction" => {
            validate_service_version(&root)?;
            // Parse eagerly so malformed transaction documents fail even
            // before a connection is opened; the handler executes the returned
            // operations inside one database transaction.
            Ok(WfsRequest::Transaction(parse_transaction(&root)?))
        }
        other => Err(WfsError::operation_not_supported(other)),
    }
}

fn parse_describe(raw: &RawWfsQuery) -> Result<DescribeFeatureTypeRequest, WfsError> {
    let value = non_empty(raw.type_names.as_deref()).ok_or_else(|| WfsError::missing("TYPENAMES"))?;
    Ok(DescribeFeatureTypeRequest {
        type_name: single_type_name(value)?,
    })
}

fn parse_get_feature(raw: &RawWfsQuery) -> Result<GetFeatureRequest, WfsError> {
    let type_names = non_empty(raw.type_names.as_deref()).ok_or_else(|| WfsError::missing("TYPENAMES"))?;
    let type_name = single_type_name(type_names)?;

    let result_type = parse_result_type(non_empty(raw.result_type.as_deref()))?;
    let count = parse_count(raw.count.as_deref(), raw.max_features.as_deref())?;
    let start_index = parse_start_index(raw.start_index.as_deref(), raw.offset.as_deref())?;
    let output_format = parse_output_format(non_empty(raw.output_format.as_deref()))?;
    let srs_name = parse_srs_name(non_empty(raw.srs_name.as_deref()))?;
    let property_names = raw
        .property_name
        .as_deref()
        .map(parse_property_names)
        .transpose()?;

    let filter_count = [
        raw.filter.is_some(),
        raw.cql_filter.is_some(),
        raw.cql2_filter.is_some(),
        raw.bbox.is_some(),
    ]
    .into_iter()
    .filter(|present| *present)
    .count();

    if filter_count > 1 {
        return Err(WfsError::invalid(
            "FILTER",
            "Specify at most one of FILTER, CQL_FILTER, CQL2_FILTER, or BBOX.",
        ));
    }

    let filter = if let Some(value) = non_empty(raw.filter.as_deref()) {
        Some(FilterInput::OgcXml(value.to_owned()))
    } else if let Some(value) = non_empty(raw.cql_filter.as_deref()) {
        Some(FilterInput::Cql {
            locator: "CQL_FILTER",
            value: value.to_owned(),
        })
    } else if let Some(value) = non_empty(raw.cql2_filter.as_deref()) {
        Some(FilterInput::Cql {
            locator: "CQL2_FILTER",
            value: value.to_owned(),
        })
    } else if let Some(value) = non_empty(raw.bbox.as_deref()) {
        Some(FilterInput::Bbox(parse_bbox_parameter(value)?))
    } else {
        None
    };

    Ok(GetFeatureRequest {
        type_name,
        result_type,
        count,
        start_index,
        output_format,
        srs_name,
        property_names,
        filter,
    })
}

fn parse_post_get_feature(root: &XmlElement) -> Result<GetFeatureRequest, WfsError> {
    let queries: Vec<&XmlElement> = root.children.iter().collect();

    if queries.is_empty() {
        return Err(WfsError::missing("Query"));
    }
    if queries.len() > 1 {
        return Err(WfsError::invalid(
            "Query",
            "Only one `Query` is supported per GetFeature request.",
        ));
    }
    let query = queries[0];
    if query.name != "Query" {
        return Err(WfsError::invalid(
            "REQUEST",
            format!("Expected a `<Query>` element, found `<{}>`.", query.name),
        ));
    }

    let type_name = query
        .attribute("typeNames")
        .or_else(|| query.attribute("typeName"))
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| WfsError::missing("TYPENAMES"))?;
    let type_name = single_type_name(type_name)?;

    let result_type = parse_result_type(
        root.attribute("resultType")
            .map(str::trim)
            .filter(|value| !value.is_empty()),
    )?;
    let count = parse_count_xml(root.attribute("count").or_else(|| root.attribute("maxFeatures")))?;
    let start_index = parse_start_index_xml(root.attribute("startIndex"))?;
    let output_format = parse_output_format(
        root.attribute("outputFormat")
            .or_else(|| query.attribute("outputFormat"))
            .map(str::trim)
            .filter(|value| !value.is_empty()),
    )?;
    let srs_name = parse_srs_name(
        query
            .attribute("srsName")
            .or_else(|| root.attribute("srsName"))
            .map(str::trim)
            .filter(|value| !value.is_empty()),
    )?;

    let mut property_names = Vec::new();
    let mut filter = None;

    for child in &query.children {
        match child.name.as_str() {
            "PropertyName" => {
                let value = child.text_trimmed();
                if !value.is_empty() {
                    property_names.extend(parse_property_names(value)?);
                }
            }
            "Filter" => {
                if filter.is_some() {
                    return Err(WfsError::invalid(
                        "FILTER",
                        "The `Query` contains more than one `Filter`.",
                    ));
                }
                filter = Some(FilterInput::OgcElement(child.clone()));
            }
            other => {
                return Err(WfsError::invalid(
                    "Query",
                    format!("The `Query` child `<{other}>` is not supported."),
                ));
            }
        }
    }

    let property_names = if property_names.is_empty() {
        None
    } else {
        Some(dedupe_property_names(property_names))
    };

    Ok(GetFeatureRequest {
        type_name,
        result_type,
        count,
        start_index,
        output_format,
        srs_name,
        property_names,
        filter,
    })
}

fn describe_type_names_from_xml(root: &XmlElement) -> Result<Vec<String>, WfsError> {
    let mut names = Vec::new();
    let mut parameter_names = Vec::new();

    for child in &root.children {
        match child.name.as_str() {
            "TypeName" => {
                let value = child.text_trimmed();
                if value.is_empty() {
                    return Err(WfsError::invalid("TYPENAMES", "A `TypeName` element is empty."));
                }
                parameter_names.push(value.to_owned());
            }
            other => {
                return Err(WfsError::invalid(
                    "REQUEST",
                    format!("The `DescribeFeatureType` child `<{other}>` is not supported."),
                ));
            }
        }
    }

    if parameter_names.is_empty()
        && let Some(attr) = root.attribute("typeNames").or_else(|| root.attribute("typeName"))
        && !attr.trim().is_empty()
    {
        parameter_names.push(attr.trim().to_owned());
    }

    if parameter_names.is_empty() {
        return Err(WfsError::missing("TYPENAMES"));
    }

    for value in parameter_names {
        for part in value.split(',') {
            let part = part.trim();
            if part.is_empty() {
                return Err(WfsError::invalid(
                    "TYPENAMES",
                    "The TYPENAMES parameter contains an empty name.",
                ));
            }
            if !names.iter().any(|existing| existing == part) {
                names.push(part.to_owned());
            }
        }
    }

    Ok(names)
}

fn single_type_name(value: &str) -> Result<String, WfsError> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();

    if parts.len() != 1 || parts[0].is_empty() {
        return Err(WfsError::invalid(
            "TYPENAMES",
            "Specify exactly one non-empty feature type name.",
        ));
    }

    Ok(parts[0].to_owned())
}

fn parse_result_type(value: Option<&str>) -> Result<ResultType, WfsError> {
    match value {
        None => Ok(ResultType::Results),
        Some(value) if value.eq_ignore_ascii_case("results") => Ok(ResultType::Results),
        Some(value) if value.eq_ignore_ascii_case("hits") => Ok(ResultType::Hits),
        Some(value) => Err(WfsError::invalid(
            "RESULT_TYPE",
            format!("The result type `{value}` is not supported; use results or hits."),
        )),
    }
}

fn parse_count(count: Option<&str>, max_features: Option<&str>) -> Result<Option<i64>, WfsError> {
    let count = non_empty(count);
    let max_features = non_empty(max_features);

    match (count, max_features) {
        (Some(count), Some(max_features)) if count != max_features => Err(WfsError::invalid(
            "COUNT",
            "COUNT and MAX_FEATURES disagree; specify only one.",
        )),
        (Some(value), _) | (None, Some(value)) => parse_count_value(value, "COUNT").map(Some),
        (None, None) => Ok(None),
    }
}

fn parse_count_xml(value: Option<&str>) -> Result<Option<i64>, WfsError> {
    match non_empty(value) {
        Some(value) => parse_count_value(value, "COUNT").map(Some),
        None => Ok(None),
    }
}

fn parse_count_value(value: &str, locator: &str) -> Result<i64, WfsError> {
    let count = value
        .parse::<i64>()
        .map_err(|_| WfsError::invalid(locator, format!("The {locator} value must be an integer.")))?;

    if count < 1 {
        return Err(WfsError::invalid(
            locator,
            format!("The {locator} value must be at least 1."),
        ));
    }

    Ok(count)
}

fn parse_start_index(start_index: Option<&str>, offset: Option<&str>) -> Result<i64, WfsError> {
    let start_index = non_empty(start_index);
    let offset = non_empty(offset);

    match (start_index, offset) {
        (Some(start), Some(offset)) if start != offset => Err(WfsError::invalid(
            "START_INDEX",
            "START_INDEX and OFFSET disagree; specify only one.",
        )),
        (Some(value), _) | (None, Some(value)) => parse_start_index_value(value),
        (None, None) => Ok(0),
    }
}

fn parse_start_index_xml(value: Option<&str>) -> Result<i64, WfsError> {
    match non_empty(value) {
        Some(value) => parse_start_index_value(value),
        None => Ok(0),
    }
}

fn parse_start_index_value(value: &str) -> Result<i64, WfsError> {
    let start_index = value
        .parse::<i64>()
        .map_err(|_| WfsError::invalid("START_INDEX", "The START_INDEX value must be an integer."))?;

    if start_index < 0 {
        return Err(WfsError::invalid(
            "START_INDEX",
            "The START_INDEX value must not be negative.",
        ));
    }

    Ok(start_index)
}

fn parse_output_format(value: Option<&str>) -> Result<OutputFormat, WfsError> {
    let Some(value) = value else {
        return Ok(OutputFormat::Gml32);
    };
    let normalized = value.trim().to_ascii_lowercase();
    let normalized = normalized.split(';').next().unwrap_or("").trim();

    if normalized == "gml32"
        || normalized == "gml3.2"
        || normalized == "gml/3.2"
        || normalized == "application/gml+xml"
        || normalized == "text/xml"
    {
        Ok(OutputFormat::Gml32)
    } else {
        Err(WfsError::invalid(
            "OUTPUTFORMAT",
            format!("The output format `{value}` is not supported; use GML 3.2."),
        ))
    }
}

fn parse_srs_name(value: Option<&str>) -> Result<Crs, WfsError> {
    let Some(value) = value else {
        return Ok(Crs::Crs84);
    };
    Crs::parse(value).map_err(|_| {
        WfsError::invalid(
            "SRSNAME",
            format!("The SRSNAME `{value}` is not supported; use CRS84, EPSG:4326, or EPSG:3857."),
        )
    })
}

fn parse_property_names(value: &str) -> Result<Vec<String>, WfsError> {
    let mut names = Vec::new();

    for part in value.split(',') {
        let part = part.trim();
        if part.is_empty() {
            return Err(WfsError::invalid(
                "PROPERTYNAME",
                "The PROPERTYNAME parameter contains an empty property name.",
            ));
        }
        names.push(normalize_property_name(part));
    }

    if names.is_empty() {
        return Err(WfsError::invalid(
            "PROPERTYNAME",
            "Specify at least one property name.",
        ));
    }

    Ok(dedupe_property_names(names))
}

fn normalize_property_name(raw: &str) -> String {
    let trimmed = raw.trim().trim_start_matches("./");
    trimmed.rsplit(':').next().unwrap_or(trimmed).trim().to_owned()
}

fn dedupe_property_names(names: Vec<String>) -> Vec<String> {
    let mut unique = Vec::with_capacity(names.len());
    for name in names {
        if !unique.iter().any(|existing| existing == &name) {
            unique.push(name);
        }
    }
    unique
}

fn parse_bbox_parameter(value: &str) -> Result<BoundingBox, WfsError> {
    let parts: Vec<&str> = value.split(',').map(str::trim).collect();
    if parts.len() != 4 && parts.len() != 5 {
        return Err(WfsError::invalid(
            "BBOX",
            "The BBOX parameter must contain four or five comma-separated values.",
        ));
    }

    let mut values = Vec::with_capacity(4);
    for part in &parts[..4] {
        let number = part
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .ok_or_else(|| WfsError::invalid("BBOX", "The BBOX values must be finite numbers."))?;
        values.push(number);
    }

    let crs = match parts.get(4) {
        Some(value) if !value.is_empty() => Crs::parse(value).map_err(|_| {
            WfsError::invalid(
                "BBOX",
                format!("The BBOX CRS `{value}` is not supported; use CRS84, EPSG:4326, or EPSG:3857."),
            )
        })?,
        Some(_) => return Err(WfsError::invalid("BBOX", "The BBOX CRS value is empty.")),
        None => Crs::Crs84,
    };

    let (min_x, min_y) = crs.to_xy(values[0], values[1]);
    let (max_x, max_y) = crs.to_xy(values[2], values[3]);
    let bbox = BoundingBox::new(min_x, min_y, max_x, max_y)
        .map_err(|error| WfsError::invalid("BBOX", format!("The BBOX is invalid: {error}.")))?;

    if crs == Crs::Crs84 {
        Ok(bbox)
    } else {
        let transformer = Transformer::new(crs, Crs::Crs84)
            .map_err(|error| WfsError::invalid("BBOX", format!("The BBOX CRS is unusable: {error}.")))?;
        transformer
            .transform_bounding_box(&bbox)
            .map_err(|error| WfsError::invalid("BBOX", format!("The BBOX could not be transformed: {error}.")))
    }
}

fn validate_service_version(root: &XmlElement) -> Result<(), WfsError> {
    if let Some(service) = root.attribute("service").map(str::trim).filter(|value| !value.is_empty())
        && !service.eq_ignore_ascii_case("WFS")
    {
        return Err(WfsError::invalid(
            "SERVICE",
            format!("The service `{service}` is not WFS."),
        ));
    }
    validate_version(root.attribute("version"))
}

fn validate_version(version: Option<&str>) -> Result<(), WfsError> {
    if let Some(version) = non_empty(version)
        && !matches!(version, "2.0" | "2.0.0")
    {
        return Err(WfsError::invalid(
            "VERSION",
            format!("Version `{version}` is not supported; use 2.0.0."),
        ));
    }
    Ok(())
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

impl FilterInput {
    /// Resolve this filter against a layer and source. Used by transaction
    /// execution as well as GetFeature.
    pub fn compile(
        &self,
        layer: &Layer,
        source: &georust_postgis::FeatureSource,
    ) -> Result<FeatureFilter, WfsError> {
        compile_filter(self, layer, source)
    }
}
