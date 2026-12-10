# ADR 0002: Storage model

- **Status:** Accepted
- **Date:** 2026-12-10
- **Deciders:** GeoRust project

## Context

GeoRust manages metadata about spatial sources: organizations, workspaces,
datastores, datasets, published layers, styles, permissions, jobs, and audit
records. The actual spatial data normally lives in a user's PostGIS database or
in a file such as a GeoPackage or Shapefile. Copying every source into a GeoRust
database would be expensive, would duplicate the source of truth, and would make
large imports a prerequisite for basic publishing.

At the same time, the control plane needs transactional metadata, configuration
history, and credential protection.

## Decision

1. **Management metadata lives in the control-plane PostgreSQL database** and is
   managed by forward-only Laravel migrations.
2. **User geospatial data stays in its source by default.** A layer is a
   published view of a dataset, not a physical copy. Import jobs copy data only
   when the user explicitly requests an import (for example, a Shapefile into
   PostGIS).
3. **Datastore and dataset records describe the source**: type, connection
   configuration, source identifier, schema metadata, native CRS, extent, and
   geometry type. Credentials are encrypted at rest and are never returned by
   the API.
4. **Externally exposed resources use non-guessable public identifiers** (UUIDs
   or equivalent). Internal integer IDs are not exposed in public APIs.
5. **Native CRS and requested output CRS are separate fields.** Publishing does
   not silently reproject data, and every output transformation is explicit.
6. **Configuration changes and sensitive administrative actions are recorded**
   in audit and configuration-version records.
7. **Values are bound, identifiers are validated.** No arbitrary SQL is accepted
   from untrusted clients, and remote URLs are treated as an SSRF risk.

## Consequences

- The control plane must coordinate consistency between metadata and remote
  sources; a remote schema change cannot be enforced by a foreign key.
- Dataset discovery and imports are asynchronous, observable, cancellable, and
  idempotent.
- Layer reads need a data-plane path that can connect to the source and enforce
  organization/workspace authorization.
- Backups must cover both control-plane metadata and the spatial data sources
  the deployment owns; the operations guide must be explicit about what GeoRust
  does not back up.
