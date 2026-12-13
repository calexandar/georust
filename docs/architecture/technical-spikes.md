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
| PROJ (GDAL bundle) | 9.7.1 | Used by the coordinate spike |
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
- `georust-geometry` — PROJ coordinate transformation.

Only real spikes are members. Future crates (renderer, tiles, WMS/WFS server)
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

**Approach:** shell out to `cs2cs` for the Phase 0 spike. The API takes source
and target CRS strings plus an `x`/`y` pair and uses the authority axis order of
each CRS, matching PROJ's default. For EPSG:4326 that is latitude, longitude.

**Verified control point:** Paris at latitude `48.8566`, longitude `2.3522`
becomes easting `261845.70624394`, northing `6250564.34954313` in EPSG:3857.
The reverse transform returns the original coordinate within `1e-9`.

**Run it:** put `cs2cs` on `PATH`, or set `GEORUST_PROJ_BIN`, then
`cargo test -p georust-geometry`.

**Finding:** axis order is a real source of defects. The spike makes the expected
order explicit in its API documentation and tests. The future OGC layer needs one
project-wide policy instead of ad-hoc swaps.

## Version and license review

| Dependency | Version | License | Decision |
| --- | --- | --- | --- |
| `sqlx` | 0.8.6 | MIT OR Apache-2.0 | Use; required by GeoZero's PostGIS adapter |
| `geozero` | 0.15.1 | MIT OR Apache-2.0 | Use |
| `geojson` | 1.0.0 | MIT OR Apache-2.0 | Use |
| `geo-types` | 0.7.21 | MIT OR Apache-2.0 | Use |
| `thiserror` | 2.x | MIT OR Apache-2.0 | Use |
| `serde` / `serde_json` | 1.x | MIT OR Apache-2.0 | Use |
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
3. **Axis order.** The transform spike uses authority axis order. OGC API
   responses normally use longitude, latitude. The output layer must define and
   test one conversion boundary rather than mixing conventions.
4. **Native packaging.** Windows developers currently install GDAL/PROJ
   separately. Decide later whether to vendor a minimal GDAL build or require a
   documented system install in production.
5. **Windows CI.** CI covers Linux. A Windows job is still deferred because the
   native GDAL/PROJ install is not automated; the CLI boundary removes the
   linking blocker.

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
absent; the GDAL and PROJ tests skip when the tools are not found.
