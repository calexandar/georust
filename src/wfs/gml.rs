//! GML 3.2.1 geometry serialization and the bounded GML geometry subset used
//! by WFS transactions.
//!
//! Output coordinates are already in the requested CRS's authority axis order;
//! input coordinates are converted from authority order into engine x/y order
//! before they reach PostGIS.

use std::fmt::Write;

use geo_types::{
    Coord, Geometry, GeometryCollection, LineString, MultiLineString, MultiPoint, MultiPolygon, Point, Polygon,
};
use georust_geometry::{Crs, validate};

use crate::models::Layer;

use super::error::{WfsError, escape_xml};
use super::xml::XmlElement;

pub const WFS_NS: &str = "http://www.opengis.net/wfs/2.0";
pub const GML_NS: &str = "http://www.opengis.net/gml/3.2";
pub const FES_NS: &str = "http://www.opengis.net/fes/2.0";
pub const OWS_NS: &str = "http://www.opengis.net/ows/1.1";
pub const GEORUST_NS: &str = "http://georust.local/wfs";

pub fn feature_type_local(layer: &Layer) -> String {
    format!("layer_{}", layer.public_id.simple())
}

pub fn feature_type_qname(layer: &Layer) -> String {
    format!("georust:{}", feature_type_local(layer))
}

/// Whether a requested feature type name refers to this layer's advertised
/// QName, local feature type name, layer name, or public id.
pub fn matches_feature_type_name(name: &str, layer: &Layer) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }

    let local = trimmed.rsplit(':').next().unwrap_or(trimmed).trim();
    let local_feature_type = feature_type_local(layer);

    local == local_feature_type
        || trimmed == layer.name
        || local == layer.name
        || trimmed == layer.public_id.to_string()
        || local == layer.public_id.simple().to_string()
}

/// A geometry parsed from GML together with the CRS declared on the geometry.
pub struct ParsedGmlGeometry {
    pub geometry: Geometry<f64>,
    pub crs: Crs,
}

/// Write the GML 3.2.1 representation of one geometry.
pub fn write_geometry(xml: &mut String, geometry: &Geometry<f64>, srs_name: &str, id_base: &str, indent: &str) {
    let mut counter = 0usize;
    write_geometry_element(xml, geometry, srs_name, id_base, &mut counter, indent);
}

fn next_geometry_id(id_base: &str, counter: &mut usize) -> String {
    let id = format!("{id_base}-{counter}");
    *counter += 1;
    id
}

fn write_geometry_element(
    xml: &mut String,
    geometry: &Geometry<f64>,
    srs_name: &str,
    id_base: &str,
    counter: &mut usize,
    indent: &str,
) {
    let id = next_geometry_id(id_base, counter);

    match geometry {
        Geometry::Point(point) => {
            let _ = writeln!(
                xml,
                "{indent}<gml:Point gml:id=\"{}\" srsName=\"{}\">",
                escape_xml(&id),
                escape_xml(srs_name)
            );
            let _ = writeln!(
                xml,
                "{indent}  <gml:pos>{}</gml:pos>",
                coordinate_pair(point.0)
            );
            let _ = writeln!(xml, "{indent}</gml:Point>");
        }
        Geometry::Line(line) => {
            let line_string = LineString::new(vec![line.start, line.end]);
            write_line_string_element(xml, &line_string, srs_name, &id, indent);
        }
        Geometry::LineString(line_string) => {
            write_line_string_element(xml, line_string, srs_name, &id, indent);
        }
        Geometry::Polygon(polygon) => {
            write_polygon_element(xml, polygon, srs_name, &id, indent);
        }
        Geometry::MultiPoint(multi_point) => {
            let _ = writeln!(
                xml,
                "{indent}<gml:MultiPoint gml:id=\"{}\" srsName=\"{}\">",
                escape_xml(&id),
                escape_xml(srs_name)
            );
            for point in &multi_point.0 {
                let _ = writeln!(xml, "{indent}  <gml:pointMember>");
                write_geometry_element(
                    xml,
                    &Geometry::Point(*point),
                    srs_name,
                    id_base,
                    counter,
                    &format!("{indent}    "),
                );
                let _ = writeln!(xml, "{indent}  </gml:pointMember>");
            }
            let _ = writeln!(xml, "{indent}</gml:MultiPoint>");
        }
        Geometry::MultiLineString(multi_line) => {
            let _ = writeln!(
                xml,
                "{indent}<gml:MultiLineString gml:id=\"{}\" srsName=\"{}\">",
                escape_xml(&id),
                escape_xml(srs_name)
            );
            for line in &multi_line.0 {
                let _ = writeln!(xml, "{indent}  <gml:lineStringMember>");
                write_geometry_element(
                    xml,
                    &Geometry::LineString(line.clone()),
                    srs_name,
                    id_base,
                    counter,
                    &format!("{indent}    "),
                );
                let _ = writeln!(xml, "{indent}  </gml:lineStringMember>");
            }
            let _ = writeln!(xml, "{indent}</gml:MultiLineString>");
        }
        Geometry::MultiPolygon(multi_polygon) => {
            let _ = writeln!(
                xml,
                "{indent}<gml:MultiPolygon gml:id=\"{}\" srsName=\"{}\">",
                escape_xml(&id),
                escape_xml(srs_name)
            );
            for polygon in &multi_polygon.0 {
                let _ = writeln!(xml, "{indent}  <gml:polygonMember>");
                write_geometry_element(
                    xml,
                    &Geometry::Polygon(polygon.clone()),
                    srs_name,
                    id_base,
                    counter,
                    &format!("{indent}    "),
                );
                let _ = writeln!(xml, "{indent}  </gml:polygonMember>");
            }
            let _ = writeln!(xml, "{indent}</gml:MultiPolygon>");
        }
        Geometry::GeometryCollection(collection) => {
            let _ = writeln!(
                xml,
                "{indent}<gml:MultiGeometry gml:id=\"{}\" srsName=\"{}\">",
                escape_xml(&id),
                escape_xml(srs_name)
            );
            for member in &collection.0 {
                let _ = writeln!(xml, "{indent}  <gml:geometryMember>");
                write_geometry_element(
                    xml,
                    member,
                    srs_name,
                    id_base,
                    counter,
                    &format!("{indent}    "),
                );
                let _ = writeln!(xml, "{indent}  </gml:geometryMember>");
            }
            let _ = writeln!(xml, "{indent}</gml:MultiGeometry>");
        }
        Geometry::Rect(rect) => {
            let min = rect.min();
            let max = rect.max();
            let ring = LineString::new(vec![
                min,
                Coord { x: max.x, y: min.y },
                max,
                Coord { x: min.x, y: max.y },
                min,
            ]);
            let polygon = Polygon::new(ring, Vec::new());
            write_polygon_element(xml, &polygon, srs_name, &id, indent);
        }
        Geometry::Triangle(triangle) => {
            let v1 = triangle.v1();
            let v2 = triangle.v2();
            let v3 = triangle.v3();
            let ring = LineString::new(vec![v1, v2, v3, v1]);
            let polygon = Polygon::new(ring, Vec::new());
            write_polygon_element(xml, &polygon, srs_name, &id, indent);
        }
    }
}

fn write_line_string_element(
    xml: &mut String,
    line: &LineString<f64>,
    srs_name: &str,
    id: &str,
    indent: &str,
) {
    let _ = writeln!(
        xml,
        "{indent}<gml:LineString gml:id=\"{}\" srsName=\"{}\">",
        escape_xml(id),
        escape_xml(srs_name)
    );
    let _ = writeln!(
        xml,
        "{indent}  <gml:posList>{}</gml:posList>",
        coordinate_list(&line.0)
    );
    let _ = writeln!(xml, "{indent}</gml:LineString>");
}

fn write_polygon_element(xml: &mut String, polygon: &Polygon<f64>, srs_name: &str, id: &str, indent: &str) {
    let _ = writeln!(
        xml,
        "{indent}<gml:Polygon gml:id=\"{}\" srsName=\"{}\">",
        escape_xml(id),
        escape_xml(srs_name)
    );
    let _ = writeln!(xml, "{indent}  <gml:exterior>");
    write_ring(xml, polygon.exterior(), &format!("{indent}    "));
    let _ = writeln!(xml, "{indent}  </gml:exterior>");

    for interior in polygon.interiors() {
        let _ = writeln!(xml, "{indent}  <gml:interior>");
        write_ring(xml, interior, &format!("{indent}    "));
        let _ = writeln!(xml, "{indent}  </gml:interior>");
    }

    let _ = writeln!(xml, "{indent}</gml:Polygon>");
}

fn write_ring(xml: &mut String, ring: &LineString<f64>, indent: &str) {
    let _ = writeln!(xml, "{indent}<gml:LinearRing>");
    let _ = writeln!(
        xml,
        "{indent}  <gml:posList>{}</gml:posList>",
        coordinate_list(&ring.0)
    );
    let _ = writeln!(xml, "{indent}</gml:LinearRing>");
}

fn coordinate_pair(coord: Coord<f64>) -> String {
    format!("{} {}", coord.x, coord.y)
}

fn coordinate_list(coords: &[Coord<f64>]) -> String {
    let mut list = String::new();
    for (index, coord) in coords.iter().enumerate() {
        if index > 0 {
            list.push(' ');
        }
        let _ = write!(list, "{} {}", coord.x, coord.y);
    }
    list
}

/// Parse a GML geometry into engine x/y coordinates and its declared CRS.
pub fn parse_gml_geometry(element: &XmlElement, default_crs: Crs) -> Result<ParsedGmlGeometry, WfsError> {
    let crs = match element.attribute("srsName") {
        Some(value) if !value.trim().is_empty() => Crs::parse(value).map_err(|_| {
            invalid_transaction(format!(
                "The geometry srsName `{value}` is not supported; use CRS84, EPSG:4326, or EPSG:3857."
            ))
        })?,
        _ => default_crs,
    };

    let geometry = parse_geometry_element(element, crs)?;

    validate(&geometry).map_err(|error| {
        invalid_transaction(format!(
            "The transaction geometry is not a valid OGC Simple Feature geometry: {error}."
        ))
    })?;

    Ok(ParsedGmlGeometry { geometry, crs })
}

fn parse_geometry_element(element: &XmlElement, crs: Crs) -> Result<Geometry<f64>, WfsError> {
    match element.name.as_str() {
        "Point" => Ok(Geometry::Point(parse_point(element, crs)?)),
        "LineString" => Ok(Geometry::LineString(parse_line_string(element, crs)?)),
        "Polygon" => Ok(Geometry::Polygon(parse_polygon(element, crs)?)),
        "MultiPoint" => Ok(Geometry::MultiPoint(parse_multi_point(element, crs)?)),
        "MultiLineString" => Ok(Geometry::MultiLineString(parse_multi_line_string(element, crs)?)),
        "MultiPolygon" => Ok(Geometry::MultiPolygon(parse_multi_polygon(element, crs)?)),
        "MultiGeometry" | "GeometryCollection" => {
            let mut members = Vec::new();
            for child in &element.children {
                match child.name.as_str() {
                    "geometryMember" => {
                        let member = child
                            .children
                            .first()
                            .ok_or_else(|| invalid_transaction("A `<gml:geometryMember>` is empty."))?;
                        members.push(parse_nested_geometry(member, crs)?);
                    }
                    "geometryMembers" => {
                        for member in &child.children {
                            members.push(parse_nested_geometry(member, crs)?);
                        }
                    }
                    "Point" | "LineString" | "Polygon" | "MultiPoint" | "MultiLineString" | "MultiPolygon"
                    | "MultiGeometry" | "GeometryCollection" | "Envelope" | "Box" => {
                        members.push(parse_geometry_element(child, resolve_nested_crs(child, crs)?)?);
                    }
                    other => {
                        return Err(invalid_transaction(format!(
                            "The GML geometry member `<{other}>` is not supported."
                        )));
                    }
                }
            }
            Ok(Geometry::GeometryCollection(GeometryCollection::new_from(members)))
        }
        "Envelope" | "Box" => Ok(Geometry::Polygon(parse_envelope(element, crs)?)),
        other => Err(invalid_transaction(format!(
            "The GML geometry type `<{other}>` is not supported."
        ))),
    }
}

fn parse_nested_geometry(element: &XmlElement, default_crs: Crs) -> Result<Geometry<f64>, WfsError> {
    let crs = resolve_nested_crs(element, default_crs)?;
    parse_geometry_element(element, crs)
}

fn resolve_nested_crs(element: &XmlElement, default_crs: Crs) -> Result<Crs, WfsError> {
    match element.attribute("srsName") {
        Some(value) if !value.trim().is_empty() => Crs::parse(value).map_err(|_| {
            invalid_transaction(format!(
                "The geometry srsName `{value}` is not supported; use CRS84, EPSG:4326, or EPSG:3857."
            ))
        }),
        _ => Ok(default_crs),
    }
}

fn parse_point(element: &XmlElement, crs: Crs) -> Result<Point<f64>, WfsError> {
    check_dimension(element)?;
    if let Some(pos) = element.child("pos") {
        let values = parse_numbers(pos.text_trimmed(), "Point coordinates")?;
        require_pair(&values, "Point")?;
        let (x, y) = crs.to_xy(values[0], values[1]);
        return Ok(Point::new(x, y));
    }
    if let Some(coordinates) = element.child("coordinates") {
        let values = parse_numbers(coordinates.text_trimmed(), "Point coordinates")?;
        require_pair(&values, "Point")?;
        let (x, y) = crs.to_xy(values[0], values[1]);
        return Ok(Point::new(x, y));
    }
    if let Some(coordinates) = element.child("coord") {
        return parse_coord_element(coordinates, crs);
    }

    Err(invalid_transaction("A GML `<Point>` requires a `<pos>` or `<coordinates>`."))
}

fn parse_coord_element(element: &XmlElement, crs: Crs) -> Result<Point<f64>, WfsError> {
    let x = element
        .child("X")
        .map(|value| value.text_trimmed().parse::<f64>())
        .transpose()
        .map_err(|_| invalid_transaction("The GML `<coord>` X value is not a number."))?
        .ok_or_else(|| invalid_transaction("The GML `<coord>` requires an `<X>`."))?;
    let y = element
        .child("Y")
        .map(|value| value.text_trimmed().parse::<f64>())
        .transpose()
        .map_err(|_| invalid_transaction("The GML `<coord>` Y value is not a number."))?
        .ok_or_else(|| invalid_transaction("The GML `<coord>` requires a `<Y>`."))?;

    if !x.is_finite() || !y.is_finite() {
        return Err(invalid_transaction("GML coordinates must be finite numbers."));
    }

    let (x, y) = crs.to_xy(x, y);
    Ok(Point::new(x, y))
}

fn parse_line_string(element: &XmlElement, crs: Crs) -> Result<LineString<f64>, WfsError> {
    check_dimension(element)?;
    let coords = parse_coord_sequence(element, crs)?;

    if coords.len() < 2 {
        return Err(invalid_transaction(
            "A GML `<LineString>` requires at least two positions.",
        ));
    }

    Ok(LineString::new(coords))
}

fn parse_polygon(element: &XmlElement, crs: Crs) -> Result<Polygon<f64>, WfsError> {
    check_dimension(element)?;
    let exterior = element
        .child("exterior")
        .ok_or_else(|| invalid_transaction("A GML `<Polygon>` requires an `<exterior>` ring."))?;
    let exterior_ring = polygon_ring(exterior, crs)?;

    let mut interiors = Vec::new();
    for interior in element.children_named("interior") {
        interiors.push(polygon_ring(interior, crs)?);
    }

    Ok(Polygon::new(exterior_ring, interiors))
}

fn polygon_ring(wrapper: &XmlElement, crs: Crs) -> Result<LineString<f64>, WfsError> {
    let ring = wrapper
        .child("LinearRing")
        .ok_or_else(|| invalid_transaction("A GML polygon ring requires a `<LinearRing>`."))?;
    let coords = parse_coord_sequence(ring, crs)?;

    if coords.len() < 4 {
        return Err(invalid_transaction(
            "A GML `<LinearRing>` requires at least four positions.",
        ));
    }

    if coords.first() != coords.last() {
        return Err(invalid_transaction(
            "The first and last positions of a GML `<LinearRing>` must match.",
        ));
    }

    Ok(LineString::new(coords))
}

fn parse_multi_point(element: &XmlElement, crs: Crs) -> Result<MultiPoint<f64>, WfsError> {
    let mut points = Vec::new();
    for child in &element.children {
        match child.name.as_str() {
            "pointMember" => {
                let member = child
                    .children
                    .first()
                    .ok_or_else(|| invalid_transaction("A `<gml:pointMember>` is empty."))?;
                let member_crs = resolve_nested_crs(member, crs)?;
                if member.name != "Point" {
                    return Err(invalid_transaction(
                        "A `<gml:pointMember>` must contain a `<gml:Point>`.",
                    ));
                }
                points.push(parse_point(member, member_crs)?);
            }
            "pointMembers" => {
                for member in &child.children {
                    let member_crs = resolve_nested_crs(member, crs)?;
                    if member.name != "Point" {
                        return Err(invalid_transaction(
                            "`<gml:pointMembers>` may only contain `<gml:Point>` elements.",
                        ));
                    }
                    points.push(parse_point(member, member_crs)?);
                }
            }
            "Point" => {
                let member_crs = resolve_nested_crs(child, crs)?;
                points.push(parse_point(child, member_crs)?);
            }
            other => {
                return Err(invalid_transaction(format!(
                    "The `<gml:MultiPoint>` child `<{other}>` is not supported."
                )));
            }
        }
    }
    Ok(MultiPoint(points))
}

fn parse_multi_line_string(element: &XmlElement, crs: Crs) -> Result<MultiLineString<f64>, WfsError> {
    let mut lines = Vec::new();
    for child in &element.children {
        match child.name.as_str() {
            "lineStringMember" => {
                let member = child
                    .children
                    .first()
                    .ok_or_else(|| invalid_transaction("A `<gml:lineStringMember>` is empty."))?;
                let member_crs = resolve_nested_crs(member, crs)?;
                if member.name != "LineString" {
                    return Err(invalid_transaction(
                        "A `<gml:lineStringMember>` must contain a `<gml:LineString>`.",
                    ));
                }
                lines.push(parse_line_string(member, member_crs)?);
            }
            "LineString" => {
                let member_crs = resolve_nested_crs(child, crs)?;
                lines.push(parse_line_string(child, member_crs)?);
            }
            other => {
                return Err(invalid_transaction(format!(
                    "The `<gml:MultiLineString>` child `<{other}>` is not supported."
                )));
            }
        }
    }
    Ok(MultiLineString(lines))
}

fn parse_multi_polygon(element: &XmlElement, crs: Crs) -> Result<MultiPolygon<f64>, WfsError> {
    let mut polygons = Vec::new();
    for child in &element.children {
        match child.name.as_str() {
            "polygonMember" => {
                let member = child
                    .children
                    .first()
                    .ok_or_else(|| invalid_transaction("A `<gml:polygonMember>` is empty."))?;
                let member_crs = resolve_nested_crs(member, crs)?;
                if member.name != "Polygon" {
                    return Err(invalid_transaction(
                        "A `<gml:polygonMember>` must contain a `<gml:Polygon>`.",
                    ));
                }
                polygons.push(parse_polygon(member, member_crs)?);
            }
            "Polygon" => {
                let member_crs = resolve_nested_crs(child, crs)?;
                polygons.push(parse_polygon(child, member_crs)?);
            }
            other => {
                return Err(invalid_transaction(format!(
                    "The `<gml:MultiPolygon>` child `<{other}>` is not supported."
                )));
            }
        }
    }
    Ok(MultiPolygon(polygons))
}

fn parse_envelope(element: &XmlElement, crs: Crs) -> Result<Polygon<f64>, WfsError> {
    let (min_x, min_y, max_x, max_y) = if let (Some(lower), Some(upper)) =
        (element.child("lowerCorner"), element.child("upperCorner"))
    {
        let lower_values = parse_numbers(lower.text_trimmed(), "Envelope lower corner")?;
        let upper_values = parse_numbers(upper.text_trimmed(), "Envelope upper corner")?;
        require_pair(&lower_values, "Envelope lower corner")?;
        require_pair(&upper_values, "Envelope upper corner")?;
        let (min_x, min_y) = crs.to_xy(lower_values[0], lower_values[1]);
        let (max_x, max_y) = crs.to_xy(upper_values[0], upper_values[1]);
        (min_x, min_y, max_x, max_y)
    } else if let Some(coordinates) = element.child("coordinates") {
        let values = parse_numbers(coordinates.text_trimmed(), "Envelope coordinates")?;
        if values.len() != 4 {
            return Err(invalid_transaction(
                "A GML Envelope `<coordinates>` requires four numbers.",
            ));
        }
        let (min_x, min_y) = crs.to_xy(values[0], values[1]);
        let (max_x, max_y) = crs.to_xy(values[2], values[3]);
        (min_x, min_y, max_x, max_y)
    } else {
        return Err(invalid_transaction(
            "A GML Envelope requires lowerCorner/upperCorner or coordinates.",
        ));
    };

    if min_x > max_x || min_y > max_y {
        return Err(invalid_transaction(
            "The GML Envelope minimums must not exceed its maximums.",
        ));
    }

    let ring = LineString::new(vec![
        Coord { x: min_x, y: min_y },
        Coord { x: max_x, y: min_y },
        Coord { x: max_x, y: max_y },
        Coord { x: min_x, y: max_y },
        Coord { x: min_x, y: min_y },
    ]);
    Ok(Polygon::new(ring, Vec::new()))
}

fn parse_coord_sequence(element: &XmlElement, crs: Crs) -> Result<Vec<Coord<f64>>, WfsError> {
    if let Some(pos_list) = element.child("posList") {
        let values = parse_numbers(pos_list.text_trimmed(), "posList")?;
        return coords_from_flat(values, crs);
    }

    if let Some(coordinates) = element.child("coordinates") {
        let values = parse_numbers(coordinates.text_trimmed(), "coordinates")?;
        return coords_from_flat(values, crs);
    }

    let positions: Vec<&XmlElement> = element.children_named("pos").collect();
    if !positions.is_empty() {
        let mut coords = Vec::with_capacity(positions.len());
        for position in positions {
            let values = parse_numbers(position.text_trimmed(), "pos")?;
            require_pair(&values, "GML position")?;
            let (x, y) = crs.to_xy(values[0], values[1]);
            coords.push(Coord { x, y });
        }
        return Ok(coords);
    }

    Err(invalid_transaction(
        "The GML coordinate sequence requires a `<posList>`, `<coordinates>`, or `<pos>` children.",
    ))
}

fn coords_from_flat(values: Vec<f64>, crs: Crs) -> Result<Vec<Coord<f64>>, WfsError> {
    if values.len() < 2 || !values.len().is_multiple_of(2) {
        return Err(invalid_transaction(
            "A GML coordinate sequence must contain pairs of finite numbers.",
        ));
    }

    let mut coords = Vec::with_capacity(values.len() / 2);
    for pair in values.chunks_exact(2) {
        let (x, y) = crs.to_xy(pair[0], pair[1]);
        coords.push(Coord { x, y });
    }
    Ok(coords)
}

fn parse_numbers(value: &str, description: &str) -> Result<Vec<f64>, WfsError> {
    if value.trim().is_empty() {
        return Err(invalid_transaction(format!("The {description} are empty.")));
    }

    let numbers = value
        .split(|character: char| character.is_whitespace() || character == ',')
        .filter(|part| !part.is_empty())
        .map(|part| {
            part.parse::<f64>().ok().filter(|number| number.is_finite()).ok_or_else(|| {
                invalid_transaction(format!("The {description} contain `{part}`, which is not a finite number."))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(numbers)
}

fn require_pair(values: &[f64], description: &str) -> Result<(), WfsError> {
    if values.len() == 2 {
        Ok(())
    } else {
        Err(invalid_transaction(format!(
            "The {description} requires exactly two coordinates; 3D coordinates are not supported."
        )))
    }
}

fn check_dimension(element: &XmlElement) -> Result<(), WfsError> {
    if let Some(dimension) = element.attribute("srsDimension") {
        let dimension = dimension.trim();
        if !dimension.is_empty() && dimension != "2" {
            return Err(invalid_transaction(
                "Only two-dimensional GML geometries are supported.",
            ));
        }
    }
    Ok(())
}

fn invalid_transaction(message: impl Into<String>) -> WfsError {
    WfsError::invalid("TRANSACTION", message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wfs::xml::parse_xml;

    #[test]
    fn parses_points_in_authority_order_and_converts_to_xy() {
        let xml = r#"<gml:Point xmlns:gml="http://www.opengis.net/gml/3.2" srsName="EPSG:4326"><gml:pos>48.8566 2.3522</gml:pos></gml:Point>"#;
        let root = parse_xml(xml).unwrap();
        let parsed = parse_gml_geometry(&root, Crs::Crs84).unwrap();

        assert_eq!(parsed.crs, Crs::Epsg4326);
        let Geometry::Point(point) = parsed.geometry else {
            panic!("expected a point");
        };
        assert!((point.x() - 2.3522).abs() < 1e-9);
        assert!((point.y() - 48.8566).abs() < 1e-9);
    }

    #[test]
    fn parses_polygon_and_envelope() {
        let polygon = r#"<gml:Polygon xmlns:gml="http://www.opengis.net/gml/3.2"><gml:exterior><gml:LinearRing><gml:posList>0 0 1 0 1 1 0 0</gml:posList></gml:LinearRing></gml:exterior></gml:Polygon>"#;
        let root = parse_xml(polygon).unwrap();
        assert!(matches!(parse_gml_geometry(&root, Crs::Crs84).unwrap().geometry, Geometry::Polygon(_)));

        let envelope = r#"<gml:Envelope xmlns:gml="http://www.opengis.net/gml/3.2"><gml:lowerCorner>2 48</gml:lowerCorner><gml:upperCorner>3 49</gml:upperCorner></gml:Envelope>"#;
        let root = parse_xml(envelope).unwrap();
        assert!(matches!(parse_gml_geometry(&root, Crs::Crs84).unwrap().geometry, Geometry::Polygon(_)));
    }

    #[test]
    fn rejects_unsupported_geometry_and_bad_coordinates() {
        let xml = r#"<gml:Curve xmlns:gml="http://www.opengis.net/gml/3.2"/>"#;
        let root = parse_xml(xml).unwrap();
        assert!(parse_gml_geometry(&root, Crs::Crs84).is_err());

        let xml = r#"<gml:Point xmlns:gml="http://www.opengis.net/gml/3.2"><gml:pos>NaN 2</gml:pos></gml:Point>"#;
        let root = parse_xml(xml).unwrap();
        assert!(parse_gml_geometry(&root, Crs::Crs84).is_err());
    }
}
