use geo_types::{Coord, Geometry, LineString, Polygon, Rect, Triangle};
use proj4rs::Proj;
use proj4rs::adaptors::transform_xy;

use crate::{AxisOrder, BoundingBox, Crs};

/// Transform a coordinate from one supported CRS to another.
///
/// Input and output are in x/y order: longitude/latitude in decimal degrees for
/// geographic CRSs and easting/northing in CRS units for projected CRSs. Use
/// [`Transformer::transform_to_authority`] when the result must follow the
/// target CRS's authority axis order, as OGC protocols require.
pub struct Transformer {
    source: Crs,
    target: Crs,
    source_projection: Proj,
    target_projection: Proj,
}

impl Transformer {
    pub fn new(source: Crs, target: Crs) -> Result<Self, TransformError> {
        Ok(Self {
            source,
            target,
            source_projection: Proj::from_epsg_code(source.srid() as u16)?,
            target_projection: Proj::from_epsg_code(target.srid() as u16)?,
        })
    }

    pub fn source(&self) -> Crs {
        self.source
    }

    pub fn target(&self) -> Crs {
        self.target
    }

    /// Whether the transformer leaves coordinates untouched.
    pub fn is_identity(&self) -> bool {
        self.source == self.target
    }

    /// Transform a coordinate and return it in the target CRS's x/y order.
    pub fn transform(&self, x: f64, y: f64) -> Result<(f64, f64), TransformError> {
        let (x, y) = to_projection(self.source, x, y)?;
        let (x, y) = transform_xy(&self.source_projection, &self.target_projection, x, y)?;

        if !x.is_finite() || !y.is_finite() {
            return Err(TransformError::NonFiniteResult);
        }

        Ok(from_projection(self.target, x, y))
    }

    /// Transform a coordinate and return it in the target CRS's authority axis
    /// order.
    pub fn transform_to_authority(&self, x: f64, y: f64) -> Result<(f64, f64), TransformError> {
        let (x, y) = self.transform(x, y)?;
        Ok(self.target.to_authority(x, y))
    }

    /// Transform a geometry in place without allocating a second geometry.
    ///
    /// The geometry is left partially transformed if a coordinate fails. Treat
    /// the error as fatal for the value being processed.
    pub fn transform_geometry_in_place(&self, geometry: &mut Geometry<f64>) -> Result<(), TransformError> {
        map_geometry_coords(geometry, &mut |coord| {
            self.transform(coord.x, coord.y).map(|(x, y)| Coord { x, y })
        })
    }

    /// Transform a geometry in place and express coordinates in the target
    /// CRS's authority axis order.
    pub fn transform_geometry_to_authority_in_place(&self, geometry: &mut Geometry<f64>) -> Result<(), TransformError> {
        self.transform_geometry_in_place(geometry)?;

        if self.target.axis_order() == AxisOrder::NorthingEasting {
            map_geometry_coords(geometry, &mut |coord| Ok(Coord { x: coord.y, y: coord.x }))?;
        }

        Ok(())
    }

    /// Transform a bounding box by sampling its boundary.
    ///
    /// The result is the envelope of the sampled boundary, which keeps a curved
    /// edge from being clipped by corner-only transforms. The sampling is an
    /// approximation, not a densified geodesic.
    pub fn transform_bounding_box(&self, bbox: &BoundingBox) -> Result<BoundingBox, TransformError> {
        let mut min_x = f64::INFINITY;
        let mut min_y = f64::INFINITY;
        let mut max_x = f64::NEG_INFINITY;
        let mut max_y = f64::NEG_INFINITY;

        for (x, y) in bbox.boundary_samples() {
            let (x, y) = self.transform(x, y)?;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }

        BoundingBox::new(min_x, min_y, max_x, max_y).map_err(TransformError::from)
    }
}

fn map_geometry_coords(
    geometry: &mut Geometry<f64>,
    apply: &mut impl FnMut(Coord<f64>) -> Result<Coord<f64>, TransformError>,
) -> Result<(), TransformError> {
    match geometry {
        Geometry::Point(point) => point.0 = apply(point.0)?,
        Geometry::Line(line) => {
            line.start = apply(line.start)?;
            line.end = apply(line.end)?;
        }
        Geometry::LineString(line) => map_line_string(line, apply)?,
        Geometry::Polygon(polygon) => map_polygon(polygon, apply)?,
        Geometry::MultiPoint(points) => {
            for point in &mut points.0 {
                point.0 = apply(point.0)?;
            }
        }
        Geometry::MultiLineString(lines) => {
            for line in &mut lines.0 {
                map_line_string(line, apply)?;
            }
        }
        Geometry::MultiPolygon(polygons) => {
            for polygon in &mut polygons.0 {
                map_polygon(polygon, apply)?;
            }
        }
        Geometry::GeometryCollection(collection) => {
            for geometry in &mut collection.0 {
                map_geometry_coords(geometry, apply)?;
            }
        }
        Geometry::Rect(rect) => map_rect(rect, apply)?,
        Geometry::Triangle(triangle) => {
            *triangle = Triangle::new(apply(triangle.v1())?, apply(triangle.v2())?, apply(triangle.v3())?);
        }
    }

    Ok(())
}

fn map_line_string(
    line: &mut LineString<f64>,
    apply: &mut impl FnMut(Coord<f64>) -> Result<Coord<f64>, TransformError>,
) -> Result<(), TransformError> {
    for coord in &mut line.0 {
        *coord = apply(*coord)?;
    }

    Ok(())
}

fn map_polygon(
    polygon: &mut Polygon<f64>,
    apply: &mut impl FnMut(Coord<f64>) -> Result<Coord<f64>, TransformError>,
) -> Result<(), TransformError> {
    let mut result = Ok(());
    polygon.exterior_mut(|ring| result = map_line_string(ring, apply));
    result?;

    let mut result = Ok(());
    polygon.interiors_mut(|rings| {
        for ring in rings {
            if let Err(error) = map_line_string(ring, apply) {
                result = Err(error);
                return;
            }
        }
    });
    result
}

fn map_rect(
    rect: &mut Rect<f64>,
    apply: &mut impl FnMut(Coord<f64>) -> Result<Coord<f64>, TransformError>,
) -> Result<(), TransformError> {
    let min = rect.min();
    let max = rect.max();
    let corners = [min, Coord { x: max.x, y: min.y }, max, Coord { x: min.x, y: max.y }];

    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;

    for corner in corners {
        let corner = apply(corner)?;
        min_x = min_x.min(corner.x);
        min_y = min_y.min(corner.y);
        max_x = max_x.max(corner.x);
        max_y = max_y.max(corner.y);
    }

    *rect = Rect::new(Coord { x: min_x, y: min_y }, Coord { x: max_x, y: max_y });

    Ok(())
}

fn to_projection(crs: Crs, x: f64, y: f64) -> Result<(f64, f64), TransformError> {
    if !x.is_finite() || !y.is_finite() {
        return Err(TransformError::NonFiniteCoordinate);
    }

    if crs.is_geographic() {
        if !(-90.0..=90.0).contains(&y) {
            return Err(TransformError::InvalidLatitude(y));
        }

        Ok((x.to_radians(), y.to_radians()))
    } else {
        Ok((x, y))
    }
}

fn from_projection(crs: Crs, x: f64, y: f64) -> (f64, f64) {
    if crs.is_geographic() {
        (x.to_degrees(), y.to_degrees())
    } else {
        (x, y)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum TransformError {
    #[error("the coordinate is not finite")]
    NonFiniteCoordinate,
    #[error("latitude {0} is outside the range [-90, 90]")]
    InvalidLatitude(f64),
    #[error(transparent)]
    Projection(#[from] proj4rs::errors::Error),
    #[error("the transformed coordinate is not finite")]
    NonFiniteResult,
    #[error(transparent)]
    Geometry(#[from] crate::GeometryError),
}

#[cfg(test)]
mod tests {
    use geo_types::{Geometry, LineString};

    use super::*;

    const PARIS_LON: f64 = 2.3522;
    const PARIS_LAT: f64 = 48.8566;

    #[test]
    fn transforms_a_control_point_to_web_mercator() {
        let transformer = Transformer::new(Crs::Crs84, Crs::Epsg3857).expect("the transformer should build");
        let (x, y) = transformer
            .transform(PARIS_LON, PARIS_LAT)
            .expect("the control point should transform");

        assert!((x - 261_845.706_243_94).abs() < 0.01, "unexpected easting: {x}");
        assert!((y - 6_250_564.349_543_13).abs() < 0.01, "unexpected northing: {y}");
    }

    #[test]
    fn round_trips_through_web_mercator() {
        let forward = Transformer::new(Crs::Crs84, Crs::Epsg3857).expect("the transformer should build");
        let reverse = Transformer::new(Crs::Epsg3857, Crs::Crs84).expect("the transformer should build");

        let (x, y) = forward
            .transform(PARIS_LON, PARIS_LAT)
            .expect("the control point should transform");
        let (longitude, latitude) = reverse.transform(x, y).expect("the point should return");

        assert!(
            (longitude - PARIS_LON).abs() < 1e-9,
            "unexpected longitude: {longitude}"
        );
        assert!((latitude - PARIS_LAT).abs() < 1e-9, "unexpected latitude: {latitude}");
    }

    #[test]
    fn converts_epsg_4326_authority_axis_order() {
        let transformer = Transformer::new(Crs::Crs84, Crs::Epsg4326).expect("the transformer should build");
        let (latitude, longitude) = transformer
            .transform_to_authority(PARIS_LON, PARIS_LAT)
            .expect("the control point should transform");

        assert!((latitude - PARIS_LAT).abs() < 1e-12);
        assert!((longitude - PARIS_LON).abs() < 1e-12);
    }

    #[test]
    fn rejects_invalid_coordinates() {
        let transformer = Transformer::new(Crs::Crs84, Crs::Epsg3857).expect("the transformer should build");

        assert!(matches!(
            transformer.transform(0.0, 95.0),
            Err(TransformError::InvalidLatitude(_))
        ));
        assert!(matches!(
            transformer.transform(f64::NAN, 0.0),
            Err(TransformError::NonFiniteCoordinate)
        ));
    }

    #[test]
    fn transforms_a_bounding_box_and_back() {
        let forward = Transformer::new(Crs::Crs84, Crs::Epsg3857).expect("the transformer should build");
        let reverse = Transformer::new(Crs::Epsg3857, Crs::Crs84).expect("the transformer should build");
        let bbox = BoundingBox::new(2.0, 48.0, 3.0, 49.0).expect("the bounding box should be valid");

        let projected = forward
            .transform_bounding_box(&bbox)
            .expect("the bounding box should transform");
        assert!(projected.min_x < projected.max_x);
        assert!(projected.min_y < projected.max_y);

        for (x, y) in bbox.corners() {
            let (x, y) = forward.transform(x, y).expect("a corner should transform");
            assert!(x >= projected.min_x && x <= projected.max_x);
            assert!(y >= projected.min_y && y <= projected.max_y);
        }

        let round_trip = reverse
            .transform_bounding_box(&projected)
            .expect("the bounding box should transform back");
        assert!((round_trip.min_x - bbox.min_x).abs() < 1e-9);
        assert!((round_trip.min_y - bbox.min_y).abs() < 1e-9);
        assert!((round_trip.max_x - bbox.max_x).abs() < 1e-9);
        assert!((round_trip.max_y - bbox.max_y).abs() < 1e-9);
    }

    #[test]
    fn transforms_large_geometries_in_place_without_reallocating() {
        let coordinates = (0..100_000)
            .map(|index| Coord {
                x: index as f64 * 1e-5,
                y: 45.0,
            })
            .collect::<Vec<_>>();
        let line = LineString(coordinates);
        let capacity = line.0.capacity();
        let pointer = line.0.as_ptr();
        let mut geometry = Geometry::LineString(line);

        let transformer = Transformer::new(Crs::Crs84, Crs::Epsg3857).expect("the transformer should build");
        transformer
            .transform_geometry_in_place(&mut geometry)
            .expect("the large geometry should transform");

        let Geometry::LineString(line) = geometry else {
            panic!("the geometry should stay a line string");
        };

        assert_eq!(line.0.capacity(), capacity);
        assert_eq!(line.0.as_ptr(), pointer);
        assert!(line.0.iter().all(|coord| coord.x.is_finite() && coord.y.is_finite()));
    }

    #[test]
    fn transforms_geometry_to_authority_order() {
        let mut geometry = Geometry::Point(geo_types::point!(x: PARIS_LON, y: PARIS_LAT));
        let transformer = Transformer::new(Crs::Crs84, Crs::Epsg4326).expect("the transformer should build");

        transformer
            .transform_geometry_to_authority_in_place(&mut geometry)
            .expect("the geometry should transform");

        let Geometry::Point(point) = geometry else {
            panic!("the geometry should stay a point");
        };

        assert!((point.x() - PARIS_LAT).abs() < 1e-12);
        assert!((point.y() - PARIS_LON).abs() < 1e-12);
    }
}
