//! Bounded raster window math, color maps, and PNG rendering for GeoRust.
//!
//! The crate is framework-independent and works on affine raster layouts. It
//! performs the pure arithmetic for turning a geographic subset or viewport
//! into a bounded source pixel window and output grid, maps scalar samples
//! through built-in color maps with explicit NoData handling, and encodes PNG
//! bytes with `tiny-skia`. GDAL process orchestration stays in the control
//! plane.

use tiny_skia::{IntSize, Pixmap};

/// The largest accepted output width or height in pixels.
pub const MAX_DIMENSION: u32 = 2048;
/// The largest accepted output pixel count. At four bytes per pixel this
/// bounds a rendered image to 16 MiB.
pub const MAX_PIXELS: u64 = 4_194_304;
/// The largest rendered RGBA buffer in bytes.
pub const MAX_RENDER_BYTES: usize = MAX_PIXELS as usize * 4;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RasterError {
    #[error("invalid raster dimensions: {0}")]
    InvalidDimensions(String),
    #[error("invalid raster geotransform: {0}")]
    InvalidTransform(String),
    #[error("invalid raster request: {0}")]
    InvalidRequest(String),
    #[error("the requested window does not intersect the raster")]
    EmptyWindow,
    #[error("the requested raster output is too large: {0}")]
    TooLarge(String),
    #[error("the raster sample buffer has {actual} values but {expected} were expected")]
    InvalidSamples { expected: usize, actual: usize },
    #[error("invalid color map: {0}")]
    InvalidColorMap(String),
    #[error("invalid color map range: {0}")]
    InvalidRange(String),
    #[error("the raster image could not be encoded: {0}")]
    Encode(String),
}

/// A raster's pixel dimensions and GDAL-order affine transform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterLayout {
    pub width: u64,
    pub height: u64,
    /// `[origin_x, pixel_width, row_rotation, origin_y, column_rotation, pixel_height]`.
    pub geo_transform: [f64; 6],
}

impl RasterLayout {
    pub fn new(width: u64, height: u64, geo_transform: [f64; 6]) -> Self {
        Self {
            width,
            height,
            geo_transform,
        }
    }

    pub fn validate(&self) -> Result<(), RasterError> {
        if self.width == 0 || self.height == 0 {
            return Err(RasterError::InvalidDimensions(
                "width and height must be at least 1".to_owned(),
            ));
        }

        if !self.geo_transform.iter().all(|value| value.is_finite()) {
            return Err(RasterError::InvalidTransform(
                "all geotransform coefficients must be finite".to_owned(),
            ));
        }

        Ok(())
    }

    /// Validate the axis-aligned north-up orientation supported by windowed
    /// reads and coverage output.
    pub fn validate_north_up(&self) -> Result<(), RasterError> {
        self.validate()?;
        let [_, pixel_width, row_rotation, _, column_rotation, pixel_height] = self.geo_transform;

        if row_rotation != 0.0 || column_rotation != 0.0 {
            return Err(RasterError::InvalidTransform(
                "rotated rasters are not supported; expected an axis-aligned north-up geotransform".to_owned(),
            ));
        }

        if pixel_width <= 0.0 || pixel_height >= 0.0 {
            return Err(RasterError::InvalidTransform(
                "only north-up rasters with a positive pixel width and negative pixel height are supported".to_owned(),
            ));
        }

        Ok(())
    }

    /// The raster extent in its native CRS as `[min_x, min_y, max_x, max_y]`.
    pub fn extent(&self) -> Result<[f64; 4], RasterError> {
        self.validate()?;
        let [
            origin_x,
            pixel_width,
            row_rotation,
            origin_y,
            column_rotation,
            pixel_height,
        ] = self.geo_transform;
        let width = self.width as f64;
        let height = self.height as f64;

        let corner = |column: f64, row: f64| {
            (
                origin_x + column * pixel_width + row * row_rotation,
                origin_y + column * column_rotation + row * pixel_height,
            )
        };
        let corners = [
            corner(0.0, 0.0),
            corner(width, 0.0),
            corner(0.0, height),
            corner(width, height),
        ];
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;

        for (x, y) in corners {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }

        Ok([min_x, min_y, max_x, max_y])
    }
}

/// A rectangular window of source pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelWindow {
    pub column: u64,
    pub row: u64,
    pub width: u64,
    pub height: u64,
}

/// A bounded windowed read plan: which source pixels to read and the output
/// grid they are resampled to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowPlan {
    pub source: PixelWindow,
    pub output_width: u32,
    pub output_height: u32,
}

/// A placement plan for rendering a raster into a map canvas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MapWindowPlan {
    pub source: PixelWindow,
    pub offset_x: u32,
    pub offset_y: u32,
    pub output_width: u32,
    pub output_height: u32,
    pub canvas_width: u32,
    pub canvas_height: u32,
}

/// Resampling algorithms supported by the GDAL adapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resampling {
    Nearest,
    Bilinear,
    Cubic,
}

impl Resampling {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "near" | "nearest" => Some(Self::Nearest),
            "bilinear" => Some(Self::Bilinear),
            "cubic" => Some(Self::Cubic),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nearest => "near",
            Self::Bilinear => "bilinear",
            Self::Cubic => "cubic",
        }
    }

    pub fn as_gdal(self) -> &'static str {
        self.as_str()
    }
}

/// Validate a requested output grid against the shared raster bounds.
pub fn validate_output_size(width: u32, height: u32) -> Result<(), RasterError> {
    if width == 0 || height == 0 {
        return Err(RasterError::InvalidDimensions(format!(
            "output width and height must be at least 1 (got {width} x {height})"
        )));
    }

    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(RasterError::TooLarge(format!(
            "output dimensions must be at most {MAX_DIMENSION} pixels per side (got {width} x {height})"
        )));
    }

    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(RasterError::TooLarge(format!(
            "output may contain at most {MAX_PIXELS} pixels (got {} )",
            u64::from(width) * u64::from(height)
        )));
    }

    Ok(())
}

/// Compute a source window clipped to `subset` and its native output grid.
///
/// `subset` is `[min_x, min_y, max_x, max_y]` in the raster's native CRS. The
/// window encompasses the intersecting pixels at the window's native pixel
/// size. Callers that return an image or coverage pass the window size through
/// [`fit_output_size`], which enforces the shared pixel bounds and applies any
/// requested scaling.
pub fn plan_window(layout: &RasterLayout, subset: [f64; 4]) -> Result<WindowPlan, RasterError> {
    layout.validate_north_up()?;
    validate_subset(subset)?;

    let extent = layout.extent()?;
    let min_x = subset[0].max(extent[0]);
    let min_y = subset[1].max(extent[1]);
    let max_x = subset[2].min(extent[2]);
    let max_y = subset[3].min(extent[3]);

    if min_x >= max_x || min_y >= max_y {
        return Err(RasterError::EmptyWindow);
    }

    let [origin_x, pixel_width, _, origin_y, _, pixel_height] = layout.geo_transform;

    let column_start = ((min_x - origin_x) / pixel_width).floor();
    let column_end = ((max_x - origin_x) / pixel_width).ceil();
    let row_start = ((max_y - origin_y) / pixel_height).floor();
    let row_end = ((min_y - origin_y) / pixel_height).ceil();

    if !column_start.is_finite() || !column_end.is_finite() || !row_start.is_finite() || !row_end.is_finite() {
        return Err(RasterError::InvalidTransform(
            "the geotransform produced a non-finite pixel window".to_owned(),
        ));
    }

    let width = layout.width as f64;
    let height = layout.height as f64;
    let column_start = column_start.clamp(0.0, width);
    let column_end = column_end.clamp(0.0, width);
    let row_start = row_start.clamp(0.0, height);
    let row_end = row_end.clamp(0.0, height);

    if column_end <= column_start || row_end <= row_start {
        return Err(RasterError::EmptyWindow);
    }

    let window = PixelWindow {
        column: column_start as u64,
        row: row_start as u64,
        width: (column_end - column_start).ceil() as u64,
        height: (row_end - row_start).ceil() as u64,
    };

    if window.width == 0
        || window.height == 0
        || window.column + window.width > layout.width
        || window.row + window.height > layout.height
    {
        return Err(RasterError::EmptyWindow);
    }

    let output_width = u32::try_from(window.width)
        .map_err(|_| RasterError::TooLarge("the source window width overflows the output grid".to_owned()))?;
    let output_height = u32::try_from(window.height)
        .map_err(|_| RasterError::TooLarge("the source window height overflows the output grid".to_owned()))?;

    Ok(WindowPlan {
        source: window,
        output_width,
        output_height,
    })
}

/// Resolve requested output axes against a window while preserving aspect
/// ratio when only one axis is supplied.
pub fn fit_output_size(
    source_width: u64,
    source_height: u64,
    requested: (Option<u32>, Option<u32>),
) -> Result<(u32, u32), RasterError> {
    if source_width == 0 || source_height == 0 {
        return Err(RasterError::InvalidDimensions(
            "the source window must have a positive size".to_owned(),
        ));
    }

    let (width, height) = match requested {
        (Some(width), Some(height)) => (width, height),
        (Some(width), None) => {
            let scaled = (u64::from(width) * source_height).div_ceil(source_width).max(1);
            let height = u32::try_from(scaled)
                .map_err(|_| RasterError::TooLarge("the scaled height overflows the output grid".to_owned()))?;
            (width, height)
        }
        (None, Some(height)) => {
            let scaled = (u64::from(height) * source_width).div_ceil(source_height).max(1);
            let width = u32::try_from(scaled)
                .map_err(|_| RasterError::TooLarge("the scaled width overflows the output grid".to_owned()))?;
            (width, height)
        }
        (None, None) => {
            let width = u32::try_from(source_width)
                .map_err(|_| RasterError::TooLarge("the source width overflows the output grid".to_owned()))?;
            let height = u32::try_from(source_height)
                .map_err(|_| RasterError::TooLarge("the source height overflows the output grid".to_owned()))?;
            (width, height)
        }
    };

    validate_output_size(width, height)?;
    Ok((width, height))
}

/// Plan how a native-CRS viewport maps onto a raster canvas.
///
/// The viewport is `[min_x, min_y, max_x, max_y]` in the raster's native CRS
/// and fills a `canvas_width` by `canvas_height` image. The returned output
/// rectangle is the intersection of the raster with that viewport, positioned
/// in canvas pixels. The source window is clipped to the dataset and resampled
/// to the overlap rectangle.
pub fn plan_map_window(
    layout: &RasterLayout,
    viewport: [f64; 4],
    canvas_width: u32,
    canvas_height: u32,
) -> Result<MapWindowPlan, RasterError> {
    layout.validate_north_up()?;
    validate_subset(viewport)?;
    validate_output_size(canvas_width, canvas_height)?;

    let extent = layout.extent()?;
    let overlap_min_x = viewport[0].max(extent[0]);
    let overlap_min_y = viewport[1].max(extent[1]);
    let overlap_max_x = viewport[2].min(extent[2]);
    let overlap_max_y = viewport[3].min(extent[3]);

    if overlap_min_x >= overlap_max_x || overlap_min_y >= overlap_max_y {
        return Err(RasterError::EmptyWindow);
    }

    let window_plan = plan_window(layout, [overlap_min_x, overlap_min_y, overlap_max_x, overlap_max_y])?;
    let viewport_width = viewport[2] - viewport[0];
    let viewport_height = viewport[3] - viewport[1];

    let left_fraction = (overlap_min_x - viewport[0]) / viewport_width;
    let right_fraction = (overlap_max_x - viewport[0]) / viewport_width;
    let top_fraction = (viewport[3] - overlap_max_y) / viewport_height;
    let bottom_fraction = (viewport[3] - overlap_min_y) / viewport_height;

    let offset_x = ((left_fraction * f64::from(canvas_width)).floor() as i64).clamp(0, i64::from(canvas_width)) as u32;
    let offset_y = ((top_fraction * f64::from(canvas_height)).floor() as i64).clamp(0, i64::from(canvas_height)) as u32;
    let end_x = ((right_fraction * f64::from(canvas_width)).ceil() as i64).clamp(0, i64::from(canvas_width)) as u32;
    let end_y = ((bottom_fraction * f64::from(canvas_height)).ceil() as i64).clamp(0, i64::from(canvas_height)) as u32;

    if end_x <= offset_x || end_y <= offset_y {
        return Err(RasterError::EmptyWindow);
    }

    let output_width = (end_x - offset_x).clamp(1, MAX_DIMENSION);
    let output_height = (end_y - offset_y).clamp(1, MAX_DIMENSION);

    if offset_x + output_width > canvas_width || offset_y + output_height > canvas_height {
        return Err(RasterError::TooLarge(
            "the raster placement does not fit the map canvas".to_owned(),
        ));
    }

    Ok(MapWindowPlan {
        source: window_plan.source,
        offset_x,
        offset_y,
        output_width,
        output_height,
        canvas_width,
        canvas_height,
    })
}

fn validate_subset(subset: [f64; 4]) -> Result<(), RasterError> {
    if !subset.iter().all(|value| value.is_finite()) {
        return Err(RasterError::InvalidRequest(
            "subset coordinates must be finite".to_owned(),
        ));
    }

    if subset[0] >= subset[2] || subset[1] >= subset[3] {
        return Err(RasterError::InvalidRequest(
            "subset minimums must be less than maximums".to_owned(),
        ));
    }

    Ok(())
}

/// Built-in scalar color maps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColorMap {
    Grayscale,
    Viridis,
    Terrain,
}

impl ColorMap {
    pub const ALL: [Self; 3] = [Self::Grayscale, Self::Viridis, Self::Terrain];

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "grayscale" | "greyscale" | "gray" => Some(Self::Grayscale),
            "viridis" => Some(Self::Viridis),
            "terrain" | "elevation" => Some(Self::Terrain),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Grayscale => "grayscale",
            Self::Viridis => "viridis",
            Self::Terrain => "terrain",
        }
    }

    /// Map a normalized value in `0..=1` to an RGB triple.
    pub fn sample(self, value: f64) -> [u8; 3] {
        let value = if value.is_finite() { value.clamp(0.0, 1.0) } else { 0.0 };

        match self {
            Self::Grayscale => {
                let level = (value * 255.0).round() as u8;
                [level, level, level]
            }
            Self::Viridis => interpolate(
                value,
                &[
                    (0.0, [68, 1, 84]),
                    (0.25, [59, 82, 139]),
                    (0.5, [33, 145, 140]),
                    (0.75, [94, 201, 98]),
                    (1.0, [253, 231, 37]),
                ],
            ),
            Self::Terrain => interpolate(
                value,
                &[
                    (0.0, [0, 97, 71]),
                    (0.2, [16, 150, 80]),
                    (0.45, [132, 189, 78]),
                    (0.65, [224, 208, 122]),
                    (0.82, [161, 106, 66]),
                    (1.0, [255, 255, 255]),
                ],
            ),
        }
    }
}

fn interpolate(value: f64, stops: &[(f64, [u8; 3])]) -> [u8; 3] {
    let mut previous = stops[0];
    for &stop in stops.iter().skip(1) {
        if value <= stop.0 {
            let span = stop.0 - previous.0;
            let t = if span <= 0.0 { 0.0 } else { (value - previous.0) / span };
            return [
                lerp_channel(previous.1[0], stop.1[0], t),
                lerp_channel(previous.1[1], stop.1[1], t),
                lerp_channel(previous.1[2], stop.1[2], t),
            ];
        }
        previous = stop;
    }

    stops[stops.len() - 1].1
}

fn lerp_channel(start: u8, end: u8, t: f64) -> u8 {
    (f64::from(start) + (f64::from(end) - f64::from(start)) * t)
        .round()
        .clamp(0.0, 255.0) as u8
}

/// Options for turning one scalar band into RGBA pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct BandRenderOptions {
    pub color_map: ColorMap,
    /// Explicit lower color-map limit. When omitted the non-NoData minimum in
    /// the window is used.
    pub min: Option<f64>,
    /// Explicit upper color-map limit. When omitted the non-NoData maximum in
    /// the window is used.
    pub max: Option<f64>,
    /// Sample value treated as NoData and rendered fully transparent.
    pub nodata: Option<f64>,
}

impl Default for BandRenderOptions {
    fn default() -> Self {
        Self {
            color_map: ColorMap::Viridis,
            min: None,
            max: None,
            nodata: None,
        }
    }
}

/// A demultiplied RGBA image bounded by [`MAX_RENDER_BYTES`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, RasterError> {
        validate_output_size(width, height)?;
        let expected = usize::try_from(u64::from(width) * u64::from(height) * 4)
            .map_err(|_| RasterError::TooLarge("the RGBA buffer overflows memory".to_owned()))?;

        if pixels.len() != expected {
            return Err(RasterError::InvalidSamples {
                expected,
                actual: pixels.len(),
            });
        }

        Ok(Self { width, height, pixels })
    }

    pub fn transparent(width: u32, height: u32) -> Result<Self, RasterError> {
        Self::filled(width, height, [0, 0, 0, 0])
    }

    /// Create an image filled with one straight-alpha RGBA color.
    pub fn filled(width: u32, height: u32, color: [u8; 4]) -> Result<Self, RasterError> {
        validate_output_size(width, height)?;
        let len = usize::try_from(u64::from(width) * u64::from(height) * 4)
            .map_err(|_| RasterError::TooLarge("the RGBA buffer overflows memory".to_owned()))?;
        let mut pixels = vec![0u8; len];

        for pixel in pixels.as_chunks_mut::<4>().0 {
            *pixel = color;
        }

        Ok(Self { width, height, pixels })
    }

    /// Encode the straight-alpha pixels as PNG. `tiny-skia` stores premultiplied
    /// pixels, so the buffer is premultiplied before it is handed over; the PNG
    /// encoder turns it back into straight-alpha PNG rows.
    pub fn encode_png(&self) -> Result<Vec<u8>, RasterError> {
        let width = IntSize::from_wh(self.width, self.height)
            .ok_or_else(|| RasterError::InvalidDimensions("the image dimensions are invalid".to_owned()))?;
        let pixmap = Pixmap::from_vec(premultiply(&self.pixels), width)
            .ok_or_else(|| RasterError::InvalidDimensions("the image buffer could not be allocated".to_owned()))?;
        pixmap
            .encode_png()
            .map_err(|error| RasterError::Encode(error.to_string()))
    }

    /// Copy `source` into this image at the given offset, skipping transparent
    /// pixels so the underlying layer remains visible.
    pub fn overlay(&mut self, source: &Self, offset_x: u32, offset_y: u32) -> Result<(), RasterError> {
        if u64::from(offset_x) + u64::from(source.width) > u64::from(self.width)
            || u64::from(offset_y) + u64::from(source.height) > u64::from(self.height)
        {
            return Err(RasterError::InvalidRequest(
                "the overlay does not fit inside the target image".to_owned(),
            ));
        }

        for row in 0..source.height {
            for column in 0..source.width {
                let source_index = ((row * source.width + column) * 4) as usize;
                let alpha = source.pixels[source_index + 3];

                if alpha == 0 {
                    continue;
                }

                let target_index = (((offset_y + row) * self.width + offset_x + column) * 4) as usize;

                if alpha == 255 {
                    self.pixels[target_index..target_index + 4]
                        .copy_from_slice(&source.pixels[source_index..source_index + 4]);
                } else {
                    blend_pixel(
                        &mut self.pixels[target_index..target_index + 4],
                        &source.pixels[source_index..source_index + 4],
                    );
                }
            }
        }

        Ok(())
    }
}

fn premultiply(pixels: &[u8]) -> Vec<u8> {
    let mut output = vec![0u8; pixels.len()];
    let (source_pixels, _) = pixels.as_chunks::<4>();
    let (target_pixels, _) = output.as_chunks_mut::<4>();

    for (source, target) in source_pixels.iter().zip(target_pixels.iter_mut()) {
        let alpha = u16::from(source[3]);

        for channel in 0..3 {
            target[channel] = ((u16::from(source[channel]) * alpha + 127) / 255) as u8;
        }

        target[3] = source[3];
    }

    output
}

fn blend_pixel(target: &mut [u8], source: &[u8]) {
    let source_alpha = f64::from(source[3]) / 255.0;
    let target_alpha = f64::from(target[3]) / 255.0;
    let out_alpha = source_alpha + target_alpha * (1.0 - source_alpha);

    if out_alpha <= 0.0 {
        target.fill(0);
        return;
    }

    for channel in 0..3 {
        let out = (f64::from(source[channel]) * source_alpha
            + f64::from(target[channel]) * target_alpha * (1.0 - source_alpha))
            / out_alpha;
        target[channel] = out.round().clamp(0.0, 255.0) as u8;
    }

    target[3] = (out_alpha * 255.0).round().clamp(0.0, 255.0) as u8;
}

/// Render one scalar band through a color map. NoData, NaN, and infinite
/// samples become fully transparent pixels. Values outside an explicit range
/// are clamped to the color map's endpoints.
pub fn render_band(
    width: u32,
    height: u32,
    samples: &[f32],
    options: &BandRenderOptions,
) -> Result<RgbaImage, RasterError> {
    validate_output_size(width, height)?;
    let expected = usize::try_from(u64::from(width) * u64::from(height))
        .map_err(|_| RasterError::TooLarge("the sample count overflows memory".to_owned()))?;

    if samples.len() != expected {
        return Err(RasterError::InvalidSamples {
            expected,
            actual: samples.len(),
        });
    }

    if let Some(min) = options.min
        && !min.is_finite()
    {
        return Err(RasterError::InvalidRange("the minimum must be finite".to_owned()));
    }
    if let Some(max) = options.max
        && !max.is_finite()
    {
        return Err(RasterError::InvalidRange("the maximum must be finite".to_owned()));
    }
    if let (Some(min), Some(max)) = (options.min, options.max)
        && max <= min
    {
        return Err(RasterError::InvalidRange(
            "the maximum must be greater than the minimum".to_owned(),
        ));
    }

    let is_nodata = |value: f32| -> bool {
        if !value.is_finite() {
            return true;
        }
        match options.nodata {
            Some(nodata) if nodata.is_nan() => value.is_nan(),
            Some(nodata) => {
                value as f64 == nodata || (value as f64 - nodata).abs() <= f64::EPSILON * nodata.abs().max(1.0)
            }
            None => false,
        }
    };

    let mut data_min = f64::INFINITY;
    let mut data_max = f64::NEG_INFINITY;
    for &sample in samples {
        if is_nodata(sample) {
            continue;
        }
        let value = f64::from(sample);
        data_min = data_min.min(value);
        data_max = data_max.max(value);
    }

    let min = options.min.or_else(|| data_min.is_finite().then_some(data_min));
    let max = options.max.or_else(|| data_max.is_finite().then_some(data_max));

    let mut pixels = vec![0u8; expected * 4];

    for (index, &sample) in samples.iter().enumerate() {
        if is_nodata(sample) {
            continue;
        }

        let (Some(min), Some(max)) = (min, max) else {
            continue;
        };

        let normalized = if max > min {
            (f64::from(sample) - min) / (max - min)
        } else {
            0.5
        };
        let [red, green, blue] = options.color_map.sample(normalized);
        let offset = index * 4;
        pixels[offset] = red;
        pixels[offset + 1] = green;
        pixels[offset + 2] = blue;
        pixels[offset + 3] = 255;
    }

    Ok(RgbaImage { width, height, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LAYOUT: RasterLayout = RasterLayout {
        width: 4,
        height: 3,
        geo_transform: [-180.0, 90.0, 0.0, 90.0, 0.0, -60.0],
    };

    #[test]
    fn computes_extent_and_clipped_windows() {
        assert_eq!(LAYOUT.extent().unwrap(), [-180.0, -90.0, 180.0, 90.0]);

        let full = plan_window(&LAYOUT, [-180.0, -90.0, 180.0, 90.0]).unwrap();
        assert_eq!(
            full.source,
            PixelWindow {
                column: 0,
                row: 0,
                width: 4,
                height: 3
            }
        );
        assert_eq!((full.output_width, full.output_height), (4, 3));

        let middle = plan_window(&LAYOUT, [-90.0, -30.0, 90.0, 30.0]).unwrap();
        assert_eq!(
            middle.source,
            PixelWindow {
                column: 1,
                row: 1,
                width: 2,
                height: 1
            }
        );

        let clipped = plan_window(&LAYOUT, [-200.0, -200.0, 0.0, 0.0]).unwrap();
        assert_eq!(clipped.source.column, 0);
        assert_eq!(clipped.source.row, 1);
        assert_eq!(clipped.source.width, 2);
        assert_eq!(clipped.source.height, 2);

        assert_eq!(
            plan_window(&LAYOUT, [180.0, 0.0, 200.0, 30.0]),
            Err(RasterError::EmptyWindow)
        );
    }

    #[test]
    fn rejects_rotated_or_upside_down_layouts() {
        let rotated = RasterLayout::new(4, 3, [-180.0, 90.0, 1.0, 90.0, 0.0, -60.0]);
        assert!(matches!(
            rotated.validate_north_up(),
            Err(RasterError::InvalidTransform(_))
        ));

        let upside_down = RasterLayout::new(4, 3, [-180.0, 90.0, 0.0, -90.0, 0.0, 60.0]);
        assert!(matches!(
            upside_down.validate_north_up(),
            Err(RasterError::InvalidTransform(_))
        ));
    }

    #[test]
    fn fits_output_sizes_with_limits() {
        assert_eq!(fit_output_size(4, 3, (None, None)).unwrap(), (4, 3));
        assert_eq!(fit_output_size(4, 3, (Some(8), Some(6))).unwrap(), (8, 6));
        assert_eq!(fit_output_size(4, 3, (Some(10), None)).unwrap(), (10, 8));
        assert_eq!(fit_output_size(4, 3, (None, Some(9))).unwrap(), (12, 9));
        assert!(matches!(
            fit_output_size(4, 3, (Some(MAX_DIMENSION + 1), Some(1))),
            Err(RasterError::TooLarge(_))
        ));
        assert!(matches!(
            fit_output_size(4, 3, (Some(2048), Some(2049))),
            Err(RasterError::TooLarge(_))
        ));
    }

    #[test]
    fn plans_map_placement_inside_a_larger_viewport() {
        let plan = plan_map_window(&LAYOUT, [-180.0, -90.0, 180.0, 90.0], 400, 300).unwrap();
        assert_eq!(plan.offset_x, 0);
        assert_eq!(plan.offset_y, 0);
        assert_eq!((plan.output_width, plan.output_height), (400, 300));

        let plan = plan_map_window(&LAYOUT, [-360.0, -90.0, 360.0, 90.0], 800, 300).unwrap();
        assert_eq!(plan.offset_x, 200);
        assert_eq!(plan.offset_y, 0);
        assert_eq!((plan.output_width, plan.output_height), (400, 300));

        let plan = plan_map_window(&LAYOUT, [0.0, 0.0, 360.0, 180.0], 400, 300).unwrap();
        assert_eq!(plan.offset_x, 0);
        assert_eq!(plan.offset_y, 150);
        assert_eq!((plan.output_width, plan.output_height), (200, 150));
        assert_eq!(
            plan.source,
            PixelWindow {
                column: 2,
                row: 0,
                width: 2,
                height: 2
            }
        );
    }

    #[test]
    fn maps_color_map_endpoints() {
        assert_eq!(ColorMap::Grayscale.sample(0.0), [0, 0, 0]);
        assert_eq!(ColorMap::Grayscale.sample(1.0), [255, 255, 255]);
        assert_eq!(ColorMap::parse("viridis"), Some(ColorMap::Viridis));
        assert_eq!(ColorMap::parse("elevation"), Some(ColorMap::Terrain));
        assert_eq!(ColorMap::parse("missing"), None);
        assert_eq!(ColorMap::Viridis.sample(1.0), [253, 231, 37]);
        assert_eq!(ColorMap::Viridis.sample(-1.0), ColorMap::Viridis.sample(0.0));
    }

    #[test]
    fn renders_nodata_transparent_and_stretches_remaining_values() {
        let samples = [10.0, 20.0, 30.0, 255.0];
        let image = render_band(
            2,
            2,
            &samples,
            &BandRenderOptions {
                color_map: ColorMap::Grayscale,
                min: None,
                max: None,
                nodata: Some(255.0),
            },
        )
        .unwrap();

        assert_eq!(&image.pixels[0..4], &[0, 0, 0, 255]);
        assert_eq!(&image.pixels[4..8], &[128, 128, 128, 255]);
        assert_eq!(&image.pixels[8..12], &[255, 255, 255, 255]);
        assert_eq!(&image.pixels[12..16], &[0, 0, 0, 0]);

        let png = image.encode_png().unwrap();
        assert_eq!(&png[..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    }

    #[test]
    fn handles_all_nodata_and_invalid_ranges() {
        let image = render_band(
            1,
            1,
            &[f32::NAN],
            &BandRenderOptions {
                color_map: ColorMap::Viridis,
                min: None,
                max: None,
                nodata: None,
            },
        )
        .unwrap();
        assert_eq!(image.pixels, vec![0, 0, 0, 0]);

        let error = render_band(
            1,
            1,
            &[1.0],
            &BandRenderOptions {
                color_map: ColorMap::Grayscale,
                min: Some(10.0),
                max: Some(5.0),
                nodata: None,
            },
        )
        .unwrap_err();
        assert!(matches!(error, RasterError::InvalidRange(_)));
    }

    #[test]
    fn overlays_transparent_pixels() {
        let mut base = RgbaImage::new(2, 1, vec![255, 0, 0, 255, 0, 255, 0, 255]).unwrap();
        let overlay = RgbaImage::new(2, 1, vec![0, 0, 0, 0, 0, 0, 255, 255]).unwrap();
        base.overlay(&overlay, 0, 0).unwrap();
        assert_eq!(base.pixels, vec![255, 0, 0, 255, 0, 0, 255, 255]);
    }

    #[test]
    fn fills_images_and_premultiplies_before_png_encoding() {
        let filled = RgbaImage::filled(2, 1, [10, 20, 30, 255]).unwrap();
        assert_eq!(filled.pixels, vec![10, 20, 30, 255, 10, 20, 30, 255]);

        let image = RgbaImage::new(1, 1, vec![100, 50, 25, 128]).unwrap();
        let png = image.encode_png().unwrap();
        let decoded = Pixmap::decode_png(&png).unwrap();
        assert_eq!(decoded.data(), &[50, 25, 13, 128]);
    }
}
