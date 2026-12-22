//! GDAL-backed vector and raster metadata inspection spike.
//!
//! Phase 0 shells out to `ogrinfo` and `gdalinfo` in JSON mode. This proves the
//! native GDAL installation and the metadata model without committing to a
//! fragile FFI linking strategy. Phase 2 can replace the process boundary with
//! the `gdal` crate once the native build story is settled.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("the GDAL tool `{tool}` was not found; install GDAL or set GEORUST_GDAL_BIN")]
    ToolUnavailable {
        tool: String,
        #[source]
        source: std::io::Error,
    },
    #[error("could not run GDAL tool `{tool}`: {source}")]
    Io {
        tool: String,
        #[source]
        source: std::io::Error,
    },
    #[error("GDAL tool `{tool}` exited with {status}: {stderr}")]
    ToolFailed {
        tool: String,
        status: String,
        stderr: String,
    },
    #[error("could not parse `{tool}` JSON output: {source}")]
    Json {
        tool: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("GDAL tool `{tool}` did not report {field}")]
    Missing { tool: String, field: &'static str },
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorDataset {
    pub driver: String,
    pub layers: Vec<VectorLayer>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorLayer {
    pub name: String,
    pub geometry_type: Option<String>,
    pub feature_count: Option<i64>,
    pub extent: Option<[f64; 4]>,
    pub epsg: Option<i32>,
    pub wkt: Option<String>,
    pub fields: Vec<VectorField>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct VectorField {
    pub name: String,
    pub field_type: String,
    pub nullable: Option<bool>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RasterDataset {
    pub driver: String,
    pub width: u64,
    pub height: u64,
    pub epsg: Option<i32>,
    pub wkt: Option<String>,
    pub geo_transform: Option<[f64; 6]>,
    pub extent: Option<[f64; 4]>,
    pub cloud_optimized: bool,
    pub bands: Vec<RasterBand>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RasterBand {
    pub index: u32,
    pub data_type: String,
    pub nodata: Option<f64>,
}

/// Inspect a vector dataset with GDAL's `ogrinfo -json` output.
pub fn inspect_vector(path: impl AsRef<Path>) -> Result<VectorDataset, FormatError> {
    let path = path.as_ref().to_string_lossy();
    let json = run_json("ogrinfo", &["-ro", "-so", "-al", "-json", &path])?;
    parse_vector_json(&json)
}

/// Parse the JSON that `ogrinfo -ro -so -al -json <path>` writes to stdout.
pub fn parse_vector_json(json: &str) -> Result<VectorDataset, FormatError> {
    let info: OgrInfo = serde_json::from_str(json).map_err(|source| FormatError::Json {
        tool: "ogrinfo".to_owned(),
        source,
    })?;

    let layers = info
        .layers
        .into_iter()
        .map(|layer| {
            let geometry = layer.geometry_fields.into_iter().next();
            let geometry_type = geometry.as_ref().map(|field| field.geometry_type.clone());
            let extent = geometry
                .as_ref()
                .and_then(|field| field.extent.as_deref())
                .and_then(four_values);
            let (epsg, wkt) = geometry
                .as_ref()
                .and_then(|field| field.coordinate_system.as_ref())
                .map(|crs| (epsg_from_projjson(crs.projjson.as_ref()), crs.wkt.clone()))
                .unwrap_or((None, None));

            VectorLayer {
                name: layer.name,
                geometry_type,
                feature_count: layer.feature_count,
                extent,
                epsg,
                wkt,
                fields: layer
                    .fields
                    .into_iter()
                    .map(|field| VectorField {
                        name: field.name,
                        field_type: field.field_type,
                        nullable: field.nullable,
                    })
                    .collect(),
            }
        })
        .collect();

    Ok(VectorDataset {
        driver: info.driver_short_name,
        layers,
    })
}

/// Inspect a raster dataset with GDAL's `gdalinfo -json` output.
pub fn inspect_raster(path: impl AsRef<Path>) -> Result<RasterDataset, FormatError> {
    let path = path.as_ref().to_string_lossy();
    let json = run_json("gdalinfo", &["-json", &path])?;
    parse_raster_json(&json)
}

/// Parse the JSON that `gdalinfo -json <path>` writes to stdout.
pub fn parse_raster_json(json: &str) -> Result<RasterDataset, FormatError> {
    let info: GdalInfo = serde_json::from_str(json).map_err(|source| FormatError::Json {
        tool: "gdalinfo".to_owned(),
        source,
    })?;

    let (width, height) = match info.size.as_slice() {
        [width, height, ..] => (*width, *height),
        _ => {
            return Err(FormatError::Missing {
                tool: "gdalinfo".to_owned(),
                field: "size",
            });
        }
    };

    let (epsg, wkt) = info
        .coordinate_system
        .as_ref()
        .map(|crs| (epsg_from_projjson(crs.projjson.as_ref()), crs.wkt.clone()))
        .unwrap_or((None, None));

    // `gdalinfo` does not expose PROJJSON under `coordinateSystem`; the STAC
    // block carries the EPSG code and, when available, the PROJJSON document.
    let epsg = epsg
        .or_else(|| {
            info.stac
                .as_ref()
                .and_then(|stac| stac.epsg)
                .and_then(|code| i32::try_from(code).ok())
        })
        .or_else(|| {
            info.stac
                .as_ref()
                .and_then(|stac| epsg_from_projjson(stac.projjson.as_ref()))
        });

    let geo_transform = info.geo_transform.as_deref().and_then(|values| {
        if values.len() == 6 {
            Some([values[0], values[1], values[2], values[3], values[4], values[5]])
        } else {
            None
        }
    });
    let extent = geo_transform
        .and_then(|transform| raster_extent(transform, i64::try_from(width).ok()?, i64::try_from(height).ok()?));
    let cloud_optimized = info
        .metadata
        .as_ref()
        .and_then(|metadata| metadata.get("IMAGE_STRUCTURE"))
        .and_then(|structure| structure.get("LAYOUT"))
        .and_then(|layout| layout.as_str())
        .is_some_and(|layout| layout == "COG");

    Ok(RasterDataset {
        driver: info.driver_short_name,
        width,
        height,
        epsg,
        wkt,
        geo_transform,
        extent,
        cloud_optimized,
        bands: info
            .bands
            .into_iter()
            .map(|band| RasterBand {
                index: band.band,
                data_type: band.data_type,
                nodata: band.nodata,
            })
            .collect(),
    })
}

fn run_json(tool: &str, args: &[&str]) -> Result<String, FormatError> {
    let output = Command::new(tool_path(tool))
        .args(args)
        .output()
        .map_err(|source| match source.kind() {
            std::io::ErrorKind::NotFound => FormatError::ToolUnavailable {
                tool: tool.to_owned(),
                source,
            },
            _ => FormatError::Io {
                tool: tool.to_owned(),
                source,
            },
        })?;

    if !output.status.success() {
        return Err(FormatError::ToolFailed {
            tool: tool.to_owned(),
            status: output.status.to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Resolve a GDAL tool name, honoring `GEORUST_GDAL_BIN` when GDAL is not on `PATH`.
pub fn tool_path(tool: &str) -> PathBuf {
    match std::env::var_os("GEORUST_GDAL_BIN") {
        Some(dir) => {
            let mut path = PathBuf::from(dir);
            path.push(if cfg!(windows) {
                format!("{tool}.exe")
            } else {
                tool.to_owned()
            });
            path
        }
        None => PathBuf::from(tool),
    }
}

/// Compute the geographic extent of a north-up or rotated raster from its affine transform.
fn raster_extent(transform: [f64; 6], width: i64, height: i64) -> Option<[f64; 4]> {
    let [
        origin_x,
        pixel_width,
        row_rotation,
        origin_y,
        column_rotation,
        pixel_height,
    ] = transform;
    let width = f64::from(i32::try_from(width).ok()?);
    let height = f64::from(i32::try_from(height).ok()?);

    let corner = |column: f64, row: f64| {
        (
            origin_x + column * pixel_width + row * row_rotation,
            origin_y + column * column_rotation + row * pixel_height,
        )
    };

    let corners = [
        corner(0.0, 0.0),
        corner(width, 0.0),
        corner(0.0, height),
        corner(width, height),
    ];
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for (x, y) in corners {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        min_x = min_x.min(x);
        min_y = min_y.min(y);
        max_x = max_x.max(x);
        max_y = max_y.max(y);
    }

    Some([min_x, min_y, max_x, max_y])
}

fn four_values(values: &[f64]) -> Option<[f64; 4]> {
    match values {
        [min_x, min_y, max_x, max_y, ..] => Some([*min_x, *min_y, *max_x, *max_y]),
        _ => None,
    }
}

fn epsg_from_projjson(projjson: Option<&serde_json::Value>) -> Option<i32> {
    let id = projjson?.get("id")?;

    if id.get("authority")?.as_str()? != "EPSG" {
        return None;
    }

    let code = id.get("code")?.as_i64()?;
    i32::try_from(code).ok()
}

#[derive(Debug, Deserialize)]
struct OgrInfo {
    #[serde(rename = "driverShortName")]
    driver_short_name: String,
    #[serde(default)]
    layers: Vec<OgrLayer>,
}

#[derive(Debug, Deserialize)]
struct OgrLayer {
    name: String,
    #[serde(rename = "geometryFields", default)]
    geometry_fields: Vec<OgrGeometryField>,
    #[serde(rename = "featureCount", default)]
    feature_count: Option<i64>,
    #[serde(default)]
    fields: Vec<OgrField>,
}

#[derive(Debug, Deserialize)]
struct OgrGeometryField {
    #[serde(rename = "type")]
    geometry_type: String,
    #[serde(default)]
    extent: Option<Vec<f64>>,
    #[serde(rename = "coordinateSystem", default)]
    coordinate_system: Option<CoordinateSystem>,
}

#[derive(Debug, Deserialize)]
struct OgrField {
    name: String,
    #[serde(rename = "type")]
    field_type: String,
    #[serde(default)]
    nullable: Option<bool>,
}

#[derive(Debug, Deserialize)]
struct CoordinateSystem {
    #[serde(default)]
    wkt: Option<String>,
    #[serde(rename = "projjson", default)]
    projjson: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct GdalInfo {
    #[serde(rename = "driverShortName")]
    driver_short_name: String,
    #[serde(default)]
    size: Vec<u64>,
    #[serde(rename = "coordinateSystem", default)]
    coordinate_system: Option<CoordinateSystem>,
    #[serde(rename = "geoTransform", default)]
    geo_transform: Option<Vec<f64>>,
    #[serde(default)]
    stac: Option<Stac>,
    #[serde(default)]
    metadata: Option<serde_json::Value>,
    #[serde(default)]
    bands: Vec<GdalBand>,
}

#[derive(Debug, Deserialize)]
struct Stac {
    #[serde(rename = "proj:epsg", default)]
    epsg: Option<i64>,
    #[serde(rename = "proj:projjson", default)]
    projjson: Option<serde_json::Value>,
}

#[derive(Debug, Deserialize)]
struct GdalBand {
    band: u32,
    #[serde(rename = "type")]
    data_type: String,
    #[serde(rename = "noDataValue", default)]
    nodata: Option<f64>,
}
