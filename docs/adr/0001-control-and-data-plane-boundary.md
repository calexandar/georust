# ADR 0001: Control plane and data plane boundary

- **Status:** Accepted
- **Date:** 2026-12-10
- **Deciders:** GeoRust project

## Context

GeoRust must provide administration, identity, configuration, and orchestration
alongside geospatial querying, coordinate transformation, rendering, and OGC
protocol handling. These concerns have different dependencies, failure modes,
and scaling profiles. Coupling spatial algorithms to the web framework would
make the engine harder to test and would force every geospatial capability
through Laravel models and request types.

The project also has to stay small enough for a focused implementation. A
premature service split, message broker, or distributed cache would add failure
modes before there is a requirement for them.

## Decision

1. Laravel for Rust is the **control plane**. It owns users, organizations,
   workspaces, datastores, datasets, layers, styles, jobs, audit records, the
   management API, and the dashboard.
2. The geospatial engine is a **data plane** built from framework-independent
   Rust crates. It owns format access, spatial queries, geometry and CRS
   operations, OGC protocol handling, rendering, and tiles.
3. Data-plane crates must not depend on Laravel ORM models or HTTP request
   types. Shared concepts are explicit Rust types in data-plane crates.
4. Begin with in-process crate calls. Split out a worker when import processing
   needs isolation, and a deployable OGC server when independent deployment or
   scaling is justified.
5. Do not introduce a message broker, Redis, or a separate service merely
   because the long-term architecture mentions one.

## Consequences

- The control plane can change its models and UI without forcing a data-plane
  rewrite, and data-plane crates can be tested against native libraries alone.
- Cross-boundary calls need explicit serialization and error mapping when the
  data plane becomes a separate process.
- Some metadata is duplicated conceptually (management metadata in the control
  database, source metadata in the data plane). Datasets record the source of
  truth; layers reference datasets instead of copying their data.
- Phase 0 creates only the crates needed for its technical spikes. Future
  crates such as `georust-renderer` and `georust-tiles` are added when those
  capabilities start.
