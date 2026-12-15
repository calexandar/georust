# ADR 0007: Geometry and CRS engine

- **Status:** Accepted
- **Date:** 2026-12-15
- **Deciders:** GeoRust project

## Context

Phase 4 served features only in CRS84. The OGC API - Features CRS extension
(Part 2) was deliberately left unimplemented until axis order, CRS parsing, and
transformation behavior had one owner. The Phase 0 coordinate spike shelled out
to the native PROJ `cs2cs` tool, which is not available in this development
environment and cannot be used from request handlers without a process per
transform.

The workspace also forbids unsafe code, so a direct native PROJ binding is not
available. A pure-Rust transform backend is needed for the data plane, with one
explicit axis-order boundary between the engine and OGC protocols.

## Decision

**Projection backend.** `georust-geometry` uses `proj4rs` with its
`crs-definitions` feature. It is a pure-Rust PROJ-compatible implementation and
ships EPSG definitions, so transforms need no native PROJ installation, process
spawn, or FFI. The crate is pinned in the workspace and its definitions are
treated as part of the dependency upgrade surface.

**Supported CRS registry.** `Crs` is a closed enum with explicit axis order and
projection metadata: OGC CRS84, EPSG:4326, and EPSG:3857. `Crs::SUPPORTED`
defines advertisement order, with CRS84 first as the default. Parsing accepts
the canonical `http://www.opengis.net/def/crs/...` URI, the corresponding
`urn:ogc:def:crs:` identifier, and the `EPSG:<code>` shorthand. A well-formed
but unregistered CRS returns `CrsError::Unsupported`; anything else returns
`CrsError::Malformed`. Adding a CRS is a deliberate registry change with an
axis-order test, not an open-ended `EPSG` lookup.

**Coordinate order.** Engine functions work in x/y order: longitude/latitude in
decimal degrees for geographic CRSs and easting/northing in CRS units for
projected CRSs. This is the order GeoJSON and PostGIS use. OGC protocols use
authority axis order, so the conversion happens at exactly one boundary:
`Crs::to_xy` and `Crs::to_authority` (or the matching `Transformer` methods).
CRS84 is longitude/latitude; EPSG:4326 is latitude/longitude; EPSG:3857 is
x/y metres.

**OGC API - Features Part 2.** The service declares the CRS conformance class.
Collections advertise the supported CRS URIs. `crs` selects output coordinates,
`bbox-crs` selects the CRS of `bbox`, and both are validated against the
registry. Responses report the output CRS in `Content-Crs` in angle brackets.
Collection extents remain CRS84, which is the Part 2 default, and
`storageCrs` identifies the source CRS.

**Bounding boxes.** `bbox` is interpreted in the authority axis order of
`bbox-crs` (CRS84 by default), converted to an x/y CRS84 box, and transformed by
the engine. The engine samples the box boundary before taking the envelope so a
curved projected edge is not clipped by corner-only transforms. The storage
crate then transforms the CRS84 envelope into the source SRID for the indexed
PostGIS predicate. Six-value boxes accept and validate the elevation pair but
the service is horizontal-only. Bounding boxes that cross the antimeridian
remain unsupported.

**Geometry validation and normalization.** `geo` supplies the OGC Simple
Feature validation, orientation, simplification, bounding box, and centroid
algorithms. `georust-geometry` exposes:

- `validate`, which returns a typed `GeometryError::Invalid` with the reported
  reasons;
- `normalize`, which removes consecutive duplicate coordinates, closes polygon
  rings, and orients exterior rings counter-clockwise with holes clockwise per
  RFC 7946;
- `bounding_box`, `centroid`, and `simplify` for later rendering and processing.

Normalization is lossless and does **not** repair self-intersections or other
topological defects. The OGC read path validates each geometry in the requested
page and answers invalid source data with a logged `NoApplicableCode` server
error rather than serializing it. Imports remain responsible for rejecting or
repairing invalid geometry.

**Precision.** Coordinates and transforms use `f64`. `proj4rs` targets agreement
with PROJ 9.x within `1e-6` metres; the unit tests pin Paris in EPSG:3857 and
round-trip it through the engine. The backend performs 2D horizontal transforms
only: no vertical datum, grid-shift, or 3D/4D pipelines are promised. Datum
shifts that require grids are therefore not a hidden behavior; a CRS that
depends on them must not be added to the registry without a new decision.

**Memory.** Geometry transforms map coordinates in place. Bounding boxes are
computed iteratively, and bbox transforms sample a fixed number of boundary
points. OGC reads remain bounded by the layer's page limits. The large-geometry
test transforms a 100,000-coordinate line without reallocating its coordinate
buffer.

## Consequences

- Phase 4's CRS84-only behavior and its rejection of other `crs` values are
  superseded for the three registered CRSs.
- No native PROJ executable, header, or import library is needed for Rust
  transforms. PostGIS still uses its own PROJ build for storage-side envelope
  transforms.
- The EPSG definitions are a dependency snapshot. Upgrading `proj4rs` or
  `crs-definitions` requires rerunning the control-point and axis-order tests.
- Expanding beyond CRS84, EPSG:4326, and EPSG:3857 means adding an explicit
  registry entry, its axis order, and its transformation tests.
- Antimeridian-crossing boxes, vertical coordinates, and grid-shift-dependent
  datums remain out of scope.
- Validating every geometry in a page adds work proportional to page content;
  page limits are the bound. Invalid source geometry is a server error, not a
  client repair path.
