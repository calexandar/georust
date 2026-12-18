use std::cmp::Ordering;

use geo_types::{Coord, Geometry, Point, Polygon};
use georust_geometry::BoundingBox;
use serde_json::{Map, Value};
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, Rect as SkiaRect, Stroke, Transform,
};

use crate::style::{
    AttributeFilter, FilterOperator, FilterValue, FillStyle, HaloStyle, LabelSource, PointShape, StrokeStyle,
    StyleDefinition, StyleRule, Symbolizer, parse_hex_color,
};

/// The largest accepted image width or height.
pub const MAX_DIMENSION: u32 = 2048;
/// The largest accepted pixel count. At four bytes per pixel this bounds a
/// rendered image to 16 MiB before PNG encoding.
pub const MAX_PIXELS: u64 = 4_194_304;

/// A feature ready to be symbolized. Attributes are used by rule filters and
/// text labels; geometries are expected in the map CRS's x/y order.
#[derive(Clone, Debug)]
pub struct RenderFeature {
    pub geometry: Geometry<f64>,
    pub attributes: Map<String, Value>,
}

impl RenderFeature {
    pub fn new(geometry: Geometry<f64>) -> Self {
        Self {
            geometry,
            attributes: Map::new(),
        }
    }
}

/// A layer to draw in order with its resolved style.
pub struct StyledLayer<'a> {
    pub style: &'a StyleDefinition,
    pub features: &'a [RenderFeature],
}

/// Rasterizes styled layers into a PNG.
pub struct MapRenderer {
    bbox: BoundingBox,
    width: u32,
    height: u32,
    background: [u8; 4],
    scale_denominator: f64,
}

impl MapRenderer {
    pub fn new(
        bbox: BoundingBox,
        width: u32,
        height: u32,
        background: [u8; 4],
        scale_denominator: f64,
    ) -> Result<Self, RenderError> {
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

        if !scale_denominator.is_finite() || scale_denominator <= 0.0 {
            return Err(RenderError::InvalidScale);
        }

        Ok(Self {
            bbox,
            width,
            height,
            background,
            scale_denominator,
        })
    }

    /// Paint the layers in order and encode the result as PNG.
    pub fn render_layers(&self, layers: &[StyledLayer<'_>]) -> Result<Vec<u8>, RenderError> {
        let mut pixmap = Pixmap::new(self.width, self.height)
            .ok_or_else(|| RenderError::InvalidDimensions("the image could not be allocated".to_owned()))?;
        pixmap.fill(to_color(self.background));

        for layer in layers {
            for feature in layer.features {
                self.draw_feature(&mut pixmap, layer.style, feature);
            }
        }

        pixmap
            .encode_png()
            .map_err(|error| RenderError::Encode(error.to_string()))
    }

    /// Convenience for tests and single-layer scenes without attributes.
    pub fn render_geometries(
        &self,
        style: &StyleDefinition,
        geometries: &[Geometry<f64>],
    ) -> Result<Vec<u8>, RenderError> {
        let features: Vec<RenderFeature> = geometries
            .iter()
            .cloned()
            .map(RenderFeature::new)
            .collect();

        self.render_layers(&[StyledLayer {
            style,
            features: &features,
        }])
    }

    fn draw_feature(&self, pixmap: &mut Pixmap, style: &StyleDefinition, feature: &RenderFeature) {
        for rule in &style.rules {
            if !self.rule_applies(rule, feature) {
                continue;
            }

            for symbolizer in &rule.symbolizers {
                self.draw_symbolizer(pixmap, symbolizer, feature);
            }
        }
    }

    fn rule_applies(&self, rule: &StyleRule, feature: &RenderFeature) -> bool {
        if let Some(min) = rule.min_scale
            && self.scale_denominator < min
        {
            return false;
        }

        if let Some(max) = rule.max_scale
            && self.scale_denominator > max
        {
            return false;
        }

        rule.filters
            .iter()
            .all(|filter| filter_matches(filter, &feature.attributes))
    }

    fn draw_symbolizer(&self, pixmap: &mut Pixmap, symbolizer: &Symbolizer, feature: &RenderFeature) {
        match symbolizer {
            Symbolizer::Point {
                size,
                shape,
                fill,
                stroke,
            } => {
                self.draw_point_geometry(
                    pixmap,
                    &feature.geometry,
                    *size,
                    *shape,
                    fill.as_ref(),
                    stroke.as_ref(),
                );
            }
            Symbolizer::Line { stroke } => {
                self.draw_line_geometry(pixmap, &feature.geometry, stroke);
            }
            Symbolizer::Polygon { fill, stroke } => {
                self.draw_polygon_geometry(pixmap, &feature.geometry, fill.as_ref(), stroke.as_ref());
            }
            Symbolizer::Text {
                label,
                size,
                fill,
                halo,
            } => {
                if let Some((x, y)) = representative_point(&feature.geometry)
                    && let Some(text) = resolve_label(label, &feature.attributes)
                {
                    self.draw_text(pixmap, x, y, &text, *size, fill, halo.as_ref());
                }
            }
        }
    }

    fn draw_point_geometry(
        &self,
        pixmap: &mut Pixmap,
        geometry: &Geometry<f64>,
        size: f64,
        shape: PointShape,
        fill: Option<&FillStyle>,
        stroke: Option<&StrokeStyle>,
    ) {
        match geometry {
            Geometry::Point(point) => self.draw_points(pixmap, std::slice::from_ref(point), size, shape, fill, stroke),
            Geometry::MultiPoint(points) => self.draw_points(pixmap, &points.0, size, shape, fill, stroke),
            Geometry::GeometryCollection(collection) => {
                for geometry in &collection.0 {
                    self.draw_point_geometry(pixmap, geometry, size, shape, fill, stroke);
                }
            }
            _ => {}
        }
    }

    fn draw_points(
        &self,
        pixmap: &mut Pixmap,
        points: &[Point<f64>],
        size: f64,
        shape: PointShape,
        fill: Option<&FillStyle>,
        stroke: Option<&StrokeStyle>,
    ) {
        let mut builder = PathBuilder::new();
        let mut drew = false;
        let radius = (size / 2.0) as f32;

        for point in points {
            let Some((x, y)) = self.to_pixel(point.x(), point.y()) else {
                continue;
            };

            push_point_shape(&mut builder, x, y, radius, shape);
            drew = true;
        }

        if !drew {
            return;
        }

        let Some(path) = builder.finish() else {
            return;
        };

        if let Some(fill) = fill {
            self.fill(pixmap, &path, fill_color(fill), FillRule::Winding, true);
        }

        if let Some(stroke) = stroke {
            self.stroke(pixmap, &path, stroke_color(stroke), stroke_width(stroke.width));
        }
    }

    fn draw_line_geometry(&self, pixmap: &mut Pixmap, geometry: &Geometry<f64>, style: &StrokeStyle) {
        match geometry {
            Geometry::Line(line) => {
                let mut builder = PathBuilder::new();
                if self.push_line(&mut builder, &[line.start, line.end]) {
                    self.draw_line_path(pixmap, builder, style);
                }
            }
            Geometry::LineString(line) => {
                let mut builder = PathBuilder::new();
                if self.push_line(&mut builder, &line.0) {
                    self.draw_line_path(pixmap, builder, style);
                }
            }
            Geometry::MultiLineString(lines) => {
                let mut builder = PathBuilder::new();
                let mut started = false;

                for line in &lines.0 {
                    started |= self.push_line(&mut builder, &line.0);
                }

                if started {
                    self.draw_line_path(pixmap, builder, style);
                }
            }
            Geometry::GeometryCollection(collection) => {
                for geometry in &collection.0 {
                    self.draw_line_geometry(pixmap, geometry, style);
                }
            }
            _ => {}
        }
    }

    fn draw_line_path(&self, pixmap: &mut Pixmap, builder: PathBuilder, style: &StrokeStyle) {
        let Some(path) = builder.finish() else {
            return;
        };

        self.stroke(pixmap, &path, stroke_color(style), stroke_width(style.width));
    }

    fn draw_polygon_geometry(
        &self,
        pixmap: &mut Pixmap,
        geometry: &Geometry<f64>,
        fill: Option<&FillStyle>,
        stroke: Option<&StrokeStyle>,
    ) {
        match geometry {
            Geometry::Polygon(polygon) => self.draw_polygon(pixmap, polygon, fill, stroke),
            Geometry::MultiPolygon(polygons) => {
                for polygon in &polygons.0 {
                    self.draw_polygon(pixmap, polygon, fill, stroke);
                }
            }
            Geometry::Rect(rect) => self.draw_polygon(pixmap, &rect.to_polygon(), fill, stroke),
            Geometry::Triangle(triangle) => self.draw_polygon(pixmap, &triangle.to_polygon(), fill, stroke),
            Geometry::GeometryCollection(collection) => {
                for geometry in &collection.0 {
                    self.draw_polygon_geometry(pixmap, geometry, fill, stroke);
                }
            }
            _ => {}
        }
    }

    fn draw_polygon(
        &self,
        pixmap: &mut Pixmap,
        polygon: &Polygon<f64>,
        fill: Option<&FillStyle>,
        stroke: Option<&StrokeStyle>,
    ) {
        let Some(path) = self.polygon_path(polygon) else {
            return;
        };

        if let Some(fill) = fill {
            self.fill(pixmap, &path, fill_color(fill), FillRule::EvenOdd, true);
        }

        if let Some(stroke) = stroke {
            self.stroke(pixmap, &path, stroke_color(stroke), stroke_width(stroke.width));
        }
    }

    fn polygon_path(&self, polygon: &Polygon<f64>) -> Option<Path> {
        let mut builder = PathBuilder::new();
        let mut started = self.push_ring(&mut builder, &polygon.exterior().0);

        for interior in polygon.interiors() {
            started |= self.push_ring(&mut builder, &interior.0);
        }

        if started { builder.finish() } else { None }
    }

    fn push_ring(&self, builder: &mut PathBuilder, coordinates: &[Coord<f64>]) -> bool {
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

    fn push_line(&self, builder: &mut PathBuilder, coordinates: &[Coord<f64>]) -> bool {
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

    fn draw_text(
        &self,
        pixmap: &mut Pixmap,
        x: f64,
        y: f64,
        text: &str,
        size: f64,
        fill: &FillStyle,
        halo: Option<&HaloStyle>,
    ) {
        let Some((center_x, center_y)) = self.to_pixel(x, y) else {
            return;
        };

        let scale = ((size / 7.0).round() as u32).clamp(1, 16);
        let characters: Vec<char> = text.chars().take(128).collect();

        if characters.is_empty() {
            return;
        }

        let glyph_width = 5 * scale;
        let spacing = scale;
        let text_width = characters.len() as u32 * (glyph_width + spacing) - spacing;
        let text_height = 7 * scale;
        let origin_x = center_x - text_width as f32 / 2.0;
        let origin_y = center_y - text_height as f32 / 2.0;

        if let Some(halo) = halo
            && let Some(path) = glyph_path(&characters, origin_x, origin_y, scale, halo.width as f32)
        {
            self.fill(
                pixmap,
                &path,
                with_alpha(&halo.color, halo.opacity),
                FillRule::Winding,
                false,
            );
        }

        if let Some(path) = glyph_path(&characters, origin_x, origin_y, scale, 0.0) {
            self.fill(
                pixmap,
                &path,
                with_alpha(&fill.color, fill.opacity),
                FillRule::Winding,
                false,
            );
        }
    }

    fn fill(&self, pixmap: &mut Pixmap, path: &Path, color: Color, fill_rule: FillRule, anti_alias: bool) {
        let mut paint = Paint::default();
        paint.set_color(color);
        paint.anti_alias = anti_alias;

        pixmap.fill_path(path, &paint, fill_rule, Transform::identity(), None);
    }

    fn stroke(&self, pixmap: &mut Pixmap, path: &Path, color: Color, stroke: Stroke) {
        let mut paint = Paint::default();
        paint.set_color(color);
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

fn push_point_shape(builder: &mut PathBuilder, x: f32, y: f32, radius: f32, shape: PointShape) {
    match shape {
        PointShape::Circle => {
            builder.push_circle(x, y, radius);
        }
        PointShape::Square => {
            if let Some(rect) = SkiaRect::from_xywh(x - radius, y - radius, radius * 2.0, radius * 2.0) {
                builder.push_rect(rect);
            }
        }
        PointShape::Triangle => {
            builder.move_to(x, y - radius);
            builder.line_to(x + radius, y + radius * 0.85);
            builder.line_to(x - radius, y + radius * 0.85);
            builder.close();
        }
    }
}

fn glyph_path(characters: &[char], origin_x: f32, origin_y: f32, scale: u32, grow: f32) -> Option<Path> {
    let mut builder = PathBuilder::new();
    let cell_width = 6 * scale;

    for (character_index, character) in characters.iter().enumerate() {
        let glyph = glyph(*character);
        let base_x = origin_x + (character_index as u32 * cell_width) as f32;

        for (row_index, row) in glyph.iter().enumerate() {
            for bit in 0..5u8 {
                if row & (1 << (4 - bit)) == 0 {
                    continue;
                }

                let x = base_x + (bit as u32 * scale) as f32 - grow;
                let y = origin_y + (row_index as u32 * scale) as f32 - grow;
                let size = scale as f32 + grow * 2.0;

                if let Some(rect) = SkiaRect::from_xywh(x, y, size, size) {
                    builder.push_rect(rect);
                }
            }
        }
    }

    builder.finish()
}

fn glyph(character: char) -> [u8; 7] {
    match character.to_ascii_uppercase() {
        'A' => [0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'B' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10001, 0b10001, 0b11110],
        'C' => [0b01110, 0b10001, 0b10000, 0b10000, 0b10000, 0b10001, 0b01110],
        'D' => [0b11110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b11110],
        'E' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b11111],
        'F' => [0b11111, 0b10000, 0b10000, 0b11110, 0b10000, 0b10000, 0b10000],
        'G' => [0b01110, 0b10001, 0b10000, 0b10111, 0b10001, 0b10001, 0b01111],
        'H' => [0b10001, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001],
        'I' => [0b01110, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        'J' => [0b00111, 0b00010, 0b00010, 0b00010, 0b00010, 0b10010, 0b01100],
        'K' => [0b10001, 0b10010, 0b10100, 0b11000, 0b10100, 0b10010, 0b10001],
        'L' => [0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b10000, 0b11111],
        'M' => [0b10001, 0b11011, 0b10101, 0b10101, 0b10001, 0b10001, 0b10001],
        'N' => [0b10001, 0b11001, 0b10101, 0b10011, 0b10001, 0b10001, 0b10001],
        'O' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'P' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10000, 0b10000, 0b10000],
        'Q' => [0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101],
        'R' => [0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001],
        'S' => [0b01111, 0b10000, 0b10000, 0b01110, 0b00001, 0b00001, 0b11110],
        'T' => [0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100],
        'U' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110],
        'V' => [0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01010, 0b00100],
        'W' => [0b10001, 0b10001, 0b10001, 0b10101, 0b10101, 0b11011, 0b10001],
        'X' => [0b10001, 0b10001, 0b01010, 0b00100, 0b01010, 0b10001, 0b10001],
        'Y' => [0b10001, 0b10001, 0b01010, 0b00100, 0b00100, 0b00100, 0b00100],
        'Z' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b10000, 0b11111],
        '0' => [0b01110, 0b10001, 0b10011, 0b10101, 0b11001, 0b10001, 0b01110],
        '1' => [0b00100, 0b01100, 0b00100, 0b00100, 0b00100, 0b00100, 0b01110],
        '2' => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b01000, 0b11111],
        '3' => [0b11110, 0b00001, 0b00001, 0b01110, 0b00001, 0b00001, 0b11110],
        '4' => [0b00010, 0b00110, 0b01010, 0b10010, 0b11111, 0b00010, 0b00010],
        '5' => [0b11111, 0b10000, 0b11110, 0b00001, 0b00001, 0b10001, 0b01110],
        '6' => [0b00110, 0b01000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110],
        '7' => [0b11111, 0b00001, 0b00010, 0b00100, 0b01000, 0b01000, 0b01000],
        '8' => [0b01110, 0b10001, 0b10001, 0b01110, 0b10001, 0b10001, 0b01110],
        '9' => [0b01110, 0b10001, 0b10001, 0b01111, 0b00001, 0b00010, 0b01100],
        '.' => [0, 0, 0, 0, 0, 0b00100, 0b00100],
        ',' => [0, 0, 0, 0, 0, 0b00100, 0b01000],
        '-' => [0, 0, 0, 0b11111, 0, 0, 0],
        '_' => [0, 0, 0, 0, 0, 0, 0b11111],
        ':' => [0, 0b00100, 0, 0, 0, 0b00100, 0],
        '/' => [0b00001, 0b00010, 0b00010, 0b00100, 0b01000, 0b01000, 0b10000],
        '(' => [0b00010, 0b00100, 0b01000, 0b01000, 0b01000, 0b00100, 0b00010],
        ')' => [0b01000, 0b00100, 0b00010, 0b00010, 0b00010, 0b00100, 0b01000],
        ' ' => [0; 7],
        _ => [0b01110, 0b10001, 0b00001, 0b00010, 0b00100, 0b00000, 0b00100],
    }
}

fn resolve_label(label: &LabelSource, attributes: &Map<String, Value>) -> Option<String> {
    match label {
        LabelSource::Literal { text } => {
            let text = text.trim();
            (!text.is_empty()).then(|| text.to_owned())
        }
        LabelSource::Property { property } => attributes.get(property).and_then(|value| match value {
            Value::String(value) => Some(value.clone()),
            Value::Number(value) => Some(value.to_string()),
            Value::Bool(value) => Some(value.to_string()),
            _ => None,
        }),
    }
}

fn filter_matches(filter: &AttributeFilter, attributes: &Map<String, Value>) -> bool {
    let Some(attribute) = attributes.get(&filter.property) else {
        return false;
    };

    match filter.value {
        FilterValue::Bool(expected) => match attribute.as_bool() {
            Some(actual) => compare_ordering(compare_bool(actual, expected), filter.operator),
            None => false,
        },
        FilterValue::Number(expected) => match attribute.as_f64() {
            Some(actual) => compare_ordering(compare_f64(actual, expected), filter.operator),
            None => false,
        },
        FilterValue::String(ref expected) => match attribute.as_str() {
            Some(actual) => compare_ordering(Some(actual.cmp(expected.as_str())), filter.operator),
            None => false,
        },
    }
}

fn compare_bool(actual: bool, expected: bool) -> Option<Ordering> {
    if actual == expected {
        Some(Ordering::Equal)
    } else {
        // Booleans only support equality; inequality is expressed by ordering
        // them false < true so `ne` still works.
        Some(actual.cmp(&expected))
    }
}

fn compare_f64(actual: f64, expected: f64) -> Option<Ordering> {
    actual.partial_cmp(&expected)
}

fn compare_ordering(ordering: Option<Ordering>, operator: FilterOperator) -> bool {
    let Some(ordering) = ordering else {
        return false;
    };

    match operator {
        FilterOperator::Eq => ordering == Ordering::Equal,
        FilterOperator::Ne => ordering != Ordering::Equal,
        FilterOperator::Lt => ordering == Ordering::Less,
        FilterOperator::Lte => ordering != Ordering::Greater,
        FilterOperator::Gt => ordering == Ordering::Greater,
        FilterOperator::Gte => ordering != Ordering::Less,
    }
}

fn representative_point(geometry: &Geometry<f64>) -> Option<(f64, f64)> {
    match geometry {
        Geometry::Point(point) => Some((point.x(), point.y())),
        Geometry::MultiPoint(points) => points.0.first().map(|point| (point.x(), point.y())),
        Geometry::Line(line) => midpoint([line.start, line.end]),
        Geometry::LineString(line) => line_midpoint(&line.0),
        Geometry::MultiLineString(lines) => lines.0.first().and_then(|line| line_midpoint(&line.0)),
        Geometry::Polygon(polygon) => polygon_centroid(polygon),
        Geometry::MultiPolygon(polygons) => polygons.0.first().and_then(polygon_centroid),
        Geometry::Rect(rect) => Some(((rect.min().x + rect.max().x) / 2.0, (rect.min().y + rect.max().y) / 2.0)),
        Geometry::Triangle(triangle) => {
            let first = triangle.v1();
            let second = triangle.v2();
            let third = triangle.v3();
            Some((
                (first.x + second.x + third.x) / 3.0,
                (first.y + second.y + third.y) / 3.0,
            ))
        }
        Geometry::GeometryCollection(collection) => collection.0.iter().find_map(representative_point),
    }
}

fn line_midpoint(coordinates: &[Coord<f64>]) -> Option<(f64, f64)> {
    if coordinates.is_empty() {
        return None;
    }

    let coordinate = coordinates[coordinates.len() / 2];
    Some((coordinate.x, coordinate.y))
}

fn midpoint(points: [Coord<f64>; 2]) -> Option<(f64, f64)> {
    Some(((points[0].x + points[1].x) / 2.0, (points[0].y + points[1].y) / 2.0))
}

fn polygon_centroid(polygon: &Polygon<f64>) -> Option<(f64, f64)> {
    ring_centroid(&polygon.exterior().0)
}

fn ring_centroid(coordinates: &[Coord<f64>]) -> Option<(f64, f64)> {
    let finite: Vec<Coord<f64>> = coordinates
        .iter()
        .copied()
        .filter(|coordinate| coordinate.x.is_finite() && coordinate.y.is_finite())
        .collect();

    if finite.is_empty() {
        return None;
    }

    if finite.len() < 3 {
        return Some(average_point(&finite));
    }

    let mut twice_area = 0.0;
    let mut centroid_x = 0.0;
    let mut centroid_y = 0.0;

    for index in 0..finite.len() {
        let current = finite[index];
        let next = finite[(index + 1) % finite.len()];
        let cross = current.x * next.y - next.x * current.y;
        twice_area += cross;
        centroid_x += (current.x + next.x) * cross;
        centroid_y += (current.y + next.y) * cross;
    }

    if twice_area.abs() < 1e-12 {
        return Some(average_point(&finite));
    }

    Some((centroid_x / (3.0 * twice_area), centroid_y / (3.0 * twice_area)))
}

fn average_point(coordinates: &[Coord<f64>]) -> (f64, f64) {
    let count = coordinates.len() as f64;
    let x = coordinates.iter().map(|coordinate| coordinate.x).sum::<f64>() / count;
    let y = coordinates.iter().map(|coordinate| coordinate.y).sum::<f64>() / count;
    (x, y)
}

fn fill_color(fill: &FillStyle) -> Color {
    with_alpha(&fill.color, fill.opacity)
}

fn stroke_color(stroke: &StrokeStyle) -> Color {
    with_alpha(&stroke.color, stroke.opacity)
}

fn with_alpha(hex: &str, opacity: f64) -> Color {
    let [red, green, blue] = parse_hex_color(hex).unwrap_or([0, 0, 0]);
    let alpha = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::from_rgba8(red, green, blue, alpha)
}

fn to_color(color: [u8; 4]) -> Color {
    Color::from_rgba8(color[0], color[1], color[2], color[3])
}

fn stroke_width(width: f64) -> Stroke {
    Stroke {
        width: width.clamp(0.01, 100.0) as f32,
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
    #[error("the scale denominator must be a finite positive number")]
    InvalidScale,
    #[error("the image could not be encoded: {0}")]
    Encode(String),
}

#[cfg(test)]
mod tests {
    use geo_types::{Coord, Geometry, LineString, MultiPoint, Point, Polygon, polygon};
    use serde_json::json;

    use super::*;
    use crate::style::builtin_style;

    fn renderer(bbox: BoundingBox) -> MapRenderer {
        MapRenderer::new(bbox, 100, 100, [255, 255, 255, 255], 10_000.0).expect("the renderer should build")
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

    fn has_color(png: &[u8], color: (u8, u8, u8)) -> bool {
        let pixmap = Pixmap::decode_png(png).expect("the PNG should decode");

        for y in 0..pixmap.height() {
            for x in 0..pixmap.width() {
                let pixel = pixmap.pixel(x, y).expect("pixel in bounds");
                if (pixel.red(), pixel.green(), pixel.blue()) == color && pixel.alpha() > 0 {
                    return true;
                }
            }
        }

        false
    }

    fn style(json: serde_json::Value) -> StyleDefinition {
        let definition: StyleDefinition = serde_json::from_value(json).expect("the style should parse");
        definition.validate().expect("the style should validate");
        definition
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

        let png = stage
            .render_geometries(&builtin_style(), &[polygon, line, point])
            .expect("the scene should render");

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
            .render_geometries(&builtin_style(), &[top_left, bottom_right])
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

        let png = stage
            .render_geometries(&builtin_style(), &[points])
            .expect("the scene should render");

        assert_ne!(pixel(&png, 20, 80), (255, 255, 255, 255));
        assert_ne!(pixel(&png, 80, 20), (255, 255, 255, 255));
    }

    #[test]
    fn renders_a_transparent_background() {
        let stage = MapRenderer::new(bbox(), 10, 10, [0, 0, 0, 0], 10_000.0).expect("the renderer should build");
        let png = stage
            .render_geometries(&builtin_style(), &[])
            .expect("the scene should render");

        assert_eq!(pixel(&png, 0, 0), (0, 0, 0, 0));
    }

    #[test]
    fn rejects_invalid_sizes_and_empty_extents() {
        assert!(matches!(
            MapRenderer::new(bbox(), 0, 10, [255, 255, 255, 255], 10_000.0),
            Err(RenderError::InvalidDimensions(_))
        ));
        assert!(matches!(
            MapRenderer::new(bbox(), MAX_DIMENSION + 1, 10, [255, 255, 255, 255], 10_000.0),
            Err(RenderError::InvalidDimensions(_))
        ));
        assert!(matches!(
            MapRenderer::new(
                BoundingBox::new(5.0, 5.0, 5.0, 9.0).expect("the bbox is valid"),
                100,
                100,
                [255, 255, 255, 255],
                10_000.0
            ),
            Err(RenderError::EmptyExtent)
        ));
        assert!(matches!(
            MapRenderer::new(bbox(), 100, 100, [255, 255, 255, 255], 0.0),
            Err(RenderError::InvalidScale)
        ));
        assert!(MapRenderer::new(bbox(), MAX_DIMENSION, MAX_DIMENSION, [255, 255, 255, 255], 10_000.0).is_ok());
    }

    #[test]
    fn skips_non_finite_coordinates() {
        let stage = renderer(bbox());
        let polygon = Geometry::Polygon(Polygon::new(
            LineString::from(vec![Coord { x: f64::NAN, y: 0.0 }, Coord { x: 1.0, y: 1.0 }]),
            vec![],
        ));

        let png = stage
            .render_geometries(&builtin_style(), &[polygon])
            .expect("the scene should render without panicking");

        assert_eq!(pixel(&png, 50, 50), (255, 255, 255, 255));
    }

    #[test]
    fn renders_point_shapes_and_opacity() {
        for (shape, expected) in [("circle", (12, 200, 44)), ("square", (12, 200, 44)), ("triangle", (12, 200, 44))] {
            let definition = style(json!({
                "rules": [{
                    "symbolizers": [{
                        "type": "point",
                        "size": 30,
                        "shape": shape,
                        "fill": { "color": "#0CC82C", "opacity": 1.0 }
                    }]
                }]
            }));
            let stage = renderer(bbox());
            let png = stage
                .render_geometries(&definition, &[point(5.0, 5.0)])
                .expect("point should render");
            assert!(has_color(&png, expected), "shape {shape} should draw its fill");
        }

        let translucent = style(json!({
            "rules": [{
                "symbolizers": [{
                    "type": "point",
                    "size": 30,
                    "shape": "square",
                    "fill": { "color": "#000000", "opacity": 0.0 }
                }]
            }]
        }));
        let stage = renderer(bbox());
        let png = stage
            .render_geometries(&translucent, &[point(5.0, 5.0)])
            .expect("point should render");
        assert_eq!(pixel(&png, 50, 50), (255, 255, 255, 255));
    }

    #[test]
    fn renders_line_and_polygon_symbolizers_with_custom_styles() {
        let stage = renderer(bbox());
        let line = Geometry::LineString(LineString::from(vec![
            Coord { x: 0.0, y: 5.0 },
            Coord { x: 10.0, y: 5.0 },
        ]));
        let line_style = style(json!({
            "rules": [{
                "symbolizers": [{ "type": "line", "stroke": { "color": "#FF8800", "width": 6, "opacity": 1.0 } }]
            }]
        }));
        let png = stage
            .render_geometries(&line_style, &[line])
            .expect("line should render");
        assert!(has_color(&png, (255, 136, 0)));

        let polygon = Geometry::Polygon(polygon![
            (x: 2.0, y: 2.0),
            (x: 8.0, y: 2.0),
            (x: 8.0, y: 8.0),
            (x: 2.0, y: 8.0),
            (x: 2.0, y: 2.0),
        ]);
        let polygon_style = style(json!({
            "rules": [{
                "symbolizers": [{
                    "type": "polygon",
                    "fill": { "color": "#0044FF", "opacity": 1.0 },
                    "stroke": { "color": "#FF0000", "opacity": 1.0, "width": 2 }
                }]
            }]
        }));
        let png = stage
            .render_geometries(&polygon_style, &[polygon])
            .expect("polygon should render");
        assert_eq!(pixel(&png, 50, 50), (0, 68, 255, 255));
        assert!(has_color(&png, (255, 0, 0)));
    }

    #[test]
    fn renders_text_labels_from_properties_with_halo() {
        let definition = style(json!({
            "rules": [{
                "symbolizers": [
                    { "type": "point", "size": 8, "fill": { "color": "#0000FF", "opacity": 1.0 } },
                    {
                        "type": "text",
                        "label": { "type": "property", "property": "name" },
                        "size": 14,
                        "fill": { "color": "#FF0000", "opacity": 1.0 },
                        "halo": { "color": "#00FF00", "opacity": 1.0, "width": 1.0 }
                    }
                ]
            }]
        }));
        let stage = renderer(bbox());
        let mut attributes = Map::new();
        attributes.insert("name".to_owned(), Value::String("A".to_owned()));
        let features = vec![RenderFeature {
            geometry: point(5.0, 5.0),
            attributes,
        }];

        let png = stage
            .render_layers(&[StyledLayer {
                style: &definition,
                features: &features,
            }])
            .expect("label should render");

        assert!(has_color(&png, (255, 0, 0)), "the glyph fill should draw");
        assert!(has_color(&png, (0, 255, 0)), "the halo should draw");
    }

    #[test]
    fn evaluates_attribute_filters_and_scale_rules() {
        let definition = style(json!({
            "rules": [
                {
                    "name": "large",
                    "filters": [
                        { "property": "population", "operator": "gte", "value": 1000 },
                        { "property": "kind", "operator": "eq", "value": "city" }
                    ],
                    "symbolizers": [{ "type": "point", "size": 20, "fill": { "color": "#FF0000", "opacity": 1.0 } }]
                },
                {
                    "name": "world",
                    "min_scale": 0,
                    "max_scale": 1000,
                    "symbolizers": [{ "type": "point", "size": 20, "fill": { "color": "#00FF00", "opacity": 1.0 } }]
                }
            ]
        }));
        let stage = renderer(bbox());
        let mut attributes = Map::new();
        attributes.insert("population".to_owned(), json!(5000));
        attributes.insert("kind".to_owned(), json!("city"));
        let matching = vec![RenderFeature {
            geometry: point(5.0, 5.0),
            attributes,
        }];

        let png = stage
            .render_layers(&[StyledLayer {
                style: &definition,
                features: &matching,
            }])
            .expect("filtered rendered");
        assert!(has_color(&png, (255, 0, 0)));

        let mut attributes = Map::new();
        attributes.insert("population".to_owned(), json!(10));
        attributes.insert("kind".to_owned(), json!("city"));
        let non_matching = vec![RenderFeature {
            geometry: point(5.0, 5.0),
            attributes,
        }];
        let png = stage
            .render_layers(&[StyledLayer {
                style: &definition,
                features: &non_matching,
            }])
            .expect("filtered rendered");
        assert!(!has_color(&png, (255, 0, 0)));

        // At this scale the large-scale rule is inactive while the world rule
        // matches every feature.
        let world_stage = MapRenderer::new(bbox(), 100, 100, [255, 255, 255, 255], 500.0).expect("valid stage");
        let png = world_stage
            .render_layers(&[StyledLayer {
                style: &definition,
                features: &non_matching,
            }])
            .expect("scale rendered");
        assert!(has_color(&png, (0, 255, 0)));
    }

    #[test]
    fn renders_layers_in_request_order() {
        let style = builtin_style();
        let geometry = Geometry::Polygon(polygon![
            (x: 2.0, y: 2.0),
            (x: 8.0, y: 2.0),
            (x: 8.0, y: 8.0),
            (x: 2.0, y: 8.0),
            (x: 2.0, y: 2.0),
        ]);
        let first = vec![RenderFeature::new(geometry.clone())];
        let second = vec![RenderFeature::new(geometry)];
        let stage = renderer(bbox());
        let png = stage
            .render_layers(&[
                StyledLayer {
                    style: &style,
                    features: &first,
                },
                StyledLayer {
                    style: &style,
                    features: &second,
                },
            ])
            .expect("layers should render");
        assert_eq!(pixel(&png, 50, 50).0, 97);
    }
}
