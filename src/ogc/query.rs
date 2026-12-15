use georust_postgis::BoundingBox;

use crate::ogc::CRS84;

/// Raw query-string values. Every field is a string so Laravel's lenient
/// query extractor cannot silently replace an invalid number with a default.
#[derive(Default)]
#[laravel::query]
pub struct RawItemsQuery {
    pub limit: Option<String>,
    pub offset: Option<String>,
    pub bbox: Option<String>,
    pub crs: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ItemsQuery {
    pub limit: i64,
    pub offset: i64,
    pub bbox: Option<BoundingBox>,
}

pub fn parse(raw: &RawItemsQuery, default_limit: i32, max_limit: i32) -> Result<ItemsQuery, String> {
    validate_crs(raw.crs.as_deref())?;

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

    let bbox = non_empty(raw.bbox.as_deref()).map(parse_bbox).transpose()?;

    Ok(ItemsQuery { limit, offset, bbox })
}

fn parse_bbox(value: &str) -> Result<BoundingBox, String> {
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

    BoundingBox::new(values[0], values[1], values[2], values[3])
        .map_err(|_| "The `bbox` parameter is invalid.".to_owned())
}

pub fn validate_crs(value: Option<&str>) -> Result<(), String> {
    if let Some(crs) = non_empty(value)
        && crs != CRS84
    {
        return Err(format!(
            "The `crs` parameter is not supported. This service returns {CRS84}."
        ));
    }

    Ok(())
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_defaults_and_limits() {
        let parsed = parse(&RawItemsQuery::default(), 100, 1_000).expect("defaults should parse");
        assert_eq!(parsed.limit, 100);
        assert_eq!(parsed.offset, 0);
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
    fn rejects_other_crs_values() {
        assert!(
            parse(
                &RawItemsQuery {
                    crs: Some("http://www.opengis.net/def/crs/EPSG/0/3857".into()),
                    ..Default::default()
                },
                100,
                1_000,
            )
            .is_err()
        );
    }
}
