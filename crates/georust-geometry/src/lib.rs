//! Coordinate transformation spike backed by the native PROJ `cs2cs` tool.
//!
//! Coordinates use the source and target CRS authority axis order, matching
//! PROJ's default behavior. For EPSG:4326 that is latitude, longitude.
//!
//! This crate deliberately shells out to PROJ for the Phase 0 spike. Phase 5
//! will replace the process boundary with a direct binding once the native
//! linking strategy is settled.

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

#[derive(Debug, thiserror::Error)]
pub enum TransformError {
    #[error("the PROJ `cs2cs` tool was not found; install PROJ or set GEORUST_PROJ_BIN")]
    ToolUnavailable(#[source] std::io::Error),
    #[error("could not run PROJ `cs2cs`: {0}")]
    Io(#[from] std::io::Error),
    #[error("PROJ `cs2cs` failed: {0}")]
    ToolFailed(String),
    #[error("could not parse PROJ `cs2cs` output: {0:?}")]
    InvalidOutput(String),
}

/// Transform a 2D coordinate from one CRS to another.
///
/// The input and output values are in the authority axis order of the source
/// and target CRS respectively. For example, EPSG:4326 is latitude, longitude
/// and EPSG:3857 is easting, northing.
pub fn transform_coordinate(from_crs: &str, to_crs: &str, x: f64, y: f64) -> Result<(f64, f64), TransformError> {
    let mut child = cs2cs_command()
        .args(["-f", "%.12f", from_crs, to_crs])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => TransformError::ToolUnavailable(error),
            _ => TransformError::Io(error),
        })?;

    {
        let mut stdin = child
            .stdin
            .take()
            .ok_or_else(|| TransformError::ToolFailed("stdin was not available".to_owned()))?;
        writeln!(stdin, "{x} {y}")?;
    }

    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(TransformError::ToolFailed(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let values: Vec<f64> = stdout
        .split_whitespace()
        .filter_map(|token| token.parse().ok())
        .collect();

    // cs2cs prints X Y Z, expressed in the target CRS authority axis order.
    if values.len() < 3 {
        return Err(TransformError::InvalidOutput(stdout.into_owned()));
    }

    let output_start = values.len() - 3;
    Ok((values[output_start], values[output_start + 1]))
}

fn cs2cs_command() -> Command {
    match std::env::var_os("GEORUST_PROJ_BIN") {
        Some(dir) => Command::new(tool_path(dir, "cs2cs")),
        None => Command::new("cs2cs"),
    }
}

fn tool_path(dir: OsString, name: &str) -> PathBuf {
    let mut path = PathBuf::from(dir);
    path.push(if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_owned()
    });
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Paris, expressed in EPSG:4326 authority order (latitude, longitude).
    const PARIS_LAT: f64 = 48.8566;
    const PARIS_LON: f64 = 2.3522;

    #[test]
    fn transforms_a_control_point_with_proj() {
        let result = transform_coordinate("EPSG:4326", "EPSG:3857", PARIS_LAT, PARIS_LON);

        let (x, y) = match result {
            Ok(coordinates) => coordinates,
            Err(TransformError::ToolUnavailable(_)) => {
                eprintln!("skipping: cs2cs is not available");
                return;
            }
            Err(error) => panic!("PROJ transform failed: {error}"),
        };

        // Expected Web Mercator location for Paris, in metres.
        assert!((x - 261_845.706_243_94).abs() < 0.01, "unexpected easting: {x}");
        assert!((y - 6_250_564.349_543_13).abs() < 0.01, "unexpected northing: {y}");
    }

    #[test]
    fn round_trips_through_web_mercator() {
        let projected = transform_coordinate("EPSG:4326", "EPSG:3857", PARIS_LAT, PARIS_LON);

        let (x, y) = match projected {
            Ok(coordinates) => coordinates,
            Err(TransformError::ToolUnavailable(_)) => {
                eprintln!("skipping: cs2cs is not available");
                return;
            }
            Err(error) => panic!("PROJ transform failed: {error}"),
        };

        let round_trip =
            transform_coordinate("EPSG:3857", "EPSG:4326", x, y).expect("the reverse PROJ transform should succeed");

        assert!(
            (round_trip.0 - PARIS_LAT).abs() < 1e-9,
            "unexpected latitude: {}",
            round_trip.0
        );
        assert!(
            (round_trip.1 - PARIS_LON).abs() < 1e-9,
            "unexpected longitude: {}",
            round_trip.1
        );
    }
}
