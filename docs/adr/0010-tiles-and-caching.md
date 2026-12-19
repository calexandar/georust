# ADR 0010: Vector tiles and tile caching

- **Status:** Accepted
- **Date:** 2026-12-19
- **Deciders:** GeoRust project

## Context

Phase 8 needs a vector tile service that reuses published layers and styles
without depending on a native tile server or an external cache. Tile
coordinates must be deterministic and match a documented OGC tile matrix set,
tile output must be valid Mapbox Vector Tiles (MVT), and cached tiles must never
outlive the layer or style configuration that produced them.

Requesting tiles on demand can read large feature sets or repeat expensive work
for every client. Seeding can additionally generate many tiles in one job. Both
paths need explicit bounds, observable progress, and cancellation.

## Decision

**Tile math and encoding in a native crate.** `georust-tiles` is a
framework-independent workspace member. It defines two OGC tile matrix sets:

- `WebMercatorQuad` in EPSG:3857 with origin `-20037508.342789244,
  20037508.342789244` and `2^z` by `2^z` matrices;
- `WorldCRS84Quad` in CRS84 with origin `-180, 90`, `2^(z+1)` columns, and
  `2^z` rows.

Both support zooms `0..=22` with 256-pixel tiles. Bounds, point lookup, and
center-based scale denominators are derived from one implementation shared by
metadata responses and tile generation.

`encode_tile` writes MVT protobuf bytes directly. It takes geometries in the
matrix set's native x/y CRS, clips points, lines, and polygons to the tile
bounds, maps them into y-down integer tile coordinates, encodes properties in
sorted key order with keys and values interned in first-seen order, and omits
empty layers. Unsupported geometry types are
skipped. The same input always produces the same bytes, which makes ETags
stable.

**OGC API - Tiles endpoints.** The control plane mounts:

- `GET /tileMatrixSets` and `GET /tileMatrixSets/{tileMatrixSetId}`;
- `GET /collections/{collection}/tiles` and
  `GET /collections/{collection}/tiles/{tileMatrixSetId}`;
- `GET /collections/{collection}/tiles/{tileMatrixSetId}/{tileMatrix}/{tileRow}/{tileCol}`.

Tile path coordinates follow OGC API - Tiles `z/y/x` order. Collections are the
same public layers used by OGC API - Features and WMS. The tile endpoint accepts
an optional `?style=` query; omitting it, or passing `default`, selects the
layer's default style and falls back to the built-in style. An unknown explicit
style is a `400 InvalidParameterValue` response. Unknown collections or matrix
sets return `404 NotFound`. Invalid zoom or row/column coordinates return `400
InvalidParameterValue`. The service advertises the OGC API - Tiles core
conformance class in addition to the Features classes.

**Bounded generation.** Each uncached tile reads at most 10,000 features from
PostGIS through the existing indexed bounding-box query with a 20-second
timeout. One extra row detects overflow; a tile with more features is rejected
rather than truncated. Stored geometries are validated, transformed into the
matrix set CRS, and filtered through the resolved style's scale and attribute
rules before encoding. The encoded tile is capped at 4 MiB. Generation and
cache operations emit structured tracing events with layer, matrix set,
coordinate, style key, configuration version, cache hit, and byte size.

**Database-backed cache and invalidation.** `tile_cache` stores the body and
strong SHA-256 ETag keyed uniquely by layer, style key, matrix set, zoom, row,
and column, plus a configuration version derived from the latest append-only
layer version and the resolved style version (`builtin`/absent style uses `0`).
Reads filter on the configuration version, so a stale row is never served even
before deletion. Updating, publishing, unpublishing, enabling, or disabling a
layer, changing its styles, or updating/deleting a style explicitly deletes
affected rows. The unique key is then updated in place with the new version,
body, and ETag.

Tile responses carry `content-type:
application/vnd.mapbox-vector-tile`, `cache-control: public, max-age=0,
must-revalidate`, and the quoted strong ETag. Matching `If-None-Match` requests,
including weak validators and comma-separated lists, return `304 Not Modified`.

**Optional seeding.** A `tile_seed_jobs` record and queued `RunTileSeed` job
warm the cache for one public layer and a bounded inclusive zoom range. A job
may generate at most 10,000 tiles; larger ranges are rejected at creation.
The job records running state, completed tile count, errors, and timestamps,
checks for cancellation before every tile, and stops updating once cancelled.
Only one pending or running seed may exist per layer. The management API
exposes list, show, create, and cancel endpoints with `tiles:read` and
`tiles:write` scopes; creation and cancellation require layer update permission
and are audited.

## Consequences

- Tiles are produced in process from the same published layer and style
  definitions as Features and WMS, with no native map server or broker.
- Deterministic encoding and strong ETags make conditional requests and cache
  sharing safe, while versioned keys and explicit invalidation prevent stale
  content.
- PostgreSQL is the only storage dependency; a local filesystem cache or shared
  cache can be added behind the same domain functions later if needed.
- Tile generation is bounded per request and per seeding job. Large layers may
  be rejected at dense zooms rather than partially served; future work can add
  generalization or background tile pipelines.
- Seeding jobs use the existing database queue and progress model, so their
  operational behavior matches import jobs.

## Verification

- `georust-tiles` unit tests cover matrix dimensions, bounds, point lookup,
  scale denominators, deterministic MVT encoding, clipping, and empty layers.
- Tile feature tests cover metadata and landing links, tile content type and
  cache headers, ETag revalidation and 304 responses, style selection, cache
  reuse, cache invalidation after style and layer updates, invalid requests,
  the feature-count bound, seeding progress, bounded zoom ranges, cancellation,
  and API token scopes.
- `cargo fmt --all`, clippy with warnings denied, the workspace test suite with a
  PostGIS database, `npm run types:check`, and `npm run check` are the required
  final checks.
