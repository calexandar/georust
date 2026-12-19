//! Deterministic Mapbox Vector Tile encoding.
//!
//! Geometries are supplied in the tile matrix set's native x/y CRS. They are
//! clipped to the tile bounding box and mapped into the tile's y-down integer
//! coordinate space before protobuf encoding. Feature properties are encoded
//! in sorted key order and keys and values are interned in first-seen order, so
//! repeated calls with the same input produce identical bytes regardless of
//! the JSON map implementation.

use std::collections::HashMap;

use geo_types::{Coord, Geometry, LineString, Polygon};
use georust_geometry::BoundingBox;
use serde_json::{Map, Value};

/// The default tile extent in MVT tile coordinates.
pub const DEFAULT_EXTENT: u32 = 4096;

const CLOSE_PATH: u32 = 7;
const LINE_TO: u32 = 2;
const MOVE_TO: u32 = 1;

const GEOM_TYPE_POINT: u64 = 1;
const GEOM_TYPE_LINESTRING: u64 = 2;
const GEOM_TYPE_POLYGON: u64 = 3;

/// A feature to encode into a vector tile.
#[derive(Clone, Debug)]
pub struct TileFeature {
    /// The feature's stable numeric id, encoded as the MVT feature id.
    pub id: Option<u64>,
    /// Geometry in the tile matrix set's native x/y CRS.
    pub geometry: Geometry<f64>,
    /// Attributes encoded as MVT tags.
    pub properties: Map<String, Value>,
}

/// A named layer of features for one tile.
#[derive(Clone, Debug)]
pub struct TileLayer<'a> {
    pub name: &'a str,
    pub features: &'a [TileFeature],
}

/// Encode layers into Mapbox Vector Tile protobuf bytes.
///
/// Features whose geometry does not intersect `tile_bounds`, whose geometry
/// type cannot be represented (for example a geometry collection), or which
/// have no encodable properties after clipping are skipped. Layers with no
/// encoded features are omitted.
pub fn encode_tile(layers: &[TileLayer<'_>], tile_bounds: BoundingBox, extent: u32) -> Vec<u8> {
    if extent == 0 {
        return Vec::new();
    }

    let mut tile = Vec::new();
    let context = EncodeContext {
        bounds: tile_bounds,
        extent: f64::from(extent),
    };

    for layer in layers {
        let encoded = encode_layer(layer, &context, extent);
        if !encoded.is_empty() {
            write_bytes_field(&mut tile, 3, &encoded);
        }
    }

    tile
}

struct EncodeContext {
    bounds: BoundingBox,
    extent: f64,
}

enum EncodedGeometry {
    /// One point or a multi-point geometry, flattened in input order.
    Points(Vec<(i64, i64)>),
    /// One or more clipped lines. Each inner vector is a continuous line.
    Lines(Vec<Vec<(i64, i64)>>),
    /// Exterior and interior rings of one or more polygons. Each ring is
    /// already oriented for MVT.
    Rings(Vec<Vec<(i64, i64)>>),
}

impl EncodedGeometry {
    fn geom_type(&self) -> u64 {
        match self {
            Self::Points(_) => GEOM_TYPE_POINT,
            Self::Lines(_) => GEOM_TYPE_LINESTRING,
            Self::Rings(_) => GEOM_TYPE_POLYGON,
        }
    }
}

fn encode_layer(layer: &TileLayer<'_>, context: &EncodeContext, extent: u32) -> Vec<u8> {
    let mut keys: Vec<String> = Vec::new();
    let mut values: Vec<MvtValue> = Vec::new();
    let mut key_index: HashMap<String, u32> = HashMap::new();
    let mut value_index: HashMap<MvtValue, u32> = HashMap::new();
    let mut features = Vec::new();

    for feature in layer.features {
        let Some(geometry) = encode_geometry(&feature.geometry, context) else {
            continue;
        };

        let mut tags = Vec::new();
        let mut properties = feature.properties.iter().collect::<Vec<_>>();
        properties.sort_unstable_by_key(|(key, _)| *key);
        for (key, value) in properties {
            let Some(value) = MvtValue::from_json(value) else {
                continue;
            };

            let key_idx = intern(&mut keys, &mut key_index, key.clone());
            let value_idx = intern(&mut values, &mut value_index, value.clone());

            tags.push(key_idx);
            tags.push(value_idx);
        }

        features.push(encode_feature(feature.id, &geometry, &tags));
    }

    if features.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::new();
    write_string_field(&mut out, 1, layer.name);

    for feature in &features {
        write_bytes_field(&mut out, 2, feature);
    }

    for key in &keys {
        write_string_field(&mut out, 3, key);
    }

    for value in &values {
        let encoded = value.encode();
        write_bytes_field(&mut out, 4, &encoded);
    }

    write_varint_field(&mut out, 5, u64::from(extent));
    write_varint_field(&mut out, 15, 2);

    out
}

fn intern<T: Clone + Eq + std::hash::Hash>(items: &mut Vec<T>, index: &mut HashMap<T, u32>, value: T) -> u32 {
    if let Some(existing) = index.get(&value) {
        return *existing;
    }

    let position = items.len() as u32;
    items.push(value.clone());
    index.insert(value, position);
    position
}

fn encode_geometry(geometry: &Geometry<f64>, context: &EncodeContext) -> Option<EncodedGeometry> {
    match geometry {
        Geometry::Point(point) => {
            let point = project_point(point.0, context)?;
            Some(EncodedGeometry::Points(vec![point]))
        }
        Geometry::MultiPoint(multi) => {
            let points = multi
                .0
                .iter()
                .filter_map(|point| project_point(point.0, context))
                .collect::<Vec<_>>();
            if points.is_empty() {
                None
            } else {
                Some(EncodedGeometry::Points(points))
            }
        }
        Geometry::LineString(line) => {
            let lines = clip_line(line, context);
            if lines.is_empty() {
                None
            } else {
                Some(EncodedGeometry::Lines(lines))
            }
        }
        Geometry::MultiLineString(multi) => {
            let mut lines = Vec::new();
            for line in &multi.0 {
                lines.extend(clip_line(line, context));
            }
            if lines.is_empty() {
                None
            } else {
                Some(EncodedGeometry::Lines(lines))
            }
        }
        Geometry::Polygon(polygon) => {
            let rings = clip_polygon(polygon, context);
            if rings.is_empty() {
                None
            } else {
                Some(EncodedGeometry::Rings(rings))
            }
        }
        Geometry::MultiPolygon(multi) => {
            let mut rings = Vec::new();
            for polygon in &multi.0 {
                rings.extend(clip_polygon(polygon, context));
            }
            if rings.is_empty() {
                None
            } else {
                Some(EncodedGeometry::Rings(rings))
            }
        }
        Geometry::Line(_) | Geometry::Rect(_) | Geometry::Triangle(_) | Geometry::GeometryCollection(_) => None,
    }
}

fn project_point(point: Coord<f64>, context: &EncodeContext) -> Option<(i64, i64)> {
    if !point.x.is_finite() || !point.y.is_finite() {
        return None;
    }

    let width = context.bounds.max_x - context.bounds.min_x;
    let height = context.bounds.max_y - context.bounds.min_y;

    if width <= 0.0 || height <= 0.0 {
        return None;
    }

    let x = (point.x - context.bounds.min_x) / width * context.extent;
    let y = (context.bounds.max_y - point.y) / height * context.extent;

    if !x.is_finite() || !y.is_finite() || x < 0.0 || x > context.extent || y < 0.0 || y > context.extent {
        return None;
    }

    Some((round_coord(x, context.extent), round_coord(y, context.extent)))
}

fn to_tile(point: Coord<f64>, context: &EncodeContext) -> Option<(f64, f64)> {
    if !point.x.is_finite() || !point.y.is_finite() {
        return None;
    }

    let width = context.bounds.max_x - context.bounds.min_x;
    let height = context.bounds.max_y - context.bounds.min_y;

    if width <= 0.0 || height <= 0.0 {
        return None;
    }

    let x = (point.x - context.bounds.min_x) / width * context.extent;
    let y = (context.bounds.max_y - point.y) / height * context.extent;
    Some((x, y))
}

fn round_coord(value: f64, extent: f64) -> i64 {
    value.clamp(0.0, extent).round() as i64
}

fn clip_line(line: &LineString<f64>, context: &EncodeContext) -> Vec<Vec<(i64, i64)>> {
    if line.0.len() < 2 {
        return Vec::new();
    }

    let extent = context.extent;
    let mut pieces: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut current: Option<Vec<(f64, f64)>> = None;

    for segment in line.0.windows(2) {
        let Some(start) = to_tile(segment[0], context) else {
            flush_piece(&mut current, &mut pieces);
            continue;
        };
        let Some(end) = to_tile(segment[1], context) else {
            flush_piece(&mut current, &mut pieces);
            continue;
        };

        let Some((clipped_start, clipped_end)) = liang_barsky(start, end, extent) else {
            flush_piece(&mut current, &mut pieces);
            continue;
        };

        match current.as_mut() {
            Some(piece) if points_close(piece.last().copied().unwrap_or(clipped_start), clipped_start) => {
                if !points_close(piece.last().copied().unwrap_or(clipped_end), clipped_end) {
                    piece.push(clipped_end);
                }
            }
            _ => {
                flush_piece(&mut current, &mut pieces);
                current = Some(vec![clipped_start, clipped_end]);
            }
        }
    }

    flush_piece(&mut current, &mut pieces);

    let mut encoded = Vec::new();
    for piece in pieces {
        let rounded = clean_line(
            piece
                .into_iter()
                .map(|(x, y)| (round_coord(x, extent), round_coord(y, extent)))
                .collect(),
        );
        if rounded.len() >= 2 {
            encoded.push(rounded);
        }
    }

    encoded
}

fn flush_piece(current: &mut Option<Vec<(f64, f64)>>, pieces: &mut Vec<Vec<(f64, f64)>>) {
    if let Some(piece) = current.take() {
        pieces.push(piece);
    }
}

fn points_close(a: (f64, f64), b: (f64, f64)) -> bool {
    let dx = a.0 - b.0;
    let dy = a.1 - b.1;
    dx * dx + dy * dy <= 1e-14
}

fn liang_barsky(start: (f64, f64), end: (f64, f64), extent: f64) -> Option<((f64, f64), (f64, f64))> {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let p = [-dx, dx, -dy, dy];
    let q = [start.0, extent - start.0, start.1, extent - start.1];

    let mut t0: f64 = 0.0;
    let mut t1: f64 = 1.0;

    for (p, q) in p.into_iter().zip(q) {
        if p.abs() <= f64::EPSILON {
            if q < 0.0 {
                return None;
            }
        } else {
            let r = q / p;
            if p < 0.0 {
                if r > t1 {
                    return None;
                }
                if r > t0 {
                    t0 = r;
                }
            } else {
                if r < t0 {
                    return None;
                }
                if r < t1 {
                    t1 = r;
                }
            }
        }
    }

    if t0 > t1 {
        return None;
    }

    Some((
        (start.0 + t0 * dx, start.1 + t0 * dy),
        (start.0 + t1 * dx, start.1 + t1 * dy),
    ))
}

fn clean_line(points: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    let mut cleaned: Vec<(i64, i64)> = Vec::with_capacity(points.len());
    for point in points {
        if cleaned.last().copied() != Some(point) {
            cleaned.push(point);
        }
    }
    cleaned
}

fn clip_polygon(polygon: &Polygon<f64>, context: &EncodeContext) -> Vec<Vec<(i64, i64)>> {
    let Some(exterior) = ring_to_tile(&polygon.exterior().0, context) else {
        return Vec::new();
    };
    let exterior = clip_ring(&exterior, context.extent);
    let Some(exterior) = normalize_ring(&exterior, context.extent, true) else {
        return Vec::new();
    };

    let mut encoded = vec![exterior];

    for interior in polygon.interiors() {
        let Some(hole) = ring_to_tile(&interior.0, context) else {
            continue;
        };
        let hole = clip_ring(&hole, context.extent);
        if let Some(hole) = normalize_ring(&hole, context.extent, false) {
            encoded.push(hole);
        }
    }

    encoded
}

fn ring_to_tile(ring: &[Coord<f64>], context: &EncodeContext) -> Option<Vec<(f64, f64)>> {
    let mut points = Vec::with_capacity(ring.len());
    for point in ring {
        let projected = to_tile(*point, context)?;
        if points.last().copied() != Some(projected) {
            points.push(projected);
        }
    }

    if points.len() >= 2 && points.first() == points.last() {
        points.pop();
    }

    if points.len() < 3 { None } else { Some(points) }
}

fn clip_ring(ring: &[(f64, f64)], extent: f64) -> Vec<(f64, f64)> {
    let output = clip_ring_edge(ring, |point| point.0 >= 0.0, |a, b| intersect_x(a, b, 0.0));
    let output = clip_ring_edge(&output, |point| point.0 <= extent, |a, b| intersect_x(a, b, extent));
    let output = clip_ring_edge(&output, |point| point.1 >= 0.0, |a, b| intersect_y(a, b, 0.0));
    let output = clip_ring_edge(&output, |point| point.1 <= extent, |a, b| intersect_y(a, b, extent));
    dedup_ring(&output)
}

fn clip_ring_edge(
    ring: &[(f64, f64)],
    inside: impl Fn((f64, f64)) -> bool,
    intersect: impl Fn((f64, f64), (f64, f64)) -> (f64, f64),
) -> Vec<(f64, f64)> {
    if ring.is_empty() {
        return Vec::new();
    }

    let mut output = Vec::with_capacity(ring.len() + 2);
    let mut previous = ring[ring.len() - 1];
    let mut previous_inside = inside(previous);

    for &current in ring {
        let current_inside = inside(current);
        if current_inside {
            if !previous_inside {
                output.push(intersect(previous, current));
            }
            output.push(current);
        } else if previous_inside {
            output.push(intersect(previous, current));
        }

        previous = current;
        previous_inside = current_inside;
    }

    output
}

fn intersect_x(a: (f64, f64), b: (f64, f64), x: f64) -> (f64, f64) {
    if (b.0 - a.0).abs() <= f64::EPSILON {
        (x, a.1)
    } else {
        let t = (x - a.0) / (b.0 - a.0);
        (x, a.1 + t * (b.1 - a.1))
    }
}

fn intersect_y(a: (f64, f64), b: (f64, f64), y: f64) -> (f64, f64) {
    if (b.1 - a.1).abs() <= f64::EPSILON {
        (a.0, y)
    } else {
        let t = (y - a.1) / (b.1 - a.1);
        (a.0 + t * (b.0 - a.0), y)
    }
}

fn dedup_ring(ring: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut cleaned: Vec<(f64, f64)> = Vec::with_capacity(ring.len());
    for &point in ring {
        if cleaned.last().copied() != Some(point) {
            cleaned.push(point);
        }
    }
    if cleaned.len() >= 2 && cleaned.first() == cleaned.last() {
        cleaned.pop();
    }
    cleaned
}

/// Round a ring and orient it for MVT: exterior rings are clockwise in tile
/// space (positive shoelace in y-down coordinates), interior rings are
/// counter-clockwise.
fn normalize_ring(ring: &[(f64, f64)], extent: f64, exterior: bool) -> Option<Vec<(i64, i64)>> {
    let rounded = ring
        .iter()
        .map(|&(x, y)| (round_coord(x, extent), round_coord(y, extent)))
        .collect::<Vec<_>>();
    let mut cleaned: Vec<(i64, i64)> = Vec::with_capacity(rounded.len());
    for point in rounded {
        if cleaned.last().copied() != Some(point) {
            cleaned.push(point);
        }
    }
    if cleaned.len() >= 2 && cleaned.first() == cleaned.last() {
        cleaned.pop();
    }

    if cleaned.len() < 3 {
        return None;
    }

    let area = signed_area(&cleaned);
    if area == 0 {
        return None;
    }

    let clockwise = area > 0;
    if clockwise != exterior {
        cleaned.reverse();
    }

    Some(cleaned)
}

fn signed_area(ring: &[(i64, i64)]) -> i128 {
    let mut sum: i128 = 0;
    for index in 0..ring.len() {
        let (x1, y1) = ring[index];
        let (x2, y2) = ring[(index + 1) % ring.len()];
        sum += i128::from(x1) * i128::from(y2) - i128::from(x2) * i128::from(y1);
    }
    sum
}

fn encode_feature(id: Option<u64>, geometry: &EncodedGeometry, tags: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();

    if let Some(id) = id {
        write_varint_field(&mut out, 1, id);
    }

    if !tags.is_empty() {
        write_packed_varints(&mut out, 2, tags.iter().map(|tag| u64::from(*tag)));
    }

    write_varint_field(&mut out, 3, geometry.geom_type());

    let commands = geometry_commands(geometry);
    write_packed_varints(&mut out, 4, commands.into_iter().map(u64::from));

    out
}

fn geometry_commands(geometry: &EncodedGeometry) -> Vec<u32> {
    let mut commands = Vec::new();
    let mut cursor_x: i64 = 0;
    let mut cursor_y: i64 = 0;

    match geometry {
        EncodedGeometry::Points(points) => {
            if !points.is_empty() {
                commands.push(command(MOVE_TO, points.len() as u32));
                for &(x, y) in points {
                    push_delta(&mut commands, &mut cursor_x, &mut cursor_y, x, y);
                }
            }
        }
        EncodedGeometry::Lines(lines) => {
            for line in lines {
                if line.len() < 2 {
                    continue;
                }
                commands.push(command(MOVE_TO, 1));
                push_delta(&mut commands, &mut cursor_x, &mut cursor_y, line[0].0, line[0].1);
                commands.push(command(LINE_TO, (line.len() - 1) as u32));
                for &(x, y) in &line[1..] {
                    push_delta(&mut commands, &mut cursor_x, &mut cursor_y, x, y);
                }
            }
        }
        EncodedGeometry::Rings(rings) => {
            for ring in rings {
                if ring.len() < 3 {
                    continue;
                }
                commands.push(command(MOVE_TO, 1));
                push_delta(&mut commands, &mut cursor_x, &mut cursor_y, ring[0].0, ring[0].1);
                commands.push(command(LINE_TO, (ring.len() - 1) as u32));
                for &(x, y) in &ring[1..] {
                    push_delta(&mut commands, &mut cursor_x, &mut cursor_y, x, y);
                }
                commands.push(command(CLOSE_PATH, 1));
            }
        }
    }

    commands
}

fn push_delta(commands: &mut Vec<u32>, cursor_x: &mut i64, cursor_y: &mut i64, x: i64, y: i64) {
    let dx = x - *cursor_x;
    let dy = y - *cursor_y;
    commands.push(zigzag(dx));
    commands.push(zigzag(dy));
    *cursor_x = x;
    *cursor_y = y;
}

fn command(id: u32, count: u32) -> u32 {
    (id & 0x7) | (count << 3)
}

fn zigzag(value: i64) -> u32 {
    ((value << 1) ^ (value >> 63)) as u32
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum MvtValue {
    String(String),
    Double(u64),
    Int(i64),
    Uint(u64),
    Bool(bool),
}

impl MvtValue {
    fn from_json(value: &Value) -> Option<Self> {
        match value {
            Value::String(value) => Some(Self::String(value.clone())),
            Value::Bool(value) => Some(Self::Bool(*value)),
            Value::Number(number) => {
                if let Some(value) = number.as_i64() {
                    Some(Self::Int(value))
                } else if let Some(value) = number.as_u64() {
                    Some(Self::Uint(value))
                } else {
                    number
                        .as_f64()
                        .filter(|value| value.is_finite())
                        .map(|value| Self::Double(value.to_bits()))
                }
            }
            Value::Null | Value::Array(_) | Value::Object(_) => None,
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Self::String(value) => write_string_field(&mut out, 1, value),
            Self::Double(bits) => {
                write_tag(&mut out, 3, 1);
                out.extend_from_slice(&bits.to_le_bytes());
            }
            Self::Int(value) => write_varint_field(&mut out, 4, *value as u64),
            Self::Uint(value) => write_varint_field(&mut out, 5, *value),
            Self::Bool(value) => write_varint_field(&mut out, 7, u64::from(*value)),
        }
        out
    }
}

fn write_tag(out: &mut Vec<u8>, field: u32, wire_type: u64) {
    write_varint(out, (u64::from(field) << 3) | wire_type);
}

fn write_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value & 0x7f) as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn write_varint_field(out: &mut Vec<u8>, field: u32, value: u64) {
    write_tag(out, field, 0);
    write_varint(out, value);
}

fn write_bytes_field(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
    write_tag(out, field, 2);
    write_varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

fn write_string_field(out: &mut Vec<u8>, field: u32, value: &str) {
    write_bytes_field(out, field, value.as_bytes());
}

fn write_packed_varints(out: &mut Vec<u8>, field: u32, values: impl Iterator<Item = u64>) {
    let mut payload = Vec::new();
    for value in values {
        write_varint(&mut payload, value);
    }
    write_bytes_field(out, field, &payload);
}

#[cfg(test)]
mod tests {
    use geo_types::{Coord, Geometry, MultiPoint, Point, Polygon};
    use serde_json::json;

    use super::*;

    fn bbox(min_x: f64, min_y: f64, max_x: f64, max_y: f64) -> BoundingBox {
        BoundingBox::new(min_x, min_y, max_x, max_y).expect("valid bbox")
    }

    fn feature(id: Option<u64>, geometry: Geometry<f64>, properties: Value) -> TileFeature {
        let properties = properties.as_object().cloned().unwrap_or_default();
        TileFeature {
            id,
            geometry,
            properties,
        }
    }

    /// Minimal reader for assertions on encoded bytes.
    fn read_varint(bytes: &[u8], offset: &mut usize) -> u64 {
        let mut value = 0u64;
        let mut shift = 0;
        loop {
            let byte = bytes[*offset];
            *offset += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return value;
            }
            shift += 7;
        }
    }

    fn field<'a>(bytes: &'a [u8], offset: &mut usize) -> (u64, u64, Option<&'a [u8]>) {
        let key = read_varint(bytes, offset);
        let field = key >> 3;
        let wire = key & 0x7;
        match wire {
            0 => (field, read_varint(bytes, offset), None),
            1 => {
                let value = u64::from_le_bytes(bytes[*offset..*offset + 8].try_into().unwrap());
                *offset += 8;
                (field, value, None)
            }
            2 => {
                let len = read_varint(bytes, offset) as usize;
                let slice = &bytes[*offset..*offset + len];
                *offset += len;
                (field, len as u64, Some(slice))
            }
            other => panic!("unexpected wire type {other}"),
        }
    }

    #[test]
    fn encodes_a_point_feature_to_exact_known_bytes() {
        let layers = [TileLayer {
            name: "layer",
            features: &[feature(
                Some(1),
                Geometry::Point(Point::new(0.0, 1.0)),
                json!({ "name": "a" }),
            )],
        }];

        let bytes = encode_tile(&layers, bbox(0.0, 0.0, 1.0, 1.0), 4096);

        // Tile { layer (field 3) } with Layer name, one Feature, key/value,
        // extent 4096 and version 2.
        let expected: Vec<u8> = vec![
            0x1a, 0x26, // tile.layers length 38
            0x0a, 0x05, b'l', b'a', b'y', b'e', b'r', // layer.name
            0x12, 0x0d, // layer.features[0] length 13
            0x08, 0x01, // id = 1
            0x12, 0x02, 0x00, 0x00, // tags = [0, 0]
            0x18, 0x01, // type = POINT
            0x22, 0x03, 0x09, 0x00, 0x00, // MoveTo(1), (0, 0)
            0x1a, 0x04, b'n', b'a', b'm', b'e', // keys[0]
            0x22, 0x03, 0x0a, 0x01, b'a', // values[0] = string "a"
            0x28, 0x80, 0x20, // extent = 4096
            0x78, 0x02, // version = 2
        ];

        assert_eq!(bytes, expected);
    }

    #[test]
    fn output_is_deterministic_for_repeated_calls() {
        let layers = [TileLayer {
            name: "places",
            features: &[
                feature(
                    Some(7),
                    Geometry::Point(Point::new(10.0, 20.0)),
                    json!({ "b": 2, "a": "x", "c": true }),
                ),
                feature(Some(8), Geometry::Point(Point::new(11.0, 21.0)), json!({ "a": "x" })),
            ],
        }];

        let first = encode_tile(&layers, bbox(0.0, 0.0, 100.0, 100.0), DEFAULT_EXTENT);
        let second = encode_tile(&layers, bbox(0.0, 0.0, 100.0, 100.0), DEFAULT_EXTENT);

        assert_eq!(first, second);
        assert!(!first.is_empty());
    }

    #[test]
    fn interns_repeated_keys_and_values_and_encodes_json_types() {
        let layers = [TileLayer {
            name: "mixed",
            features: &[
                feature(
                    Some(1),
                    Geometry::Point(Point::new(0.5, 0.5)),
                    json!({ "k": "v", "n": 42, "f": 1.5, "b": true, "skip": null }),
                ),
                feature(
                    None,
                    Geometry::Point(Point::new(0.5, 0.5)),
                    json!({ "k": "v", "n": 42 }),
                ),
            ],
        }];

        let bytes = encode_tile(&layers, bbox(0.0, 0.0, 1.0, 1.0), 4096);

        let mut offset = 0;
        let (tile_field, _, layer_slice) = field(&bytes, &mut offset);
        assert_eq!(tile_field, 3);
        let layer = layer_slice.expect("layer bytes");

        let mut offset = 0;
        let mut keys = Vec::new();
        let mut values = Vec::new();
        let mut feature_count = 0;
        while offset < layer.len() {
            let (field_number, value, slice) = field(layer, &mut offset);
            match field_number {
                1 => assert_eq!(slice, Some(b"mixed".as_slice())),
                2 => {
                    feature_count += 1;
                    let mut inner = 0;
                    let feature_bytes = slice.expect("feature");
                    let mut tag_values = Vec::new();
                    let mut has_id = false;
                    while inner < feature_bytes.len() {
                        let (f, inner_value, s) = field(feature_bytes, &mut inner);
                        match f {
                            1 => has_id = inner_value == 1,
                            2 => {
                                let packed = s.expect("packed tags");
                                let mut cursor = 0;
                                while cursor < packed.len() {
                                    tag_values.push(read_varint(packed, &mut cursor));
                                }
                            }
                            3 => assert_eq!(inner_value, 1),
                            4 => assert!(s.is_some()),
                            _ => {}
                        }
                    }
                    if feature_count == 1 {
                        assert!(has_id);
                        // Four encodable properties, null skipped; BTreeMap
                        // iterates keys in alphabetical order.
                        assert_eq!(tag_values, vec![0, 0, 1, 1, 2, 2, 3, 3]);
                    } else {
                        assert!(!has_id);
                        // "k" and "n" reuse the first feature's key/value
                        // indices.
                        assert_eq!(tag_values, vec![2, 2, 3, 3]);
                    }
                }
                3 => keys.push(String::from_utf8(slice.unwrap().to_vec()).unwrap()),
                4 => values.push(slice.unwrap().to_vec()),
                5 => assert_eq!(value, 4096),
                15 => assert_eq!(value, 2),
                other => panic!("unexpected layer field {other}"),
            }
        }

        assert_eq!(feature_count, 2);
        assert_eq!(
            keys,
            vec!["b".to_owned(), "f".to_owned(), "k".to_owned(), "n".to_owned()]
        );
        // true, 1.5, "v", 42: 4 distinct values, interned once each.
        assert_eq!(values.len(), 4);
        assert_eq!(values[0], vec![0x38, 0x01]);
        assert_eq!(values[1][0], 0x19); // double field 3, wire type 1
        assert_eq!(values[1][1..].len(), 8);
        assert_eq!(values[2], vec![0x0a, 0x01, b'v']);
        assert_eq!(values[3], vec![0x20, 42]);
    }

    #[test]
    fn clips_lines_to_the_tile_and_splits_reentering_lines() {
        let line = LineString::from(vec![
            Coord { x: -1.0, y: 0.5 },
            Coord { x: 0.5, y: 0.5 },
            Coord { x: 2.0, y: 0.5 },
        ]);

        let layers = [TileLayer {
            name: "roads",
            features: &[feature(None, Geometry::LineString(line), json!({}))],
        }];

        let bytes = encode_tile(&layers, bbox(0.0, 0.0, 1.0, 1.0), 100);
        assert!(!bytes.is_empty());

        // Decode geometry command stream from the feature.
        let commands = extract_geometry(&bytes);
        // MoveTo(1), (0, 50), LineTo(2), (50, 0), (50, 0): the two visible
        // segments join into one continuous line across x=50.
        assert_eq!(commands, vec![9, 0, 100, 18, 100, 0, 100, 0]);
    }

    #[test]
    fn clips_and_orients_polygon_rings_for_mvt() {
        // A square larger than the tile, given counter-clockwise in x/y.
        let polygon = Polygon::new(
            LineString::from(vec![
                Coord { x: -1.0, y: -1.0 },
                Coord { x: 2.0, y: -1.0 },
                Coord { x: 2.0, y: 2.0 },
                Coord { x: -1.0, y: 2.0 },
                Coord { x: -1.0, y: -1.0 },
            ]),
            vec![],
        );

        let layers = [TileLayer {
            name: "areas",
            features: &[feature(None, Geometry::Polygon(polygon), json!({}))],
        }];

        let bytes = encode_tile(&layers, bbox(0.0, 0.0, 1.0, 1.0), 100);
        let commands = extract_geometry(&bytes);

        // MoveTo(1), LineTo(3), ClosePath(1)
        assert_eq!(commands[0], 9);
        assert_eq!(commands[3], 26);
        assert_eq!(*commands.last().unwrap(), 15);

        let vertices = polygon_vertices(&commands);
        assert_eq!(vertices.len(), 4);

        // Decode the four integer vertices and verify positive shoelace area in
        // y-down tile coordinates (clockwise on screen).
        let area: i64 = (0..vertices.len())
            .map(|i| {
                let (x1, y1) = vertices[i];
                let (x2, y2) = vertices[(i + 1) % vertices.len()];
                x1 * y2 - x2 * y1
            })
            .sum();
        assert!(area > 0, "exterior ring should have positive area, got {area}");
    }

    #[test]
    fn skips_unrepresentable_empty_layers_and_off_tile_features() {
        let collection = Geometry::GeometryCollection(geo_types::GeometryCollection::new_from(vec![Geometry::Point(
            Point::new(0.5, 0.5),
        )]));
        let layers = [
            TileLayer {
                name: "empty",
                features: &[],
            },
            TileLayer {
                name: "skipped",
                features: &[
                    feature(None, collection, json!({})),
                    feature(None, Geometry::Point(Point::new(5.0, 5.0)), json!({})),
                ],
            },
        ];

        assert!(encode_tile(&layers, bbox(0.0, 0.0, 1.0, 1.0), 4096).is_empty());
    }

    #[test]
    fn encodes_multipoint_as_one_moveto_command() {
        let points = MultiPoint::new(vec![Point::new(0.0, 1.0), Point::new(1.0, 0.0)]);
        let layers = [TileLayer {
            name: "points",
            features: &[feature(None, Geometry::MultiPoint(points), json!({}))],
        }];

        let bytes = encode_tile(&layers, bbox(0.0, 0.0, 1.0, 1.0), 100);
        let commands = extract_geometry(&bytes);
        // MoveTo(2) = (2 << 3) | 1 = 17, then two points.
        assert_eq!(commands[0], 17);
        assert_eq!(commands.len(), 5);
    }

    fn extract_geometry(tile: &[u8]) -> Vec<u32> {
        let mut offset = 0;
        let (_, _, layer) = field(tile, &mut offset);
        let layer = layer.expect("layer");
        let mut offset = 0;
        while offset < layer.len() {
            let (field_number, _, slice) = field(layer, &mut offset);
            if field_number != 2 {
                continue;
            }
            let feature = slice.expect("feature");
            let mut inner = 0;
            while inner < feature.len() {
                let (feature_field, _, value) = field(feature, &mut inner);
                if feature_field == 4 {
                    let packed = value.expect("geometry");
                    let mut cursor = 0;
                    let mut commands = Vec::new();
                    while cursor < packed.len() {
                        commands.push(read_varint(packed, &mut cursor) as u32);
                    }
                    return commands;
                }
            }
        }
        panic!("no geometry found");
    }

    fn polygon_vertices(commands: &[u32]) -> Vec<(i64, i64)> {
        let mut cursor_x = 0i64;
        let mut cursor_y = 0i64;
        let mut vertices = Vec::new();
        let mut index = 0;
        while index < commands.len() {
            let command = commands[index];
            index += 1;
            let id = command & 0x7;
            let count = (command >> 3) as usize;
            match id {
                1 | 2 => {
                    for _ in 0..count {
                        cursor_x += unzigzag(commands[index]);
                        cursor_y += unzigzag(commands[index + 1]);
                        index += 2;
                        vertices.push((cursor_x, cursor_y));
                    }
                }
                7 => {}
                other => panic!("unexpected command {other}"),
            }
        }
        vertices
    }

    fn unzigzag(value: u32) -> i64 {
        i64::from((value >> 1) as i32) ^ -i64::from((value & 1) as i32)
    }
}
