use std::ffi::OsString;
use std::path::Path;

use georust_formats::{parse_raster_json, parse_vector_json, tool_path};

use crate::geospatial::{
    DatasetAttribute, DatasetKind, DatasetSnapshot, DatasetSource, FileFormat, GeospatialError, RasterBandInfo,
    RasterInfo,
};

/// Inspects a file with GDAL's JSON metadata tools. The tools only read
/// metadata and summaries, so even a large file is never loaded into memory.
pub async fn inspect(path: &Path, format: FileFormat) -> Result<Vec<DatasetSnapshot>, GeospatialError> {
    match format.kind() {
        DatasetKind::Raster => inspect_raster(path).await.map(|snapshot| vec![snapshot]),
        DatasetKind::Vector => inspect_vector(path).await,
    }
}

async fn inspect_vector(path: &Path) -> Result<Vec<DatasetSnapshot>, GeospatialError> {
    let json = run_tool(
        "ogrinfo",
        [
            OsString::from("-ro"),
            OsString::from("-so"),
            OsString::from("-al"),
            OsString::from("-json"),
            path.as_os_str().to_owned(),
        ],
    )
    .await?;

    let dataset = parse_vector_json(&json).map_err(|error| GeospatialError::InvalidDataset {
        message: error.to_string(),
    })?;
    let fallback_name = file_stem(path);

    Ok(dataset
        .layers
        .into_iter()
        .map(|layer| {
            let name = if layer.name.trim().is_empty() {
                fallback_name.clone()
            } else {
                layer.name.clone()
            };

            DatasetSnapshot {
                name: name.clone(),
                kind: DatasetKind::Vector,
                source: DatasetSource::File {
                    layer: Some(layer.name),
                },
                geometry_type: layer.geometry_type.filter(|geometry_type| !geometry_type.is_empty()),
                feature_count: layer.feature_count,
                srid: layer.epsg,
                crs_wkt: layer.wkt,
                extent: layer.extent,
                attributes: layer
                    .fields
                    .into_iter()
                    .map(|field| DatasetAttribute {
                        name: field.name,
                        field_type: field.field_type,
                        nullable: field.nullable,
                    })
                    .collect(),
                raster: None,
            }
        })
        .collect())
}

async fn inspect_raster(path: &Path) -> Result<DatasetSnapshot, GeospatialError> {
    let json = run_tool("gdalinfo", [OsString::from("-json"), path.as_os_str().to_owned()]).await?;

    let raster = parse_raster_json(&json).map_err(|error| GeospatialError::InvalidDataset {
        message: error.to_string(),
    })?;

    Ok(DatasetSnapshot {
        name: file_stem(path),
        kind: DatasetKind::Raster,
        source: DatasetSource::File { layer: None },
        geometry_type: None,
        feature_count: None,
        srid: raster.epsg,
        crs_wkt: raster.wkt,
        extent: raster.extent,
        attributes: Vec::new(),
        raster: Some(RasterInfo {
            width: raster.width,
            height: raster.height,
            bands: raster
                .bands
                .into_iter()
                .map(|band| RasterBandInfo {
                    index: band.index,
                    data_type: band.data_type,
                    nodata: band.nodata,
                })
                .collect(),
            driver: raster.driver,
            cloud_optimized: raster.cloud_optimized,
            geo_transform: raster.geo_transform,
        }),
    })
}

async fn run_tool(tool: &str, arguments: impl IntoIterator<Item = OsString>) -> Result<String, GeospatialError> {
    let mut command = vec![tool_path(tool).into_os_string()];
    command.extend(arguments);

    let result = laravel::process::run(command)
        .await
        .map_err(|error| GeospatialError::from_tool(tool, error.to_string()))?;

    if !result.successful() {
        let stderr = result.error_output();
        let message = if stderr.trim().is_empty() {
            format!("The tool exited with {:?}.", result.exit_code())
        } else {
            stderr.trim().to_owned()
        };

        return Err(GeospatialError::from_tool(tool, message));
    }

    Ok(result.output().into_owned())
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("dataset")
        .to_owned()
}
