# ADR 0004: Datastore discovery and imports

- **Status:** Accepted
- **Date:** 2026-12-13
- **Deciders:** GeoRust project

## Context

Phase 2 connects GeoRust to real sources: PostGIS databases, GeoJSON,
GeoPackage, Shapefile, and GeoTIFF files. The control plane needs enough
metadata to manage those sources without becoming the geospatial engine, and
users need a safe way to test connections, inspect sources, and copy vector
files into PostGIS. Credentials, large files, and long-running imports are the
main risks.

## Decision

1. **Datastores belong to organizations.** A datastore is either a PostGIS
   connection or a privately stored file. PostGIS credentials are encrypted at
   rest with `Encrypted<PostgisCredentials>` and never serialized to Inertia or
   the API. Uploaded files are stored under generated identifiers; the client
   file name is display metadata only.
2. **PostGIS discovery is read-only catalog work.** The control plane connects
   with `sqlx`, sets statement and lock timeouts, reads `geometry_columns`,
   `information_schema`, `spatial_ref_sys`, and computes counts and extents
   server-side. Identifiers are validated and quoted before they appear in SQL.
   Driver failures are mapped to short messages that name the host, user, or
   database but never the password or raw connection string.
3. **File inspection uses the GDAL CLI boundary.** `ogrinfo -json` and
   `gdalinfo -json` run through `laravel::process`; parsing and the
   framework-independent JSON models live in `georust-formats`. Metadata flags
   keep feature rows out of application memory. This resolves the Phase 0 open
   decision in favour of the CLI boundary instead of linking GDAL.
4. **Imports are asynchronous and replace-based.** `ogr2ogr` copies a vector
   file into a PostGIS datastore with `-overwrite`, receives the password via
   `PGPASSWORD`, and streams `-progress` output into the import record. Schema
   and table names are normalized to safe PostgreSQL identifiers. Only one
   import may be active for a dataset, and the job re-checks that the import is
   still pending before starting. Cancellation marks the import and stops the
   child process; the next import replaces the partial target table.
5. **The control plane orchestrates, the data plane serves.** Discovery and
   import orchestration are management capabilities, so they live with the
   Laravel application. Feature serving, rendering, and OGC handling remain in
   the framework-independent data plane.

## Consequences

- The control-plane host needs GDAL/PROJ command-line tools and data files, as
  documented in the native setup guide.
- A cancelled or failed import can leave a partially written target table;
  `-overwrite` makes retrying the same target safe.
- Encrypted credentials are decrypted in memory while testing a connection or
  running an import, so process environments and logs must keep them out of
  error messages.
- Discovery cannot remove a dataset that disappeared from the source. Dataset
  lifecycle changes belong with layer publishing in a later phase.
