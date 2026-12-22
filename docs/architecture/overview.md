# GeoRust architecture overview

GeoRust is split into a **control plane** and a **data plane**. The split is the
main architectural constraint in the project: administration code must not
become the geospatial engine, and geospatial code must not depend on Laravel
models or request types.

## Control plane

The control plane is the existing Laravel for Rust application at the workspace
root (`src/`). It owns:

- users, organizations, memberships, roles, and permissions;
- workspaces, datastores, datasets, layers, styles, and metadata;
- encrypted connection configuration;
- import and processing job orchestration;
- configuration versioning and audit records;
- the management REST API and the Inertia dashboard.

It stores management metadata in PostgreSQL. Since Phase 2 it also orchestrates
metadata discovery and imports: read-only catalog queries against PostGIS, GDAL
command-line inspection of stored files, and `ogr2ogr` import jobs. Since
Phase 4 it also mounts the public OGC API - Features service at the root,
resolving published layers and delegating feature reads to the
framework-independent PostGIS crate. Feature queries, geometry handling, and
CRS transforms stay in the native crates rather than in Laravel handlers.
Since Phase 6 it also mounts WMS 1.3.0 at `/wms`, delegating rasterization and
PNG encoding to `georust-render`. Since Phase 7 it owns the reusable style
registry, style versioning and previews, layer style associations, and SLD
import/export, while the renderer evaluates the canonical style definition.
Since Phase 8 it also serves OGC API - Tiles endpoints and caches generated
Mapbox Vector Tiles in PostgreSQL, with optional bounded seeding jobs; tile
matrix math and MVT encoding live in `georust-tiles`. Since Phase 9 it
publishes raster layers through WMS and a scoped WCS 2.0.1 interface at `/wcs`,
orchestrating bounded windowed `gdal_translate` reads while raster window math,
NoData handling, color maps, and RGBA composition live in `georust-raster`.

## Data plane

The data plane is native Rust. Phase 0 established three spike crates with real
boundaries rather than a large speculative workspace:

| Crate | Responsibility | Phase 0 spike |
| --- | --- | --- |
| `crates/georust-postgis` | Read spatial data from PostGIS | Read a geometry and its SRID, serialize it as GeoJSON |
| `crates/georust-formats` | Inspect file-backed geospatial sources | GeoPackage, Shapefile, and GeoTIFF metadata through GDAL |
| `crates/georust-geometry` | Geometry and CRS operations | Validate geometry and transform coordinates with a pure-Rust PROJ implementation |
| `crates/georust-render` | Map rasterization and symbolization | Draw points, lines, and polygons to PNG with a pure-Rust rasterizer |
| `crates/georust-tiles` | Tile matrix sets and vector tiles | Deterministic tile coordinates, bounds, scale, and Mapbox Vector Tile encoding |
| `crates/georust-raster` | Raster window math and rendering | Bounded window planning, resampling, color maps, NoData handling, RGBA composition, and PNG encoding |

These crates are framework-independent. The OGC API - Features, OGC API - Tiles,
WMS, and WCS services are currently mounted in the control plane and depend on
`georust-postgis`, `georust-geometry`, `georust-render`, `georust-tiles`, and
`georust-raster` directly. A separate deployable server
(`apps/geospatial-server`) can take over that role when the data plane needs an
independent deployment.

## Workspace layout

```text
georust/
├── Cargo.toml                 # Laravel control plane package + Cargo workspace
├── rust-toolchain.toml        # Pinned Rust toolchain
├── src/                       # Laravel Rust control plane
├── crates/
│   ├── georust-formats/
│   ├── georust-geometry/
│   ├── georust-postgis/
│   ├── georust-raster/
│   ├── georust-render/
│   └── georust-tiles/
├── database/                  # Control-plane migrations and seeders
├── resources/js/              # Inertia + React dashboard
├── docs/
│   ├── adr/
│   ├── architecture/
│   └── development/
└── tests/                     # Control-plane HTTP feature tests
```

Production crates for WFS and later capabilities are added only when those
capabilities begin, not as empty placeholders.

## Communication and deployment

Start with in-process crate calls from the control plane and the future OGC
server. Introduce a separate worker only when import processing needs isolation,
and an HTTP boundary only when the data plane needs an independent deployment.
Do not add Redis or a message broker until a concrete cache, queue, or
coordination requirement exists.

## Phase 0 state

- The control plane scaffold builds and its existing tests remain in place.
- The native environment is documented for Windows development and Linux CI.
- PostgreSQL 18 + PostGIS 3.7, GDAL 3.12, and PROJ are verified locally.
- The three spike crates have automated tests. The PostGIS test runs when
  `GEORUST_TEST_DATABASE_URL` is set; the GDAL tests run when their tools are on
  `PATH` or `GEORUST_GDAL_BIN` is set. CRS transform tests are pure Rust and
  always run.

## Phase 2 state

- Datastores model PostGIS connections and privately stored files, with
  encrypted credentials, safe connection errors, and organization ownership.
- PostGIS discovery reports spatial tables, geometry columns and types,
  attributes, SRID/CRS, feature counts, and extents without reading feature
  rows. File discovery does the same through GDAL metadata tools.
- Vector files can be imported into PostGIS by a queued job that exposes
  progress, supports cancellation, and replaces the target table on retry.
- The dashboard manages datastores, shows dataset metadata, starts imports, and
  polls active imports. The management API exposes basic datastore, dataset,
  and import endpoints with dedicated token scopes.

## Phase 3 state

- Layers reference datasets without copying features. Metadata, native and
  output CRS, exposed attributes, limits, bounds, and a style key are validated
  against the source dataset.
- Every configuration change appends an immutable version snapshot, and
  creation, updates, publication, availability changes, and deletion are
  recorded in the audit log.
- A single publication gate requires a layer to be both enabled and published.
  Disabled or unpublished layers are treated as missing by the public lookup
  used by future data-plane services.
- The dashboard lists layers, edits and previews their validated metadata and
  schema, and controls publication and availability. The management API exposes
  equivalent endpoints with `layers:read` and `layers:write` scopes.

## Phase 4 state

- The OGC API - Features service is mounted at the root and serves the landing
  page, conformance declaration, OpenAPI document, collections, items, and
  single features. The stock welcome page remains at `/welcome`.
- Collections come from public layers backed by PostGIS vector datasets with a
  single-column primary key. Disabled, unpublished, non-PostGIS, and
  key-less sources are hidden.
- Features are ordered by the source primary key, paged within the layer's
  configured limits, and filtered by a CRS84 `bbox` through an indexed PostGIS
  predicate.
- Output was CRS84 only in Phase 4. `Content-Crs` reported the response CRS and
  other `crs` values were rejected until the Phase 5 engine defined CRS
  negotiation.

## Phase 5 state

- `georust-geometry` is a reusable geometry and CRS engine with a closed
  supported-CRS registry (OGC CRS84, EPSG:4326, EPSG:3857), typed parsing
  errors, and explicit authority axis order. For example, EPSG:4326 responses
  are latitude/longitude.
- Transforms use pure-Rust `proj4rs` with bundled EPSG definitions. They need no
  native PROJ executable or FFI, run in process, and map geometry coordinates in
  place. A 100,000-coordinate test pins bounded memory.
- Geometry helpers provide OGC Simple Feature validation, lossless
  normalization (duplicate removal, ring closure, RFC 7946 winding), bounding
  boxes, centroids, and simplification for later rendering and processing.
- The OGC API - Features service implements the Part 2 CRS conformance class.
  `crs` selects output coordinates, `bbox-crs` selects the CRS of `bbox`,
  collections advertise the supported CRS URIs, and responses carry
  `Content-Crs` in angle brackets.
- Invalid stored geometry is reported as a logged `NoApplicableCode` server
  error. Antimeridian-crossing boxes, vertical coordinates, and grid-shift
  dependent datums remain out of scope.

## Phase 6 state

- The WMS 1.3.0 service is mounted at `/wms` and serves `GetCapabilities`,
  `GetMap`, and `GetFeatureInfo` for the same public PostGIS layers as OGC API
  - Features. Layer names are layer `public_id` values.
- `georust-render` rasterizes points, lines, polygons, multi-geometries, and
  collections with one built-in style and encodes PNG using pure-Rust
  `tiny-skia`. No native map server or rendering library is required.
- Maps support `CRS:84`, `EPSG:4326`, and `EPSG:3857`. WMS `BBOX` follows the
  CRS authority axis order, so EPSG:4326 is latitude/longitude while CRS84 is
  longitude/latitude.
- Rendering is bounded to 2048 pixels per side, 4,194,304 pixels per image,
  50,000 features across all requested layers, ten layers, ten feature-info
  results per query layer, and a 20-second database read.
- Failures are WMS `ServiceExceptionReport` documents with protocol exception
  codes. JPEG, SVG, legends, dimensions, and vendor parameters remain out of
  scope.

## Phase 7 state

- `georust-render` owns the canonical style schema: point, line, polygon, and
  text symbolizers; fill, stroke, opacity, size, label, and halo properties;
  scale ranges; and AND-only attribute filters. Unknown properties are rejected
  rather than ignored.
- The style registry stores organization-scoped styles with UUIDv7 public ids,
  append-only version snapshots, audit records, and normalized unique names.
  The dashboard and management API provide create, edit, preview, delete, and
  SLD import/export.
- Layers associate many reusable styles through `layer_style` and choose one as
  their default. Default selection through the association endpoint must be one
  of the associated styles.
- Draft previews render a PNG without saving the style, using either a selected
  organization layer or a deterministic sample scene.
- WMS advertises associated styles in capabilities, resolves `STYLES` against
  them, passes attributes to the renderer for filters and labels, and computes
  a scale denominator for scale-dependent rules.
- The SLD subset supports one layer/style, rules, scale ranges, AND-only
  filters, point marks, line and polygon symbolizers, and text labels. `Or`,
  `Not`, dash arrays, and other unsupported constructs fail explicitly.

## Phase 8 state

- `georust-tiles` defines deterministic tile matrix sets (`WebMercatorQuad` and
  `WorldCRS84Quad`), tile bounds, row/column lookup, and scale denominators, and
  encodes deterministic Mapbox Vector Tiles in pure Rust.
- OGC API - Tiles endpoints serve tile matrix sets, collection tilesets, tileset
  metadata, and vector tiles at
  `/collections/{collection}/tiles/{tileMatrixSetId}/{tileMatrix}/{tileRow}/{tileCol}`.
  Tile coordinates use the OGC `z/y/x` order and optional `?style=` selects an
  associated layer style; the layer default is used otherwise.
- Vector tiles are generated from bounded, timed PostGIS reads (10,000 features
  and 20 seconds per tile), filtered through the resolved style rules, validated,
  transformed into the matrix set CRS, and capped at 4 MiB encoded size.
- The database-backed `tile_cache` is keyed by layer, style, matrix set,
  coordinate, and configuration version derived from the latest append-only
  layer version and style version. Layer and style configuration changes delete
  affected cache rows and bump the version so stale tiles are never served.
- Tile responses use `application/vnd.mapbox-vector-tile`, a strong SHA-256
  ETag, `Cache-Control: public, max-age=0, must-revalidate`, and answer matching
  `If-None-Match` requests with `304 Not Modified`.
- Optional tile seeding jobs warm the cache for a bounded zoom range (at most
  10,000 tiles), record progress, check for cancellation between tiles, and are
  managed through the API with `tiles:read` and `tiles:write` scopes.

## Phase 9 state

- `georust-raster` provides north-up raster layout validation, bounded window
  and scale planning, nearest/bilinear/cubic resampling names, grayscale,
  viridis, and terrain color maps, NoData transparency, bounded RGBA
  composition, and PNG encoding.
- Raster dataset metadata includes driver, Cloud Optimized GeoTIFF flag, and
  geotransform alongside dimensions, bands, data types, NoData, CRS, and
  extent. GeoTIFF files are supported; rotated, sheared, or unsupported-CRS
  rasters are rejected.
- Raster datasets can be published as layers. Raster layers are resolved
  separately from vector layers, so OGC API - Features, vector tiles, seeding,
  and style previews remain vector/PostGIS-only; raster imports into PostGIS
  remain rejected.
- WMS renders published raster layers with the built-in color maps and the
  layer's default color map, supports mixed vector/raster `GetMap` compositing
  in layer order, advertises raster layers as non-queryable, and returns
  `LayerNotQueryable` for raster `GetFeatureInfo`.
- `/wcs` serves WCS 2.0.1 `GetCapabilities`, `DescribeCoverage`, and
  `GetCoverage` for single-part north-up coverages in their native CRS.
  GeoTIFF output preserves CRS and geotransform for subsets, scale sizes,
  resampling, and band subsets; PNG output supports a single band with color map
  and optional color range. Requests are bounded to 2048 pixels per side,
  4,194,304 pixels, 64 MiB GeoTIFF output, 64 bands, and 20 seconds, with
  temporary workspaces cleaned up and child processes killed on timeout or
  cancellation. Request errors return OWS `ExceptionReport` documents.
- The landing page, conformance declaration, and OpenAPI document advertise the
  WMS and WCS endpoints and WCS core conformance.

See [`docs/architecture/technical-spikes.md`](technical-spikes.md) for results,
version and license review, and unresolved decisions,
[`docs/adr/0004-datastore-discovery-and-imports.md`](../adr/0004-datastore-discovery-and-imports.md)
for the Phase 2 decisions,
[`docs/adr/0005-layer-publishing-and-configuration.md`](../adr/0005-layer-publishing-and-configuration.md)
for the Phase 3 decisions,
[`docs/adr/0006-ogc-features-service.md`](../adr/0006-ogc-features-service.md)
for the Phase 4 decisions, and
[`docs/adr/0007-geometry-and-crs-engine.md`](../adr/0007-geometry-and-crs-engine.md)
for the Phase 5 decisions, and
[`docs/adr/0008-wms-map-rendering.md`](../adr/0008-wms-map-rendering.md)
for the Phase 6 decisions, and
[`docs/adr/0009-styles-and-cartography.md`](../adr/0009-styles-and-cartography.md)
for the Phase 7 decisions, and
[`docs/adr/0010-tiles-and-caching.md`](../adr/0010-tiles-and-caching.md)
for the Phase 8 decisions, and
[`docs/adr/0011-raster-and-wcs.md`](../adr/0011-raster-and-wcs.md)
for the Phase 9 decisions.
