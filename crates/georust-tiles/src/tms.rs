use georust_geometry::{BoundingBox, Crs};

/// The width and height in pixels of every tile in the supported matrix sets.
pub const TILE_SIZE: u32 = 256;

/// The highest tile matrix supported by this service. Higher zoom levels are
/// rejected instead of allowing unbounded matrix dimensions or coordinates.
pub const MAX_ZOOM: u32 = 22;

const WEB_MERCATOR_EXTENT: f64 = 20_037_508.342789244;
const EARTH_RADIUS_METERS: f64 = 6_378_137.0;
const STANDARD_PIXEL_SIZE_METERS: f64 = 0.00028;

/// A coordinate in a tile matrix. Rows increase from north to south and
/// columns increase from west to east; row maps to the OGC `tileRow` path
/// parameter and column maps to `tileCol`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TileCoord {
    pub zoom: u32,
    pub col: u32,
    pub row: u32,
}

impl TileCoord {
    pub const fn new(zoom: u32, col: u32, row: u32) -> Self {
        Self { zoom, col, row }
    }
}

/// The supported OGC Tile Matrix Sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TileMatrixSet {
    /// Web Mercator quadrature, EPSG:3857.
    WebMercatorQuad,
    /// World CRS84 quadrature, OGC:CRS84, two tiles wide at level zero.
    WorldCrs84Quad,
}

impl TileMatrixSet {
    pub const ALL: [Self; 2] = [Self::WebMercatorQuad, Self::WorldCrs84Quad];

    /// The stable identifier used in URLs and tile metadata.
    pub const fn id(self) -> &'static str {
        match self {
            Self::WebMercatorQuad => "WebMercatorQuad",
            Self::WorldCrs84Quad => "WorldCRS84Quad",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        match id {
            "WebMercatorQuad" => Some(Self::WebMercatorQuad),
            "WorldCRS84Quad" => Some(Self::WorldCrs84Quad),
            _ => None,
        }
    }

    pub const fn crs(self) -> Crs {
        match self {
            Self::WebMercatorQuad => Crs::Epsg3857,
            Self::WorldCrs84Quad => Crs::Crs84,
        }
    }

    pub const fn min_zoom(self) -> u32 {
        0
    }

    pub const fn max_zoom(self) -> u32 {
        MAX_ZOOM
    }

    /// The top-left corner of the matrix set in native x/y order.
    pub const fn origin(self) -> (f64, f64) {
        match self {
            Self::WebMercatorQuad => (-WEB_MERCATOR_EXTENT, WEB_MERCATOR_EXTENT),
            Self::WorldCrs84Quad => (-180.0, 90.0),
        }
    }

    /// The number of tile columns at a zoom level, or `None` when the zoom is
    /// outside the supported range.
    pub fn matrix_width(self, zoom: u32) -> Option<u32> {
        if zoom > MAX_ZOOM {
            return None;
        }

        Some(match self {
            Self::WebMercatorQuad => 1u32 << zoom,
            Self::WorldCrs84Quad => 2u32 << zoom,
        })
    }

    /// The number of tile rows at a zoom level, or `None` when the zoom is
    /// outside the supported range.
    pub fn matrix_height(self, zoom: u32) -> Option<u32> {
        if zoom > MAX_ZOOM {
            return None;
        }

        Some(1u32 << zoom)
    }

    /// The number of tiles in one zoom level.
    pub fn tile_count(self, zoom: u32) -> Option<u64> {
        let width = u64::from(self.matrix_width(zoom)?);
        let height = u64::from(self.matrix_height(zoom)?);
        width.checked_mul(height)
    }

    /// The total number of tiles across an inclusive zoom range.
    pub fn tile_count_for_range(self, min_zoom: u32, max_zoom: u32) -> Option<u64> {
        if min_zoom > max_zoom || max_zoom > MAX_ZOOM {
            return None;
        }

        let mut total = 0u64;
        for zoom in min_zoom..=max_zoom {
            total = total.checked_add(self.tile_count(zoom)?)?;
        }
        Some(total)
    }

    /// The width of one tile in native CRS units (metres for Web Mercator,
    /// degrees for CRS84). Tiles are square in the matrix set's units.
    pub fn cell_size(self, zoom: u32) -> Option<f64> {
        if zoom > MAX_ZOOM {
            return None;
        }

        Some(match self {
            Self::WebMercatorQuad => (2.0 * WEB_MERCATOR_EXTENT) / f64::from(1u32 << zoom),
            Self::WorldCrs84Quad => 360.0 / f64::from(self.matrix_width(zoom)?),
        })
    }

    /// Validate a coordinate against this matrix set's zoom and matrix limits.
    pub fn validate(self, coord: TileCoord) -> bool {
        let Some(width) = self.matrix_width(coord.zoom) else {
            return false;
        };
        let Some(height) = self.matrix_height(coord.zoom) else {
            return false;
        };

        coord.col < width && coord.row < height
    }

    /// The tile's extent in the matrix set's native x/y CRS.
    pub fn tile_bounds(self, coord: TileCoord) -> Option<BoundingBox> {
        if !self.validate(coord) {
            return None;
        }

        let cell = self.cell_size(coord.zoom)?;
        let (origin_x, origin_y) = self.origin();
        let min_x = origin_x + f64::from(coord.col) * cell;
        let max_x = min_x + cell;
        let max_y = origin_y - f64::from(coord.row) * cell;
        let min_y = max_y - cell;

        BoundingBox::new(min_x, min_y, max_x, max_y).ok()
    }

    /// The tile's center in the matrix set's native x/y CRS.
    pub fn tile_center(self, coord: TileCoord) -> Option<(f64, f64)> {
        let bounds = self.tile_bounds(coord)?;
        Some(((bounds.min_x + bounds.max_x) / 2.0, (bounds.min_y + bounds.max_y) / 2.0))
    }

    /// The tile containing a point in the matrix set's native x/y CRS.
    /// Boundary coordinates on the right or bottom edge belong to the last
    /// tile in that direction.
    pub fn tile_for_point(self, zoom: u32, x: f64, y: f64) -> Option<TileCoord> {
        let width = self.matrix_width(zoom)?;
        let height = self.matrix_height(zoom)?;
        let cell = self.cell_size(zoom)?;
        let (origin_x, origin_y) = self.origin();
        let max_x = origin_x + cell * f64::from(width);
        let min_y = origin_y - cell * f64::from(height);

        if !x.is_finite() || !y.is_finite() {
            return None;
        }

        if x < origin_x || x > max_x || y < min_y || y > origin_y {
            return None;
        }

        let col = ((x - origin_x) / cell).floor().clamp(0.0, f64::from(width - 1)) as u32;
        let row = ((origin_y - y) / cell).floor().clamp(0.0, f64::from(height - 1)) as u32;

        Some(TileCoord::new(zoom, col, row))
    }

    /// The OGC scale denominator for the tile, evaluated at the tile center.
    /// Ground resolution uses the center latitude and the standard 0.28 mm
    /// pixel size so scale-dependent styling rules behave consistently.
    pub fn scale_denominator(self, coord: TileCoord) -> Option<f64> {
        let bounds = self.tile_bounds(coord)?;
        let (_, center_y) = self.tile_center(coord)?;
        let tile_pixels = f64::from(TILE_SIZE);
        let ground_cell_meters = match self {
            Self::WebMercatorQuad => {
                let projected_cell = bounds.max_x - bounds.min_x;
                let latitude = web_mercator_latitude(center_y);
                projected_cell / tile_pixels * latitude.cos().abs()
            }
            Self::WorldCrs84Quad => {
                let degrees = bounds.max_x - bounds.min_x;
                let meters_per_degree = EARTH_RADIUS_METERS * std::f64::consts::PI / 180.0;
                degrees * meters_per_degree * center_y.to_radians().cos().abs() / tile_pixels
            }
        };

        let denominator = ground_cell_meters / STANDARD_PIXEL_SIZE_METERS;

        denominator.is_finite().then_some(denominator)
    }
}

fn web_mercator_latitude(y: f64) -> f64 {
    2.0 * (y / EARTH_RADIUS_METERS).exp().atan() - std::f64::consts::FRAC_PI_2
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_close(actual: f64, expected: f64, tolerance: f64) {
        assert!(
            (actual - expected).abs() <= tolerance,
            "expected {actual} to be within {tolerance} of {expected}"
        );
    }

    #[test]
    fn web_mercator_quad_matrix_dimensions_and_bounds_are_deterministic() {
        let set = TileMatrixSet::WebMercatorQuad;

        assert_eq!(set.matrix_width(0), Some(1));
        assert_eq!(set.matrix_height(0), Some(1));
        assert_eq!(set.matrix_width(3), Some(8));
        assert_eq!(set.matrix_height(3), Some(8));
        assert_eq!(set.matrix_width(MAX_ZOOM + 1), None);
        assert_eq!(set.tile_count(3), Some(64));
        assert_eq!(set.tile_count_for_range(0, 2), Some(1 + 4 + 16));

        let bounds = set.tile_bounds(TileCoord::new(0, 0, 0)).expect("root tile exists");
        assert_close(bounds.min_x, -WEB_MERCATOR_EXTENT, 1e-9);
        assert_close(bounds.max_x, WEB_MERCATOR_EXTENT, 1e-9);
        assert_close(bounds.min_y, -WEB_MERCATOR_EXTENT, 1e-9);
        assert_close(bounds.max_y, WEB_MERCATOR_EXTENT, 1e-9);

        // At zoom 1 the north-west tile ends at the origin; the south-east
        // tile starts there.
        let north_west = set.tile_bounds(TileCoord::new(1, 0, 0)).expect("tile exists");
        let south_east = set.tile_bounds(TileCoord::new(1, 1, 1)).expect("tile exists");
        assert_close(north_west.max_x, 0.0, 1e-9);
        assert_close(north_west.min_y, 0.0, 1e-9);
        assert_close(south_east.min_x, 0.0, 1e-9);
        assert_close(south_east.max_y, 0.0, 1e-9);
        assert_close(south_east.max_x, WEB_MERCATOR_EXTENT, 1e-9);
        assert_close(south_east.min_y, -WEB_MERCATOR_EXTENT, 1e-9);

        assert!(!set.validate(TileCoord::new(1, 2, 0)));
        assert!(!set.validate(TileCoord::new(1, 0, 2)));
        assert!(set.tile_bounds(TileCoord::new(MAX_ZOOM + 1, 0, 0)).is_none());

        let root_scale = set
            .scale_denominator(TileCoord::new(0, 0, 0))
            .expect("root scale exists");
        assert_close(root_scale, 559_082_264.028_717_8, 1e-3);
    }

    #[test]
    fn world_crs84_quad_has_two_tiles_across_at_level_zero() {
        let set = TileMatrixSet::WorldCrs84Quad;

        assert_eq!(set.matrix_width(0), Some(2));
        assert_eq!(set.matrix_height(0), Some(1));
        assert_eq!(set.matrix_width(1), Some(4));
        assert_eq!(set.matrix_height(1), Some(2));
        assert_eq!(set.tile_count(1), Some(8));
        assert_eq!(set.cell_size(0), Some(180.0));
        assert_close(set.cell_size(1).unwrap(), 90.0, 1e-12);

        let west = set.tile_bounds(TileCoord::new(0, 0, 0)).expect("tile exists");
        let east = set.tile_bounds(TileCoord::new(0, 1, 0)).expect("tile exists");
        assert_close(west.min_x, -180.0, 1e-12);
        assert_close(west.max_x, 0.0, 1e-12);
        assert_close(west.min_y, -90.0, 1e-12);
        assert_close(west.max_y, 90.0, 1e-12);
        assert_close(east.min_x, 0.0, 1e-12);
        assert_close(east.max_x, 180.0, 1e-12);
        assert_close(east.min_y, -90.0, 1e-12);
        assert_close(east.max_y, 90.0, 1e-12);

        let north_west = set.tile_bounds(TileCoord::new(1, 0, 0)).expect("tile exists");
        assert_close(north_west.min_x, -180.0, 1e-12);
        assert_close(north_west.max_x, -90.0, 1e-12);
        assert_close(north_west.max_y, 90.0, 1e-12);
        assert_close(north_west.min_y, 0.0, 1e-12);

        let root_scale = set
            .scale_denominator(TileCoord::new(0, 0, 0))
            .expect("root scale exists");
        assert_close(root_scale, 279_541_132.014_358_9, 1e-2);

        let coord = set
            .tile_for_point(1, 2.3522, 48.8566)
            .expect("Paris falls inside the matrix");
        assert_eq!(coord, TileCoord::new(1, 2, 0));
        assert_eq!(set.tile_for_point(0, 180.0, -90.0), Some(TileCoord::new(0, 1, 0)));
        assert_eq!(set.tile_for_point(0, -180.0, 90.0), Some(TileCoord::new(0, 0, 0)));
        assert_eq!(set.tile_for_point(0, 181.0, 0.0), None);
    }

    #[test]
    fn web_mercator_point_lookup_matches_tile_bounds() {
        let set = TileMatrixSet::WebMercatorQuad;
        let coord = set
            .tile_for_point(2, 2_352_200.0, 6_253_000.0)
            .expect("point falls inside the matrix");
        let bounds = set.tile_bounds(coord).expect("tile exists");

        assert!(bounds.min_x <= 2_352_200.0 && 2_352_200.0 <= bounds.max_x);
        assert!(bounds.min_y <= 6_253_000.0 && 6_253_000.0 <= bounds.max_y);
    }

    #[test]
    fn parses_only_the_supported_matrix_set_ids() {
        assert_eq!(
            TileMatrixSet::parse("WebMercatorQuad"),
            Some(TileMatrixSet::WebMercatorQuad)
        );
        assert_eq!(
            TileMatrixSet::parse("WorldCRS84Quad"),
            Some(TileMatrixSet::WorldCrs84Quad)
        );
        assert_eq!(TileMatrixSet::parse("webmercatorquad"), None);
        assert_eq!(TileMatrixSet::parse("Other"), None);
    }
}
