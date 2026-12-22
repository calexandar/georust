use georust_raster::BandRenderOptions;
use laravel::http::Response;
use laravel::prelude::*;

use crate::geospatial::raster as raster_access;
use crate::geospatial::raster::RasterAccessError;
use crate::wcs::{
    CoverageFormat, DescribeCoverageRequest, GetCoverageRequest, Operation, RawWcsQuery, WcsError, capabilities_xml,
    describe_xml, parse,
};

use super::ogc::{PublishedRaster, published_raster, published_rasters};

pub async fn service(request: Request) -> Response {
    let raw = RawWcsQuery::from_query_string(request.uri().query().unwrap_or_default());

    match parse(&raw) {
        Ok(Operation::GetCapabilities) => capabilities().await,
        Ok(Operation::DescribeCoverage(describe)) => describe_coverage(describe).await,
        Ok(Operation::GetCoverage(coverage)) => get_coverage(coverage).await,
        Err(error) => exception(error),
    }
}

async fn capabilities() -> Response {
    match published_rasters().await {
        Ok(rasters) => {
            Response::new(capabilities_xml(&rasters)).with_header("content-type", "application/xml; charset=utf-8")
        }
        Err(error) => {
            tracing::error!(error = %error, "WCS capabilities lookup failed");
            exception(WcsError::no_applicable_code(
                "The capabilities document could not be built.",
            ))
        }
    }
}

async fn describe_coverage(request: DescribeCoverageRequest) -> Response {
    let mut rasters = Vec::with_capacity(request.coverage_ids.len());

    for identifier in &request.coverage_ids {
        match resolve_coverage(identifier).await {
            Ok(raster) => rasters.push(raster),
            Err(error) => return exception(error),
        }
    }

    Response::new(describe_xml(&rasters)).with_header("content-type", "application/xml; charset=utf-8")
}

async fn get_coverage(request: GetCoverageRequest) -> Response {
    let raster = match resolve_coverage(&request.coverage_id).await {
        Ok(raster) => raster,
        Err(error) => return exception(error),
    };

    for (axis_name, subset) in [("x", &request.subset.x), ("y", &request.subset.y)] {
        if let Some(subset) = subset
            && let Some(crs) = subset.crs
            && crs.srid() != raster.crs.srid()
        {
            return exception(WcsError::invalid(
                "SUBSET",
                format!("The {axis_name} axis SUBSET requests a CRS different from the coverage CRS."),
            ));
        }
    }

    let Some(extent) = raster.grid_extent() else {
        return exception(WcsError::no_applicable_code("The coverage geometry is unavailable."));
    };
    let subset_bounds = request.subset.bounds(extent);
    let window_plan = match georust_raster::plan_window(&raster.layout, subset_bounds) {
        Ok(plan) => plan,
        Err(error) => return exception(coverage_access_error(error.into())),
    };
    let (output_width, output_height) = match georust_raster::fit_output_size(
        window_plan.source.width,
        window_plan.source.height,
        (request.scale_x, request.scale_y),
    ) {
        Ok(size) => size,
        Err(error) => return exception(coverage_access_error(error.into())),
    };

    let bands = match select_bands(&raster, &request) {
        Ok(bands) => bands,
        Err(error) => return exception(error),
    };

    match request.format {
        CoverageFormat::Tiff => {
            let bytes = match raster_access::read_window_geotiff(
                &raster.path,
                window_plan.source,
                output_width,
                output_height,
                request.resampling,
                &bands,
                raster_access::RASTER_TIMEOUT,
            )
            .await
            {
                Ok(bytes) => bytes,
                Err(error) => return exception(coverage_access_error(error)),
            };

            Response::new(bytes)
                .with_header("content-type", "image/tiff")
                .with_header("cache-control", "no-store")
        }
        CoverageFormat::Png => {
            let Some(&band) = bands.first() else {
                return exception(WcsError::invalid(
                    "RANGESUBSET",
                    "Select one band for PNG coverage output.",
                ));
            };
            let window = match raster_access::read_window_float32(
                &raster.path,
                window_plan.source,
                output_width,
                output_height,
                request.resampling,
                band,
                raster_access::RASTER_TIMEOUT,
            )
            .await
            {
                Ok(window) => window,
                Err(error) => return exception(coverage_access_error(error)),
            };
            let options = BandRenderOptions {
                color_map: request.color_map,
                min: request.color_range.map(|range| range.0),
                max: request.color_range.map(|range| range.1),
                nodata: raster.band_nodata(band),
            };
            let image = match georust_raster::render_band(window.width, window.height, &window.samples, &options) {
                Ok(image) => image,
                Err(error) => return exception(coverage_access_error(error.into())),
            };
            let png = match image.encode_png() {
                Ok(png) => png,
                Err(error) => return exception(coverage_access_error(error.into())),
            };

            Response::new(png)
                .with_header("content-type", "image/png")
                .with_header("cache-control", "no-store")
        }
    }
}

fn select_bands(raster: &PublishedRaster, request: &GetCoverageRequest) -> Result<Vec<u32>, WcsError> {
    let available: Vec<u32> = raster.raster.bands.iter().map(|band| band.index).collect();

    if available.is_empty() {
        return Err(WcsError::no_applicable_code("The coverage has no bands."));
    }

    let bands = match &request.bands {
        Some(bands) => bands.clone(),
        None if request.format == CoverageFormat::Tiff => available.clone(),
        None => vec![available[0]],
    };

    if bands.is_empty() || bands.len() > raster_access::MAX_RASTER_BANDS {
        return Err(WcsError::invalid(
            "RANGESUBSET",
            format!(
                "A coverage may select between 1 and {} bands.",
                raster_access::MAX_RASTER_BANDS
            ),
        ));
    }

    if let Some(missing) = bands.iter().find(|band| !available.contains(band)) {
        return Err(WcsError::invalid(
            "RANGESUBSET",
            format!("The coverage has no band `{missing}`."),
        ));
    }

    Ok(bands)
}

async fn resolve_coverage(identifier: &str) -> Result<PublishedRaster, WcsError> {
    let Ok(public_id) = laravel::str::Uuid::parse_str(identifier) else {
        return Err(WcsError::coverage_not_found(identifier));
    };

    match published_raster(public_id).await {
        Ok(Some(raster)) => Ok(raster),
        Ok(None) => Err(WcsError::coverage_not_found(identifier)),
        Err(error) => {
            tracing::error!(error = %error, coverage = identifier, "WCS coverage lookup failed");
            Err(WcsError::no_applicable_code(
                "The requested coverage could not be loaded.",
            ))
        }
    }
}

fn coverage_access_error(error: RasterAccessError) -> WcsError {
    match error {
        RasterAccessError::Timeout => WcsError::timeout(),
        RasterAccessError::TooLarge(message) => WcsError::invalid("SCALESIZE", message),
        RasterAccessError::EmptyWindow => WcsError::invalid("SUBSET", "The requested coverage window is empty."),
        error if error.is_request_error() => WcsError::invalid("SUBSET", error.to_string()),
        error => {
            tracing::error!(error = %error, "WCS coverage access failed");
            WcsError::no_applicable_code("The coverage data could not be read.")
        }
    }
}

fn exception(error: WcsError) -> Response {
    let status = if error.is_server_error() {
        StatusCode::INTERNAL_SERVER_ERROR
    } else {
        StatusCode::BAD_REQUEST
    };

    Response::new(error.exception_xml())
        .with_status(status)
        .with_header("content-type", "application/xml; charset=utf-8")
}
