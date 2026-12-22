# Native development setup

GeoRust is developed without containers. This guide covers the native
PostgreSQL/PostGIS, GDAL, and PROJ installation used by the workspace. The
Windows steps are the ones verified for Phase 0; the Ubuntu steps mirror what CI
runs.

The repository pins Rust in `rust-toolchain.toml` (currently `1.99.1`).
`rustup` installs it automatically on the first `cargo` command.

## Versions

| Component | Verified version |
| --- | --- |
| Rust | 1.99.1 |
| Node.js | 26.14.0 (CI uses 24) |
| PostgreSQL | 18.7 |
| PostGIS | 3.7.0 |
| GDAL | 3.12.1 |
| PROJ | 9.7.1 (GDAL bundle) / 9.8.1 (PostGIS bundle) |

Newer patch releases are usually fine. Check the version and the tests before
assuming compatibility.

Vector map rendering has no native prerequisite. `georust-render` uses the
pure-Rust `tiny-skia` rasterizer and its PNG encoder, so it needs no GDAL,
PROJ, or map server installation. Raster WMS rendering and WCS coverage reads
shell out to `gdal_translate`, so GDAL 3.12 (with `gdal-data` and `projlib`)
must be installed for raster tests and raster requests; no GDAL library is
linked into the Rust workspace.

## Windows

### 1. Rust

Install `rustup` from <https://rustup.rs>, then from the repository root:

```powershell
rustup show
```

The pinned toolchain is downloaded if needed. Visual Studio 2022 with the "Desktop
development with C++" workload provides the MSVC linker.

### 2. PostgreSQL and PostGIS

Install PostgreSQL 18 from the EDB installer, then install PostGIS through Stack
Builder or from the PostGIS Windows bundle. If PostgreSQL is managed by another
application, copy the bundle into that installation instead:

- `bin\*` → the PostgreSQL `bin` directory;
- `lib\*` → the PostgreSQL `lib` directory (often `lib\postgresql`);
- `share\extension\*` → the PostgreSQL `share\extension` directory (often
  `share\postgresql\extension`).

Do not overwrite existing `libcrypto`/`libssl` DLLs. PostGIS may also need
`libbrotlidec.dll`, `libbrotlicommon.dll`, and `libnghttp2-14.dll`; copy them from
the PostgreSQL or Git for Windows `ucrt64` runtime if the extension fails to
load.

Verify the server:

```powershell
psql -U postgres -h 127.0.0.1 -c "SELECT version();"
```

Create the development and spike databases:

```powershell
createdb -U postgres -h 127.0.0.1 georust
createdb -U postgres -h 127.0.0.1 georust_spike
psql -U postgres -h 127.0.0.1 -d georust_spike -c "CREATE EXTENSION postgis;"
psql -U postgres -h 127.0.0.1 -d georust_spike -c "SELECT postgis_full_version();"
```

The last query should report the PostGIS, GEOS, and PROJ versions.

### 3. GDAL (with PROJ)

Install GDAL 3.12 (for example the GISInternals or OSGeo4W package). The Rust
crates do not link GDAL, so only the command-line tools and data files are
required. GDAL and PostGIS use their own PROJ builds; the Rust CRS engine is
pure Rust and needs no PROJ executable or library.

If you installed from an MSI, either use the normal installer or extract it
without registering:

```powershell
msiexec /a gdal-3.12.1-msvc-x64.msi /qb TARGETDIR=C:\Tools\GDAL
```

Set the environment for the current shell (adjust the paths):

```powershell
$gdal = 'C:\Tools\GDAL'
$env:Path = "$gdal;$env:Path"
$env:GDAL_DATA = "$gdal\gdal-data"
$env:PROJ_DATA = "$gdal\projlib"
```

Verify:

```powershell
gdalinfo --version
ogrinfo --version
```

Both commands must work before running the GDAL spike tests. The `projlib`
directory supplies GDAL's CRS data.

### 4. Environment variables for tests

```powershell
$env:DATABASE_URL = 'postgres://postgres@127.0.0.1/georust'
$env:GEORUST_TEST_DATABASE_URL = 'postgres://postgres@127.0.0.1/georust_spike'

# Only needed when the tools are not already on PATH:
$env:GEORUST_GDAL_BIN = 'C:\Tools\GDAL'
```

`GEORUST_GDAL_BIN` points at the directory containing the executables, not at
the executable files themselves.

### 5. Run the checks

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm ci
npm run types:check
npm run check
```

The PostGIS spike skips when `GEORUST_TEST_DATABASE_URL` is unset. The GDAL
spike and raster WMS/WCS tests skip when their tools are unavailable, so a
green run without those variables does not prove the native stack works. Set
them for a real check. Do not set `GEORUST_GDAL_BIN` when running import tests
that expect the `ogr2ogr` executable name in the process path; putting the GDAL
bin directory on `PATH` works for both inspection and raster tests. The CRS
transform and pure raster tests run unconditionally because they use pure Rust.

## Ubuntu / Debian

CI installs distribution packages instead of containers:

```bash
sudo apt-get update
sudo apt-get install -y postgresql postgresql-contrib postgis gdal-bin proj-bin
sudo systemctl start postgresql
```

Create the test database and enable PostGIS:

```bash
sudo -u postgres psql -c "ALTER USER postgres PASSWORD 'password';"
sudo -u postgres createdb georust_test
sudo -u postgres psql -d georust_test -c "CREATE EXTENSION postgis;"
```

Then export:

```bash
export DATABASE_URL='postgres://postgres:password@127.0.0.1:5432/georust_test'
export GEORUST_TEST_DATABASE_URL="$DATABASE_URL"
```

GDAL's data directories are normally found automatically on Linux. If they are
not:

```bash
export GDAL_DATA=/usr/share/gdal
export PROJ_DATA=/usr/share/proj
```

## Troubleshooting

- **`PostGIS extension not found`** — the extension files are in the wrong
  PostgreSQL `share` directory, or the server was installed after PostGIS. Check
  `pg_config --sharedir` and `pg_config --pkglibdir` and copy the bundle into
  those exact paths.
- **`could not load library "postgis-3.dll"`** — a transitive DLL is missing.
  Use a dependency viewer and copy the missing runtime DLLs next to the
  PostgreSQL binaries.
- **`gdalinfo` or `ogrinfo` not found by a test** - set `GEORUST_GDAL_BIN`, or
  add the directory to `PATH` for the shell that runs `cargo`.
- **`gdalinfo` reports no EPSG code** — the dataset may have no authority code
  even if it has a WKT. The spike reports `None` rather than guessing.
- **Rust version mismatch** — run `rustup show`; `rust-toolchain.toml` should
  select 1.99.1. Remove a stale `rustup override` if another toolchain wins.
