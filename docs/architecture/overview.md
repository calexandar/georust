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
command-line inspection of stored files, and `ogr2ogr` import jobs. It does not
serve features, parse OGC requests, render maps, or stream spatial data.

## Data plane

The data plane is native Rust. Phase 0 established three spike crates with real
boundaries rather than a large speculative workspace:

| Crate | Responsibility | Phase 0 spike |
| --- | --- | --- |
| `crates/georust-postgis` | Read spatial data from PostGIS | Read a geometry and its SRID, serialize it as GeoJSON |
| `crates/georust-formats` | Inspect file-backed geospatial sources | GeoPackage, Shapefile, and GeoTIFF metadata through GDAL |
| `crates/georust-geometry` | Geometry and CRS operations | Transform coordinates with native PROJ |

These crates are framework-independent. A future deployable OGC server
(`apps/geospatial-server`) will depend on them, beginning with OGC API - Features
for PostGIS-backed vector layers.

## Workspace layout

```text
georust/
├── Cargo.toml                 # Laravel control plane package + Cargo workspace
├── rust-toolchain.toml        # Pinned Rust toolchain
├── src/                       # Laravel Rust control plane
├── crates/
│   ├── georust-formats/
│   ├── georust-geometry/
│   └── georust-postgis/
├── database/                  # Control-plane migrations and seeders
├── resources/js/              # Inertia + React dashboard
├── docs/
│   ├── adr/
│   ├── architecture/
│   └── development/
└── tests/                     # Control-plane HTTP feature tests
```

Production crates for rendering, tiles, WMS, WFS, and raster access are added
only when those capabilities begin, not as empty placeholders.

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
  `GEORUST_TEST_DATABASE_URL` is set; the GDAL and PROJ tests run when their
  tools are on `PATH` or `GEORUST_GDAL_BIN` / `GEORUST_PROJ_BIN` is set.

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

See [`docs/architecture/technical-spikes.md`](technical-spikes.md) for results,
version and license review, and unresolved decisions,
[`docs/adr/0004-datastore-discovery-and-imports.md`](../adr/0004-datastore-discovery-and-imports.md)
for the Phase 2 decisions, and
[`docs/adr/0005-layer-publishing-and-configuration.md`](../adr/0005-layer-publishing-and-configuration.md)
for the Phase 3 decisions.
