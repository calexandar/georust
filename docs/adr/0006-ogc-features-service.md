# ADR 0006: Read-only OGC API - Features service

- **Status:** Accepted
- **Date:** 2026-12-15
- **Deciders:** GeoRust project

## Context

Phase 4 delivers the first public data-plane surface: a read-only OGC API -
Features service for published, PostGIS-backed vector layers. ADR 0003 fixed
the resource model and deferred full CRS behavior. ADR 0005 made a layer's
`public_id` the stable public identifier.

The service has to answer with data it can actually serve. A layer is a
configuration over a dataset; only PostGIS vector datasets expose features
directly, and only layers that are enabled and published may be visible.

## Decision

The service runs in the control-plane process, mounted at the root ahead of the
web routes. The stock welcome page moves to `/welcome`; dashboard and
authentication routes keep their paths.

**Identifiers.** `collectionId` is the layer's `public_id`, not its normalized
name. Public identifiers stay stable when metadata changes, are not enumerable,
and do not collide across organizations.

**Exposed collections.** A layer appears in `/collections` only when it is
public (`enabled` and published), its dataset is a vector dataset whose source
is PostGIS, and the owning datastore has usable credentials. Tables need a
single-column primary key to give features a stable id and a deterministic
order. Everything else is skipped rather than advertised and then failing.

**Conformance.** The service declares OGC API - Features Part 1 Core, GeoJSON,
and OpenAPI 3.0. It does not claim CRS (Part 2) conformance until Phase 5
defines axis-order behavior.

**CRS.** Output is always CRS84
(`http://www.opengis.net/def/crs/OGC/1.3/CRS84`). Stored geometries are
transformed to EPSG:4326 coordinates in longitude/latitude order. A `crs` query
value other than CRS84 is rejected with `InvalidParameterValue`. GeoJSON
responses carry a `Content-Crs` header; no legacy GeoJSON `crs` member is
written. Collection metadata advertises CRS84 and the dataset's storage CRS.

**Queries.** `limit` defaults to the layer's default limit and is capped by its
maximum limit. `offset` is a non-negative integer. Features are ordered by the
source primary key, so pages are deterministic. `bbox` is interpreted as CRS84
and transformed into the storage SRID; the predicate uses the geometry index
(`geom && envelope`) plus `ST_Intersects` for exactness. SQL identifiers are
validated and quoted; values, limits, offsets, and bounding boxes are bound
parameters.

**Errors.** Invalid query parameters return `400` with an
`InvalidParameterValue` JSON body. Unknown, disabled, or unpublished
collections and unknown features return `404` with a `NotFound` body. Feature
source failures return `500` without exposing connection details.

## Consequences

- The control plane and data plane remain separate in code: the handlers resolve
  public layers and pass validated source descriptions to the framework-free
  `georust-postgis` crate.
- Full CRS negotiation, axis order, and non-4326 output are Phase 5 work.
- Layers without a primary key, non-PostGIS datasets, and datastores without
  credentials are invisible until their source can be served safely.
- Bounding boxes that cross the antimeridian are rejected in this phase; the
  CRS engine will own that behavior later.
