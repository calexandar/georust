# GDAL spike fixtures

These small, deterministic fixtures were generated with GDAL 3.12.1 and are
used by `crates/georust-formats/tests/inspect.rs`.

`places.geojson` contains two WGS 84 points (Paris and Lyon). The GeoPackage and
Shapefile versions were created from it, and the GeoTIFF is a 4 × 3 Byte raster
with a documented NoData value.

Regenerate them from the repository root with GDAL on `PATH`:

```powershell
ogr2ogr -f GPKG crates/georust-formats/tests/fixtures/places.gpkg `
  crates/georust-formats/tests/fixtures/places.geojson -nln places -a_srs EPSG:4326

ogr2ogr -f "ESRI Shapefile" `
  crates/georust-formats/tests/fixtures/places_shp/places.shp `
  crates/georust-formats/tests/fixtures/places.geojson -nln places -a_srs EPSG:4326

gdal_create -of GTiff -outsize 4 3 -bands 1 -ot Byte -a_srs EPSG:4326 `
  -a_ullr -180 90 180 -90 -a_nodata 255 -burn 42 `
  crates/georust-formats/tests/fixtures/elevation.tif
```

The tests assert the driver, layer name, geometry type, feature count, EPSG
code, extent, fields, raster dimensions, geotransform, band type, and NoData
value reported by GDAL.
