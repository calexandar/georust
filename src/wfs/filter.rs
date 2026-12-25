//! Safe compilation of OGC Filter XML and CQL2 text into the PostGIS filter
//! tree. Every attribute reference is validated against the exposed feature
//! source and every value is later bound as a SQL parameter.

use georust_geometry::{BoundingBox, Crs, FilterOperator, FilterValue, Transformer};
use georust_postgis::{FeatureFilter, FeatureSource};

use crate::models::Layer;

use super::error::WfsError;
use super::xml::{XmlElement, parse_xml};

/// A filter supplied with a WFS request, in any of the supported encodings.
#[derive(Clone, Debug, PartialEq)]
pub enum FilterInput {
    /// OGC Filter 2.0 XML from the FILTER KVP parameter.
    OgcXml(String),
    /// A parsed `<Filter>` element from an XML request body.
    OgcElement(XmlElement),
    /// CQL2 text from CQL_FILTER or CQL2_FILTER.
    Cql {
        locator: &'static str,
        value: String,
    },
    /// A CRS84 bounding box from the BBOX KVP parameter.
    Bbox(BoundingBox),
}

/// Validate and compile a request filter against an exposed feature source.
pub fn compile_filter(
    input: &FilterInput,
    layer: &Layer,
    source: &FeatureSource,
) -> Result<FeatureFilter, WfsError> {
    let _ = layer;

    match input {
        FilterInput::OgcXml(xml) => parse_ogc_filter(xml, source),
        FilterInput::OgcElement(element) => parse_ogc_filter_element(element, source),
        FilterInput::Cql { locator, value } => parse_cql_filter(value, source, locator),
        FilterInput::Bbox(bbox) => Ok(FeatureFilter::Bbox(*bbox)),
    }
}

const MAX_FILTER_DEPTH: usize = 64;
const MAX_CQL_BYTES: usize = 64 * 1024;
const MAX_CQL_VALUES: usize = 500;

/// Parse an OGC Filter 2.0 (FES) XML document.
pub fn parse_ogc_filter(xml: &str, source: &FeatureSource) -> Result<FeatureFilter, WfsError> {
    if xml.len() > MAX_CQL_BYTES {
        return Err(WfsError::invalid(
            "FILTER",
            format!("The FILTER value exceeds the {MAX_CQL_BYTES}-byte limit."),
        ));
    }

    let root = parse_xml(xml).map_err(|error| WfsError::invalid("FILTER", error.message))?;
    parse_ogc_filter_element(&root, source)
}

/// Parse a parsed `<Filter>` element, as received in an XML request body.
pub fn parse_ogc_filter_element(root: &XmlElement, source: &FeatureSource) -> Result<FeatureFilter, WfsError> {
    if root.name != "Filter" {
        return Err(invalid_filter(format!(
            "The filter root element must be `<Filter>`, found `<{}>`.",
            root.name
        )));
    }

    if root.children.len() != 1 {
        return Err(invalid_filter(
            "The `<Filter>` element must contain exactly one predicate.",
        ));
    }

    parse_predicate(&root.children[0], source, 0)
}

fn parse_predicate(
    element: &XmlElement,
    source: &FeatureSource,
    depth: usize,
) -> Result<FeatureFilter, WfsError> {
    if depth > MAX_FILTER_DEPTH {
        return Err(invalid_filter("The filter nesting depth is too large."));
    }

    match element.name.as_str() {
        "And" | "Or" => {
            if element.children.len() < 2 {
                return Err(invalid_filter(format!(
                    "`<{}>` requires at least two child predicates.",
                    element.name
                )));
            }
            let filters = element
                .children
                .iter()
                .map(|child| parse_predicate(child, source, depth + 1))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(if element.name == "And" {
                FeatureFilter::And(filters)
            } else {
                FeatureFilter::Or(filters)
            })
        }
        "Not" => {
            if element.children.len() != 1 {
                return Err(invalid_filter("`<Not>` requires exactly one child predicate."));
            }
            Ok(FeatureFilter::Not(Box::new(parse_predicate(
                &element.children[0],
                source,
                depth + 1,
            )?)))
        }
        "PropertyIsNull" | "PropertyIsNil" => {
            if element.children.len() != 1 {
                return Err(invalid_filter(format!(
                    "`<{}>` requires exactly one property reference.",
                    element.name
                )));
            }
            let property = parse_property_reference(&element.children[0])?;
            validate_property(source, &property)?;
            Ok(FeatureFilter::IsNull { property })
        }
        "PropertyIsNotNull" => {
            if element.children.len() != 1 {
                return Err(invalid_filter(
                    "`<PropertyIsNotNull>` requires exactly one property reference.",
                ));
            }
            let property = parse_property_reference(&element.children[0])?;
            validate_property(source, &property)?;
            Ok(FeatureFilter::IsNotNull { property })
        }
        "PropertyIsEqualTo"
        | "PropertyIsNotEqualTo"
        | "PropertyIsLessThan"
        | "PropertyIsLessThanOrEqualTo"
        | "PropertyIsGreaterThan"
        | "PropertyIsGreaterThanOrEqualTo" => parse_comparison(element, source),
        "BBOX" => parse_bbox_filter(element, source),
        "Intersects" | "Within" | "Contains" => parse_spatial_filter(element, source),
        other => Err(invalid_filter(format!(
            "The filter operator `{other}` is not supported."
        ))),
    }
}

fn parse_comparison(element: &XmlElement, source: &FeatureSource) -> Result<FeatureFilter, WfsError> {
    if element.children.len() != 2 {
        return Err(invalid_filter(format!(
            "`<{}>` requires one property reference and one literal.",
            element.name
        )));
    }

    let (property, literal) = if element.children[0].name == "Literal" {
        (&element.children[1], &element.children[0])
    } else {
        (&element.children[0], &element.children[1])
    };
    let property = parse_property_reference(property)?;
    validate_property(source, &property)?;
    let value = parse_xml_literal(literal)?;
    let operator = match element.name.as_str() {
        "PropertyIsEqualTo" => FilterOperator::Eq,
        "PropertyIsNotEqualTo" => FilterOperator::Ne,
        "PropertyIsLessThan" => FilterOperator::Lt,
        "PropertyIsLessThanOrEqualTo" => FilterOperator::Lte,
        "PropertyIsGreaterThan" => FilterOperator::Gt,
        "PropertyIsGreaterThanOrEqualTo" => FilterOperator::Gte,
        _ => unreachable!("caller matches comparison operators"),
    };

    Ok(FeatureFilter::Compare {
        property,
        operator,
        value,
    })
}

fn parse_xml_literal(element: &XmlElement) -> Result<FilterValue, WfsError> {
    if element.name != "Literal" {
        return Err(invalid_filter(format!(
            "Expected `<Literal>`, found `<{}>`.",
            element.name
        )));
    }

    if !element.children.is_empty() {
        return Err(invalid_filter("`<Literal>` must contain only text."));
    }

    let raw = element.text.as_str();
    let trimmed = raw.trim();
    let declared = element
        .attribute("type")
        .unwrap_or("")
        .rsplit([':', '#'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();

    let value = match declared.as_str() {
        "string" | "token" | "normalizedstring" => FilterValue::String(raw.to_owned()),
        "boolean" => FilterValue::Bool(parse_bool(trimmed)?),
        "integer" | "int" | "long" | "short" | "nonnegativeinteger" | "positiveinteger" => {
            let number = trimmed
                .parse::<i64>()
                .map_err(|_| invalid_filter(format!("`{raw}` is not an integer literal.")))?;
            FilterValue::Number(number as f64)
        }
        "double" | "float" | "decimal" => {
            let number = parse_finite_number(trimmed)?;
            FilterValue::Number(number)
        }
        "" => infer_literal(raw),
        _ => return Err(invalid_filter(format!("The literal type `{declared}` is not supported."))),
    };

    Ok(value)
}

fn infer_literal(raw: &str) -> FilterValue {
    let trimmed = raw.trim();

    if trimmed.eq_ignore_ascii_case("true") {
        return FilterValue::Bool(true);
    }
    if trimmed.eq_ignore_ascii_case("false") {
        return FilterValue::Bool(false);
    }
    if let Ok(number) = trimmed.parse::<f64>()
        && number.is_finite()
    {
        return FilterValue::Number(number);
    }

    FilterValue::String(raw.to_owned())
}

fn parse_bool(value: &str) -> Result<bool, WfsError> {
    if value.eq_ignore_ascii_case("true") || value == "1" {
        Ok(true)
    } else if value.eq_ignore_ascii_case("false") || value == "0" {
        Ok(false)
    } else {
        Err(invalid_filter(format!("`{value}` is not a boolean literal.")))
    }
}

fn parse_finite_number(value: &str) -> Result<f64, WfsError> {
    let number = value
        .parse::<f64>()
        .map_err(|_| invalid_filter(format!("`{value}` is not a numeric literal.")))?;

    if number.is_finite() {
        Ok(number)
    } else {
        Err(invalid_filter("Filter numbers must be finite."))
    }
}

fn parse_bbox_filter(element: &XmlElement, source: &FeatureSource) -> Result<FeatureFilter, WfsError> {
    let mut property = None;
    let mut geometry = None;

    for child in &element.children {
        if matches!(child.name.as_str(), "ValueReference" | "PropertyName") {
            if property.is_some() {
                return Err(invalid_filter("`<BBOX>` contains more than one property reference."));
            }
            property = Some(parse_property_reference(child)?);
        } else if geometry.is_none() {
            geometry = Some(child);
        } else {
            return Err(invalid_filter("`<BBOX>` contains an unexpected child element."));
        }
    }

    if let Some(property) = &property {
        validate_geometry_property(source, property)?;
    }

    let geometry = geometry.ok_or_else(|| invalid_filter("`<BBOX>` requires a GML envelope."))?;
    let bbox = parse_gml_envelope(geometry, Crs::Crs84)?;
    Ok(FeatureFilter::Bbox(bbox))
}

fn parse_spatial_filter(element: &XmlElement, source: &FeatureSource) -> Result<FeatureFilter, WfsError> {
    if element.children.len() != 2 {
        return Err(invalid_filter(format!(
            "`<{}>` requires a property reference and a GML envelope.",
            element.name
        )));
    }

    let (property_element, geometry) = if matches!(
        element.children[0].name.as_str(),
        "ValueReference" | "PropertyName"
    ) {
        (&element.children[0], &element.children[1])
    } else {
        (&element.children[1], &element.children[0])
    };

    let property = parse_property_reference(property_element)?;
    validate_geometry_property(source, &property)?;
    let bbox = parse_gml_envelope(geometry, Crs::Crs84)?;
    Ok(FeatureFilter::Bbox(bbox))
}

fn parse_gml_envelope(element: &XmlElement, default_crs: Crs) -> Result<BoundingBox, WfsError> {
    match element.name.as_str() {
        "Envelope" | "Box" => {}
        other => {
            return Err(invalid_filter(format!(
                "Geometry element `<{other}>` is not supported; use a GML Envelope or Box."
            )));
        }
    }

    let crs = match element.attribute("srsName") {
        Some(value) if !value.trim().is_empty() => Crs::parse(value)
            .map_err(|_| invalid_filter(format!("The geometry srsName `{value}` is not supported.")))?,
        _ => default_crs,
    };

    let (min_x, min_y, max_x, max_y) = if let (Some(lower), Some(upper)) =
        (element.child("lowerCorner"), element.child("upperCorner"))
    {
        let (first_x, first_y) = parse_corner(lower.text_trimmed(), crs)?;
        let (second_x, second_y) = parse_corner(upper.text_trimmed(), crs)?;
        (first_x, first_y, second_x, second_y)
    } else if let Some(coordinates) = element.child("coordinates") {
        let values = parse_number_list(coordinates.text_trimmed())?;
        if values.len() != 4 {
            return Err(invalid_filter(
                "GML `<coordinates>` must contain four envelope numbers.",
            ));
        }
        let (min_x, min_y) = crs.to_xy(values[0], values[1]);
        let (max_x, max_y) = crs.to_xy(values[2], values[3]);
        (min_x, min_y, max_x, max_y)
    } else {
        return Err(invalid_filter(
            "A GML envelope requires lowerCorner/upperCorner or coordinates.",
        ));
    };

    let bbox = BoundingBox::new(min_x, min_y, max_x, max_y)
        .map_err(|error| invalid_filter(format!("The filter bounding box is invalid: {error}.")))?;

    if crs == Crs::Crs84 {
        Ok(bbox)
    } else {
        Transformer::new(crs, Crs::Crs84)
            .map_err(|error| invalid_filter(format!("The filter bounding box CRS is unusable: {error}.")))?
            .transform_bounding_box(&bbox)
            .map_err(|error| invalid_filter(format!("The filter bounding box could not be transformed: {error}.")))
    }
}

fn parse_corner(value: &str, crs: Crs) -> Result<(f64, f64), WfsError> {
    let values = parse_number_list(value)?;
    if values.len() != 2 {
        return Err(invalid_filter(
            "A GML envelope corner must contain two numbers.",
        ));
    }
    Ok(crs.to_xy(values[0], values[1]))
}

fn parse_number_list(value: &str) -> Result<Vec<f64>, WfsError> {
    let values = value
        .split(|character: char| character.is_whitespace() || character == ',')
        .filter(|part| !part.is_empty())
        .map(|part| parse_finite_number(part))
        .collect::<Result<Vec<_>, _>>()?;

    if values.is_empty() {
        return Err(invalid_filter("Expected numbers in the filter geometry."));
    }

    Ok(values)
}

fn parse_property_reference(element: &XmlElement) -> Result<String, WfsError> {
    if !matches!(element.name.as_str(), "ValueReference" | "PropertyName") {
        return Err(invalid_filter(format!(
            "Expected a property reference, found `<{}>`.",
            element.name
        )));
    }
    if !element.children.is_empty() {
        return Err(invalid_filter("A property reference must contain only text."));
    }

    normalize_property_reference(element.text_trimmed())
}

fn normalize_property_reference(raw: &str) -> Result<String, WfsError> {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_prefix("./").unwrap_or(trimmed);

    if trimmed.is_empty() || trimmed.contains('/') {
        return Err(invalid_filter(format!(
            "The property reference `{raw}` is not supported; use a simple property name."
        )));
    }

    let name = trimmed
        .rsplit_once(':')
        .map_or(trimmed, |(_, local)| local)
        .trim();

    if name.is_empty() {
        return Err(invalid_filter(format!("The property reference `{raw}` is empty.")));
    }

    Ok(name.to_owned())
}

fn validate_property(source: &FeatureSource, property: &str) -> Result<(), WfsError> {
    if source.has_property(property) {
        Ok(())
    } else {
        Err(invalid_filter(format!(
            "The filter property `{property}` is not exposed by this feature type."
        )))
    }
}

fn validate_geometry_property(source: &FeatureSource, property: &str) -> Result<(), WfsError> {
    if property == source.geometry_column() {
        Ok(())
    } else {
        Err(invalid_filter(format!(
            "The spatial filter property `{property}` must reference the geometry property `{}`.",
            source.geometry_column()
        )))
    }
}

fn invalid_filter(message: impl Into<String>) -> WfsError {
    WfsError::invalid("FILTER", message)
}

/// Parse a CQL2 text expression (`CQL_FILTER` or `CQL2_FILTER`).
pub fn parse_cql_filter(value: &str, source: &FeatureSource, locator: &str) -> Result<FeatureFilter, WfsError> {
    if value.len() > MAX_CQL_BYTES {
        return Err(WfsError::invalid(
            locator,
            format!("The {locator} value exceeds the {MAX_CQL_BYTES}-byte limit."),
        ));
    }

    let tokens = tokenize_cql(value, locator)?;
    let mut parser = CqlParser {
        tokens,
        position: 0,
        source,
        locator,
        values: 0,
    };
    let filter = parser.parse_or(0)?;

    if parser.peek() != &Token::Eof {
        return Err(parser.error("Unexpected tokens after the CQL2 expression."));
    }

    Ok(filter)
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    String(String),
    Number(f64),
    LParen,
    RParen,
    Comma,
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
    Eof,
}

fn tokenize_cql(value: &str, locator: &str) -> Result<Vec<Token>, WfsError> {
    let bytes = value.as_bytes();
    let mut index = 0;
    let mut tokens = Vec::new();

    while index < bytes.len() {
        let byte = bytes[index];

        if byte.is_ascii_whitespace() {
            index += 1;
            continue;
        }

        match byte {
            b'(' => {
                tokens.push(Token::LParen);
                index += 1;
            }
            b')' => {
                tokens.push(Token::RParen);
                index += 1;
            }
            b',' => {
                tokens.push(Token::Comma);
                index += 1;
            }
            b'=' => {
                tokens.push(Token::Eq);
                index += 1;
            }
            b'<' => {
                if bytes.get(index + 1) == Some(&b'=') {
                    tokens.push(Token::Lte);
                    index += 2;
                } else if bytes.get(index + 1) == Some(&b'>') {
                    tokens.push(Token::Ne);
                    index += 2;
                } else {
                    tokens.push(Token::Lt);
                    index += 1;
                }
            }
            b'>' => {
                if bytes.get(index + 1) == Some(&b'=') {
                    tokens.push(Token::Gte);
                    index += 2;
                } else {
                    tokens.push(Token::Gt);
                    index += 1;
                }
            }
            b'!' if bytes.get(index + 1) == Some(&b'=') => {
                tokens.push(Token::Ne);
                index += 2;
            }
            b'\'' => {
                let (decoded, next) = read_quoted(value, index + 1, '\'', locator)?;
                tokens.push(Token::String(decoded));
                index = next;
            }
            b'"' => {
                let (decoded, next) = read_quoted(value, index + 1, '"', locator)?;
                if decoded.is_empty() {
                    return Err(WfsError::invalid(locator, "A quoted CQL2 identifier is empty."));
                }
                tokens.push(Token::Ident(decoded));
                index = next;
            }
            b'-' | b'+' | b'0'..=b'9' => {
                let start = index;
                index += 1;
                while index < bytes.len()
                    && (bytes[index].is_ascii_digit()
                        || matches!(bytes[index], b'.' | b'e' | b'E' | b'+' | b'-'))
                {
                    if matches!(bytes[index], b'+' | b'-')
                        && !matches!(bytes[index - 1], b'e' | b'E')
                    {
                        break;
                    }
                    index += 1;
                }
                let number = value[start..index]
                    .parse::<f64>()
                    .ok()
                    .filter(|number| number.is_finite())
                    .ok_or_else(|| WfsError::invalid(locator, format!("`{}` is not a number.", &value[start..index])))?;
                tokens.push(Token::Number(number));
            }
            _ if byte.is_ascii_alphabetic() || byte == b'_' => {
                let start = index;
                index += 1;
                while index < bytes.len()
                    && (bytes[index].is_ascii_alphanumeric() || matches!(bytes[index], b'_' | b'.'))
                {
                    index += 1;
                }
                tokens.push(Token::Ident(value[start..index].to_owned()));
            }
            _ => {
                return Err(WfsError::invalid(
                    locator,
                    format!("Unexpected character `{}` in the CQL2 expression.", byte as char),
                ));
            }
        }
    }

    tokens.push(Token::Eof);
    Ok(tokens)
}

fn read_quoted(value: &str, start: usize, quote: char, locator: &str) -> Result<(String, usize), WfsError> {
    let mut decoded = String::new();
    let mut chars = value[start..].char_indices();

    while let Some((offset, character)) = chars.next() {
        if character == quote {
            if let Some((next_offset, next_character)) = chars.next() {
                if next_character == quote {
                    decoded.push(quote);
                    continue;
                }
                return Ok((decoded, start + next_offset));
            }
            return Ok((decoded, value.len()));
        }
        decoded.push(character);
        let _ = offset;
    }

    Err(WfsError::invalid(locator, "Unterminated quoted value in the CQL2 expression."))
}

struct CqlParser<'a> {
    tokens: Vec<Token>,
    position: usize,
    source: &'a FeatureSource,
    locator: &'static str,
    values: usize,
}

impl<'a> CqlParser<'a> {
    fn peek(&self) -> &Token {
        &self.tokens[self.position]
    }

    fn next(&mut self) -> Token {
        let token = self.tokens[self.position].clone();
        if self.position + 1 < self.tokens.len() {
            self.position += 1;
        }
        token
    }

    fn error(&self, message: impl Into<String>) -> WfsError {
        WfsError::invalid(self.locator, message)
    }

    fn is_keyword(&self, keyword: &str) -> bool {
        matches!(self.peek(), Token::Ident(value) if value.eq_ignore_ascii_case(keyword))
    }

    fn eat_keyword(&mut self, keyword: &str) -> bool {
        if self.is_keyword(keyword) {
            self.next();
            true
        } else {
            false
        }
    }

    fn expect_keyword(&mut self, keyword: &str) -> Result<(), WfsError> {
        if self.eat_keyword(keyword) {
            Ok(())
        } else {
            Err(self.error(format!("Expected `{keyword}` in the CQL2 expression.")))
        }
    }

    fn expect(&mut self, token: Token, description: &str) -> Result<(), WfsError> {
        if self.peek() == &token {
            self.next();
            Ok(())
        } else {
            Err(self.error(format!("Expected {description} in the CQL2 expression.")))
        }
    }

    fn parse_or(&mut self, depth: usize) -> Result<FeatureFilter, WfsError> {
        if depth > MAX_FILTER_DEPTH {
            return Err(self.error("The filter nesting depth is too large."));
        }
        let first = self.parse_and(depth)?;
        let mut filters = vec![first];

        while self.eat_keyword("OR") {
            filters.push(self.parse_and(depth)?);
        }

        Ok(if filters.len() == 1 {
            filters.pop().expect("one filter is present")
        } else {
            FeatureFilter::Or(filters)
        })
    }

    fn parse_and(&mut self, depth: usize) -> Result<FeatureFilter, WfsError> {
        let first = self.parse_not(depth)?;
        let mut filters = vec![first];

        while self.eat_keyword("AND") {
            filters.push(self.parse_not(depth)?);
        }

        Ok(if filters.len() == 1 {
            filters.pop().expect("one filter is present")
        } else {
            FeatureFilter::And(filters)
        })
    }

    fn parse_not(&mut self, depth: usize) -> Result<FeatureFilter, WfsError> {
        if self.eat_keyword("NOT") {
            if depth >= MAX_FILTER_DEPTH {
                return Err(self.error("The filter nesting depth is too large."));
            }
            Ok(FeatureFilter::Not(Box::new(self.parse_not(depth + 1)?)))
        } else {
            self.parse_primary(depth)
        }
    }

    fn parse_primary(&mut self, depth: usize) -> Result<FeatureFilter, WfsError> {
        if self.peek() == &Token::LParen {
            self.next();
            if depth >= MAX_FILTER_DEPTH {
                return Err(self.error("The filter nesting depth is too large."));
            }
            let filter = self.parse_or(depth + 1)?;
            self.expect(Token::RParen, "`)`")?;
            return Ok(filter);
        }

        if self.eat_keyword("INCLUDE") {
            self.ensure_value_limit()?;
            return Ok(FeatureFilter::Include);
        }
        if self.eat_keyword("EXCLUDE") {
            self.ensure_value_limit()?;
            return Ok(FeatureFilter::Exclude);
        }

        if self.is_keyword("S_INTERSECTS") {
            return self.parse_cql_intersects();
        }
        if self.is_keyword("BBOX") {
            return self.parse_cql_bbox_function();
        }

        let property = self.parse_property()?;

        if self.eat_keyword("IS") {
            let negated = self.eat_keyword("NOT");
            self.expect_keyword("NULL")?;
            return Ok(if negated {
                FeatureFilter::IsNotNull { property }
            } else {
                FeatureFilter::IsNull { property }
            });
        }

        let (is_in, negated_in) = if self.eat_keyword("NOT") {
            if !self.is_keyword("IN") {
                return Err(self.error("Expected `IN` or `NULL` after `IS`/`NOT`."));
            }
            self.next();
            (true, true)
        } else if self.eat_keyword("IN") {
            (true, false)
        } else {
            (false, false)
        };

        if is_in {
            return self.parse_in_list(property, negated_in);
        }

        let operator = match self.next() {
            Token::Eq => FilterOperator::Eq,
            Token::Ne => FilterOperator::Ne,
            Token::Lt => FilterOperator::Lt,
            Token::Lte => FilterOperator::Lte,
            Token::Gt => FilterOperator::Gt,
            Token::Gte => FilterOperator::Gte,
            _ => return Err(self.error("Expected a comparison operator in the CQL2 expression.")),
        };
        let value = self.parse_literal()?;
        self.ensure_value_limit()?;

        Ok(FeatureFilter::Compare {
            property,
            operator,
            value,
        })
    }

    fn parse_in_list(&mut self, property: String, negated: bool) -> Result<FeatureFilter, WfsError> {
        self.expect(Token::LParen, "`(` after `IN`")?;
        let mut filters = Vec::new();

        loop {
            let value = self.parse_literal()?;
            self.ensure_value_limit()?;
            filters.push(FeatureFilter::Compare {
                property: property.clone(),
                operator: FilterOperator::Eq,
                value,
            });

            if self.peek() == &Token::Comma {
                self.next();
                continue;
            }
            break;
        }

        self.expect(Token::RParen, "`)` after the IN list")?;
        if filters.is_empty() {
            return Err(self.error("The IN list must contain at least one value."));
        }

        let filter = FeatureFilter::Or(filters);
        Ok(if negated {
            FeatureFilter::Not(Box::new(filter))
        } else {
            filter
        })
    }

    fn parse_cql_intersects(&mut self) -> Result<FeatureFilter, WfsError> {
        self.next();
        self.expect(Token::LParen, "`(` after `S_INTERSECTS`")?;
        let property = self.parse_property()?;
        self.validate_geometry_property(&property)?;
        self.expect(Token::Comma, "`,` in `S_INTERSECTS`")?;

        if !self.eat_keyword("BBOX") {
            return Err(self.error("`S_INTERSECTS` supports only a `BBOX(...)` geometry literal."));
        }
        self.expect(Token::LParen, "`(` after `BBOX`")?;
        let bbox = self.parse_four_numbers()?;
        self.expect(Token::RParen, "`)` after the BBOX literal")?;
        self.expect(Token::RParen, "`)` after `S_INTERSECTS`")?;
        Ok(FeatureFilter::Bbox(bbox))
    }

    fn parse_cql_bbox_function(&mut self) -> Result<FeatureFilter, WfsError> {
        self.next();
        self.expect(Token::LParen, "`(` after `BBOX`")?;
        let property = self.parse_property()?;
        self.validate_geometry_property(&property)?;
        self.expect(Token::Comma, "`,` in `BBOX`")?;
        let bbox = self.parse_four_numbers()?;
        self.expect(Token::RParen, "`)` after `BBOX`")?;
        Ok(FeatureFilter::Bbox(bbox))
    }

    fn parse_four_numbers(&mut self) -> Result<BoundingBox, WfsError> {
        let mut values = Vec::with_capacity(4);
        for index in 0..4 {
            if index > 0 {
                self.expect(Token::Comma, "`,` between BBOX numbers")?;
            }
            match self.next() {
                Token::Number(number) => values.push(number),
                _ => return Err(self.error("The BBOX literal must contain four numbers.")),
            }
        }
        BoundingBox::new(values[0], values[1], values[2], values[3])
            .map_err(|error| self.error(format!("The BBOX literal is invalid: {error}.")))
    }

    fn parse_property(&mut self) -> Result<String, WfsError> {
        let property = match self.next() {
            Token::Ident(value) => value,
            _ => return Err(self.error("Expected a property name in the CQL2 expression.")),
        };
        let name = normalize_property_reference(&property).map_err(|error| self.error(error.message))?;
        validate_property(self.source, &name).map_err(|error| self.error(error.message))?;
        Ok(name)
    }

    fn validate_geometry_property(&self, property: &str) -> Result<(), WfsError> {
        validate_geometry_property(self.source, property).map_err(|error| self.error(error.message))
    }

    fn parse_literal(&mut self) -> Result<FilterValue, WfsError> {
        match self.next() {
            Token::String(value) => Ok(FilterValue::String(value)),
            Token::Number(value) => Ok(FilterValue::Number(value)),
            Token::Ident(value) if value.eq_ignore_ascii_case("true") => Ok(FilterValue::Bool(true)),
            Token::Ident(value) if value.eq_ignore_ascii_case("false") => Ok(FilterValue::Bool(false)),
            _ => Err(self.error("Expected a string, number, or boolean literal in the CQL2 expression.")),
        }
    }

    fn ensure_value_limit(&mut self) -> Result<(), WfsError> {
        self.values += 1;
        if self.values > MAX_CQL_VALUES {
            Err(self.error(format!("The CQL2 filter may contain at most {MAX_CQL_VALUES} values.")))
        } else {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source() -> FeatureSource {
        FeatureSource::new("public", "places", "geom", "id", &["name".to_owned(), "population".to_owned()], 4326)
            .unwrap()
    }

    #[test]
    fn compiles_ogc_comparisons_and_boolean_logic() {
        let xml = r#"<fes:Filter xmlns:fes="http://www.opengis.net/fes/2.0">
          <fes:And>
            <fes:PropertyIsEqualTo>
              <fes:ValueReference>name</fes:ValueReference>
              <fes:Literal>Paris</fes:Literal>
            </fes:PropertyIsEqualTo>
            <fes:PropertyIsGreaterThan>
              <fes:ValueReference>population</fes:ValueReference>
              <fes:Literal type="xsd:integer">1000</fes:Literal>
            </fes:PropertyIsGreaterThan>
          </fes:And>
        </fes:Filter>"#;

        let filter = parse_ogc_filter(xml, &source()).unwrap();
        let FeatureFilter::And(children) = filter else {
            panic!("expected an And filter");
        };
        assert_eq!(children.len(), 2);
    }

    #[test]
    fn rejects_unknown_properties_and_functions() {
        let unknown = r#"<Filter><PropertyIsEqualTo><ValueReference>secret</ValueReference><Literal>x</Literal></PropertyIsEqualTo></Filter>"#;
        assert!(parse_ogc_filter(unknown, &source()).is_err());

        let unsupported = r#"<Filter><SortBy/></Filter>"#;
        assert!(parse_ogc_filter(unsupported, &source()).is_err());
    }

    #[test]
    fn compiles_cql2_comparisons_in_null_and_bbox() {
        let filter = parse_cql_filter(
            "name = 'Paris' AND population IS NOT NULL AND (population >= 10 OR INCLUDE)",
            &source(),
            "CQL_FILTER",
        )
        .unwrap();
        let FeatureFilter::And(children) = filter else {
            panic!("expected an And filter");
        };
        assert_eq!(children.len(), 3);

        let bbox = parse_cql_filter(
            "S_INTERSECTS(geom, BBOX(2, 48, 3, 49))",
            &source(),
            "CQL2_FILTER",
        )
        .unwrap();
        assert!(matches!(bbox, FeatureFilter::Bbox(_)));
    }

    #[test]
    fn compiles_cql_in_list_and_quoted_literals() {
        let filter = parse_cql_filter("name IN ('A''B', 'C')", &source(), "CQL_FILTER").unwrap();
        let FeatureFilter::Or(values) = filter else {
            panic!("expected an Or filter");
        };
        assert_eq!(values.len(), 2);
    }
}
