use georust_geometry::{BoundingBox, Crs, CrsError, TransformError, Transformer};

/// Raw query-string values. Every field is a string so Laravel's lenient
/// query extractor cannot silently replace an invalid number with a default.
#[derive(Default)]
#[laravel::query]
pub struct RawItemsQuery {
    pub limit: Option<String>,
    pub offset: Option<String>,
    pub bbox: Option<String>,
    #[serde(rename = "bbox-crs")]
    pub bbox_crs: Option<String>,
    pub crs: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemsQuery {
    pub limit: i64,
    pub offset: i64,
    /// A CRS84 bounding box in x/y order.
    pub bbox: Option<BoundingBox>,
    pub crs: Crs,
}

pub fn parse(raw: &RawItemsQuery, default_limit: i32, max_limit: i32) -> Result<ItemsQuery, String> {
    let crs = parse_output_crs(raw.crs.as_deref())?;
    let bbox_crs = parse_crs("bbox-crs", raw.bbox_crs.as_deref())?;

    let limit = match non_empty(raw.limit.as_deref()) {
        Some(value) => value
            .parse::<i64>()
            .map_err(|_| "The `limit` parameter must be an integer.".to_owned())?,
        None => i64::from(default_limit),
    };

    if limit < 1 {
        return Err("The `limit` parameter must be at least 1.".to_owned());
    }

    if limit > i64::from(max_limit) {
        return Err(format!(
            "The `limit` parameter must be at most {max_limit} for this collection."
        ));
    }

    let offset = match non_empty(raw.offset.as_deref()) {
        Some(value) => value
            .parse::<i64>()
            .map_err(|_| "The `offset` parameter must be an integer.".to_owned())?,
        None => 0,
    };

    if offset < 0 {
        return Err("The `offset` parameter must not be negative.".to_owned());
    }

    let bbox = non_empty(raw.bbox.as_deref())
        .map(|value| parse_bbox(value, bbox_crs))
        .transpose()?;

    Ok(ItemsQuery {
        limit,
        offset,
        bbox,
        crs,
    })
}

pub fn parse_output_crs(value: Option<&str>) -> Result<Crs, String> {
    parse_crs("crs", value)
}

fn parse_crs(parameter: &str, value: Option<&str>) -> Result<Crs, String> {
    let Some(value) = non_empty(value) else {
        return Ok(Crs::Crs84);
    };

    Crs::parse(value).map_err(|error| match error {
        CrsError::Unsupported(value) => format!(
            "The `{parameter}` parameter is not supported: {value}. Supported values are {}.",
            supported_crs()
        ),
        CrsError::Malformed(value) => {
            format!("The `{parameter}` parameter is not a recognized CRS identifier: {value}.")
        }
    })
}

fn parse_bbox(value: &str, bbox_crs: Crs) -> Result<BoundingBox, String> {
    let values = value
        .split(',')
        .map(str::trim)
        .map(|part| {
            part.parse::<f64>()
                .map_err(|_| "The `bbox` parameter must contain numbers.".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;

    if values.len() != 4 && values.len() != 6 {
        return Err("The `bbox` parameter must contain four or six numbers.".to_owned());
    }

    if !values.iter().all(|value| value.is_finite()) {
        return Err("The `bbox` parameter must contain finite numbers.".to_owned());
    }

    if values[0] > values[2] || values[1] > values[3] {
        return Err("The `bbox` minimums must not exceed its maximums.".to_owned());
    }

    if values.len() == 6 && values[4] > values[5] {
        return Err("The `bbox` minimum elevation must not exceed its maximum.".to_owned());
    }

    let (min_x, min_y) = bbox_crs.to_xy(values[0], values[1]);
    let (max_x, max_y) = bbox_crs.to_xy(values[2], values[3]);

    let bbox = BoundingBox::new(min_x, min_y, max_x, max_y)
        .map_err(|error| format!("The `bbox` parameter is invalid: {error}."))?;

    if bbox_crs == Crs::Crs84 {
        return Ok(bbox);
    }

    let transformer = Transformer::new(bbox_crs, Crs::Crs84)
        .map_err(|error| format!("The `bbox-crs` parameter could not be used: {error}."))?;

    transformer.transform_bounding_box(&bbox).map_err(|error| match error {
        TransformError::InvalidLatitude(_) | TransformError::NonFiniteCoordinate => {
            "The `bbox` parameter is outside the valid range for `bbox-crs`.".to_owned()
        }
        _ => format!("The `bbox` parameter could not be transformed: {error}."),
    })
}

fn supported_crs() -> String {
    Crs::SUPPORTED.map(Crs::uri).join(", ")
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CRS84: &str = "http://www.opengis.net/def/crs/OGC/1.3/CRS84";
    const EPSG_4326: &str = "http://www.opengis.net/def/crs/EPSG/0/4326";
    const EPSG_3857: &str = "http://www.opengis.net/def/crs/EPSG/0/3857";

    #[test]
    fn parses_defaults_and_limits() {
        let parsed = parse(&RawItemsQuery::default(), 100, 1_000).expect("defaults should parse");
        assert_eq!(parsed.limit, 100);
        assert_eq!(parsed.offset, 0);
        assert_eq!(parsed.crs, Crs::Crs84);
        assert!(
            parse(
                &RawItemsQuery {
                    limit: Some("0".into()),
                    ..Default::default()
                },
                100,
                1_000
            )
            .is_err()
        );
        assert!(
            parse(
                &RawItemsQuery {
                    limit: Some("1001".into()),
                    ..Default::default()
                },
                100,
                1_000
            )
            .is_err()
        );
    }

    #[test]
    fn parses_four_and_six_value_bboxes() {
        let parsed = parse(
            &RawItemsQuery {
                bbox: Some("-1,-2,3,4".into()),
                ..Default::default()
            },
            100,
            1_000,
        )
        .expect("bbox should parse");

        assert_eq!(
            parsed.bbox,
            Some(BoundingBox {
                min_x: -1.0,
                min_y: -2.0,
                max_x: 3.0,
                max_y: 4.0,
            })
        );

        assert!(
            parse(
                &RawItemsQuery {
                    bbox: Some("-1,-2,3,4,10,20".into()),
                    ..Default::default()
                },
                100,
                1_000,
            )
            .is_ok()
        );

        assert!(
            parse(
                &RawItemsQuery {
                    bbox: Some("-1,-2,3".into()),
                    ..Default::default()
                },
                100,
                1_000,
            )
            .is_err()
        );
    }

    #[test]
    fn interprets_epsg_4326_bboxes_in_latitude_longitude_order() {
        let parsed = parse(
            &RawItemsQuery {
                bbox: Some("48,2,49,3".into()),
                bbox_crs: Some(EPSG_4326.into()),
                ..Default::default()
            },
            100,
            1_000,
        )
        .expect("the bbox should parse");

        let bbox = parsed.bbox.expect("the bbox should be present");
        assert!((bbox.min_x - 2.0).abs() < 1e-9);
        assert!((bbox.min_y - 48.0).abs() < 1e-9);
        assert!((bbox.max_x - 3.0).abs() < 1e-9);
        assert!((bbox.max_y - 49.0).abs() < 1e-9);
    }

    #[test]
    fn transforms_projected_bboxes_into_crs84() {
        let parsed = parse(
            &RawItemsQuery {
                bbox: Some("261000,6250000,262000,6251000".into()),
                bbox_crs: Some(EPSG_3857.into()),
                ..Default::default()
            },
            100,
            1_000,
        )
        .expect("the bbox should parse");

        let bbox = parsed.bbox.expect("the bbox should be present");
        assert!(bbox.min_x < 2.3522 && bbox.max_x > 2.3522);
        assert!(bbox.min_y < 48.8566 && bbox.max_y > 48.8566);
    }

    #[test]
    fn accepts_supported_output_crs_values() {
        for (value, expected) in [
            (None, Crs::Crs84),
            (Some(CRS84), Crs::Crs84),
            (Some(EPSG_4326), Crs::Epsg4326),
            (Some(EPSG_3857), Crs::Epsg3857),
        ] {
            assert_eq!(parse_output_crs(value).expect("the CRS should parse"), expected);
        }
    }

    #[test]
    fn rejects_unsupported_or_malformed_crs_values() {
        for (field, value) in [
            ("crs", "http://www.opengis.net/def/crs/EPSG/0/2154"),
            ("crs", "not-a-crs"),
            ("bbox-crs", "http://www.opengis.net/def/crs/EPSG/0/2154"),
        ] {
            let parsed = parse(
                &RawItemsQuery {
                    crs: (field == "crs").then(|| value.to_owned()),
                    bbox_crs: (field == "bbox-crs").then(|| value.to_owned()),
                    bbox: (field == "bbox-crs").then(|| "-10,-10,10,10".to_owned()),
                    ..Default::default()
                },
                100,
                1_000,
            );

            assert!(parsed.is_err(), "{field}={value}");
        }
    }

    #[test]
    fn rejects_invalid_bbox_values() {
        for bbox in ["1,2,3", "a,b,c,d", "10,0,-10,20", "0,1,0,1,3,2"] {
            assert!(
                parse(
                    &RawItemsQuery {
                        bbox: Some(bbox.into()),
                        ..Default::default()
                    },
                    100,
                    1_000,
                )
                .is_err(),
                "{bbox}"
            );
        }
    }
}
