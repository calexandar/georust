use crate::GeometryError;

/// An axis-aligned bounding box in x/y coordinate order.
///
/// The values are expressed in the coordinate order of the CRS they belong to:
/// longitude/latitude for geographic CRSs and easting/northing for projected
/// CRSs. Convert protocol axis order before constructing a bounding box.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoundingBox {
    pub min_x: f64,
    pub min_y: f64,
    pub max_x: f64,
    pub max_y: f64,
}

impl BoundingBox {
    pub fn new(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> Result<Self, GeometryError> {
        let values = [min_x, min_y, max_x, max_y];

        if !values.iter().all(|value| value.is_finite()) {
            return Err(GeometryError::InvalidBoundingBox(
                "values must be finite numbers".to_owned(),
            ));
        }

        if min_x > max_x || min_y > max_y {
            return Err(GeometryError::InvalidBoundingBox(
                "minimums must not exceed maximums".to_owned(),
            ));
        }

        Ok(Self {
            min_x,
            min_y,
            max_x,
            max_y,
        })
    }

    /// The four corners in x/y order, starting at the lower-left corner.
    pub fn corners(self) -> [(f64, f64); 4] {
        [
            (self.min_x, self.min_y),
            (self.max_x, self.min_y),
            (self.max_x, self.max_y),
            (self.min_x, self.max_y),
        ]
    }

    /// Samples the boundary so a curve that bends between corners is covered.
    ///
    /// The samples are not a densification of a geodesic; they keep the
    /// transformed envelope from dropping area on projections that curve.
    pub(crate) fn boundary_samples(self) -> Vec<(f64, f64)> {
        const SEGMENTS: usize = 8;

        let width = self.max_x - self.min_x;
        let height = self.max_y - self.min_y;
        let mut samples = Vec::with_capacity(4 * (SEGMENTS + 1));

        for step in 0..=SEGMENTS {
            let fraction = step as f64 / SEGMENTS as f64;
            let x = self.min_x + width * fraction;
            let y = self.min_y + height * fraction;

            samples.push((x, self.min_y));
            samples.push((self.max_x, y));
            samples.push((x, self.max_y));
            samples.push((self.min_x, y));
        }

        samples
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_bounding_boxes() {
        assert!(BoundingBox::new(1.0, 2.0, 0.0, 4.0).is_err());
        assert!(BoundingBox::new(f64::NAN, 2.0, 3.0, 4.0).is_err());
        assert!(BoundingBox::new(0.0, 0.0, 0.0, 0.0).is_ok());
    }

    #[test]
    fn samples_every_edge() {
        let samples = BoundingBox::new(0.0, 0.0, 1.0, 1.0)
            .expect("the bounding box should be valid")
            .boundary_samples();

        assert_eq!(samples.len(), 36);
        assert!(samples.contains(&(0.0, 0.0)));
        assert!(samples.contains(&(1.0, 0.0)));
        assert!(samples.contains(&(1.0, 1.0)));
        assert!(samples.contains(&(0.0, 1.0)));
    }
}
