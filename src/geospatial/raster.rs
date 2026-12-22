//! GDAL-backed windowed raster reads and bounded GeoTIFF extracts.
//!
//! Pure window arithmetic, resampling names, color maps, and PNG rendering
//! live in `georust-raster`. This module only orchestrates `gdal_translate`
//! for a bounded source window, enforces time and byte limits, and guarantees
//! temporary files are removed.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use georust_formats::tool_path;
use georust_raster::{PixelWindow, RasterError, Resampling, validate_output_size};
use laravel::process::Process;

/// Maximum time one GDAL raster operation may run before it is killed.
pub const RASTER_TIMEOUT: Duration = Duration::from_secs(20);
/// Maximum size of a generated coverage body.
pub const MAX_COVERAGE_BYTES: usize = 64 * 1024 * 1024;
/// Maximum number of bands a coverage may select or return at once.
pub const MAX_RASTER_BANDS: usize = 64;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RasterAccessError {
    #[error("invalid raster request: {0}")]
    InvalidRequest(String),
    #[error("the requested raster window is too large: {0}")]
    TooLarge(String),
    #[error("the raster request timed out")]
    Timeout,
    #[error("the GDAL raster tool could not be started: {0}")]
    ToolUnavailable(String),
    #[error("the GDAL raster tool failed: {0}")]
    ToolFailed(String),
    #[error("the raster file could not be read: {0}")]
    Io(String),
    #[error("the raster window does not intersect the dataset")]
    EmptyWindow,
    #[error("the raster dataset is missing its geotransform")]
    MissingGeotransform,
}

impl From<RasterError> for RasterAccessError {
    fn from(error: RasterError) -> Self {
        match error {
            RasterError::TooLarge(message) => Self::TooLarge(message),
            RasterError::InvalidDimensions(message)
            | RasterError::InvalidTransform(message)
            | RasterError::InvalidRequest(message)
            | RasterError::InvalidColorMap(message)
            | RasterError::InvalidRange(message) => Self::InvalidRequest(message),
            RasterError::InvalidSamples { expected, actual } => Self::InvalidRequest(format!(
                "the raster sample buffer has {actual} values but {expected} were expected"
            )),
            RasterError::Encode(message) => Self::InvalidRequest(message),
            RasterError::EmptyWindow => Self::EmptyWindow,
        }
    }
}

impl RasterAccessError {
    pub fn is_request_error(&self) -> bool {
        matches!(
            self,
            Self::InvalidRequest(_) | Self::TooLarge(_) | Self::EmptyWindow | Self::MissingGeotransform
        )
    }
}

/// A raw Float32 raster window in band-sequential (planar) layout.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterWindow {
    pub width: u32,
    pub height: u32,
    pub band: u32,
    pub samples: Vec<f32>,
}

/// Read one bounded band window with `gdal_translate -srcwin -outsize`.
///
/// The output is converted to native-endian Float32 and bounded to the
/// renderer's pixel budget before the process starts. Dropping the process
/// future (for example when a request is cancelled) kills the child process,
/// and the configured timeout kills it if GDAL runs too long.
pub async fn read_window_float32(
    source: &Path,
    window: PixelWindow,
    output_width: u32,
    output_height: u32,
    resampling: Resampling,
    band: u32,
    timeout: Duration,
) -> Result<RasterWindow, RasterAccessError> {
    validate_window(window)?;
    validate_output_size(output_width, output_height)?;

    if band == 0 {
        return Err(RasterAccessError::InvalidRequest("band numbers start at 1".to_owned()));
    }

    let workspace = TempWorkspace::new()?;
    let output = workspace.path().join("window.raw");
    let arguments = vec![
        tool_path("gdal_translate").into_os_string(),
        OsString::from("-q"),
        OsString::from("-of"),
        OsString::from("ENVI"),
        OsString::from("-ot"),
        OsString::from("Float32"),
        OsString::from("-b"),
        OsString::from(band.to_string()),
        OsString::from("-srcwin"),
        OsString::from(window.column.to_string()),
        OsString::from(window.row.to_string()),
        OsString::from(window.width.to_string()),
        OsString::from(window.height.to_string()),
        OsString::from("-outsize"),
        OsString::from(output_width.to_string()),
        OsString::from(output_height.to_string()),
        OsString::from("-r"),
        OsString::from(resampling.as_gdal()),
        source.as_os_str().to_owned(),
        output.as_os_str().to_owned(),
    ];

    run_gdal(arguments, timeout).await?;

    let expected = usize::try_from(u64::from(output_width) * u64::from(output_height))
        .map_err(|_| RasterAccessError::TooLarge("the output pixel count overflows memory".to_owned()))?;
    let bytes = tokio::fs::read(&output)
        .await
        .map_err(|error| RasterAccessError::Io(error.to_string()))?;

    if bytes.len() != expected * 4 {
        return Err(RasterAccessError::Io(format!(
            "the raster window is {} bytes but {} were expected",
            bytes.len(),
            expected * 4
        )));
    }

    let samples = bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| f32::from_le_bytes(*chunk))
        .collect();

    Ok(RasterWindow {
        width: output_width,
        height: output_height,
        band,
        samples,
    })
}

/// Extract one bounded GeoTIFF coverage window with `gdal_translate -of GTiff`.
///
/// The source CRS and geotransform are copied by GDAL for the new window and
/// scale; the caller verifies the resulting bytes are within the configured
/// limit before they are returned to the client.
pub async fn read_window_geotiff(
    source: &Path,
    window: PixelWindow,
    output_width: u32,
    output_height: u32,
    resampling: Resampling,
    bands: &[u32],
    timeout: Duration,
) -> Result<Vec<u8>, RasterAccessError> {
    validate_window(window)?;
    validate_output_size(output_width, output_height)?;

    if bands.is_empty() || bands.len() > MAX_RASTER_BANDS {
        return Err(RasterAccessError::InvalidRequest(format!(
            "a coverage must select between 1 and {MAX_RASTER_BANDS} bands"
        )));
    }

    if bands.contains(&0) {
        return Err(RasterAccessError::InvalidRequest("band numbers start at 1".to_owned()));
    }

    let pixel_count = u64::from(output_width) * u64::from(output_height);
    let estimated = pixel_count.saturating_mul(bands.len() as u64).saturating_mul(8);
    if estimated > MAX_COVERAGE_BYTES as u64 {
        return Err(RasterAccessError::TooLarge(format!(
            "the generated coverage may exceed {MAX_COVERAGE_BYTES} bytes"
        )));
    }

    let workspace = TempWorkspace::new()?;
    let output = workspace.path().join("coverage.tif");
    let mut arguments = vec![
        tool_path("gdal_translate").into_os_string(),
        OsString::from("-q"),
        OsString::from("-of"),
        OsString::from("GTiff"),
        OsString::from("-srcwin"),
        OsString::from(window.column.to_string()),
        OsString::from(window.row.to_string()),
        OsString::from(window.width.to_string()),
        OsString::from(window.height.to_string()),
        OsString::from("-outsize"),
        OsString::from(output_width.to_string()),
        OsString::from(output_height.to_string()),
        OsString::from("-r"),
        OsString::from(resampling.as_gdal()),
    ];

    for band in bands {
        arguments.push(OsString::from("-b"));
        arguments.push(OsString::from(band.to_string()));
    }

    arguments.push(source.as_os_str().to_owned());
    arguments.push(output.as_os_str().to_owned());

    run_gdal(arguments, timeout).await?;

    let metadata = tokio::fs::metadata(&output)
        .await
        .map_err(|error| RasterAccessError::Io(error.to_string()))?;

    if metadata.len() > MAX_COVERAGE_BYTES as u64 {
        return Err(RasterAccessError::TooLarge(format!(
            "the generated coverage exceeds {MAX_COVERAGE_BYTES} bytes"
        )));
    }

    tokio::fs::read(&output)
        .await
        .map_err(|error| RasterAccessError::Io(error.to_string()))
}

fn validate_window(window: PixelWindow) -> Result<(), RasterAccessError> {
    if window.width == 0 || window.height == 0 {
        return Err(RasterAccessError::InvalidRequest(
            "the source window must have a positive size".to_owned(),
        ));
    }

    Ok(())
}

async fn run_gdal(arguments: Vec<OsString>, timeout: Duration) -> Result<(), RasterAccessError> {
    let process = Process::new(arguments)
        .timeout(timeout)
        .start()
        .map_err(|error| RasterAccessError::ToolUnavailable(error.to_string()))?;

    let result = match process.wait().await {
        Ok(result) => result,
        Err(error) => {
            if error.downcast_ref::<laravel::process::ProcessTimedOut>().is_some() {
                return Err(RasterAccessError::Timeout);
            }

            let message = error.to_string();
            if message.to_ascii_lowercase().contains("not found")
                || message.to_ascii_lowercase().contains("cannot find")
            {
                return Err(RasterAccessError::ToolUnavailable(message));
            }

            return Err(RasterAccessError::ToolFailed(message));
        }
    };

    if !result.successful() {
        let stderr = result.error_output();
        let message = if stderr.trim().is_empty() {
            format!("gdal_translate exited with {:?}", result.exit_code())
        } else {
            stderr.trim().to_owned()
        };

        if message.to_ascii_lowercase().contains("not found") || message.to_ascii_lowercase().contains("cannot find") {
            return Err(RasterAccessError::ToolUnavailable(message));
        }

        return Err(RasterAccessError::ToolFailed(message));
    }

    Ok(())
}

/// A unique temporary directory removed on drop, including after errors,
/// timeouts, or cancelled futures.
struct TempWorkspace {
    path: PathBuf,
}

impl TempWorkspace {
    fn new() -> Result<Self, RasterAccessError> {
        let base = laravel::config()
            .app
            .storage_path("app/private")
            .join("tmp")
            .join("rasters");
        Self::create_in(base)
    }

    fn create_in(base: PathBuf) -> Result<Self, RasterAccessError> {
        let path = base.join(laravel::str::uuid7().to_string());

        std::fs::create_dir_all(&path)
            .map_err(|error| RasterAccessError::Io(format!("could not create the raster workspace: {error}")))?;

        Ok(Self { path })
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempWorkspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_workspace_is_removed_on_drop() {
        let base = std::env::temp_dir().join(format!("georust-raster-test-{}", laravel::str::uuid7()));
        let path = {
            let workspace = TempWorkspace::create_in(base.clone()).expect("the workspace should be created");
            let path = workspace.path().to_path_buf();
            assert!(path.exists());
            path
        };

        assert!(!path.exists());
        let _ = std::fs::remove_dir_all(base);
    }
}
