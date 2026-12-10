# ADR 0003: Initial OGC target

- **Status:** Accepted
- **Date:** 2026-12-10
- **Deciders:** GeoRust project

## Context

GeoRust needs a first public service that exercises the domain model and the
query pipeline without committing to the full surface of GeoServer. The main
candidates are OGC API - Features, WMS, and WFS.

OGC API - Features is the smallest coherent target:

- its resource model (landing page, conformance, collections, items) maps closely
  to the planned dataset/layer model;
- it uses JSON and GeoJSON, which the Phase 0 spikes already exercise;
- it forces the team to solve pagination, bounding-box filtering, stable
  ordering, feature serialization, and output CRS explicitly;
- it does not require XML parsing, map rendering, or style processing in the
  first release.

## Decision

The initial public OGC target is **OGC API - Features Part 1: Core**, with the
following operations:

- `GET /`
- `GET /conformance`
- `GET /api`
- `GET /collections`
- `GET /collections/{collectionId}`
- `GET /collections/{collectionId}/items`
- `GET /collections/{collectionId}/items/{featureId}`

The implementation starts with PostGIS-backed vector layers. Bounding-box
filtering, deterministic pagination, a declared default and maximum page size,
null attribute handling, and protocol-appropriate invalid-parameter errors are
part of the first version.

CRS support follows the chosen OGC API - Features CRS conformance class once the
geometry/CRS engine has an explicit axis-order policy. WMS 1.3.0, WFS 2.0, WMTS,
OGC API - Tiles, WCS, and OGC API - Processes are later phases.

GeoRust will publish a standards matrix with the exact specification version,
supported conformance classes, known limitations, and test status. Internal
tests are not certification; no claim of OGC certification or full compliance
is made before the official conformance process is completed.

## Consequences

- The first release is narrowly scoped: PostGIS + layer publishing + OGC API -
  Features + management dashboard.
- GeoJSON serialization, bbox handling, paging, and CRS behavior become the
  first protocol invariants to test.
- WMS/WFS compatibility work is deferred until the read pipeline is stable.
- The data plane must not claim conformance classes it does not test.
