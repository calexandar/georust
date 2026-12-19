# ADR 0008: WMS 1.3.0 map rendering

- **Status:** Accepted
- **Date:** 2026-12-16
- **Deciders:** GeoRust project

## Context

Phases 0-5 delivered the control plane, PostGIS reads, layer publishing, OGC
API - Features, and the pure-Rust geometry and CRS engine. Phase 6 adds a map
service so clients that do not consume OGC API - Features can request rendered
images of the same public layers.

The service needs to parse and answer WMS 1.3.0 `GetCapabilities`, `GetMap`, and
`GetFeatureInfo` requests. It must reuse the published-layer gate, the bounded
PostGIS read path, and the supported-CRS registry. It must rasterize points,
lines, and polygons without a native rendering stack, because the workspace
forbids unsafe code and the development environment has no MapServer or
GeoServer deployment.

Rendering also introduces resources that feature reads did not: image
allocation, per-request geometry volume, and request latency. Those limits have
to be enforced in the service, not left to clients.

## Decision

**A separate render crate.** `crates/georust-render` is a framework-independent
crate that accepts geometries already in the map CRS's x/y order and returns PNG
bytes. It holds the symbolization and rasterization boundary; the control plane
still owns HTTP parsing, layer lookup, database reads, and CRS negotiation.

**Rasterizer.** The crate uses `tiny-skia` 0.12 with its `png-format` feature
(`BSD-3-Clause`) and the `png` encoder it brings in. It is pure Rust, needs no
native libraries, and the workspace's `unsafe_code = "forbid"` lint stays in
place.

**Symbolization.** One deterministic built-in style draws:

- points as filled circles with a darker outline;
- lines as stroked polylines;
- polygons as translucent fills with an outline, holes cut with the even-odd
  fill rule.

The renderer also draws rectangles, triangles, multi-geometries, and geometry
collections. Non-finite coordinates are skipped rather than panicking. Phase 7
adds the reusable style registry and symbolizer schema on top of this renderer;
the built-in style remains the fallback for layers without an associated
default.

**WMS protocol module.** `src/wms` parses requests, builds capabilities XML,
and models service exceptions. Parameter names are matched case-insensitively,
as the specification requires, and the last duplicate wins. `SRS` is accepted
as an alias for `CRS` for older clients, but the canonical service is 1.3.0.

**Axis order.** WMS 1.3.0 `BBOX` follows the authority axis order of `CRS`:
longitude/latitude for `CRS:84`, latitude/longitude for `EPSG:4326`, and
easting/northing for `EPSG:3857`. Parsing converts the box to engine x/y order,
and `georust-geometry` handles the actual transform. A latitude outside
`[-90, 90]` is rejected rather than silently swapped. Layer names are the
layer's `public_id`, matching the OGC API collection id, and capabilities
advertise the same three CRS values as the feature service.

**Layers and styles.** Comma-separated `LAYERS` values are rendered in request
order. Each name must resolve to a public PostGIS layer. Since Phase 7, each
`STYLES` entry may name any style associated with that layer. An empty entry or
`default` selects the layer's configured default, falling back to the built-in
style. Capabilities advertise the built-in `default` style plus every associated
style. A request may combine up to ten layers.

**Scale-aware rendering.** `GetMap` computes a scale denominator from the
request width and extent (metres for EPSG:3857, or longitude span adjusted by the
centre latitude for geographic CRS). Style rules whose scale range does not
contain that denominator are skipped, and feature attributes are passed to the
renderer so attribute filters and property labels can be evaluated.

**Limits.** The service enforces:

- `WIDTH` and `HEIGHT` between 1 and 2048, with at most 4,194,304 pixels;
- at most 50,000 features across all layers in one map, queried with
  `limit + 1` so an over-budget extent fails instead of silently truncating;
- at most ten `GetFeatureInfo` features per query layer;
- a 20-second bound on each database read.

The pixel cap bounds the raster buffer at 16 MiB before PNG encoding, and the
feature cap bounds decoded geometry. A request over either cap receives a
service exception with HTTP 400. Database failures and timeouts receive
`NoApplicableCode` with HTTP 500, and invalid stored geometry is logged with its
feature id before returning the same error.

**Feature information.** `GetFeatureInfo` converts the requested pixel to a
one-pixel box in the map CRS, transforms it to CRS84, and reads up to
`FEATURE_COUNT` matching features from each `QUERY_LAYERS` entry. The response
is a GeoJSON `FeatureCollection` with the layer's feature links. Only
`application/json` is advertised; HTML output is not implemented.

**Errors.** Every failure is a `ServiceExceptionReport` in the
`http://www.opengis.net/ogc` namespace with a WMS exception code
(`MissingParameterValue`, `InvalidParameterValue`, `InvalidCRS`,
`InvalidFormat`, `LayerNotDefined`, `StyleNotDefined`, `LayerNotQueryable`,
`OperationNotSupported`, or `NoApplicableCode`).

## Consequences

- The service renders without GDAL, PROJ, or a map server. The only new
  dependency surface is `tiny-skia` and its encoder.
- Rendering is synchronous and bounded by the pixel and feature caps. Tile
  caching, asynchronous map jobs, and a separate map server deployment remain
  future work.
- JPEG, SVG, legends, time and elevation dimensions, filters, and vendor
  parameters are not supported in Phase 6. Phase 7 adds scale ranges, attribute
  filters, and text symbolizers through the style registry; advanced SLD
  constructs and collision-aware label placement remain out of scope.
- The built-in style is deliberately plain. It is now the fallback when a layer
  has no configured default; associated styles are resolved through the Phase 7
  registry.
- Antimeridian-crossing boxes, vertical coordinates, and grid-shift dependent
  datums keep the same limitations as the feature service.
- Feature count is enforced per map request, not per layer, so combining layers
  cannot bypass the geometry budget.

## Verification

- `georust-render` unit tests assert PNG signatures, pixel colors, y-axis
  flipping, multi-geometry and collection drawing, transparent backgrounds,
  invalid-size rejection, and non-finite coordinate handling.
- Real-PostGIS WMS tests cover capabilities accuracy, PNG output in CRS84,
  EPSG:4326, and EPSG:3857, EPSG:4326 axis order, multi-layer rendering,
  feature information at a pixel, invalid parameters and exception codes, the
  feature budget, associated-style selection, capabilities style advertising,
  and unknown-style exceptions.
- `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace` run with a PostGIS test database, alongside
  `npm run types:check` and `npm run check`.
