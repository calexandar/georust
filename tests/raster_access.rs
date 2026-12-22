use std::path::PathBuf;
use std::time::Duration;

use app::geospatial::raster::{MAX_RASTER_BANDS, RasterAccessError, read_window_float32, read_window_geotiff};
use georust_raster::{PixelWindow, Resampling};
use laravel::testing::prelude::*;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("crates/georust-formats/tests/fixtures/elevation.tif")
}

fn gdal_available() -> bool {
    let available = std::process::Command::new(georust_formats::tool_path("gdal_translate"))
        .arg("--version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());

    if !available {
        eprintln!("skipping: GDAL gdal_translate is not available");
    }

    available
}

#[laravel::test]
async fn reads_a_bounded_float32_window_and_cleans_up(_app: Application) -> laravel::Result<()> {
    if !gdal_available() {
        return Ok(());
    }

    let workspace_base = laravel::config().app.storage_path("app/private").join("tmp/rasters");
    let before: Vec<_> = match std::fs::read_dir(&workspace_base) {
        Ok(entries) => entries.filter_map(Result::ok).map(|entry| entry.file_name()).collect(),
        Err(_) => Vec::new(),
    };

    let window = read_window_float32(
        &fixture(),
        PixelWindow {
            column: 1,
            row: 1,
            width: 2,
            height: 1,
        },
        4,
        2,
        Resampling::Nearest,
        1,
        Duration::from_secs(20),
    )
    .await
    .expect("the window should be read with gdal_translate");

    assert_eq!(window.width, 4);
    assert_eq!(window.height, 2);
    assert_eq!(window.band, 1);
    assert_eq!(window.samples.len(), 8);
    assert!(window.samples.iter().all(|sample| *sample == 42.0));

    let after: Vec<_> = match std::fs::read_dir(&workspace_base) {
        Ok(entries) => entries.filter_map(Result::ok).map(|entry| entry.file_name()).collect(),
        Err(_) => Vec::new(),
    };
    assert_eq!(before, after, "temporary raster workspaces should be removed");

    Ok(())
}

#[laravel::test]
async fn rejects_invalid_raster_windows_before_running_gdal(_app: Application) -> laravel::Result<()> {
    let source = PathBuf::from("missing.tif");
    let window = PixelWindow {
        column: 0,
        row: 0,
        width: 1,
        height: 1,
    };

    let error = read_window_geotiff(&source, window, 1, 1, Resampling::Nearest, &[], Duration::from_secs(1))
        .await
        .unwrap_err();
    assert!(matches!(error, RasterAccessError::InvalidRequest(_)));

    let too_many: Vec<u32> = (1..=(MAX_RASTER_BANDS as u32 + 1)).collect();
    let error = read_window_geotiff(
        &source,
        window,
        1,
        1,
        Resampling::Nearest,
        &too_many,
        Duration::from_secs(1),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RasterAccessError::InvalidRequest(_)));

    let error = read_window_geotiff(
        &source,
        window,
        2049,
        1,
        Resampling::Nearest,
        &[1],
        Duration::from_secs(1),
    )
    .await
    .unwrap_err();
    assert!(matches!(error, RasterAccessError::TooLarge(_)));

    let error = read_window_float32(&source, window, 1, 1, Resampling::Nearest, 0, Duration::from_secs(1))
        .await
        .unwrap_err();
    assert!(matches!(error, RasterAccessError::InvalidRequest(_)));

    Ok(())
}
