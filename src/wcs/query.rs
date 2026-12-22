use georust_geometry::Crs;
use georust_raster::{ColorMap, MAX_DIMENSION, Resampling};

use super::WcsError;

/// The most coverage identifiers one DescribeCoverage request may list.
pub const MAX_COVERAGE_IDS: usize = 20;

/// Raw WCS 2.0.1 KVP query parameters. Scalar parameters keep their raw string
/// so missing and malformed values stay distinguishable; repeatable subset and
/// scaling parameters keep every occurrence.
#[derive(Default)]
pub struct RawWcsQuery {
    pub service: Option<String>,
    pub request: Option<String>,
    pub version: Option<String>,
    pub coverage_id: Option<String>,
    pub format: Option<String>,
    pub subsets: Vec<String>,
    pub scale_sizes: Vec<String>,
    pub range_subset: Option<String>,
    pub interpolation: Option<String>,
    pub color_map: Option<String>,
    pub color_range: Option<String>,
}

impl RawWcsQuery {
    /// Read WCS parameters from a query string. Parameter names are matched
    /// case-insensitively and the last scalar value wins.
    pub fn from_query_string(query: &str) -> Self {
        let mut raw = Self::default();
        let mut pairs = serde_urlencoded::from_str::<Vec<(String, String)>>(query).unwrap_or_default();

        for (key, value) in pairs.drain(..) {
            match key.to_ascii_uppercase().as_str() {
                "SERVICE" => raw.service = Some(value),
                "REQUEST" => raw.request = Some(value),
                "VERSION" => raw.version = Some(value),
                "COVERAGEID" => raw.coverage_id = Some(value),
                "FORMAT" => raw.format = Some(value),
                "SUBSET" => raw.subsets.push(value),
                "SCALESIZE" => raw.scale_sizes.push(value),
                "RANGESUBSET" => {
                    raw.range_subset = Some(match raw.range_subset {
                        Some(existing) => format!("{existing},{value}"),
                        None => value,
                    });
                }
                "INTERPOLATION" => raw.interpolation = Some(value),
                "COLORMAP" | "COLOR_MAP" => raw.color_map = Some(value),
                "COLORRANGE" | "COLOR_RANGE" => raw.color_range = Some(value),
                _ => {}
            }
        }

        raw
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Operation {
    GetCapabilities,
    DescribeCoverage(DescribeCoverageRequest),
    GetCoverage(GetCoverageRequest),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DescribeCoverageRequest {
    pub coverage_ids: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoverageFormat {
    Tiff,
    Png,
}

impl CoverageFormat {
    pub fn media_type(self) -> &'static str {
        match self {
            Self::Tiff => "image/tiff",
            Self::Png => "image/png",
        }
    }
}

/// A half-open or closed native-CRS axis interval from `SUBSET=axis(min,max)`.
#[derive(Clone, Debug, PartialEq)]
pub struct AxisSubset {
    pub min: f64,
    pub max: f64,
    pub crs: Option<Crs>,
}

/// Requested native-CRS subsets. Coordinates are internal x/y (longitude and
/// latitude for geographic rasters); `Long`/`Lat` are accepted as aliases.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SubsetSelection {
    pub x: Option<AxisSubset>,
    pub y: Option<AxisSubset>,
}

impl SubsetSelection {
    /// The requested subset clipped later against the raster extent, or the
    /// full raster extent when one axis was omitted.
    pub fn bounds(&self, extent: [f64; 4]) -> [f64; 4] {
        [
            self.x.as_ref().map_or(extent[0], |subset| subset.min),
            self.y.as_ref().map_or(extent[1], |subset| subset.min),
            self.x.as_ref().map_or(extent[2], |subset| subset.max),
            self.y.as_ref().map_or(extent[3], |subset| subset.max),
        ]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GetCoverageRequest {
    pub coverage_id: String,
    pub format: CoverageFormat,
    pub subset: SubsetSelection,
    pub scale_x: Option<u32>,
    pub scale_y: Option<u32>,
    pub bands: Option<Vec<u32>>,
    pub resampling: Resampling,
    pub color_map: ColorMap,
    pub color_range: Option<(f64, f64)>,
}

pub fn parse(raw: &RawWcsQuery) -> Result<Operation, WcsError> {
    if let Some(service) = non_empty(raw.service.as_deref())
        && !service.eq_ignore_ascii_case("WCS")
    {
        return Err(WcsError::invalid(
            "SERVICE",
            format!("The service `{service}` is not WCS."),
        ));
    }

    if let Some(version) = non_empty(raw.version.as_deref())
        && !matches!(version, "2.0" | "2.0.0" | "2.0.1")
    {
        return Err(WcsError::invalid(
            "VERSION",
            format!("Version `{version}` is not supported; use 2.0.1."),
        ));
    }

    let request = non_empty(raw.request.as_deref()).ok_or_else(|| WcsError::missing("REQUEST"))?;

    match request.to_ascii_uppercase().as_str() {
        "GETCAPABILITIES" => Ok(Operation::GetCapabilities),
        "DESCRIBECOVERAGE" => parse_describe_coverage(raw).map(Operation::DescribeCoverage),
        "GETCOVERAGE" => parse_get_coverage(raw).map(Operation::GetCoverage),
        other => Err(WcsError::operation_not_supported(other)),
    }
}

fn parse_describe_coverage(raw: &RawWcsQuery) -> Result<DescribeCoverageRequest, WcsError> {
    let value = non_empty(raw.coverage_id.as_deref()).ok_or_else(|| WcsError::missing("COVERAGEID"))?;
    let mut coverage_ids: Vec<String> = Vec::new();

    for identifier in value.split(',') {
        let identifier = identifier.trim();

        if identifier.is_empty() {
            return Err(WcsError::invalid(
                "COVERAGEID",
                "The COVERAGEID parameter contains an empty identifier.",
            ));
        }

        if !coverage_ids.iter().any(|existing| existing == identifier) {
            coverage_ids.push(identifier.to_owned());
        }
    }

    if coverage_ids.len() > MAX_COVERAGE_IDS {
        return Err(WcsError::invalid(
            "COVERAGEID",
            format!("At most {MAX_COVERAGE_IDS} coverage identifiers may be requested at once."),
        ));
    }

    Ok(DescribeCoverageRequest { coverage_ids })
}

fn parse_get_coverage(raw: &RawWcsQuery) -> Result<GetCoverageRequest, WcsError> {
    let coverage_id = non_empty(raw.coverage_id.as_deref()).ok_or_else(|| WcsError::missing("COVERAGEID"))?;

    if coverage_id.contains(',') {
        return Err(WcsError::invalid(
            "COVERAGEID",
            "GetCoverage requests exactly one coverage identifier.",
        ));
    }

    let format = parse_format(raw.format.as_deref())?;
    let subset = parse_subsets(&raw.subsets)?;
    let (scale_x, scale_y) = parse_scale_sizes(&raw.scale_sizes)?;
    let bands = raw.range_subset.as_deref().map(parse_range_subset).transpose()?;

    if format == CoverageFormat::Png && bands.as_ref().is_some_and(|bands| bands.len() != 1) {
        return Err(WcsError::invalid(
            "RANGESUBSET",
            "PNG coverage output supports exactly one band.",
        ));
    }

    let resampling = match non_empty(raw.interpolation.as_deref()) {
        Some(value) => Resampling::parse(value).ok_or_else(|| {
            WcsError::invalid(
                "INTERPOLATION",
                format!("The interpolation `{value}` is not supported; use nearest, bilinear, or cubic."),
            )
        })?,
        None => Resampling::Nearest,
    };

    let requested_color_map = non_empty(raw.color_map.as_deref());
    let requested_color_range = non_empty(raw.color_range.as_deref());

    if format == CoverageFormat::Tiff && (requested_color_map.is_some() || requested_color_range.is_some()) {
        return Err(WcsError::invalid(
            "COLORMAP",
            "COLORMAP and COLORRANGE only apply to image/png coverage output.",
        ));
    }

    let color_map = match requested_color_map {
        Some(value) => ColorMap::parse(value).ok_or_else(|| {
            WcsError::invalid(
                "COLORMAP",
                format!("The color map `{value}` is not supported; use grayscale, viridis, or terrain."),
            )
        })?,
        None => ColorMap::Grayscale,
    };

    let color_range = requested_color_range
        .map(|value| parse_range(value, "COLORRANGE"))
        .transpose()?;

    Ok(GetCoverageRequest {
        coverage_id: coverage_id.to_owned(),
        format,
        subset,
        scale_x,
        scale_y,
        bands,
        resampling,
        color_map,
        color_range,
    })
}

fn parse_format(value: Option<&str>) -> Result<CoverageFormat, WcsError> {
    let value = non_empty(value).ok_or_else(|| WcsError::missing("FORMAT"))?;

    if value.eq_ignore_ascii_case("image/tiff") {
        Ok(CoverageFormat::Tiff)
    } else if value.eq_ignore_ascii_case("image/png") {
        Ok(CoverageFormat::Png)
    } else {
        Err(WcsError::invalid(
            "FORMAT",
            format!("The format `{value}` is not supported; use image/tiff or image/png."),
        ))
    }
}

fn parse_subsets(values: &[String]) -> Result<SubsetSelection, WcsError> {
    let mut selection = SubsetSelection::default();

    for value in values {
        for (head, body) in parse_parenthesized(value, "SUBSET")? {
            let (axis, crs) = match head.split_once(',') {
                Some((axis, crs)) => (axis.trim(), Some(crs.trim())),
                None => (head.trim(), None),
            };

            let crs =
                match crs {
                    Some("") => {
                        return Err(WcsError::invalid("SUBSET", "The SUBSET CRS identifier is empty."));
                    }
                    Some(value) => Some(Crs::parse(value).map_err(|_| {
                        WcsError::invalid("SUBSET", format!("The SUBSET CRS `{value}` is not supported."))
                    })?),
                    None => None,
                };

            let values = body
                .split(',')
                .map(str::trim)
                .map(|part| {
                    part.parse::<f64>()
                        .map_err(|_| WcsError::invalid("SUBSET", "The SUBSET interval must contain two numbers."))
                })
                .collect::<Result<Vec<_>, _>>()?;

            if values.len() != 2 {
                return Err(WcsError::invalid(
                    "SUBSET",
                    "The SUBSET interval must contain two numbers.",
                ));
            }

            if !values.iter().all(|value| value.is_finite()) {
                return Err(WcsError::invalid(
                    "SUBSET",
                    "The SUBSET interval must contain finite numbers.",
                ));
            }

            if values[0] >= values[1] {
                return Err(WcsError::invalid(
                    "SUBSET",
                    "The SUBSET minimum must be less than its maximum.",
                ));
            }

            let axis_subset = AxisSubset {
                min: values[0],
                max: values[1],
                crs,
            };

            match axis_identifier(axis, "SUBSET")? {
                Axis::X => {
                    if selection.x.is_some() {
                        return Err(WcsError::invalid(
                            "SUBSET",
                            "The x axis may only be given once in SUBSET.",
                        ));
                    }
                    selection.x = Some(axis_subset);
                }
                Axis::Y => {
                    if selection.y.is_some() {
                        return Err(WcsError::invalid(
                            "SUBSET",
                            "The y axis may only be given once in SUBSET.",
                        ));
                    }
                    selection.y = Some(axis_subset);
                }
            }
        }
    }

    Ok(selection)
}

fn parse_scale_sizes(values: &[String]) -> Result<(Option<u32>, Option<u32>), WcsError> {
    let mut scale_x = None;
    let mut scale_y = None;

    for value in values {
        for (head, body) in parse_parenthesized(value, "SCALESIZE")? {
            let size = body
                .trim()
                .parse::<u32>()
                .map_err(|_| WcsError::invalid("SCALESIZE", "The SCALESIZE value must be an integer."))?;

            if size == 0 || size > MAX_DIMENSION {
                return Err(WcsError::invalid(
                    "SCALESIZE",
                    format!("The SCALESIZE value must be between 1 and {MAX_DIMENSION}."),
                ));
            }

            match axis_identifier(head.trim(), "SCALESIZE")? {
                Axis::X => {
                    if scale_x.is_some() {
                        return Err(WcsError::invalid("SCALESIZE", "The x axis may only be scaled once."));
                    }
                    scale_x = Some(size);
                }
                Axis::Y => {
                    if scale_y.is_some() {
                        return Err(WcsError::invalid("SCALESIZE", "The y axis may only be scaled once."));
                    }
                    scale_y = Some(size);
                }
            }
        }
    }

    Ok((scale_x, scale_y))
}

fn parse_range_subset(value: &str) -> Result<Vec<u32>, WcsError> {
    let mut bands: Vec<u32> = Vec::new();

    for entry in value.split(',') {
        let entry = entry.trim();

        if entry.is_empty() {
            return Err(WcsError::invalid(
                "RANGESUBSET",
                "The RANGESUBSET parameter contains an empty band identifier.",
            ));
        }

        let lower = entry.to_ascii_lowercase();
        let digits = lower.strip_prefix("band-").unwrap_or(&lower);
        let band = digits.parse::<u32>().ok().filter(|band| *band > 0).ok_or_else(|| {
            WcsError::invalid(
                "RANGESUBSET",
                format!("The band identifier `{entry}` is invalid; use band-1, band-2, ... or 1, 2, ..."),
            )
        })?;

        if !bands.contains(&band) {
            bands.push(band);
        }
    }

    if bands.is_empty() {
        return Err(WcsError::invalid("RANGESUBSET", "Select at least one band."));
    }

    Ok(bands)
}

fn parse_range(value: &str, locator: &str) -> Result<(f64, f64), WcsError> {
    let values = value
        .split(',')
        .map(str::trim)
        .map(|part| {
            part.parse::<f64>()
                .map_err(|_| WcsError::invalid(locator, format!("The {locator} parameter must contain two numbers.")))
        })
        .collect::<Result<Vec<_>, _>>()?;

    if values.len() != 2 || !values.iter().all(|value| value.is_finite()) {
        return Err(WcsError::invalid(
            locator,
            format!("The {locator} parameter must contain two finite numbers."),
        ));
    }

    if values[0] >= values[1] {
        return Err(WcsError::invalid(
            locator,
            format!("The {locator} minimum must be less than its maximum."),
        ));
    }

    Ok((values[0], values[1]))
}

/// Split `head(body)` entries separated by top-level commas, e.g.
/// `x(100), y(200)`. Parentheses delimit each entry.
fn parse_parenthesized(value: &str, locator: &str) -> Result<Vec<(String, String)>, WcsError> {
    let mut entries = Vec::new();
    let mut rest = value.trim();

    while !rest.is_empty() {
        let open = rest.find('(').ok_or_else(|| {
            WcsError::invalid(locator, format!("The {locator} parameter must use axis(value) syntax."))
        })?;
        let close = rest[open + 1..]
            .find(')')
            .map(|index| open + 1 + index)
            .ok_or_else(|| {
                WcsError::invalid(locator, format!("The {locator} parameter must use axis(value) syntax."))
            })?;
        let head = rest[..open].trim();
        let body = rest[open + 1..close].trim();

        if head.is_empty() {
            return Err(WcsError::invalid(
                locator,
                format!("The {locator} parameter is missing its axis name."),
            ));
        }

        entries.push((head.to_owned(), body.to_owned()));
        rest = rest[close + 1..].trim_start();

        if let Some(stripped) = rest.strip_prefix(',') {
            rest = stripped.trim_start();
        } else if !rest.is_empty() {
            return Err(WcsError::invalid(
                locator,
                format!("The {locator} parameter contains unexpected trailing characters."),
            ));
        }
    }

    Ok(entries)
}

enum Axis {
    X,
    Y,
}

fn axis_identifier(value: &str, locator: &str) -> Result<Axis, WcsError> {
    match value.to_ascii_lowercase().as_str() {
        "x" | "long" | "longitude" | "e" | "easting" => Ok(Axis::X),
        "y" | "lat" | "latitude" | "n" | "northing" => Ok(Axis::Y),
        _ => Err(WcsError::invalid(
            locator,
            format!("The axis `{value}` is not supported; use x/Long or y/Lat."),
        )),
    }
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|value| !value.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(request: &str) -> RawWcsQuery {
        RawWcsQuery {
            service: Some("WCS".to_owned()),
            request: Some(request.to_owned()),
            version: Some("2.0.1".to_owned()),
            ..Default::default()
        }
    }

    #[test]
    fn parses_capabilities_and_describe_coverage() {
        assert_eq!(parse(&raw("GetCapabilities")).unwrap(), Operation::GetCapabilities);

        let mut describe = raw("DescribeCoverage");
        describe.coverage_id = Some("one,two".to_owned());
        assert_eq!(
            parse(&describe).unwrap(),
            Operation::DescribeCoverage(DescribeCoverageRequest {
                coverage_ids: vec!["one".to_owned(), "two".to_owned()],
            })
        );
    }

    #[test]
    fn parses_get_coverage_parameters() {
        let mut request = raw("GetCoverage");
        request.coverage_id = Some("coverage-id".to_owned());
        request.format = Some("image/png".to_owned());
        request.subsets = vec!["x,EPSG:4326(-100,-50)".to_owned(), "Lat(10,40)".to_owned()];
        request.scale_sizes = vec!["x(128), y(64)".to_owned()];
        request.range_subset = Some("band-1".to_owned());
        request.interpolation = Some("bilinear".to_owned());
        request.color_map = Some("terrain".to_owned());
        request.color_range = Some("0,255".to_owned());

        let Operation::GetCoverage(coverage) = parse(&request).unwrap() else {
            panic!("expected GetCoverage");
        };

        assert_eq!(coverage.coverage_id, "coverage-id");
        assert_eq!(coverage.format, CoverageFormat::Png);
        assert_eq!(coverage.scale_x, Some(128));
        assert_eq!(coverage.scale_y, Some(64));
        assert_eq!(coverage.bands, Some(vec![1]));
        assert_eq!(coverage.resampling, Resampling::Bilinear);
        assert_eq!(coverage.color_map, ColorMap::Terrain);
        assert_eq!(coverage.color_range, Some((0.0, 255.0)));
        assert_eq!(
            coverage.subset.x.as_ref().map(|axis| (axis.min, axis.max)),
            Some((-100.0, -50.0))
        );
        assert_eq!(
            coverage.subset.y.as_ref().map(|axis| (axis.min, axis.max)),
            Some((10.0, 40.0))
        );
        assert_eq!(
            coverage.subset.x.as_ref().and_then(|axis| axis.crs),
            Some(Crs::Epsg4326)
        );
    }

    #[test]
    fn rejects_invalid_get_coverage_requests() {
        let mut base = raw("GetCoverage");
        base.coverage_id = Some("coverage-id".to_owned());
        base.format = Some("image/tiff".to_owned());

        let mut duplicate = base_copy(&base);
        duplicate.subsets = vec!["x(0,1)".to_owned(), "x(1,2)".to_owned()];
        assert!(parse(&duplicate).is_err());

        let mut reversed = base_copy(&base);
        reversed.subsets = vec!["x(2,1)".to_owned()];
        assert!(parse(&reversed).is_err());

        let mut png_bands = base_copy(&base);
        png_bands.format = Some("image/png".to_owned());
        png_bands.range_subset = Some("1,2".to_owned());
        assert!(parse(&png_bands).is_err());

        let mut tiff_colors = base_copy(&base);
        tiff_colors.color_map = Some("terrain".to_owned());
        assert!(parse(&tiff_colors).is_err());

        let mut bad_format = base_copy(&base);
        bad_format.format = Some("image/jpeg".to_owned());
        assert!(parse(&bad_format).is_err());
    }

    fn base_copy(raw: &RawWcsQuery) -> RawWcsQuery {
        RawWcsQuery {
            service: raw.service.clone(),
            request: raw.request.clone(),
            version: raw.version.clone(),
            coverage_id: raw.coverage_id.clone(),
            format: raw.format.clone(),
            subsets: raw.subsets.clone(),
            scale_sizes: raw.scale_sizes.clone(),
            range_subset: raw.range_subset.clone(),
            interpolation: raw.interpolation.clone(),
            color_map: raw.color_map.clone(),
            color_range: raw.color_range.clone(),
        }
    }
}
