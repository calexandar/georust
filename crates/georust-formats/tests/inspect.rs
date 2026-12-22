use std::path::PathBuf;

use georust_formats::{FormatError, RasterDataset, VectorDataset, inspect_raster, inspect_vector};

fn fixture(path: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(path)
}

fn vector_or_skip(path: &str) -> Option<VectorDataset> {
    match inspect_vector(fixture(path)) {
        Ok(dataset) => Some(dataset),
        Err(FormatError::ToolUnavailable { .. }) => {
            eprintln!("skipping: GDAL ogrinfo is not available");
            None
        }
        Err(error) => panic!("GDAL vector inspection failed: {error}"),
    }
}

fn raster_or_skip(path: &str) -> Option<RasterDataset> {
    match inspect_raster(fixture(path)) {
        Ok(dataset) => Some(dataset),
        Err(FormatError::ToolUnavailable { .. }) => {
            eprintln!("skipping: GDAL gdalinfo is not available");
            None
        }
        Err(error) => panic!("GDAL raster inspection failed: {error}"),
    }
}

#[test]
fn inspects_a_geopackage() {
    let Some(dataset) = vector_or_skip("places.gpkg") else {
        return;
    };

    assert_eq!(dataset.driver, "GPKG");
    let layer = dataset.layers.first().expect("the GeoPackage should contain a layer");

    assert_eq!(layer.name, "places");
    assert_eq!(layer.geometry_type.as_deref(), Some("Point"));
    assert_eq!(layer.feature_count, Some(2));
    assert_eq!(layer.epsg, Some(4326));
    assert!(layer.wkt.is_some());

    let extent = layer.extent.expect("the layer should have an extent");
    assert!((extent[0] - 2.3522).abs() < 1e-9);
    assert!((extent[1] - 45.764).abs() < 1e-9);
    assert!((extent[2] - 4.8357).abs() < 1e-9);
    assert!((extent[3] - 48.8566).abs() < 1e-9);

    let field_names: Vec<&str> = layer.fields.iter().map(|field| field.name.as_str()).collect();
    assert!(field_names.contains(&"name"));
    assert!(field_names.contains(&"population"));
}

#[test]
fn inspects_a_shapefile() {
    let Some(dataset) = vector_or_skip("places_shp/places.shp") else {
        return;
    };

    assert_eq!(dataset.driver, "ESRI Shapefile");
    let layer = dataset.layers.first().expect("the shapefile should contain a layer");

    assert_eq!(layer.name, "places");
    assert_eq!(layer.geometry_type.as_deref(), Some("Point"));
    assert_eq!(layer.feature_count, Some(2));
    assert_eq!(layer.epsg, Some(4326));
}

#[test]
fn reads_geotiff_metadata() {
    let Some(dataset) = raster_or_skip("elevation.tif") else {
        return;
    };

    assert_eq!(dataset.driver, "GTiff");
    assert_eq!(dataset.width, 4);
    assert_eq!(dataset.height, 3);
    assert_eq!(dataset.epsg, Some(4326));
    assert!(dataset.wkt.is_some());
    assert_eq!(dataset.geo_transform, Some([-180.0, 90.0, 0.0, 90.0, 0.0, -60.0]));
    assert!(!dataset.cloud_optimized);

    let band = dataset.bands.first().expect("the GeoTIFF should contain a band");
    assert_eq!(band.index, 1);
    assert_eq!(band.data_type, "Byte");
    assert_eq!(band.nodata, Some(255.0));
}
