# ADR 0011: Raster publishing and WCS

- **Status:** Accepted
- **Date:** 2026-12-22
- **Deciders:** GeoRust project

## Context

Phase 9 publishes raster datasets and provides coverage access. Raster
requests must read only the requested window instead of loading entire files,
preserve CRS and geotransform metadata, apply documented band and NoData
behavior, and bound pixel dimensions, memory, and processing time. The
service must stay consistent with the Phase 6–8 split: pure geospatial work in
framework-independent native crates, process and metadata orchestration in the
control plane, and vector services restricted to PostGIS vector layers.

WMS already renders vector layers through `georust-render`. Raster layers need
to render into the same map image, including mixed vector/raster requests, and
coverage output needs a first OGC service endpoint.

## Decision

**Pure raster math in `georust-raster`.** A new framework-independent crate
owns the side-effect-free raster logic:

- `RasterLayout` validates the affine geotransform and supports north-up
  axis-aligned rasters only, deriving the native extent from the transform.
- `plan_window` maps a requested CRS extent to a source pixel window;
  `fit_output_size` derives bounded output dimensions for a scale request;
  `plan_map_window` maps a map viewport onto the canvas with an offset.
- `validate_output_size` enforces 2048 pixels per side and 4,194,304 pixels per
  output image. `Resampling` supports `nearest`, `bilinear`, and `cubic`.
- `ColorMap` provides `grayscale`, `viridis`, and `terrain`. `render_band`
  applies a color map or an explicit min/max range and turns NoData samples
  into transparent pixels. `RgbaImage` composites straight-alpha layers and
  encodes PNG through `tiny-skia` with premultiplied alpha.

`georust-render::MapRenderer::render_layers_rgba` returns straight-alpha RGBA
pixels so vector and raster layers composite in map order into one PNG.

**GDAL CLI orchestration in the control plane.** `src/geospatial/raster.rs`
shells out to `gdal_translate` for the two boundaries that need GDAL's format
decoding:

- `read_window_float32` runs `-of ENVI -ot Float32 -b N -srcwin x y w h
  -outsize W H -r <method>` and reads one bounded native-endian Float32 band
  for WMS rendering and PNG coverages.
- `read_window_geotiff` runs `-of GTiff` with the same window, output size,
  and resampling options plus `-b` per selected band; GDAL copies the source
  CRS and adjusts the geotransform for the new window and scale.

Both validate the window and output size before starting the process, cap
raster processing at 20 seconds, cap GeoTIFF output at 64 MiB and 64 bands,
and kill the child process on timeout or when the request future is dropped.
Temporary working directories under private storage are removed on drop,
including after errors, timeouts, and cancelled futures.

**Raster dataset metadata and publication.** Stored `RasterInfo` now includes
`driver`, `cloud_optimized`, and `geo_transform` (absent for legacy rows) in
addition to dimensions, bands, data type, and NoData. The dataset's SRID, WKT,
and extent continue to store the CRS and extent. Cloud Optimized GeoTIFFs are
detected by GDAL and reported as COG metadata; access still uses windowed
`gdal_translate` reads.

Layer publishing accepts raster datasets as well as vector datasets. A
separate `PublishedRaster` lookup resolves published layers backed by raster
dataset kind, a file datastore with a stored path, at least one band, a
geotransform, and a north-up layout in a supported CRS (`CRS84`, `EPSG:4326`,
`EPSG:3857`). Invalid, rotated, unsupported-CRS, or missing-source rasters are
not published rather than failing other layers. `PublishedCollection` remains
vector/PostGIS-only so OGC API - Features, vector tiles, seeding, and style
previews never expose raster layers. Raster imports into PostGIS remain
rejected.

**WMS raster rendering.** WMS capabilities list published raster layers with
`queryable="0"`, their CRS, WGS84 extent, and built-in color-map styles.
`STYLES` accepts `default` (resolving the layer's configured built-in color map
or grayscale) or `grayscale`, `viridis`, and `terrain`; an unknown style is
`StyleNotDefined`. `GetMap` transforms the map BBOX into the raster's native
CRS when needed, plans a bounded map window, reads band 1, uses nearest
resampling for integer bands and bilinear for floating-point bands, applies the
band's NoData value as transparency, and composites raster and vector layers
in request order on one canvas. Raster layers cannot answer `GetFeatureInfo`
and return `LayerNotQueryable`. Raster layer default styles are validated as
built-in color maps rather than registered vector styles.

**WCS 2.0.1 KVP at `/wcs`.** The control plane mounts a deliberately scoped
WCS 2.0.1 key-value interface:

- `GetCapabilities` lists published raster coverages with a CRS84
  `WGS84BoundingBox`, coverage id, subtype `RectifiedGridCoverage`, and
  operation metadata for `GetCapabilities`, `DescribeCoverage`, and
  `GetCoverage`.
- `DescribeCoverage` accepts up to 20 `COVERAGEID` values and returns
  `CoverageDescriptions` with a GML envelope in the native CRS authority axis
  order, grid limits and origin, `RectifiedGridCoverage`, `image/tiff` as the
  native format, and one `swe:field` per band with data type and
  `swe:nilValue` for NoData.
- `GetCoverage` produces a single-part coverage in the native CRS. `SUBSET`
  accepts `axis(min,max)` or `axis,crs(min,max)` for `x`/`Long` and `y`/`Lat`
  aliases and must name the native CRS when given. `SCALESIZE` accepts
  axis/size pairs, repeated or comma-separated. `RANGESUBSET` selects bands as
  `band-1` or `1`; GeoTIFF defaults to all available bands, while PNG requires
  exactly one band. `INTERPOLATION` accepts `nearest`, `bilinear`, or `cubic`
  and defaults to `nearest`.
- `FORMAT=image/tiff` returns a GeoTIFF with the requested window, output
  size, resampling, and band subset; GDAL preserves the CRS and computes the
  window's geotransform. `FORMAT=image/png` renders a single band with
  `COLORMAP` (grayscale, viridis, terrain) and optional `COLORRANGE=min,max`;
  NoData becomes transparent.
- The KVP parser rejects malformed, duplicate, out-of-range, conflicting, or
  unsupported parameters. Errors are `ows:ExceptionReport` XML with OWS codes
  `MissingParameterValue`, `InvalidParameterValue`, `OperationNotSupported`,
  and `NoApplicableCode`; request errors return HTTP 400 and server failures
  return HTTP 500.

The OGC API landing page and conformance declaration advertise WCS core plus
links to `/wms` and `/wcs`, and the OpenAPI document describes both services.

## Consequences

- Raster reads are windowed and bounded by pixel count, output bytes, band
  count, and a 20-second process timeout; large or invalid requests fail fast
  before GDAL runs. Cancelling a request future kills the child process and
  removes its temporary workspace.
- Raster functionality follows the existing GDAL CLI boundary, so `gdalinfo`
  inspection and `gdal_translate` reads need no native library linkage and
  keep the workspace `unsafe` prohibition. Per-request process startup remains
  the cost of that choice.
- The first WCS scope covers north-up axis-aligned GeoTIFF coverages in
  supported CRS with single-part output in the native CRS. Rotation, sheared
  transforms, unsupported CRS, multi-part covers, CRS extension output, and
  format negotiation beyond GeoTIFF and PNG are rejected explicitly.
- Vector services and raster services share publication and layer metadata but
  remain separate resolution paths: a malformed raster cannot break OGC API -
  Features or vector tile listings, and raster layers are never offered as
  features or vector tiles.
- COG headers and layout are reported, but COG range-request optimization
  through GDAL virtual filesystems is not added in this phase.

## Verification

- `georust-raster` unit tests cover extent and north-up validation, window
  planning, output fitting, map windows, resampling validation, color maps,
  NoData transparency, RGBA overlay, and PNG encoding.
- Native raster tests verify bounded windowed Float32 reads, temporary workspace
  cleanup, invalid window rejection, and size/band limits.
- Feature tests cover raster layer publishing, WMS raster capabilities, styles,
  GetMap output, `LayerNotQueryable`, mixed vector/raster maps, WCS
  capabilities and DescribeCoverage metadata, GeoTIFF window/scale/band output
  with preserved CRS and geotransform, PNG color maps and ranges, WCS exception
  codes and statuses, and rejection of rotated raster metadata.
- `cargo fmt --all`, clippy with warnings denied, the workspace test suite with
  PostGIS and GDAL, `npm run types:check`, and `npm run check` are the required
  final checks.
