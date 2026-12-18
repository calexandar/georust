use georust_geometry::{BoundingBox, Crs};
use georust_render::{MAX_DIMENSION, MAX_PIXELS};

use super::WmsError;

/// The most layers a single map request may draw.
pub const MAX_LAYERS: usize = 10;
/// The most features a single map request may load across all layers.
pub const MAX_RENDER_FEATURES: usize = 50_000;
/// The most features GetFeatureInfo returns.
pub const MAX_FEATURE_INFO_COUNT: usize = 10;

/// Raw WMS query parameters. Every field is a string so missing and malformed
/// values are distinguished before conversion.
#[derive(Default)]
pub struct RawWmsQuery {
    pub service: Option<String>,
    pub request: Option<String>,
    pub version: Option<String>,
    pub layers: Option<String>,
    pub styles: Option<String>,
    pub crs: Option<String>,
    pub bbox: Option<String>,
    pub width: Option<String>,
    pub height: Option<String>,
    pub format: Option<String>,
    pub transparent: Option<String>,
    pub bgcolor: Option<String>,
    pub query_layers: Option<String>,
    pub i: Option<String>,
    pub j: Option<String>,
    pub x: Option<String>,
    pub y: Option<String>,
    pub info_format: Option<String>,
    pub feature_count: Option<String>,
}

impl RawWmsQuery {
    /// Read WMS parameters from a query string. Parameter names are matched
    /// case-insensitively, as WMS 1.3.0 requires, and the last duplicate wins.
    pub fn from_query_string(query: &str) -> Self {
        let mut raw = Self::default();
        let mut pairs = serde_urlencoded::from_str::<Vec<(String, String)>>(query).unwrap_or_default();

        for (key, value) in pairs.drain(..) {
            match key.to_ascii_uppercase().as_str() {
                "SERVICE" => raw.service = Some(value),
                "REQUEST" => raw.request = Some(value),
                "VERSION" => raw.version = Some(value),
                "LAYERS" => raw.layers = Some(value),
                "STYLES" => raw.styles = Some(value),
                "CRS" | "SRS" => raw.crs = Some(value),
                "BBOX" => raw.bbox = Some(value),
                "WIDTH" => raw.width = Some(value),
                "HEIGHT" => raw.height = Some(value),
                "FORMAT" => raw.format = Some(value),
                "TRANSPARENT" => raw.transparent = Some(value),
                "BGCOLOR" => raw.bgcolor = Some(value),
                "QUERY_LAYERS" => raw.query_layers = Some(value),
                "I" => raw.i = Some(value),
                "J" => raw.j = Some(value),
                "X" => raw.x = Some(value),
                "Y" => raw.y = Some(value),
                "INFO_FORMAT" => raw.info_format = Some(value),
                "FEATURE_COUNT" => raw.feature_count = Some(value),
                _ => {}
            }
        }

        raw
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    GetCapabilities,
    GetMap(GetMapRequest),
    GetFeatureInfo(GetFeatureInfoRequest),
}

#[derive(Clone, Debug, PartialEq)]
pub struct GetMapRequest {
    pub layers: Vec<String>,
    pub styles: Vec<String>,
    pub crs: Crs,
    pub bbox: BoundingBox,
    pub width: u32,
    pub height: u32,
    pub transparent: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GetFeatureInfoRequest {
    pub query_layers: Vec<String>,
    pub crs: Crs,
    pub bbox: BoundingBox,
    pub width: u32,
    pub height: u32,
    pub i: u32,
    pub j: u32,
    pub feature_count: usize,
}

pub fn parse(raw: &RawWmsQuery) -> Result<Operation, WmsError> {
    if let Some(service) = non_empty(raw.service.as_deref())
        && !service.eq_ignore_ascii_case("WMS")
    {
        return Err(WmsError::invalid(
            "SERVICE",
            format!("The service `{service}` is not WMS."),
        ));
    }

    if let Some(version) = non_empty(raw.version.as_deref())
        && version != "1.3.0"
        && version != "1.3"
    {
        return Err(WmsError::invalid(
            "VERSION",
            format!("Version `{version}` is not supported; use 1.3.0."),
        ));
    }

    let request = non_empty(raw.request.as_deref()).ok_or_else(|| WmsError::missing("REQUEST"))?;

    match request.to_ascii_uppercase().as_str() {
        "GETCAPABILITIES" => Ok(Operation::GetCapabilities),
        "GETMAP" => parse_get_map(raw).map(Operation::GetMap),
        "GETFEATUREINFO" => parse_get_feature_info(raw).map(Operation::GetFeatureInfo),
        other => Err(WmsError::operation_not_supported(other)),
    }
}

fn parse_get_map(raw: &RawWmsQuery) -> Result<GetMapRequest, WmsError> {
    let layers = parse_layers(raw.layers.as_deref())?;
    let styles = parse_styles(raw.styles.as_deref(), layers.len())?;
    let crs = parse_crs(raw.crs.as_deref())?;
    let bbox = parse_bbox(raw.bbox.as_deref(), crs)?;
    let width = parse_dimension("WIDTH", raw.width.as_deref())?;
    let height = parse_dimension("HEIGHT", raw.height.as_deref())?;
    parse_map_format(raw.format.as_deref())?;
    let transparent = parse_bool("TRANSPARENT", raw.transparent.as_deref())?.unwrap_or(false);

    Ok(GetMapRequest {
        layers,
        styles,
        crs,
        bbox,
        width,
        height,
        transparent,
    })
}

fn parse_get_feature_info(raw: &RawWmsQuery) -> Result<GetFeatureInfoRequest, WmsError> {
    let layers = parse_layers(raw.layers.as_deref())?;
    let query_layers = parse_layers(raw.query_layers.as_deref())?;

    if query_layers.len() > layers.len()
        || query_layers
            .iter()
            .any(|query| !layers.iter().any(|layer| layer.eq_ignore_ascii_case(query)))
    {
        let query = query_layers.first().map(String::as_str).unwrap_or_default();
        return Err(WmsError::layer_not_queryable(query));
    }

    let crs = parse_crs(raw.crs.as_deref())?;
    let bbox = parse_bbox(raw.bbox.as_deref(), crs)?;
    let width = parse_dimension("WIDTH", raw.width.as_deref())?;
    let height = parse_dimension("HEIGHT", raw.height.as_deref())?;
    parse_map_format(raw.format.as_deref())?;
    parse_info_format(raw.info_format.as_deref())?;

    let i = parse_pixel("I", raw.i.as_deref().or(raw.x.as_deref()), width)?;
    let j = parse_pixel("J", raw.j.as_deref().or(raw.y.as_deref()), height)?;
    let feature_count = parse_feature_count(raw.feature_count.as_deref())?;

    Ok(GetFeatureInfoRequest {
        query_layers,
        crs,
        bbox,
        width,
        height,
        i,
        j,
        feature_count,
    })
}

fn parse_layers(value: Option<&str>) -> Result<Vec<String>, WmsError> {
    let value = non_empty(value).ok_or_else(|| WmsError::missing("LAYERS"))?;
    let mut layers = Vec::new();

    for layer in value.split(',') {
        let layer = layer.trim();

        if layer.is_empty() {
            return Err(WmsError::invalid(
                "LAYERS",
                "The LAYERS parameter contains an empty layer name.",
            ));
        }

        if !layers.iter().any(|existing: &String| existing == layer) {
            layers.push(layer.to_owned());
        }
    }

    if layers.is_empty() {
        return Err(WmsError::missing("LAYERS"));
    }

    if layers.len() > MAX_LAYERS {
        return Err(WmsError::invalid(
            "LAYERS",
            format!("At most {MAX_LAYERS} layers may be requested at once."),
        ));
    }

    Ok(layers)
}

fn parse_styles(value: Option<&str>, layers: usize) -> Result<Vec<String>, WmsError> {
    let Some(value) = non_empty(value) else {
        return Ok(vec!["default".to_owned(); layers]);
    };

    let styles: Vec<String> = value
        .split(',')
        .map(|style| {
            let style = style.trim();
            if style.is_empty() {
                "default".to_owned()
            } else {
                style.to_owned()
            }
        })
        .collect();

    if styles.len() != layers {
        return Err(WmsError::invalid(
            "STYLES",
            format!("STYLES must list exactly one style for each of the {layers} requested layers."),
        ));
    }

    Ok(styles)
}

fn parse_crs(value: Option<&str>) -> Result<Crs, WmsError> {
    let value = non_empty(value).ok_or_else(|| WmsError::missing("CRS"))?;

    Crs::parse(value).map_err(|_| WmsError::invalid_crs(value))
}

fn parse_bbox(value: Option<&str>, crs: Crs) -> Result<BoundingBox, WmsError> {
    let value = non_empty(value).ok_or_else(|| WmsError::missing("BBOX"))?;
    let values = value
        .split(',')
        .map(str::trim)
        .map(|part| {
            part.parse::<f64>()
                .map_err(|_| WmsError::invalid("BBOX", "The BBOX parameter must contain four numbers."))
        })
        .collect::<Result<Vec<_>, _>>()?;

    if values.len() != 4 {
        return Err(WmsError::invalid(
            "BBOX",
            "The BBOX parameter must contain four numbers.",
        ));
    }

    if !values.iter().all(|value| value.is_finite()) {
        return Err(WmsError::invalid(
            "BBOX",
            "The BBOX parameter must contain finite numbers.",
        ));
    }

    if values[0] > values[2] || values[1] > values[3] {
        return Err(WmsError::invalid(
            "BBOX",
            "The BBOX minimums must not exceed its maximums.",
        ));
    }

    let (min_x, min_y) = crs.to_xy(values[0], values[1]);
    let (max_x, max_y) = crs.to_xy(values[2], values[3]);

    let bbox = BoundingBox::new(min_x, min_y, max_x, max_y)
        .map_err(|error| WmsError::invalid("BBOX", format!("The BBOX parameter is invalid: {error}.")))?;

    if bbox.min_x >= bbox.max_x || bbox.min_y >= bbox.max_y {
        return Err(WmsError::invalid(
            "BBOX",
            "The BBOX parameter must have a non-zero width and height.",
        ));
    }

    Ok(bbox)
}

fn parse_dimension(parameter: &str, value: Option<&str>) -> Result<u32, WmsError> {
    let value = non_empty(value).ok_or_else(|| WmsError::missing(parameter))?;
    let value = value
        .parse::<u32>()
        .map_err(|_| WmsError::invalid(parameter, format!("The {parameter} parameter must be an integer.")))?;

    if value == 0 || value > MAX_DIMENSION {
        return Err(WmsError::invalid(
            parameter,
            format!("The {parameter} parameter must be between 1 and {MAX_DIMENSION}."),
        ));
    }

    Ok(value)
}

fn parse_pixel(parameter: &str, value: Option<&str>, limit: u32) -> Result<u32, WmsError> {
    let value = non_empty(value).ok_or_else(|| WmsError::missing(parameter))?;
    let value = value
        .parse::<u32>()
        .map_err(|_| WmsError::invalid(parameter, format!("The {parameter} parameter must be an integer.")))?;

    if value >= limit {
        return Err(WmsError::invalid(
            parameter,
            format!("The {parameter} parameter must be less than {limit}."),
        ));
    }

    Ok(value)
}

fn parse_feature_count(value: Option<&str>) -> Result<usize, WmsError> {
    let Some(value) = non_empty(value) else {
        return Ok(1);
    };

    let value = value
        .parse::<usize>()
        .map_err(|_| WmsError::invalid("FEATURE_COUNT", "The FEATURE_COUNT parameter must be an integer."))?;

    if value == 0 || value > MAX_FEATURE_INFO_COUNT {
        return Err(WmsError::invalid(
            "FEATURE_COUNT",
            format!("The FEATURE_COUNT parameter must be between 1 and {MAX_FEATURE_INFO_COUNT}."),
        ));
    }

    Ok(value)
}

fn parse_map_format(value: Option<&str>) -> Result<(), WmsError> {
    let value = non_empty(value).ok_or_else(|| WmsError::missing("FORMAT"))?;

    if value.eq_ignore_ascii_case("image/png") {
        Ok(())
    } else {
        Err(WmsError::invalid_format(value))
    }
}

fn parse_info_format(value: Option<&str>) -> Result<(), WmsError> {
    let value = non_empty(value).ok_or_else(|| WmsError::missing("INFO_FORMAT"))?;

    if value.eq_ignore_ascii_case("application/json") || value.eq_ignore_ascii_case("text/json") {
        Ok(())
    } else {
        Err(WmsError::invalid_format(value))
    }
}

fn parse_bool(parameter: &str, value: Option<&str>) -> Result<Option<bool>, WmsError> {
    let Some(value) = non_empty(value) else {
        return Ok(None);
    };

    if value.eq_ignore_ascii_case("TRUE") || value == "1" {
        Ok(Some(true))
    } else if value.eq_ignore_ascii_case("FALSE") || value == "0" {
        Ok(Some(false))
    } else {
        Err(WmsError::invalid(
            parameter,
            format!("The {parameter} parameter must be TRUE or FALSE."),
        ))
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

/// The WMS spec caps the image area; the renderer enforces the same bound.
pub fn ensure_pixel_budget(width: u32, height: u32) -> Result<(), WmsError> {
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(WmsError::invalid(
            "WIDTH",
            format!("The map may contain at most {MAX_PIXELS} pixels."),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CRS84: &str = "CRS:84";
    const EPSG_4326: &str = "EPSG:4326";

    fn map_query(extra: &[(&str, &str)]) -> RawWmsQuery {
        let mut raw = RawWmsQuery {
            service: Some("WMS".to_owned()),
            request: Some("GetMap".to_owned()),
            version: Some("1.3.0".to_owned()),
            layers: Some("layer-id".to_owned()),
            styles: Some("default".to_owned()),
            crs: Some(CRS84.to_owned()),
            bbox: Some("2,48,3,49".to_owned()),
            width: Some("256".to_owned()),
            height: Some("256".to_owned()),
            format: Some("image/png".to_owned()),
            ..Default::default()
        };

        for (field, value) in extra {
            match *field {
                "crs" => raw.crs = Some((*value).to_owned()),
                "bbox" => raw.bbox = Some((*value).to_owned()),
                "width" => raw.width = Some((*value).to_owned()),
                "height" => raw.height = Some((*value).to_owned()),
                "format" => raw.format = Some((*value).to_owned()),
                "layers" => raw.layers = Some((*value).to_owned()),
                "styles" => raw.styles = Some((*value).to_owned()),
                other => panic!("unexpected field {other}"),
            }
        }

        raw
    }

    #[test]
    fn parses_get_map_and_axis_order() {
        let Operation::GetMap(map) = parse(&map_query(&[])).expect("the map request should parse") else {
            panic!("expected GetMap");
        };

        assert_eq!(map.crs, Crs::Crs84);
        assert_eq!(map.bbox, BoundingBox::new(2.0, 48.0, 3.0, 49.0).unwrap());
        assert_eq!(map.width, 256);
        assert_eq!(map.styles, vec!["default".to_owned()]);

        let Operation::GetMap(map) =
            parse(&map_query(&[("crs", EPSG_4326), ("bbox", "48,2,49,3")])).expect("the map request should parse")
        else {
            panic!("expected GetMap");
        };

        assert_eq!(map.crs, Crs::Epsg4326);
        assert_eq!(map.bbox, BoundingBox::new(2.0, 48.0, 3.0, 49.0).unwrap());
    }

    #[test]
    fn parses_get_capabilities() {
        let raw = RawWmsQuery {
            service: Some("WMS".to_owned()),
            request: Some("GetCapabilities".to_owned()),
            ..Default::default()
        };

        assert_eq!(
            parse(&raw).expect("capabilities should parse"),
            Operation::GetCapabilities
        );
    }

    #[test]
    fn parses_get_feature_info_pixels() {
        let raw = RawWmsQuery {
            service: Some("WMS".to_owned()),
            request: Some("GetFeatureInfo".to_owned()),
            version: Some("1.3.0".to_owned()),
            layers: Some("one,two".to_owned()),
            query_layers: Some("two".to_owned()),
            styles: Some("default,default".to_owned()),
            crs: Some(EPSG_4326.to_owned()),
            bbox: Some("48,2,49,3".to_owned()),
            width: Some("100".to_owned()),
            height: Some("100".to_owned()),
            format: Some("image/png".to_owned()),
            i: Some("35".to_owned()),
            j: Some("14".to_owned()),
            info_format: Some("application/json".to_owned()),
            feature_count: Some("2".to_owned()),
            ..Default::default()
        };

        let Operation::GetFeatureInfo(info) = parse(&raw).expect("feature info should parse") else {
            panic!("expected GetFeatureInfo");
        };

        assert_eq!(info.query_layers, vec!["two".to_owned()]);
        assert_eq!(info.i, 35);
        assert_eq!(info.j, 14);
        assert_eq!(info.feature_count, 2);
    }

    #[test]
    fn rejects_invalid_requests() {
        let missing = RawWmsQuery {
            request: Some("GetMap".to_owned()),
            ..Default::default()
        };
        assert!(parse(&missing).is_err());

        for raw in [
            map_query(&[("crs", "EPSG:2154")]),
            map_query(&[("bbox", "3,49,2,48")]),
            map_query(&[("bbox", "2,48,2,49")]),
            map_query(&[("format", "image/jpeg")]),
            map_query(&[("width", "0")]),
            map_query(&[("width", "2049")]),
            map_query(&[("layers", "")]),
            map_query(&[("layers", "one,two"), ("styles", "default")]),
            map_query(&[("styles", "default,default")]),
        ] {
            assert!(parse(&raw).is_err());
        }
    }
}
