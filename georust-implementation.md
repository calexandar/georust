# GeoRust --- Implementation Plan

> **Project direction:** Build an open-source, OGC-compatible geospatial
> server using Laravel Rust for the management/control plane and native
> Rust services for geospatial data access, processing, rendering, and
> OGC APIs.
>
> **Development constraint:** Use native system installations. Do not
> introduce Docker or Docker Compose into development or deployment
> instructions.

## 1. Product vision

GeoRust aims to provide a modern, extensible geospatial server that can
publish, query, render, tile, and process geospatial data through open
standards.

The project should be developed incrementally. It is not necessary---or
realistic---to reproduce every GeoServer feature in the first release.
The first useful release should make it possible to:

1.  Connect to a PostGIS database or import common geospatial files.
2.  Discover datasets and publish them as layers.
3.  Expose published vector layers through OGC API -- Features.
4.  Preview and inspect layers in a web dashboard.
5.  Add map rendering, tiles, raster support, and additional OGC
    services in later releases.

### Product principles

-   Standards-first, with documented implementation status and
    conformance tests.
-   Open-source core with a clear extension boundary.
-   Native Rust data plane; do not couple geospatial processing to
    Laravel ORM models.
-   Laravel Rust owns administration, identity, configuration, and
    orchestration.
-   Keep the first implementation small enough to maintain. Add crates
    and services when boundaries become real needs, not just because
    they appear in the long-term architecture.
-   Preserve source coordinate reference systems (CRS) and metadata.
-   Make long-running imports, tile generation, and processing
    cancellable, observable, and retry-safe.
-   Never load an entire large dataset into memory when streaming,
    paging, windowed reads, or database-side processing is possible.

## 2. High-level architecture

Separate the platform into a **control plane** and a **data plane**.

### 2.1 Control plane --- Laravel Rust

Responsibilities:

-   Users, organizations, memberships, roles, and permissions.
-   Workspaces, datastores, datasets, layers, styles, and metadata.
-   Connection configuration and encrypted credentials.
-   Import and processing job orchestration.
-   Configuration versioning and audit history.
-   Management REST API.
-   Web dashboard using React, TypeScript, and Inertia.
-   Live job/status updates to the dashboard.

Laravel Rust should manage geospatial resources, but it should not
become the geospatial engine. Keep spatial algorithms, format drivers,
OGC protocol handling, and map rendering in Rust libraries/services with
framework-independent interfaces.

### 2.2 Data plane --- native Rust

Responsibilities:

-   OGC service endpoints.
-   PostGIS and file-backed data access.
-   Geometry operations and CRS transformations.
-   Feature filtering, paging, and serialization.
-   Map rendering and tile generation.
-   Raster access and processing.
-   Resource limits, cancellation, and query execution controls.

Start with one deployable Rust geospatial server and a small set of
internal crates. Split workers or services only when load, deployment,
or isolation requirements justify it.

### 2.3 Suggested component diagram

``` text
                         ┌──────────────────────────┐
                         │ React + TypeScript UI    │
                         │ Inertia dashboard        │
                         └────────────┬─────────────┘
                                      │
                                      ▼
                         ┌──────────────────────────┐
                         │ Laravel Rust             │
                         │ Control plane             │
                         │                          │
                         │ Auth / Organizations      │
                         │ Workspaces / Datastores   │
                         │ Layers / Styles / Jobs    │
                         │ Management API / Audit    │
                         └───────┬───────────┬──────┘
                                 │           │
                       config/API│           │events/jobs
                                 ▼           ▼
                      ┌────────────────┐  ┌────────────────┐
                      │ Rust OGC       │  │ Worker process │
                      │ geospatial API │  │ imports/tiles  │
                      └───────┬────────┘  └───────┬────────┘
                              │                   │
                ┌─────────────┼───────────────────┼─────────────┐
                ▼             ▼                   ▼             ▼
           ┌────────┐   ┌──────────┐        ┌──────────┐  ┌──────────┐
           │ PostGIS│   │ GDAL/PROJ│        │ Filesystem│  │ Cache    │
           └────────┘   └──────────┘        └──────────┘  └──────────┘
```

The diagram is conceptual. Choose the actual communication mechanism
after the initial technical spikes. Avoid adding a message broker or
Redis dependency before a concrete requirement exists.

## 3. Technology choices

Treat these as candidate technologies. Verify current maintenance, API
compatibility, licensing, and platform support before locking versions.

  -----------------------------------------------------------------------
  Area                    Candidate               Purpose
  ----------------------- ----------------------- -----------------------
  Management application  Laravel Rust            Control plane and
                                                  dashboard backend

  Frontend                React, TypeScript,      Administration and map
                          Inertia                 preview

  Map preview             MapLibre GL JS          Interactive map in the
                                                  dashboard

  Data plane HTTP         Axum, Tokio, Tower      Standalone async Rust
                                                  service

  Database access         SQLx                    Typed, parameterized
                                                  database queries

  Spatial database        PostgreSQL + PostGIS    Spatial storage,
                                                  indexing, and queries

  Geometry                `geo`, `geo-types`,     Geometry models and
                          `geojson`               GeoJSON

  CRS                     PROJ                    Coordinate
                                                  transformations and CRS
                                                  operations

  Geospatial formats      GDAL                    Broad vector/raster
                                                  format support

  Serialization           Serde, `quick-xml`      JSON and XML protocol
                                                  payloads

  Errors                  `thiserror`             Typed library errors

  Observability           `tracing`               Structured logs and
                                                  spans

  Cache                   In-process cache first; Metadata/tile caching
                          Redis later if needed   and coordination

  Raster/image            GDAL, `image`           Raster access and image
                                                  output

  Vector tiles            Evaluate `mvt` and      Mapbox Vector Tile
                          related crates          encoding

  Compression             `zstd`                  Optional tile/data
                                                  compression
  -----------------------------------------------------------------------

GDAL and PROJ have native system dependencies. Document installation and
linking for each supported operating system. Do not assume a Rust crate
replaces the functionality or maturity of the underlying native library.

## 4. Repository structure

Begin with a modest workspace. Expand it as the implementation
establishes stable boundaries.

``` text
georust/
├── Cargo.toml
├── rust-toolchain.toml
├── AGENTS.md
├── apps/
│   ├── geospatial-server/
│   └── import-worker/             # Add when import processing needs isolation
├── crates/
│   ├── georust-domain/
│   ├── georust-storage/
│   ├── georust-postgis/
│   ├── georust-geometry/
│   ├── georust-formats/
│   ├── georust-ogc-common/
│   └── georust-ogc-features/
├── database/
│   ├── migrations/
│   └── seeds/
├── resources/
│   └── js/
├── tests/
│   ├── integration/
│   ├── ogc-conformance/
│   ├── compatibility/
│   └── performance/
└── docs/
    ├── architecture/
    ├── adr/
    ├── development/
    └── standards/
```

Potential later crates include `georust-wms`, `georust-wfs`,
`georust-wmts`, `georust-wcs`, `georust-renderer`, `georust-tiles`,
`georust-styles`, `georust-projection`, and `georust-raster`. Do not
create empty crates for all of them in the initial phase.

## 5. Core domain model

Keep management metadata separate from user geospatial data. A layer is
a published view of a dataset, not necessarily a physical copy of it.

### Initial entities

  -----------------------------------------------------------------------
  Entity                              Important fields / relationships
  ----------------------------------- -----------------------------------
  Organization                        id, name, slug, settings

  OrganizationMember                  organization_id, user_id, role

  Workspace                           organization_id, name, slug,
                                      description

  Datastore                           workspace_id, type, connection
                                      config, encrypted credentials

  Dataset                             datastore_id, source identifier,
                                      source type, schema metadata

  Layer                               workspace_id, dataset_id, name,
                                      title, description, enabled

  LayerCRS                            layer_id, native_crs,
                                      supported/output CRS values

  LayerAttribute                      layer_id, name, data type,
                                      nullable, exposed

  LayerMetadata                       layer_id, keywords, abstract,
                                      attribution, bounds

  Style                               workspace_id, name, format,
                                      definition, version

  LayerStyle                          layer_id, style_id, is_default

  Permission                          subject, resource, action, effect

  ApiToken                            organization_id, hashed token,
                                      scopes, expiry

  AuditLog                            actor, action, resource, timestamp,
                                      details

  ImportJob                           source, target datastore, status,
                                      progress, error

  ConfigurationVersion                resource, version, serialized
                                      configuration
  -----------------------------------------------------------------------

Add `TileSet`, `TileJob`, `Coverage`, `CoverageBand`,
`ProcessDefinition`, and `ProcessExecution` only when those capabilities
are implemented.

### Data and security rules

-   Use UUIDs or another non-guessable public identifier for externally
    exposed resources.
-   Encrypt datastore credentials at rest; never return secrets through
    APIs.
-   Store only the minimum connection details required.
-   Use parameterized SQL for all values and strictly validate
    identifiers.
-   Do not accept arbitrary SQL from untrusted clients.
-   Enforce organization/workspace authorization in both the management
    API and data plane.
-   Treat external URLs and remote data sources as an SSRF risk.
    Restrict schemes, destinations, redirects, and private-network
    access.
-   Apply query timeouts, result limits, maximum feature counts, and
    request-size limits.
-   Keep native CRS separate from requested output CRS.
-   Record configuration changes and important administrative actions.

## 6. API strategy

### 6.1 Management API

Version the management API from the beginning.

Example routes:

``` text
/api/v1/organizations
/api/v1/workspaces
/api/v1/workspaces/{workspace}/datastores
/api/v1/datastores/{datastore}/test-connection
/api/v1/datastores/{datastore}/datasets
/api/v1/datasets/{dataset}/publish
/api/v1/layers
/api/v1/layers/{layer}
/api/v1/layers/{layer}/styles
/api/v1/import-jobs
/api/v1/jobs/{job}
/api/v1/api-tokens
```

Use consistent validation, pagination, error envelopes, authorization,
and API documentation.

### 6.2 OGC services

Implement one service at a time and publish a standards matrix
documenting specification version, supported conformance classes, known
limitations, and test status.

  -----------------------------------------------------------------------
  Service                 Initial target          Later capabilities
  ----------------------- ----------------------- -----------------------
  OGC API -- Features     Core landing,           CRS, filtering, CQL2
                          conformance,            
                          collections, items      

  WMS                     1.3.0 capabilities and  Feature info, richer
                          map output              styling

  WMTS                    1.0.0 core              RESTful tile access and
                                                  seeding

  OGC API -- Tiles        Core tile access        Additional tile matrix
                                                  sets

  WFS                     2.0.0 read operations   Transactions, locks,
                                                  legacy versions

  WCS                     2.0.x coverage access   Advanced coverage
                                                  operations

  OGC API -- Processes    Process discovery and   Async jobs and richer
                          execution               process catalog

  WPS                     Compatibility subset if Additional process
                          justified               interoperability
  -----------------------------------------------------------------------

Prioritize OGC API -- Features before WMS/WFS. It offers a useful first
public API and validates the resource model and query pipeline.

Do not claim OGC certification or full compliance until the relevant
official conformance process has been completed. A passing internal test
suite is not the same as certification.

## 7. Phased implementation roadmap

Each phase should produce a usable, testable result. Do not begin the
next phase merely because code exists; complete its acceptance criteria
first.

### Phase 0 --- Discovery, technical spikes, and project foundation

**Goal:** Reduce technical uncertainty and establish a reproducible
native development environment.

Tasks:

1.  Inspect the existing repository, if one exists. Preserve working
    code and conventions.
2.  Write architecture decision records (ADRs) for the control/data
    plane boundary, storage model, and initial OGC target.
3.  Create the Cargo workspace and pin the Rust toolchain.
4.  Verify local PostgreSQL and PostGIS connectivity.
5.  Run small spikes for:
    -   Reading a PostGIS geometry and its SRID.
    -   Serializing a feature as GeoJSON.
    -   Inspecting a GeoPackage and a Shapefile using GDAL.
    -   Reading GeoTIFF metadata.
    -   Transforming coordinates using PROJ.
6.  Establish formatting, linting, tests, and CI.
7.  Document native dependency installation for supported development
    platforms.

**Deliverables:** Architecture notes, ADRs, working Cargo workspace,
native setup guide, technical spike results.

**Acceptance criteria:**

-   A developer can build and test the workspace without containers.
-   PostGIS, GDAL, and PROJ versions and setup steps are documented.
-   Each spike has a small automated test or reproducible example.
-   The selected crate/native-library versions and licensing have been
    reviewed.

### Phase 1 --- Control plane foundation

**Goal:** Manage users and geospatial resources before exposing public
OGC services.

Tasks:

1.  Implement authentication and account management using the
    established Laravel Rust conventions.
2.  Add organizations and memberships.
3.  Add workspaces and role/permission policies.
4.  Add API token creation, hashing, scopes, and expiry.
5.  Add audit logging for sensitive management actions.
6.  Build initial dashboard pages for organizations, workspaces, and
    settings.
7.  Define management API response and error conventions.

**Deliverables:** Authenticated control plane, organization/workspace
management, API authorization, basic dashboard.

**Acceptance criteria:**

-   Users cannot access another organization's resources without
    explicit permission.
-   API tokens are stored hashed and can be revoked.
-   Sensitive changes produce audit records.
-   Authorization is tested at route and domain/service boundaries.

### Phase 2 --- Datastores and dataset discovery

**Goal:** Connect to real geospatial sources and inspect their contents.

Initial sources:

-   PostgreSQL/PostGIS datastore.
-   GeoJSON.
-   GeoPackage.
-   Shapefile.
-   GeoTIFF metadata inspection.

Tasks:

1.  Define datastore and dataset domain interfaces.
2.  Implement a PostGIS connection provider.
3.  Implement GDAL-backed file inspection.
4.  Discover tables/layers, geometry columns, geometry types,
    attributes, CRS, and extents.
5.  Add connection testing and safe credential storage.
6.  Add dataset discovery UI.
7.  Add import jobs for supported file sources, initially into PostGIS
    where appropriate.

**Deliverables:** Datastore management, dataset discovery, file
inspection, first import workflow.

**Acceptance criteria:**

-   Connection failures return safe, actionable errors without leaking
    secrets.
-   Dataset inspection does not load entire datasets into memory.
-   Geometry type, attributes, SRID/CRS, and extent are reported
    accurately.
-   Imports are idempotent or detect duplicate execution.
-   Large imports expose progress and can be cancelled safely.

### Phase 3 --- Layer publishing and configuration

**Goal:** Turn discovered datasets into stable, permission-aware
published layers.

Tasks:

1.  Implement layer creation from a dataset.
2.  Add title, abstract, keywords, attribution, and bounds.
3.  Record native CRS and supported output CRS.
4.  Configure exposed attributes and default query limits.
5.  Add enable/disable and publish/unpublish states.
6.  Add default style assignment.
7.  Add configuration versioning and audit history.
8.  Build layer list, detail, and preview pages.

**Deliverables:** Published layer registry and dashboard management.

**Acceptance criteria:**

-   A layer references its source dataset without copying data
    unnecessarily.
-   Layer configuration can be validated and versioned.
-   Disabled or unauthorized layers cannot be accessed through public
    services.
-   A layer can be inspected in the dashboard with its metadata and
    schema.

### Phase 4 --- OGC API -- Features

**Goal:** Deliver the first public OGC service for vector data.

Implement:

-   `GET /` landing page.
-   `GET /conformance`.
-   `GET /api`.
-   `GET /collections`.
-   `GET /collections/{collectionId}`.
-   `GET /collections/{collectionId}/items`.
-   `GET /collections/{collectionId}/items/{featureId}`.

Tasks:

1.  Define the OGC API routing and response layer.
2.  Implement collection metadata from published layers.
3.  Implement GeoJSON Feature and FeatureCollection serialization.
4.  Add pagination and stable ordering.
5.  Add `bbox` filtering.
6.  Add output CRS support according to the selected conformance class.
7.  Add authorization and public/private layer rules.
8.  Add OpenAPI documentation.
9.  Create protocol fixtures and conformance tests.

**Deliverables:** Read-only OGC API -- Features service for
PostGIS-backed vector layers.

**Acceptance criteria:**

-   Responses match the declared conformance classes.
-   Pagination is deterministic and bounded.
-   Spatial filtering uses indexed database queries where possible.
-   Queries use parameterized values and validated identifiers.
-   Invalid parameters return protocol-appropriate errors.
-   Tests cover empty results, null attributes, multiple geometry types,
    CRS handling, and large result sets.

### Phase 5 --- Geometry and CRS engine

**Goal:** Establish reusable geometry and coordinate transformation
capabilities.

Tasks:

1.  Define internal geometry and CRS abstractions.
2.  Implement geometry validation and normalization.
3.  Integrate PROJ transformations.
4.  Define CRS parsing and supported CRS registry behavior.
5.  Test axis order and CRS serialization carefully.
6.  Add geometry operations needed by later rendering and processing.
7.  Document precision and invalid-geometry behavior.

**Deliverables:** Reusable geometry and CRS libraries.

**Acceptance criteria:**

-   Native CRS metadata is preserved.
-   Transformations are tested against known control points.
-   Axis-order behavior is explicit and tested for OGC protocols.
-   Invalid geometries produce typed errors or documented repair
    behavior.
-   Large geometries are handled with bounded memory.

### Phase 6 --- WMS and map rendering

**Goal:** Render published vector layers as map images.

Initial WMS scope:

-   `GetCapabilities`.
-   `GetMap`.
-   `GetFeatureInfo` where practical.

Tasks:

1.  Implement WMS 1.3.0 request parsing and validation.
2.  Build a rendering pipeline: request → layer lookup → query extent →
    feature retrieval → CRS transform → symbolization → image encoding.
3.  Support PNG initially; add JPEG where appropriate.
4.  Implement point, line, and polygon symbolization.
5.  Add scale and output-size limits.
6.  Add feature information queries.
7.  Test axis-order and bounding-box behavior, especially for EPSG:4326.

**Deliverables:** First WMS-compatible map rendering endpoint.

**Acceptance criteria:**

-   Capabilities accurately describe available layers and supported
    operations.
-   Map requests enforce width, height, feature-count, timeout, and
    memory limits.
-   Rendering uses bounded queries and does not fetch unrelated
    features.
-   Protocol and visual regression tests cover representative datasets.

### Phase 7 --- Styles and cartography

**Goal:** Make map appearance manageable and reusable.

Tasks:

1.  Define a canonical internal style representation.
2.  Support point, line, polygon, and text symbolizers.
3.  Add color, opacity, stroke, fill, size, and label properties.
4.  Add scale-dependent rules and basic attribute filters.
5.  Associate multiple styles with layers and choose a default.
6.  Build a style editor and map preview.
7.  Evaluate a practical SLD import/export subset.

**Deliverables:** Style registry, style editor, reusable styles, richer
WMS output.

**Acceptance criteria:**

-   Style definitions are validated and versioned.
-   Unsupported style properties fail clearly rather than being silently
    misinterpreted.
-   Style changes can be previewed before publication.
-   Rendering tests cover each supported symbolizer.

### Phase 8 --- Vector tiles and tile services

**Goal:** Serve efficient map tiles for interactive clients.

Tasks:

1.  Define supported tile matrix sets and coordinate calculations.
2.  Implement Mapbox Vector Tile encoding.
3.  Add OGC API -- Tiles and/or WMTS endpoints.
4.  Add cache keys based on layer, style, matrix, coordinate, and
    configuration version.
5.  Implement bounded tile generation and cache invalidation.
6.  Add optional tile seeding jobs.
7.  Start with local filesystem or database-backed cache; add object
    storage later if needed.

**Deliverables:** Vector tile endpoint, tile cache, optional tile
seeding.

**Acceptance criteria:**

-   Tile matrix calculations are covered by deterministic tests.
-   Cache entries invalidate when layer/style configuration changes.
-   Tile generation is bounded, observable, and cancellable.
-   Tile responses include correct content types and cache headers.

### Phase 9 --- Raster and WCS

**Goal:** Publish raster datasets and provide coverage access.

Tasks:

1.  Inspect raster metadata, dimensions, bands, data types, NoData
    values, geotransform, and CRS.
2.  Support GeoTIFF and evaluate Cloud Optimized GeoTIFF (COG) access.
3.  Implement windowed raster reads and resampling.
4.  Add raster rendering and color maps.
5.  Define coverage metadata and coverage query model.
6.  Implement a selected WCS 2.0.x scope or OGC API -- Coverages based
    on user demand.
7.  Add limits for pixel dimensions, memory, and processing time.

**Deliverables:** Raster metadata, raster map rendering, first coverage
endpoint.

**Acceptance criteria:**

-   Raster requests use windowed reads rather than loading entire files.
-   Band and NoData behavior is documented and tested.
-   CRS and geotransform are preserved.
-   Large raster requests are bounded and cancellable.

### Phase 10 --- WFS compatibility

**Goal:** Support clients that require WFS interoperability.

Tasks:

1.  Implement WFS 2.0.0 capabilities and feature read operations.
2.  Implement schema/feature type descriptions.
3.  Add GML serialization for the selected geometry and property types.
4.  Add filter support, reusing the internal query/filter model.
5.  Evaluate CQL2 support.
6.  Add transactions and locking only after read operations are stable.
7.  Ensure writes run in database transactions and enforce layer
    permissions.

**Deliverables:** WFS 2.0 read compatibility, followed by a carefully
scoped transactional subset if needed.

**Acceptance criteria:**

-   Supported operations and versions are explicit in capabilities.
-   XML parsing is hardened against unsafe entity expansion and
    oversized input.
-   Filters are compiled safely to parameterized queries.
-   Transaction tests cover rollback, authorization, and concurrent
    updates.

### Phase 11 --- Processing and workflows

**Goal:** Offer reusable geospatial processing operations with durable
execution.

Candidate operations:

-   Buffer.
-   Intersect.
-   Union.
-   Difference.
-   Simplify.
-   Reproject.
-   Clip.
-   Basic raster operations, later.

Tasks:

1.  Define a process registry and typed input/output schemas.
2.  Implement a process execution abstraction.
3.  Add synchronous execution for small bounded operations.
4.  Add asynchronous jobs for long-running work.
5.  Implement progress, cancellation, retry policy, and result storage.
6.  Expose a selected OGC API -- Processes scope.
7.  Evaluate WPS compatibility only where there is a real
    interoperability need.

**Deliverables:** Process catalog, job execution, first processing
endpoints.

**Acceptance criteria:**

-   Each process declares input/output types and resource limits.
-   Long-running jobs survive application restarts according to the
    chosen durable workflow design.
-   Retries are safe and do not duplicate side effects.
-   Users can inspect status and cancel permitted jobs.
-   Process execution is isolated from request-serving workloads where
    necessary.

### Phase 12 --- Production readiness and release

**Goal:** Make the platform secure, operable, documented, and
installable.

Tasks:

1.  Perform threat modeling and security review.
2.  Test organization and layer isolation.
3.  Review credential encryption, API tokens, and secret handling.
4.  Add rate limits, query limits, timeouts, and concurrency controls.
5.  Add structured logs, metrics, tracing, and health checks.
6.  Add backup and restore procedures for metadata and spatial data.
7.  Test graceful shutdown and job recovery.
8.  Benchmark representative workloads.
9.  Provide native Linux installation scripts and systemd service units.
10. Document PostgreSQL/PostGIS, GDAL, PROJ, Rust, and frontend runtime
    dependencies.
11. Publish upgrade and migration procedures.
12. Run the relevant OGC conformance test suites and publish the exact
    results.

**Deliverables:** Release candidate, installation guide, operations
guide, security notes, conformance report.

**Acceptance criteria:**

-   A clean native Linux installation can be completed from documented
    instructions.
-   Services run under dedicated system users with least privilege.
-   Backups can be restored and verified.
-   Logs and metrics make failures diagnosable.
-   Load and security tests have documented results.
-   Standards support claims match actual tested behavior.

## 8. Native development environment --- no Docker

Do not add Dockerfiles, Docker Compose files, container-based
development dependencies, or container-first instructions.

### Required local tools

-   Rust toolchain managed with `rustup`.
-   PostgreSQL with PostGIS extension.
-   GDAL.
-   PROJ.
-   Node.js and the package manager selected by the frontend.
-   Git and the project's normal formatting/linting tools.

Redis is **optional**, not a Phase 0 requirement. Add it only when a
concrete cache, queue, or coordination requirement justifies it.

### Environment documentation

Provide platform-specific setup instructions. For Windows development,
include PowerShell 7 commands and clearly document native library paths
and environment variables required by GDAL/PROJ. For Linux production,
document package installation and systemd service configuration.

Use environment variables or a local untracked configuration file for
secrets. Provide a safe example configuration with placeholder values
only.

## 9. Testing strategy

### Unit tests

-   Geometry validation and operations.
-   CRS parsing and transformation.
-   Bounding-box and axis-order logic.
-   Query/filter compilation.
-   Style validation and scale rules.
-   Tile matrix calculations.
-   Serialization and protocol error mapping.

### Integration tests

-   PostGIS reads, spatial filters, indexes, and transactions.
-   GDAL vector and raster inspection.
-   PROJ transformations.
-   Import workflows, cancellation, and retry behavior.
-   Cache invalidation and job recovery.

### OGC protocol tests

-   Maintain request/response fixtures for every implemented operation.
-   Test required and invalid parameters.
-   Test content types, status codes, pagination, and CRS behavior.
-   Use official OGC validators and TEAM Engine suites where applicable.
-   Publish supported conformance classes and test results.

### GeoServer compatibility tests

Use GeoServer as a behavioral reference, not as a source of assumptions.
Create deterministic datasets and issue equivalent requests to both
systems. Compare semantic feature results, metadata, and rendered output
within a defined visual tolerance. Do not require byte-for-byte XML or
image equality.

### Performance and security tests

-   Large feature collections and complex geometries.
-   Spatial index usage and query plans.
-   Large raster windows.
-   High concurrency and cancellation.
-   Oversized XML/JSON requests.
-   SQL injection and identifier validation.
-   SSRF and remote-resource access.
-   Tenant isolation and authorization bypass attempts.
-   Memory and CPU limits.

## 10. OpenCode project instructions

Create a root `AGENTS.md` with project-wide rules. Suggested content:

``` markdown
# Project Engineering Rules

## Before changing code
- Inspect the existing repository and relevant modules first.
- Reuse established conventions and working abstractions.
- Do not overwrite or replace working functionality without a clear reason.
- Identify the smallest vertical slice that delivers the requested behavior.

## Architecture
- Keep the Laravel Rust control plane separate from the geospatial engine.
- Keep geospatial domain logic independent of Laravel-specific ORM models.
- Prefer clear domain types and explicit interfaces over generic abstractions.
- Add crates only when a meaningful boundary exists.
- Record significant architectural decisions as ADRs.

## Rust
- Use strict types and explicit error handling.
- Avoid unwrap() and expect() in production paths.
- Do not block Tokio runtime threads with blocking I/O or CPU-heavy work.
- Use bounded concurrency and support cancellation for long-running operations.
- Add unit and integration tests with each vertical slice.
- Run formatting, linting, and tests before completing a task.

## Geospatial correctness
- Preserve native CRS and metadata.
- Make output CRS transformations explicit.
- Test axis-order behavior for every relevant OGC protocol.
- Use spatial indexes and database-side filtering where possible.
- Do not load entire large datasets into memory.
- Validate geometries and document precision/repair behavior.

## Security
- Use parameterized SQL for values and validate identifiers.
- Never expose datastore credentials or secrets.
- Enforce organization and layer permissions in every access path.
- Apply request, query, memory, and execution limits.
- Treat remote URLs as an SSRF risk.

## Development environment
- Do not use Docker or Docker Compose.
- Use native system installations.
- Document PostgreSQL/PostGIS, GDAL, and PROJ setup.
- Redis is optional and must not be introduced without a concrete requirement.
- Provide PowerShell 7 guidance for Windows development where relevant.
- Provide native Linux installation and systemd guidance for production.
```

## 11. Recommended delivery milestones

Avoid relying on calendar estimates before the technical spikes
establish the real complexity. Track outcomes instead.

  -----------------------------------------------------------------------
  Milestone                           Result
  ----------------------------------- -----------------------------------
  M0 --- Foundation                   Native development setup, Cargo
                                      workspace, technical spikes

  M1 --- Manage                       Authentication, organizations,
                                      workspaces, permissions

  M2 --- Connect                      PostGIS datastore and file dataset
                                      inspection

  M3 --- Publish                      Layer registry and configuration

  M4 --- Serve features               First OGC API -- Features
                                      implementation

  M5 --- Render maps                  WMS and basic styles

  M6 --- Serve tiles                  Vector tiles and tile cache

  M7 --- Raster                       Raster metadata, rendering,
                                      coverage access

  M8 --- Interoperate                 WFS read compatibility and selected
                                      transactions

  M9 --- Process                      Geospatial processing and durable
                                      jobs

  M10 --- Release                     Security, operations, native
                                      install, conformance report
  -----------------------------------------------------------------------

A focused solo effort may take many months and potentially more than a
year to reach broad GeoServer-like coverage. Keep the first public
milestone narrow: **PostGIS + layer publishing + OGC API -- Features + a
useful management dashboard**.

## 12. First implementation task

Start with Phase 0 only. Do not generate the entire platform in one
pass.

Use this prompt in OpenCode:

``` text
Read the project's AGENTS.md and inspect the existing repository before making changes.

Implement Phase 0 of docs/implementation.md only.

Goals:
1. Inspect the current repository, toolchain, and existing conventions.
2. Propose the smallest appropriate Cargo workspace structure.
3. Verify native PostgreSQL/PostGIS, GDAL, and PROJ availability.
4. Create small technical spikes for:
   - Connecting to PostGIS and reading a geometry with its SRID.
   - Serializing a feature as GeoJSON.
   - Inspecting a GeoPackage using GDAL.
   - Reading GeoTIFF metadata using GDAL.
   - Transforming a coordinate using PROJ.
5. Add formatting, linting, and test commands.
6. Document exact native setup steps for the development platform.
7. Record technical findings and unresolved decisions in docs/architecture.

Constraints:
- Do not use Docker or Docker Compose.
- Do not add Redis unless a concrete Phase 0 requirement is demonstrated.
- Do not implement future phases.
- Do not create empty crates for future features.
- Do not overwrite working code or configuration.
- Verify crate versions, APIs, licensing, and native dependencies before choosing them.
- Keep examples small and reproducible.

Before editing, report the repository findings and proposed file changes. Then implement the approved Phase 0 scope, run the available checks, and summarize what passed, what failed, and what remains unresolved.
```

## 13. Definition of a successful first release

The first meaningful public release should let an administrator:

1.  Sign in and create an organization/workspace.
2.  Connect a PostGIS datastore.
3.  Discover a spatial table and inspect its schema, geometry type, CRS,
    and extent.
4.  Publish it as a layer with title, description, and access rules.
5.  Retrieve the collection and its features through OGC API --
    Features.
6.  Preview the layer in the dashboard.

This is a focused, demonstrable product foundation. WMS, WFS, WMTS,
raster, styling, and processing can then grow around the same tested
domain and data-access foundations.
