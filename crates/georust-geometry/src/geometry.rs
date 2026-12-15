use geo::orient::Direction;
use geo::{BoundingRect, Centroid, GeometryCollection, Orient, RemoveRepeatedPoints, Simplify, Validation};
use geo_types::{Geometry, Point, Polygon};

use crate::BoundingBox;

/// Validate a geometry against the OGC Simple Feature rules.
///
/// The error carries the first layer of reasons reported by the validator.
/// Validation is explicit rather than automatic because it walks every
/// coordinate and is only needed at data-quality boundaries.
pub fn validate(geometry: &Geometry<f64>) -> Result<(), GeometryError> {
    let errors = geometry.validation_errors();

    if errors.is_empty() {
        return Ok(());
    }

    let reasons = errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");

    Err(GeometryError::Invalid(reasons))
}

/// Normalize a geometry without repairing its topology.
///
/// This removes consecutive repeated coordinates, closes polygon rings, and
/// orients exterior rings counter-clockwise with holes clockwise as RFC 7946
/// requires. Self-intersections and other topological defects are left in
/// place for [`validate`] to report.
pub fn normalize(geometry: &mut Geometry<f64>) {
    geometry.remove_repeated_points_mut();
    normalize_winding(geometry);
}

/// The axis-aligned bounding box of a geometry, or `None` when it has no
/// coordinates.
pub fn bounding_box(geometry: &Geometry<f64>) -> Option<BoundingBox> {
    let rect = geometry.bounding_rect()?;
    BoundingBox::new(rect.min().x, rect.min().y, rect.max().x, rect.max().y).ok()
}

/// The centroid of a geometry, or `None` when it has no coordinates.
pub fn centroid(geometry: &Geometry<f64>) -> Option<Point<f64>> {
    geometry.centroid()
}

/// Simplify a geometry with the Ramer-Douglas-Peucker algorithm.
///
/// The tolerance is expressed in the geometry's coordinate units. Point, line,
/// rectangle, and triangle geometries are returned unchanged.
pub fn simplify(geometry: &Geometry<f64>, tolerance: f64) -> Result<Geometry<f64>, GeometryError> {
    if !tolerance.is_finite() || tolerance < 0.0 {
        return Err(GeometryError::InvalidTolerance);
    }

    Ok(match geometry {
        Geometry::LineString(line) => Geometry::LineString(line.simplify(tolerance)),
        Geometry::MultiLineString(lines) => Geometry::MultiLineString(lines.simplify(tolerance)),
        Geometry::Polygon(polygon) => Geometry::Polygon(polygon.simplify(tolerance)),
        Geometry::MultiPolygon(polygons) => Geometry::MultiPolygon(polygons.simplify(tolerance)),
        Geometry::GeometryCollection(collection) => {
            let simplified = collection
                .0
                .iter()
                .map(|geometry| simplify(geometry, tolerance))
                .collect::<Result<Vec<_>, _>>()?;

            Geometry::GeometryCollection(GeometryCollection::new_from(simplified))
        }
        other => other.clone(),
    })
}

fn normalize_winding(geometry: &mut Geometry<f64>) {
    match geometry {
        Geometry::Polygon(polygon) => normalize_polygon(polygon),
        Geometry::MultiPolygon(polygons) => polygons.0.iter_mut().for_each(normalize_polygon),
        Geometry::GeometryCollection(collection) => {
            collection.0.iter_mut().for_each(normalize_winding);
        }
        _ => {}
    }
}

fn normalize_polygon(polygon: &mut Polygon<f64>) {
    polygon.exterior_mut(|_| {});
    polygon.interiors_mut(|_| {});
    *polygon = polygon.orient(Direction::Default);
}

#[derive(Debug, thiserror::Error)]
pub enum GeometryError {
    #[error("invalid geometry: {0}")]
    Invalid(String),
    #[error("the tolerance must be a finite, non-negative number")]
    InvalidTolerance,
    #[error("invalid bounding box: {0}")]
    InvalidBoundingBox(String),
}

#[cfg(test)]
mod tests {
    use geo::Winding;
    use geo::winding_order::WindingOrder;
    use geo_types::{Coord, LineString, MultiPolygon, Polygon, polygon};

    use super::*;

    fn square() -> Geometry<f64> {
        Geometry::Polygon(polygon![
            (x: 0.0, y: 0.0),
            (x: 1.0, y: 0.0),
            (x: 1.0, y: 1.0),
            (x: 0.0, y: 1.0),
            (x: 0.0, y: 0.0),
        ])
    }

    #[test]
    fn accepts_valid_geometries_and_reports_invalid_ones() {
        assert!(validate(&square()).is_ok());

        let bow_tie = Geometry::Polygon(Polygon::new(
            LineString::from(vec![
                Coord { x: 0.0, y: 0.0 },
                Coord { x: 1.0, y: 1.0 },
                Coord { x: 1.0, y: 0.0 },
                Coord { x: 0.0, y: 1.0 },
                Coord { x: 0.0, y: 0.0 },
            ]),
            vec![],
        ));

        assert!(matches!(validate(&bow_tie), Err(GeometryError::Invalid(_))));
    }

    #[test]
    fn normalizes_rings_without_repairing_topology() {
        let mut geometry = Geometry::Polygon(Polygon::new(
            LineString::from(vec![
                Coord { x: 0.0, y: 0.0 },
                Coord { x: 0.0, y: 0.0 },
                Coord { x: 0.0, y: 1.0 },
                Coord { x: 1.0, y: 1.0 },
                Coord { x: 1.0, y: 0.0 },
            ]),
            vec![],
        ));

        normalize(&mut geometry);

        let Geometry::Polygon(polygon) = geometry else {
            panic!("the geometry should stay a polygon");
        };

        assert!(polygon.exterior().is_closed());
        assert_eq!(polygon.exterior().0.len(), 5);
        assert_eq!(polygon.exterior().winding_order(), Some(WindingOrder::CounterClockwise));

        let mut bow_tie = Geometry::Polygon(Polygon::new(
            LineString::from(vec![
                Coord { x: 0.0, y: 0.0 },
                Coord { x: 1.0, y: 1.0 },
                Coord { x: 1.0, y: 0.0 },
                Coord { x: 0.0, y: 1.0 },
                Coord { x: 0.0, y: 0.0 },
            ]),
            vec![],
        ));

        normalize(&mut bow_tie);

        assert!(matches!(validate(&bow_tie), Err(GeometryError::Invalid(_))));
    }

    #[test]
    fn normalizes_multipolygon_winding() {
        let clockwise = Polygon::new(
            LineString::from(vec![
                Coord { x: 0.0, y: 0.0 },
                Coord { x: 0.0, y: 1.0 },
                Coord { x: 1.0, y: 1.0 },
                Coord { x: 1.0, y: 0.0 },
                Coord { x: 0.0, y: 0.0 },
            ]),
            vec![],
        );
        let mut geometry = Geometry::MultiPolygon(MultiPolygon(vec![clockwise.clone()]));

        normalize(&mut geometry);

        let Geometry::MultiPolygon(polygons) = geometry else {
            panic!("the geometry should stay a multipolygon");
        };

        assert_eq!(
            polygons.0[0].exterior().winding_order(),
            Some(WindingOrder::CounterClockwise)
        );
    }

    #[test]
    fn computes_bounds_and_centroids() {
        let bounds = bounding_box(&square()).expect("the square should have bounds");
        assert_eq!(bounds, BoundingBox::new(0.0, 0.0, 1.0, 1.0).unwrap());

        let centroid = centroid(&square()).expect("the square should have a centroid");
        assert!((centroid.x() - 0.5).abs() < 1e-12);
        assert!((centroid.y() - 0.5).abs() < 1e-12);

        let empty = Geometry::LineString(LineString::empty());
        assert!(bounding_box(&empty).is_none());
        assert!(super::centroid(&empty).is_none());
    }

    #[test]
    fn simplifies_lines_and_rejects_invalid_tolerances() {
        let geometry = Geometry::LineString(LineString::from(vec![
            Coord { x: 0.0, y: 0.0 },
            Coord { x: 1.0, y: 0.01 },
            Coord { x: 2.0, y: 0.0 },
        ]));

        let simplified = simplify(&geometry, 0.1).expect("the line should simplify");
        let Geometry::LineString(line) = simplified else {
            panic!("the geometry should stay a line string");
        };
        assert_eq!(line.0.len(), 2);

        assert!(matches!(
            simplify(&geometry, -1.0),
            Err(GeometryError::InvalidTolerance)
        ));
        assert!(matches!(
            simplify(&geometry, f64::NAN),
            Err(GeometryError::InvalidTolerance)
        ));
    }
}
