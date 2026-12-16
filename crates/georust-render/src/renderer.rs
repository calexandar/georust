use geo_types::{Geometry, LineString, Point, Polygon, Rect, Triangle};
use georust_geometry::BoundingBox;
use tiny_skia::{Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Stroke, Transform};

use crate::RenderStyle;

/// The largest accepted image width or height.
pub const MAX_DIMENSION: u32 = 2048;
/// The largest accepted pixel count. At four bytes per pixel this bounds a
/// rendered image to 16 MiB before PNG encoding.
pub const MAX_PIXELS: u64 = 4_194_304;

/// Rasterizes geometries into a PNG using the built-in symbolization.
pub struct MapRenderer {
    bbox: BoundingBox,
    width: u32,
    height: u32,
    style: RenderStyle,
}

impl MapRenderer {
    pub fn new(bbox: BoundingBox, width: u32, height: u32, style: RenderStyle) -> Result<Self, RenderError> {
        if width == 0 || height == 0 {
            return Err(RenderError::InvalidDimensions(
                "width and height must be at least 1".to_owned(),
            ));
        }

        if width > MAX_DIMENSION || height > MAX_DIMENSION {
            return Err(RenderError::InvalidDimensions(format!(
                "width and height must be at most {MAX_DIMENSION}"
            )));
        }

        if u64::from(width) * u64::from(height) > MAX_PIXELS {
            return Err(RenderError::InvalidDimensions(format!(
                "the image must contain at most {MAX_PIXELS} pixels"
            )));
        }

        if bbox.min_x >= bbox.max_x || bbox.min_y >= bbox.max_y {
            return Err(RenderError::EmptyExtent);
        }

        Ok(Self {
            bbox,
            width,
            height,
            style,
        })
    }

    /// Render the geometries to PNG bytes. Coordinates are expected in the
    /// map CRS's x/y order.
    pub fn render(&self, geometries: &[Geometry<f64>]) -> Result<Vec<u8>, RenderError> {
        let mut pixmap = Pixmap::new(self.width, self.height)
            .ok_or_else(|| RenderError::InvalidDimensions("the image could not be allocated".to_owned()))?;
        pixmap.fill(to_color(self.style.background));

        for geometry in geometries {
            self.draw(&mut pixmap, geometry);
        }

        pixmap
            .encode_png()
            .map_err(|error| RenderError::Encode(error.to_string()))
    }

    fn draw(&self, pixmap: &mut Pixmap, geometry: &Geometry<f64>) {
        match geometry {
            Geometry::Point(point) => self.draw_points(pixmap, std::slice::from_ref(point)),
            Geometry::MultiPoint(points) => self.draw_points(pixmap, &points.0),
            Geometry::Line(line) => {
                let mut builder = PathBuilder::new();
                if self.push_line(&mut builder, &[line.start, line.end]) {
                    self.draw_line_path(pixmap, builder);
                }
            }
            Geometry::LineString(line) => self.draw_line(pixmap, line),
            Geometry::MultiLineString(lines) => {
                let mut builder = PathBuilder::new();
                let mut started = false;

                for line in &lines.0 {
                    started |= self.push_line(&mut builder, &line.0);
                }

                if started {
                    self.draw_line_path(pixmap, builder);
                }
            }
            Geometry::Polygon(polygon) => self.draw_polygon(pixmap, polygon),
            Geometry::MultiPolygon(polygons) => {
                for polygon in &polygons.0 {
                    self.draw_polygon(pixmap, polygon);
                }
            }
            Geometry::Rect(rect) => self.draw_rect(pixmap, *rect),
            Geometry::Triangle(triangle) => self.draw_triangle(pixmap, *triangle),
            Geometry::GeometryCollection(collection) => {
                for geometry in &collection.0 {
                    self.draw(pixmap, geometry);
                }
            }
        }
    }

    fn draw_points(&self, pixmap: &mut Pixmap, points: &[Point<f64>]) {
        let mut builder = PathBuilder::new();
        let mut drew = false;

        for point in points {
            let Some((x, y)) = self.to_pixel(point.x(), point.y()) else {
                continue;
            };

            builder.push_circle(x, y, self.style.point_radius);
            drew = true;
        }

        if !drew {
            return;
        }

        let Some(path) = builder.finish() else {
            return;
        };

        self.fill(pixmap, &path, self.style.point_fill, FillRule::Winding);
        self.stroke(pixmap, &path, self.style.point_stroke, stroke(1.0));
    }

    fn draw_line(&self, pixmap: &mut Pixmap, line: &LineString<f64>) {
        let mut builder = PathBuilder::new();

        if self.push_line(&mut builder, &line.0) {
            self.draw_line_path(pixmap, builder);
        }
    }

    fn draw_line_path(&self, pixmap: &mut Pixmap, builder: PathBuilder) {
        let Some(path) = builder.finish() else {
            return;
        };

        self.stroke(pixmap, &path, self.style.line_color, stroke(self.style.line_width));
    }

    fn draw_polygon(&self, pixmap: &mut Pixmap, polygon: &Polygon<f64>) {
        let Some(path) = self.polygon_path(polygon) else {
            return;
        };

        self.fill(pixmap, &path, self.style.polygon_fill, FillRule::EvenOdd);
        self.stroke(
            pixmap,
            &path,
            self.style.polygon_stroke,
            stroke(self.style.polygon_stroke_width),
        );
    }

    fn draw_rect(&self, pixmap: &mut Pixmap, rect: Rect<f64>) {
        self.draw_polygon(pixmap, &rect.to_polygon());
    }

    fn draw_triangle(&self, pixmap: &mut Pixmap, triangle: Triangle<f64>) {
        self.draw_polygon(pixmap, &triangle.to_polygon());
    }

    fn polygon_path(&self, polygon: &Polygon<f64>) -> Option<Path> {
        let mut builder = PathBuilder::new();
        let mut started = self.push_ring(&mut builder, &polygon.exterior().0);

        for interior in polygon.interiors() {
            started |= self.push_ring(&mut builder, &interior.0);
        }

        if started { builder.finish() } else { None }
    }

    fn push_ring(&self, builder: &mut PathBuilder, coordinates: &[geo_types::Coord<f64>]) -> bool {
        let mut started = false;

        for coordinate in coordinates {
            let Some((x, y)) = self.to_pixel(coordinate.x, coordinate.y) else {
                continue;
            };

            if started {
                builder.line_to(x, y);
            } else {
                builder.move_to(x, y);
                started = true;
            }
        }

        if started {
            builder.close();
        }

        started
    }

    fn push_line(&self, builder: &mut PathBuilder, coordinates: &[geo_types::Coord<f64>]) -> bool {
        let mut started = false;

        for coordinate in coordinates {
            let Some((x, y)) = self.to_pixel(coordinate.x, coordinate.y) else {
                continue;
            };

            if started {
                builder.line_to(x, y);
            } else {
                builder.move_to(x, y);
                started = true;
            }
        }

        started
    }

    fn fill(&self, pixmap: &mut Pixmap, path: &Path, color: [u8; 4], fill_rule: FillRule) {
        let mut paint = Paint::default();
        paint.set_color(to_color(color));
        paint.anti_alias = true;

        pixmap.fill_path(path, &paint, fill_rule, Transform::identity(), None);
    }

    fn stroke(&self, pixmap: &mut Pixmap, path: &Path, color: [u8; 4], stroke: Stroke) {
        let mut paint = Paint::default();
        paint.set_color(to_color(color));
        paint.anti_alias = true;

        pixmap.stroke_path(path, &paint, &stroke, Transform::identity(), None);
    }

    fn to_pixel(&self, x: f64, y: f64) -> Option<(f32, f32)> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }

        let x = (x - self.bbox.min_x) / (self.bbox.max_x - self.bbox.min_x) * f64::from(self.width);
        let y = (self.bbox.max_y - y) / (self.bbox.max_y - self.bbox.min_y) * f64::from(self.height);

        if !x.is_finite() || !y.is_finite() {
            return None;
        }

        Some((x as f32, y as f32))
    }
}

fn to_color(color: [u8; 4]) -> Color {
    Color::from_rgba8(color[0], color[1], color[2], color[3])
}

fn stroke(width: f32) -> Stroke {
    Stroke {
        width,
        line_cap: LineCap::Round,
        line_join: LineJoin::Round,
        ..Stroke::default()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("invalid map size: {0}")]
    InvalidDimensions(String),
    #[error("the map extent has no area")]
    EmptyExtent,
    #[error("the image could not be encoded: {0}")]
    Encode(String),
}

#[cfg(test)]
mod tests {
    use geo_types::{Coord, Geometry, LineString, MultiPoint, Point, Polygon, polygon};

    use super::*;

    fn renderer(bbox: BoundingBox) -> MapRenderer {
        MapRenderer::new(bbox, 100, 100, RenderStyle::default()).expect("the renderer should build")
    }

    fn bbox() -> BoundingBox {
        BoundingBox::new(0.0, 0.0, 10.0, 10.0).expect("the bbox should be valid")
    }

    fn point(x: f64, y: f64) -> Geometry<f64> {
        Geometry::Point(Point::new(x, y))
    }

    fn pixel(png: &[u8], x: u32, y: u32) -> (u8, u8, u8, u8) {
        let pixmap = Pixmap::decode_png(png).expect("the PNG should decode");
        let pixel = pixmap.pixel(x, y).expect("the pixel should be in bounds");

        (pixel.red(), pixel.green(), pixel.blue(), pixel.alpha())
    }

    #[test]
    fn renders_points_lines_and_polygons() {
        let stage = renderer(bbox());
        let polygon = Geometry::Polygon(polygon![
            (x: 1.0, y: 1.0),
            (x: 9.0, y: 1.0),
            (x: 9.0, y: 9.0),
            (x: 1.0, y: 9.0),
            (x: 1.0, y: 1.0),
        ]);
        let line = Geometry::LineString(LineString::from(vec![
            Coord { x: 0.0, y: 5.0 },
            Coord { x: 10.0, y: 5.0 },
        ]));
        let point = point(5.0, 5.0);

        let png = stage.render(&[polygon, line, point]).expect("the scene should render");

        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(pixel(&png, 0, 0), (255, 255, 255, 255));
        assert_eq!(pixel(&png, 50, 50).0, 196);
        assert_eq!(pixel(&png, 50, 50).1, 48);
        assert_eq!(pixel(&png, 50, 50).2, 43);
        assert_ne!(pixel(&png, 20, 50), (255, 255, 255, 255));
        assert_ne!(pixel(&png, 30, 30), (255, 255, 255, 255));
    }

    #[test]
    fn flips_y_when_mapping_to_pixels() {
        let stage = renderer(bbox());
        let top_left = point(1.0, 9.0);
        let bottom_right = point(9.0, 1.0);

        let png = stage
            .render(&[top_left, bottom_right])
            .expect("the scene should render");

        assert_ne!(pixel(&png, 10, 10), (255, 255, 255, 255));
        assert_ne!(pixel(&png, 90, 90), (255, 255, 255, 255));
        assert_eq!(pixel(&png, 90, 10), (255, 255, 255, 255));
        assert_eq!(pixel(&png, 10, 90), (255, 255, 255, 255));
    }

    #[test]
    fn renders_collections_and_multi_geometries() {
        let stage = renderer(bbox());
        let points = Geometry::MultiPoint(MultiPoint::new(vec![Point::new(2.0, 2.0), Point::new(8.0, 8.0)]));

        let png = stage.render(&[points]).expect("the scene should render");

        assert_ne!(pixel(&png, 20, 80), (255, 255, 255, 255));
        assert_ne!(pixel(&png, 80, 20), (255, 255, 255, 255));
    }

    #[test]
    fn renders_a_transparent_background() {
        let stage = MapRenderer::new(bbox(), 10, 10, RenderStyle::transparent()).expect("the renderer should build");
        let png = stage.render(&[]).expect("the scene should render");

        assert_eq!(pixel(&png, 0, 0), (0, 0, 0, 0));
    }

    #[test]
    fn rejects_invalid_sizes_and_empty_extents() {
        assert!(matches!(
            MapRenderer::new(bbox(), 0, 10, RenderStyle::default()),
            Err(RenderError::InvalidDimensions(_))
        ));
        assert!(matches!(
            MapRenderer::new(bbox(), MAX_DIMENSION + 1, 10, RenderStyle::default()),
            Err(RenderError::InvalidDimensions(_))
        ));
        assert!(matches!(
            MapRenderer::new(
                BoundingBox::new(5.0, 5.0, 5.0, 9.0).expect("the bbox is valid"),
                100,
                100,
                RenderStyle::default()
            ),
            Err(RenderError::EmptyExtent)
        ));
        assert!(MapRenderer::new(bbox(), MAX_DIMENSION, MAX_DIMENSION, RenderStyle::default()).is_ok());
    }

    #[test]
    fn skips_non_finite_coordinates() {
        let stage = renderer(bbox());
        let polygon = Geometry::Polygon(Polygon::new(
            LineString::from(vec![Coord { x: f64::NAN, y: 0.0 }, Coord { x: 1.0, y: 1.0 }]),
            vec![],
        ));

        let png = stage
            .render(&[polygon])
            .expect("the scene should render without panicking");

        assert_eq!(pixel(&png, 50, 50), (255, 255, 255, 255));
    }
}
