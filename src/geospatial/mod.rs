pub mod credentials;
pub mod error;
pub mod files;
pub mod postgis;
pub mod raster;

use laravel::prelude::*;
use serde::{Deserialize, Serialize};

pub use credentials::PostgisCredentials;
pub use error::GeospatialError;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DatasetKind {
    Vector,
    Raster,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DatasetSource {
    Postgis {
        schema: String,
        table: String,
        geometry_column: String,
        #[serde(default)]
        id_column: Option<String>,
    },
    File {
        layer: Option<String>,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DatasetAttribute {
    pub name: String,
    pub field_type: String,
    pub nullable: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RasterBandInfo {
    pub index: u32,
    pub data_type: String,
    pub nodata: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RasterInfo {
    pub width: u64,
    pub height: u64,
    pub bands: Vec<RasterBandInfo>,
    #[serde(default)]
    pub driver: String,
    #[serde(default)]
    pub cloud_optimized: bool,
    /// GDAL-order affine transform: origin x/y, pixel width, row rotation,
    /// column rotation, and pixel height.
    #[serde(default)]
    pub geo_transform: Option<[f64; 6]>,
}

/// Metadata discovered for one layer or raster without loading its features into memory.
#[derive(Clone, Debug, PartialEq)]
pub struct DatasetSnapshot {
    pub name: String,
    pub kind: DatasetKind,
    pub source: DatasetSource,
    pub geometry_type: Option<String>,
    pub feature_count: Option<i64>,
    pub srid: Option<i32>,
    pub crs_wkt: Option<String>,
    pub extent: Option<[f64; 4]>,
    pub attributes: Vec<DatasetAttribute>,
    pub raster: Option<RasterInfo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileFormat {
    GeoJson,
    GeoPackage,
    Shapefile,
    GeoTiff,
}

impl FileFormat {
    pub fn from_file_name(name: &str) -> Option<Self> {
        let extension = std::path::Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())?
            .to_ascii_lowercase();

        match extension.as_str() {
            "geojson" | "json" => Some(Self::GeoJson),
            "gpkg" => Some(Self::GeoPackage),
            "shp" | "zip" => Some(Self::Shapefile),
            "tif" | "tiff" => Some(Self::GeoTiff),
            _ => None,
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "geojson" => Some(Self::GeoJson),
            "geopackage" => Some(Self::GeoPackage),
            "shapefile" => Some(Self::Shapefile),
            "geotiff" => Some(Self::GeoTiff),
            _ => None,
        }
    }

    /// The extension used when the uploaded file is stored, chosen from the
    /// validated allow-list rather than the client's raw name.
    pub fn storage_extension(self) -> &'static str {
        match self {
            Self::GeoJson => "geojson",
            Self::GeoPackage => "gpkg",
            Self::Shapefile => "shp",
            Self::GeoTiff => "tif",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::GeoJson => "geojson",
            Self::GeoPackage => "geopackage",
            Self::Shapefile => "shapefile",
            Self::GeoTiff => "geotiff",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::GeoJson => "GeoJSON",
            Self::GeoPackage => "GeoPackage",
            Self::Shapefile => "Shapefile",
            Self::GeoTiff => "GeoTIFF",
        }
    }

    pub fn kind(self) -> DatasetKind {
        match self {
            Self::GeoTiff => DatasetKind::Raster,
            Self::GeoJson | Self::GeoPackage | Self::Shapefile => DatasetKind::Vector,
        }
    }
}
