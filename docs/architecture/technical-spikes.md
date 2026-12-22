# Phase 0 technical spikes

- **Date:** 2026-12-10
- **Status:** Complete, with one deferred decision (GDAL FFI)

Phase 0 reduced uncertainty about the native geospatial stack and produced
small, reproducible tests for the capabilities later phases depend on. This page
records what was verified, how to run it, and what remains open.

## Environment

| Component | Version | Notes |
| --- | --- | --- |
| Rust | 1.99.1 | Pinned in `rust-toolchain.toml` |
| PostgreSQL | 18.7 | Native install |
| PostGIS | 3.7.0 | Native extension in the development database |
| GEOS | 3.15.1-CAPI-1.21.2 | Used by PostGIS |
| PROJ (GDAL bundle) | 9.7.1 | GDAL tooling; Rust transforms are pure Rust since Phase 5 |
| PROJ (PostGIS bundle) | 9.8.1 | Used by PostGIS |
| GDAL | 3.12.1 "Chicoutimi" | CLI tools only |

The development checks were run on Windows. The CI job runs the same commands
on Ubuntu with distribution packages; see
[`docs/development/native-setup.md`](../development/native-setup.md).

## Workspace

The existing Laravel for Rust application remains the workspace root package.
The Phase 0 spike crates live under `crates/`:

- `georust-postgis` — PostGIS geometry + SRID read and GeoJSON serialization.
- `georust-formats` — GDAL-backed GeoPackage, Shapefile, and GeoTIFF metadata.
- `georust-geometry` - Geometry validation and normalization, plus pure-Rust CRS
  transformation.
- `georust-render` - Map symbolization and rasterization to PNG.
- `georust-tiles` - Tile matrix sets and deterministic Mapbox Vector Tile
  encoding.
- `georust-raster` - Bounded raster window math, color maps, NoData handling,
  and RGBA rendering.

Only real spikes are members. Future crates (WFS server and later capabilities)
are added when their phases begin.

## Results

### PostGIS geometry and SRID

**Crates:** `sqlx 0.8.6`, `geozero 0.15.1` with `with-postgis-sqlx`, `geo-types
0.7.21`, `geojson 1.0.0`.

The spike creates a temporary `geometry(Point, 4326)` table, inserts Paris with
`ST_SetSRID(ST_MakePoint(2.3522, 48.8566), 4326)`, reads the geometry through
GeoZero's SQLx adapter, and selects `ST_SRID` separately. The record keeps the
SRID next to the decoded geometry so later OGC code can decide how to advertise
CRS information. GeoJSON serialization uses `geo-types` → `geojson`.

**Verified assertions:** SRID is `4326`; the serialized geometry is a `Point`
with coordinates `[2.3522, 48.8566]`; properties round-trip as JSON.

**Run it:** set `GEORUST_TEST_DATABASE_URL` to a database with PostGIS, then
`cargo test -p georust-postgis`.

**Finding:** the GeoJSON document intentionally does not embed a legacy `crs`
member. The SRID stays an explicit value until the OGC API CRS extension is
implemented.

### GDAL file inspection

**Approach:** shell out to `ogrinfo -so -al -json` and `gdalinfo -json` and parse
the documented JSON. Fixtures are checked in under
`crates/georust-formats/tests/fixtures/` and their regeneration commands are in
the fixture README.

**Verified:**

- GeoPackage: driver `GPKG`, layer `places`, geometry `Point`, 2 features,
  EPSG:4326, extent covering Paris and Lyon, `name` and `population` fields.
- Shapefile: driver `ESRI Shapefile`, layer `places`, 2 features, EPSG:4326 from
  the `.prj` sidecar.
- GeoTIFF: driver `GTiff`, 4 × 3 pixels, EPSG:4326, geotransform
  `[-180, 90, 0, 90, 0, -60]`, one `Byte` band, NoData `255`.

**Run it:** put `ogrinfo` and `gdalinfo` on `PATH`, or set `GEORUST_GDAL_BIN` to
their directory, then `cargo test -p georust-formats`.

**Finding:** `ogrinfo` exposes `coordinateSystem.projjson`, but `gdalinfo` does
not. Raster EPSG codes are read from `stac.proj:epsg` (with
`stac.proj:projjson` as a fallback). The spike models both shapes rather than
assuming a shared field.

### PROJ coordinate transform

**Phase 0 approach:** shell out to `cs2cs`. The API took source and target CRS
strings plus an `x`/`y` pair and used the authority axis order of each CRS,
matching PROJ's default. For EPSG:4326 that is latitude, longitude.

**Phase 5 replacement:** the shell-out is gone. `georust-geometry` now uses
`proj4rs` 0.3.1 with bundled `crs-definitions`, so transforms run in process
without a native PROJ executable, a process per transform, or FFI. Engine
coordinates are x/y order; authority axis order is converted at one explicit
boundary. See
[ADR 0007](../adr/0007-geometry-and-crs-engine.md).

**Verified control point:** Paris at longitude `2.3522`, latitude `48.8566`
becomes easting `261845.70624394`, northing `6250564.34954313` in EPSG:3857.
The reverse transform returns the original coordinate within `1e-9`. A
100,000-coordinate line transforms in place without reallocating its buffer.

**Run it:** `cargo test -p georust-geometry`. The tests always run and do not
require native PROJ tools.

**Finding:** axis order is a real source of defects. The engine now has one
project-wide policy: CRS84 and EPSG:3857 are x/y, and EPSG:4326 is
latitude/longitude only at protocol boundaries. Parsing, transforms, bounding
boxes, and OGC responses share that policy and test it.

### WMS map rendering

**Approach:** `georust-render` maps geometry coordinates into pixel space and
draws with `tiny-skia` 0.12, then encodes PNG through its `png-format` feature.
It is pure Rust, so rendering needs no native GDAL, PROJ, or map server, and the
workspace `unsafe_code = "forbid"` lint still applies. Geometry arrives already
transformed to the map CRS's x/y order; the control plane owns WMS parsing,
layer lookup, bounded PostGIS reads, and CRS negotiation.

**Phase 7 style layer:** the same crate now owns the canonical style schema and
the practical SLD 1.0 subset. Styles support point, line, polygon, and text
symbolizers; fill/stroke/opacity/size/label/halo properties; scale ranges; and
AND-only attribute filters. Serde rejects unknown fields, and semantic
validation rejects invalid colors, opacities, sizes, and empty symbolizer sets.
SLD import/export uses `xmlparser` 0.13 and rejects unsupported constructs
explicitly.

**Verified:**

- point, line, polygon, and text output with exact pixel assertions;
- the y axis flips from north-up coordinates to top-down image rows;
- multi-geometries and nested geometry collections draw;
- transparent backgrounds encode with a zero alpha;
- sizes above 2048 pixels per side or 4,194,304 pixels are rejected;
- non-finite coordinates are skipped without panicking;
- scale rules and attribute filters select the intended symbolizers;
- labels render from feature properties with optional halos;
- SLD import/export round-trips the built-in style and rejects malformed or
  unsupported documents.

**Run it:** `cargo test -p georust-render` and the real-PostGIS WMS tests with
`GEORUST_TEST_DATABASE_URL` set.

**Finding:** a small rasterizer covers map symbolization without a native
dependency. The style registry lives in the control plane because it needs
organization ownership, versioning, audit, and authorization; the renderer only
evaluates the validated canonical definition.

### Vector tiles

**Approach:** `georust-tiles` owns tile matrix math and MVT encoding with no
third-party tile or protobuf dependency. `WebMercatorQuad` uses EPSG:3857 with
`2^z` by `2^z` matrices; `WorldCRS84Quad` uses CRS84 with `2^(z+1)` columns by
`2^z` rows so level zero spans the world in two tiles. Both cap zoom at 22 and
tile size at 256 pixels. Tile bounds, row/column lookup from a point, and scale
denominators evaluated at the tile center are deterministic.

The control plane resolves published layers and styles, reads a bounded page of
features from PostGIS (10,000 features and a 20-second timeout per tile),
validates and transforms geometries into the tile matrix CRS, filters features
through the resolved style's scale and attribute rules, and passes native
coordinates to `encode_tile`. The encoder clips points, lines, and polygons to
the tile bounds, maps them to y-down MVT tile coordinates, encodes properties
in sorted key order, interns keys and values in first-seen order, and emits
identical bytes for identical input.

**Verified:**

- tile matrix dimensions, origins, bounds, point lookup, and scale denominators
  for both matrix sets;
- deterministic MVT bytes for points, lines, polygons, clipping, empty layers,
  and attribute value types;
- real-PostGIS tile responses carry the MVT content type, strong ETag, and
  revalidation headers, and matching `If-None-Match` requests return 304;
- cached rows are removed when a layer or style configuration changes and the
  regenerated tile carries a new configuration version and ETag;
- oversized feature sets and invalid matrix coordinates, zooms, or styles are
  rejected without caching;
- seeding jobs warm every tile in the requested zoom range, report progress,
  and stop when cancelled; zoom ranges above the 10,000-tile bound are rejected.

**Run it:** `cargo test -p georust-tiles` and the real-PostGIS tile tests with
`GEORUST_TEST_DATABASE_URL` set.

**Finding:** a compact, dependency-free MVT encoder plus a database-backed
cache covers the Phase 8 tile service without adding a tile server or external
cache. Cache configuration versions derive from the existing layer and style
version history, so invalidation is explicit and stale tiles cannot be served.

### Raster access and WCS

**Approach:** `georust-raster` is a pure-Rust crate that validates north-up
affine geotransforms, plans source pixel windows and bounded output sizes,
derives viewport windows for WMS, names resampling methods, applies the
grayscale, viridis, and terrain color maps, masks NoData as transparent, and
composes straight-alpha RGBA layers into PNG through `tiny-skia`. The control
plane keeps the GDAL CLI boundary: `gdal_translate -of ENVI -ot Float32
-srcwin x y w h -outsize W H -r <method>` reads one bounded band window for
WMS and PNG coverages, while `-of GTiff` with `-b` per band produces coverage
GeoTIFFs whose CRS and geotransform are derived by GDAL for the window and
scale. Processes use a 20-second timeout, are killed when the request future is
dropped, and write into temporary workspaces that are removed on drop.

**Verified:**

- raster metadata inspection covers driver, dimensions, bands, data types,
  NoData, geotransform, extent, EPSG, Cloud Optimized GeoTIFF flag, and WKT
  from `gdalinfo -json`;
- pure raster tests cover north-up validation, window and output fitting,
  resampling validation, color maps, NoData transparency, RGBA overlay, and PNG
  encoding;
- native raster tests cover windowed Float32 reads, cleanup of temporary
  workspaces, invalid window rejection, and output/band limits;
- WMS raster feature tests cover capabilities, built-in color-map styles,
  raster map output, `LayerNotQueryable` feature info, and mixed vector/raster
  compositing;
- WCS feature tests cover capabilities and DescribeCoverage XML, GeoTIFF
  window/scale/band output with CRS and geotransform checks, PNG color maps and
  ranges, OWS exception codes and HTTP statuses, and rotated raster rejection.

**Run it:** `cargo test -p georust-raster`, then the raster feature tests with
`GDAL` tools on `PATH` or `GEORUST_GDAL_BIN` set (and
`GEORUST_TEST_DATABASE_URL` for PostGIS-backed mixed maps).

**Finding:** windowed `gdal_translate` calls provide GeoTIFF decoding,
resampling, and metadata preservation without linking GDAL or introducing
`unsafe`. The cost is one process per request window, which is bounded by
explicit pixel, byte, band, and time limits. The WCS 2.0.1 KVP scope is
intentionally narrow: single-part native-CRS coverages with GeoTIFF and PNG
outputs.

## Version and license review

| Dependency | Version | License | Decision |
| --- | --- | --- | --- |
| `sqlx` | 0.8.6 | MIT OR Apache-2.0 | Use; required by GeoZero's PostGIS adapter |
| `geozero` | 0.15.1 | MIT OR Apache-2.0 | Use |
| `geojson` | 1.0.0 | MIT OR Apache-2.0 | Use |
| `geo-types` | 0.7.21 | MIT OR Apache-2.0 | Use |
| `geo` | 0.34.0 | MIT OR Apache-2.0 | Use; validation, orientation, bounds, simplification |
| `proj4rs` | 0.3.1 | MIT OR Apache-2.0 | Use; pure-Rust CRS transforms |
| `crs-definitions` | 0.6.0 | MIT OR Apache-2.0 | Use; bundled EPSG definitions for `proj4rs` |
| `tiny-skia` | 0.12.0 | BSD-3-Clause | Use; pure-Rust map and raster rendering and PNG encoding |
| `png` | 0.18.1 | MIT OR Apache-2.0 | Use; PNG encoder behind `tiny-skia` |
| `thiserror` | 2.x | MIT OR Apache-2.0 | Use |
| `serde` / `serde_json` | 1.x | MIT OR Apache-2.0 | Use |
| `serde_urlencoded` | 0.7.x | MIT OR Apache-2.0 | Use; case-insensitive WMS query parsing |
| `xmlparser` | 0.13.6 | MIT OR Apache-2.0 | Use; practical SLD import without DTD support |
| `tokio` | 1.x | MIT | Use |
| `gdal` (Rust) | 0.19.0 | MIT | Deferred; see below |
| GDAL | 3.12.1 | MIT | Native CLI tools |
| PROJ | 9.7.1 / 9.8.1 | MIT | Native library and CLI |
| PostGIS | 3.7.0 | GPL-2.0-or-later | Optional server extension, not linked |
| GEOS | 3.15.1 | LGPL-2.1-or-later | Used inside PostGIS |
| PostgreSQL | 18.7 | PostgreSQL License | Server |

All Rust crates selected for the workspace are permissively licensed. PostGIS
and GEOS run as separate server components; GeoRust does not link them into the
application binary.

## Open decisions

1. **GDAL Rust binding — resolved in Phase 2.** `gdal-sys 0.12` ships bindings
   through GDAL 3.11, while the verified Windows install is GDAL 3.12.1. The
   Windows MSI does not include `gdal_i.lib`, which the MSVC build needs. Phase 2
   keeps the CLI boundary (option c): `georust-formats` parses
   `ogrinfo`/`gdalinfo -json` output, and imports invoke `ogr2ogr`. Revisit this
   only if per-call process overhead becomes measurable.
2. **`sqlx` 0.9.** `sqlx 0.9.1` would require bypassing GeoZero's PostGIS
   adapter, which currently depends on `sqlx 0.8`. Stay on 0.8 until GeoZero
   supports 0.9 or a raw WKB path is justified.
3. **Axis order - resolved in Phase 5.** The geometry engine uses x/y order
   internally and converts authority axis order at one boundary. CRS84 and
   EPSG:3857 are x/y; EPSG:4326 is latitude/longitude. Parsing, bbox handling,
   response serialization, and tests share that policy.
4. **Native packaging.** Windows developers currently install GDAL/PROJ
   separately. Decide later whether to vendor a minimal GDAL build or require a
   documented system install in production.
5. **Windows CI.** CI covers Linux. A Windows job is still deferred because the
   native GDAL/PROJ install is not automated; the CLI boundary removes the
   linking blocker.
6. **COG range access - deferred in Phase 9.** Cloud Optimized GeoTIFFs are
   detected and reported, but reads still use a local `gdal_translate` window.
   Virtual file system range reads and remote object storage can be added behind
   the same raster access boundary if datasets grow beyond local storage.

## Reproducing the full check

With PostgreSQL/PostGIS and GDAL/PROJ available (see the setup guide):

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm run types:check
npm run check
```

`cargo test --workspace` includes the native spikes when their environment
variables are set. The PostGIS test skips when `GEORUST_TEST_DATABASE_URL` is
absent; the GDAL tests skip when the tools are not found. The CRS transform
tests are pure Rust and always run.
