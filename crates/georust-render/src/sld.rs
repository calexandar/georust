//! A practical subset of OGC Styled Layer Descriptor 1.0 that maps one-to-one
//! to the canonical style definition.
//!
//! Supported: one layer, one style, one feature-type style, rules with names,
//! scale denominators, an AND-only attribute filter, and point (mark), line,
//! polygon, and text symbolizers. Unsupported elements and properties are
//! rejected with an explicit error rather than ignored.

use std::fmt::Write;

use crate::style::{
    AttributeFilter, FilterOperator, FilterValue, FillStyle, HaloStyle, LabelSource, PointShape, StrokeStyle,
    StyleDefinition, StyleRule, Symbolizer,
};

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SldError {
    #[error("invalid SLD XML: {0}")]
    Xml(String),
    #[error("unsupported SLD element or property: {0}")]
    Unsupported(String),
    #[error("invalid SLD value: {0}")]
    Invalid(String),
}

/// Parse the supported SLD subset into a validated canonical style.
pub fn import_sld(xml: &str) -> Result<StyleDefinition, SldError> {
    let root = parse_tree(xml)?;

    if root.name != "StyledLayerDescriptor" {
        return Err(SldError::Unsupported(format!(
            "root element `{}` (expected StyledLayerDescriptor)",
            root.name
        )));
    }

    let layer = one_child(&root, &["UserLayer", "NamedLayer"], "StyledLayerDescriptor")?;
    let style_name = if layer.name == "UserLayer" { "UserStyle" } else { "NamedStyle" };
    let style = one_child(layer, &[style_name], &layer.name)?;
    let feature_type_style = one_child(style, &["FeatureTypeStyle"], style_name)?;

    let mut rules = Vec::new();

    for child in &feature_type_style.children {
        match child.name.as_str() {
            "Rule" => rules.push(parse_rule(child)?),
            "Name" | "Title" | "Abstract" => {}
            other => return Err(unsupported_element(other)),
        }
    }

    if rules.is_empty() {
        return Err(SldError::Invalid(
            "FeatureTypeStyle must contain at least one Rule".to_owned(),
        ));
    }

    let definition = StyleDefinition { rules };
    definition.validate().map_err(SldError::Invalid)?;

    Ok(definition)
}

/// Serialize a validated canonical style as SLD 1.0.
pub fn export_sld(definition: &StyleDefinition) -> Result<String, SldError> {
    definition.validate().map_err(SldError::Invalid)?;

    let mut xml = String::with_capacity(2048);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<StyledLayerDescriptor version=\"1.0.0\" \
         xmlns=\"http://www.opengis.net/sld\" \
         xmlns:ogc=\"http://www.opengis.net/ogc\">\n",
    );
    xml.push_str("  <UserLayer>\n");
    xml.push_str("    <UserStyle>\n");
    xml.push_str("      <FeatureTypeStyle>\n");

    for rule in &definition.rules {
        write_rule(&mut xml, rule);
    }

    xml.push_str("      </FeatureTypeStyle>\n");
    xml.push_str("    </UserStyle>\n");
    xml.push_str("  </UserLayer>\n");
    xml.push_str("</StyledLayerDescriptor>\n");

    Ok(xml)
}

fn parse_rule(element: &Element) -> Result<StyleRule, SldError> {
    ensure_no_text(element)?;
    let mut name = None;
    let mut min_scale = None;
    let mut max_scale = None;
    let mut filters = Vec::new();
    let mut symbolizers = Vec::new();

    for child in &element.children {
        match child.name.as_str() {
            "Name" => {
                if name.is_some() {
                    return Err(SldError::Invalid("Rule contains more than one Name".to_owned()));
                }
                name = Some(child.text().trim().to_owned());
            }
            "Title" | "Abstract" => {}
            "MinScaleDenominator" => {
                if min_scale.is_some() {
                    return Err(SldError::Invalid(
                        "Rule contains more than one MinScaleDenominator".to_owned(),
                    ));
                }
                min_scale = Some(parse_number(child, "MinScaleDenominator")?);
            }
            "MaxScaleDenominator" => {
                if max_scale.is_some() {
                    return Err(SldError::Invalid(
                        "Rule contains more than one MaxScaleDenominator".to_owned(),
                    ));
                }
                max_scale = Some(parse_number(child, "MaxScaleDenominator")?);
            }
            "Filter" => {
                if !filters.is_empty() {
                    return Err(SldError::Invalid("Rule contains more than one Filter".to_owned()));
                }
                collect_filters(child, &mut filters)?;
            }
            "PointSymbolizer" => symbolizers.push(parse_point_symbolizer(child)?),
            "LineSymbolizer" => symbolizers.push(parse_line_symbolizer(child)?),
            "PolygonSymbolizer" => symbolizers.push(parse_polygon_symbolizer(child)?),
            "TextSymbolizer" => symbolizers.push(parse_text_symbolizer(child)?),
            "RasterSymbolizer" | "VendorOption" | "ElseFilter" => return Err(unsupported_element(&child.name)),
            other => return Err(unsupported_element(other)),
        }
    }

    Ok(StyleRule {
        name,
        min_scale,
        max_scale,
        filters,
        symbolizers,
    })
}

fn parse_point_symbolizer(element: &Element) -> Result<Symbolizer, SldError> {
    ensure_no_text(element)?;
    let graphic = one_child(element, &["Graphic"], "PointSymbolizer")?;
    ensure_no_text(graphic)?;

    let mut mark = None;
    let mut size = 8.0;

    for child in &graphic.children {
        match child.name.as_str() {
            "Mark" => {
                if mark.is_some() {
                    return Err(SldError::Invalid(
                        "Graphic contains more than one Mark".to_owned(),
                    ));
                }
                mark = Some(child);
            }
            "Size" => size = parse_number(child, "Size")?,
            other => return Err(unsupported_element(other)),
        }
    }

    let mark = mark.ok_or_else(|| SldError::Invalid("Graphic must contain a Mark".to_owned()))?;
    ensure_no_text(mark)?;

    let mut shape = PointShape::Circle;
    let mut has_shape = false;
    let mut fill = None;
    let mut stroke = None;

    for child in &mark.children {
        match child.name.as_str() {
            "WellKnownName" => {
                let value = child.text().trim().to_ascii_lowercase();
                shape = match value.as_str() {
                    "circle" => PointShape::Circle,
                    "square" => PointShape::Square,
                    "triangle" => PointShape::Triangle,
                    other => {
                        return Err(SldError::Unsupported(format!(
                            "WellKnownName `{other}` (supported: circle, square, triangle)"
                        )));
                    }
                };
                has_shape = true;
            }
            "Fill" => {
                if fill.is_some() {
                    return Err(SldError::Invalid("Mark contains more than one Fill".to_owned()));
                }
                fill = Some(parse_fill(child)?);
            }
            "Stroke" => {
                if stroke.is_some() {
                    return Err(SldError::Invalid("Mark contains more than one Stroke".to_owned()));
                }
                stroke = Some(parse_stroke(child)?);
            }
            other => return Err(unsupported_element(other)),
        }
    }

    if !has_shape {
        return Err(SldError::Invalid("Mark must contain a WellKnownName".to_owned()));
    }

    Ok(Symbolizer::Point {
        size,
        shape,
        fill,
        stroke,
    })
}

fn parse_line_symbolizer(element: &Element) -> Result<Symbolizer, SldError> {
    ensure_no_text(element)?;
    let stroke = one_child(element, &["Stroke"], "LineSymbolizer")?;

    Ok(Symbolizer::Line {
        stroke: parse_stroke(stroke)?,
    })
}

fn parse_polygon_symbolizer(element: &Element) -> Result<Symbolizer, SldError> {
    ensure_no_text(element)?;
    let mut fill = None;
    let mut stroke = None;

    for child in &element.children {
        match child.name.as_str() {
            "Fill" => {
                if fill.is_some() {
                    return Err(SldError::Invalid(
                        "PolygonSymbolizer contains more than one Fill".to_owned(),
                    ));
                }
                fill = Some(parse_fill(child)?);
            }
            "Stroke" => {
                if stroke.is_some() {
                    return Err(SldError::Invalid(
                        "PolygonSymbolizer contains more than one Stroke".to_owned(),
                    ));
                }
                stroke = Some(parse_stroke(child)?);
            }
            other => return Err(unsupported_element(other)),
        }
    }

    Ok(Symbolizer::Polygon { fill, stroke })
}

fn parse_text_symbolizer(element: &Element) -> Result<Symbolizer, SldError> {
    ensure_no_text(element)?;
    let mut label = None;
    let mut size = 10.0;
    let mut fill = None;
    let mut halo = None;

    for child in &element.children {
        match child.name.as_str() {
            "Label" => {
                if label.is_some() {
                    return Err(SldError::Invalid(
                        "TextSymbolizer contains more than one Label".to_owned(),
                    ));
                }
                label = Some(parse_label(child)?);
            }
            "Font" => {
                ensure_no_text(child)?;
                for parameter in &child.children {
                    match parameter.name.as_str() {
                        "Size" => size = parse_number(parameter, "Font Size")?,
                        other => return Err(unsupported_element(other)),
                    }
                }
            }
            "Fill" => {
                if fill.is_some() {
                    return Err(SldError::Invalid(
                        "TextSymbolizer contains more than one Fill".to_owned(),
                    ));
                }
                fill = Some(parse_fill(child)?);
            }
            "Halo" => {
                if halo.is_some() {
                    return Err(SldError::Invalid(
                        "TextSymbolizer contains more than one Halo".to_owned(),
                    ));
                }
                halo = Some(parse_halo(child)?);
            }
            other => return Err(unsupported_element(other)),
        }
    }

    let label = label.ok_or_else(|| SldError::Invalid("TextSymbolizer requires a Label".to_owned()))?;
    let fill = fill.ok_or_else(|| SldError::Invalid("TextSymbolizer requires a Fill".to_owned()))?;

    Ok(Symbolizer::Text {
        label,
        size,
        fill,
        halo,
    })
}

fn parse_label(element: &Element) -> Result<LabelSource, SldError> {
    if let Some(child) = element.children.first()
        && element.children.len() == 1
    {
        match child.name.as_str() {
            "PropertyName" => {
                return Ok(LabelSource::Property {
                    property: child.text().trim().to_owned(),
                });
            }
            "Literal" => {
                return Ok(LabelSource::Literal {
                    text: child.text().trim().to_owned(),
                });
            }
            other => return Err(unsupported_element(other)),
        }
    }

    Err(SldError::Invalid(
        "Label must contain exactly one Literal or PropertyName".to_owned(),
    ))
}

fn parse_halo(element: &Element) -> Result<HaloStyle, SldError> {
    ensure_no_text(element)?;
    let mut radius = None;
    let mut fill = None;

    for child in &element.children {
        match child.name.as_str() {
            "Radius" => radius = Some(parse_number(child, "Halo Radius")?),
            "Fill" => fill = Some(parse_fill(child)?),
            other => return Err(unsupported_element(other)),
        }
    }

    let radius = radius.ok_or_else(|| SldError::Invalid("Halo requires a Radius".to_owned()))?;
    let fill = fill.ok_or_else(|| SldError::Invalid("Halo requires a Fill".to_owned()))?;

    Ok(HaloStyle {
        color: fill.color,
        opacity: fill.opacity,
        width: radius,
    })
}

fn parse_fill(element: &Element) -> Result<FillStyle, SldError> {
    let parameters = color_parameters(element)?;
    let color = parameters
        .color
        .ok_or_else(|| SldError::Invalid("Fill requires a `fill` parameter".to_owned()))?;

    Ok(FillStyle {
        color,
        opacity: parameters.opacity.unwrap_or(1.0),
    })
}

fn parse_stroke(element: &Element) -> Result<StrokeStyle, SldError> {
    let parameters = color_parameters(element)?;
    let color = parameters
        .color
        .ok_or_else(|| SldError::Invalid("Stroke requires a `stroke` parameter".to_owned()))?;

    Ok(StrokeStyle {
        color,
        opacity: parameters.opacity.unwrap_or(1.0),
        width: parameters.width.unwrap_or(1.0),
    })
}

struct ColorParameters {
    color: Option<String>,
    opacity: Option<f64>,
    width: Option<f64>,
}

fn color_parameters(element: &Element) -> Result<ColorParameters, SldError> {
    ensure_no_text(element)?;
    let mut parameters = ColorParameters {
        color: None,
        opacity: None,
        width: None,
    };

    for child in &element.children {
        if child.name != "SvgParameter" && child.name != "CssParameter" {
            return Err(unsupported_element(&child.name));
        }

        let name = child
            .attribute("name")
            .ok_or_else(|| SldError::Invalid(format!("{} requires a name attribute", child.name)))?;
        let value = child.text().trim();

        match name.trim() {
            "fill" | "stroke" => {
                parameters.color = Some(parse_sld_color(value)?);
            }
            "fill-opacity" | "stroke-opacity" => {
                parameters.opacity = Some(parse_f64(value, "opacity")?);
            }
            "stroke-width" => {
                parameters.width = Some(parse_f64(value, "stroke-width")?);
            }
            other => {
                return Err(SldError::Unsupported(format!(
                    "{} parameter `{other}`",
                    child.name
                )));
            }
        }
    }

    Ok(parameters)
}

fn collect_filters(element: &Element, filters: &mut Vec<AttributeFilter>) -> Result<(), SldError> {
    ensure_no_text(element)?;

    if element.children.len() != 1 {
        return Err(SldError::Invalid(
            "Filter must contain exactly one expression".to_owned(),
        ));
    }

    let expression = &element.children[0];

    match expression.name.as_str() {
        "And" => {
            ensure_no_text(expression)?;

            if expression.children.is_empty() {
                return Err(SldError::Invalid("Filter And must contain comparisons".to_owned()));
            }

            for child in &expression.children {
                collect_comparison(child, filters)?;
            }

            Ok(())
        }
        "Or" | "Not" => Err(unsupported_element(&expression.name)),
        _ => collect_comparison(expression, filters),
    }
}

fn collect_comparison(element: &Element, filters: &mut Vec<AttributeFilter>) -> Result<(), SldError> {
    if element.name == "And" {
        ensure_no_text(element)?;
        for child in &element.children {
            collect_comparison(child, filters)?;
        }
        return Ok(());
    }

    let operator = match element.name.as_str() {
        "PropertyIsEqualTo" => FilterOperator::Eq,
        "PropertyIsNotEqualTo" => FilterOperator::Ne,
        "PropertyIsLessThan" => FilterOperator::Lt,
        "PropertyIsLessThanOrEqualTo" => FilterOperator::Lte,
        "PropertyIsGreaterThan" => FilterOperator::Gt,
        "PropertyIsGreaterThanOrEqualTo" => FilterOperator::Gte,
        other => return Err(unsupported_element(other)),
    };

    ensure_no_text(element)?;

    if element.children.len() != 2
        || element.children[0].name != "PropertyName"
        || element.children[1].name != "Literal"
    {
        return Err(SldError::Invalid(format!(
            "{} requires a PropertyName followed by a Literal",
            element.name
        )));
    }

    if !element.children[0].children.is_empty() || !element.children[1].children.is_empty() {
        return Err(SldError::Invalid(
            "PropertyName and Literal must contain text only".to_owned(),
        ));
    }

    let property = element.children[0].text().trim().to_owned();
    let value = parse_literal(element.children[1].text().trim());

    filters.push(AttributeFilter {
        property,
        operator,
        value,
    });

    Ok(())
}

fn parse_literal(value: &str) -> FilterValue {
    if value.eq_ignore_ascii_case("true") {
        FilterValue::Bool(true)
    } else if value.eq_ignore_ascii_case("false") {
        FilterValue::Bool(false)
    } else if let Ok(number) = value.parse::<f64>()
        && number.is_finite()
    {
        FilterValue::Number(number)
    } else {
        FilterValue::String(value.to_owned())
    }
}

fn parse_sld_color(value: &str) -> Result<String, SldError> {
    let Some(hex) = value.strip_prefix('#') else {
        return Err(SldError::Unsupported(format!(
            "color `{value}` (use #RRGGBB or #RGB)"
        )));
    };

    if !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(SldError::Invalid(format!("color `{value}` is not hexadecimal")));
    }

    match hex.len() {
        6 => Ok(format!("#{}", hex.to_ascii_uppercase())),
        3 => {
            let mut expanded = String::with_capacity(7);
            expanded.push('#');
            for character in hex.chars() {
                expanded.push(character);
                expanded.push(character);
            }
            Ok(expanded.to_ascii_uppercase())
        }
        _ => Err(SldError::Invalid(format!(
            "color `{value}` must use #RRGGBB or #RGB"
        ))),
    }
}

fn parse_number(element: &Element, name: &str) -> Result<f64, SldError> {
    if !element.children.is_empty() {
        return Err(SldError::Invalid(format!("{name} must contain text only")));
    }

    parse_f64(element.text().trim(), name)
}

fn parse_f64(value: &str, name: &str) -> Result<f64, SldError> {
    let number = value
        .parse::<f64>()
        .map_err(|_| SldError::Invalid(format!("{name} `{value}` is not a number")))?;

    if !number.is_finite() {
        return Err(SldError::Invalid(format!("{name} `{value}` is not finite")));
    }

    Ok(number)
}

fn one_child<'a>(element: &'a Element, allowed: &[&str], context: &str) -> Result<&'a Element, SldError> {
    let mut found = None;

    for child in &element.children {
        if allowed.contains(&child.name.as_str()) {
            if found.is_some() {
                return Err(SldError::Invalid(format!(
                    "{context} must contain exactly one {}",
                    allowed.join(" or ")
                )));
            }
            found = Some(child);
        } else if matches!(child.name.as_str(), "Name" | "Title" | "Abstract" | "IsDefault") {
            continue;
        } else {
            return Err(unsupported_element(&child.name));
        }
    }

    found.ok_or_else(|| {
        SldError::Invalid(format!(
            "{context} must contain one {}",
            allowed.join(" or ")
        ))
    })
}

fn ensure_no_text(element: &Element) -> Result<(), SldError> {
    if !element.text.trim().is_empty() {
        return Err(SldError::Invalid(format!(
            "element `{}` contains unexpected text",
            element.name
        )));
    }

    Ok(())
}

fn unsupported_element(name: &str) -> SldError {
    SldError::Unsupported(format!("element `{name}`"))
}

fn write_rule(xml: &mut String, rule: &StyleRule) {
    xml.push_str("        <Rule>\n");

    if let Some(name) = &rule.name {
        let _ = writeln!(xml, "          <Name>{}</Name>", escape(name));
    }

    if let Some(min_scale) = rule.min_scale {
        let _ = writeln!(xml, "          <MinScaleDenominator>{min_scale}</MinScaleDenominator>");
    }

    if let Some(max_scale) = rule.max_scale {
        let _ = writeln!(xml, "          <MaxScaleDenominator>{max_scale}</MaxScaleDenominator>");
    }

    if !rule.filters.is_empty() {
        write_filter(xml, &rule.filters);
    }

    for symbolizer in &rule.symbolizers {
        write_symbolizer(xml, symbolizer);
    }

    xml.push_str("        </Rule>\n");
}

fn write_filter(xml: &mut String, filters: &[AttributeFilter]) {
    xml.push_str("          <ogc:Filter>\n");

    if filters.len() > 1 {
        xml.push_str("            <ogc:And>\n");
    }

    let indent = if filters.len() > 1 { "              " } else { "            " };

    for filter in filters {
        let tag = match filter.operator {
            FilterOperator::Eq => "PropertyIsEqualTo",
            FilterOperator::Ne => "PropertyIsNotEqualTo",
            FilterOperator::Lt => "PropertyIsLessThan",
            FilterOperator::Lte => "PropertyIsLessThanOrEqualTo",
            FilterOperator::Gt => "PropertyIsGreaterThan",
            FilterOperator::Gte => "PropertyIsGreaterThanOrEqualTo",
        };
        let value = match &filter.value {
            FilterValue::Bool(value) => value.to_string(),
            FilterValue::Number(value) => value.to_string(),
            FilterValue::String(value) => value.clone(),
        };

        let _ = writeln!(xml, "{indent}<ogc:{tag}>");
        let _ = writeln!(
            xml,
            "{indent}  <ogc:PropertyName>{}</ogc:PropertyName>",
            escape(&filter.property)
        );
        let _ = writeln!(xml, "{indent}  <ogc:Literal>{}</ogc:Literal>", escape(&value));
        let _ = writeln!(xml, "{indent}</ogc:{tag}>");
    }

    if filters.len() > 1 {
        xml.push_str("            </ogc:And>\n");
    }

    xml.push_str("          </ogc:Filter>\n");
}

fn write_symbolizer(xml: &mut String, symbolizer: &Symbolizer) {
    match symbolizer {
        Symbolizer::Point {
            size,
            shape,
            fill,
            stroke,
        } => {
            xml.push_str("          <PointSymbolizer>\n");
            xml.push_str("            <Graphic>\n");
            xml.push_str("              <Mark>\n");
            let shape = match shape {
                PointShape::Circle => "circle",
                PointShape::Square => "square",
                PointShape::Triangle => "triangle",
            };
            let _ = writeln!(xml, "                <WellKnownName>{shape}</WellKnownName>");
            if let Some(fill) = fill {
                write_fill(xml, fill, "                ");
            }
            if let Some(stroke) = stroke {
                write_stroke(xml, stroke, "                ");
            }
            xml.push_str("              </Mark>\n");
            let _ = writeln!(xml, "              <Size>{size}</Size>");
            xml.push_str("            </Graphic>\n");
            xml.push_str("          </PointSymbolizer>\n");
        }
        Symbolizer::Line { stroke } => {
            xml.push_str("          <LineSymbolizer>\n");
            write_stroke(xml, stroke, "            ");
            xml.push_str("          </LineSymbolizer>\n");
        }
        Symbolizer::Polygon { fill, stroke } => {
            xml.push_str("          <PolygonSymbolizer>\n");
            if let Some(fill) = fill {
                write_fill(xml, fill, "            ");
            }
            if let Some(stroke) = stroke {
                write_stroke(xml, stroke, "            ");
            }
            xml.push_str("          </PolygonSymbolizer>\n");
        }
        Symbolizer::Text {
            label,
            size,
            fill,
            halo,
        } => {
            xml.push_str("          <TextSymbolizer>\n");
            match label {
                LabelSource::Property { property } => {
                    let _ = writeln!(
                        xml,
                        "            <Label><ogc:PropertyName>{}</ogc:PropertyName></Label>",
                        escape(property)
                    );
                }
                LabelSource::Literal { text } => {
                    let _ = writeln!(
                        xml,
                        "            <Label><ogc:Literal>{}</ogc:Literal></Label>",
                        escape(text)
                    );
                }
            }
            xml.push_str("            <Font>\n");
            let _ = writeln!(xml, "              <Size>{size}</Size>");
            xml.push_str("            </Font>\n");
            write_fill(xml, fill, "            ");
            if let Some(halo) = halo {
                xml.push_str("            <Halo>\n");
                let _ = writeln!(xml, "              <Radius>{}</Radius>", halo.width);
                let halo_fill = FillStyle {
                    color: halo.color.clone(),
                    opacity: halo.opacity,
                };
                write_fill(xml, &halo_fill, "              ");
                xml.push_str("            </Halo>\n");
            }
            xml.push_str("          </TextSymbolizer>\n");
        }
    }
}

fn write_fill(xml: &mut String, fill: &FillStyle, indent: &str) {
    let _ = writeln!(xml, "{indent}<Fill>");
    let _ = writeln!(
        xml,
        "{indent}  <CssParameter name=\"fill\">{}</CssParameter>",
        escape(&fill.color)
    );
    let _ = writeln!(
        xml,
        "{indent}  <CssParameter name=\"fill-opacity\">{}</CssParameter>",
        fill.opacity
    );
    let _ = writeln!(xml, "{indent}</Fill>");
}

fn write_stroke(xml: &mut String, stroke: &StrokeStyle, indent: &str) {
    let _ = writeln!(xml, "{indent}<Stroke>");
    let _ = writeln!(
        xml,
        "{indent}  <CssParameter name=\"stroke\">{}</CssParameter>",
        escape(&stroke.color)
    );
    let _ = writeln!(
        xml,
        "{indent}  <CssParameter name=\"stroke-opacity\">{}</CssParameter>",
        stroke.opacity
    );
    let _ = writeln!(
        xml,
        "{indent}  <CssParameter name=\"stroke-width\">{}</CssParameter>",
        stroke.width
    );
    let _ = writeln!(xml, "{indent}</Stroke>");
}

fn escape(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());

    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }

    escaped
}

struct Element {
    name: String,
    attributes: Vec<(String, String)>,
    children: Vec<Element>,
    text: String,
}

impl Element {
    fn new(name: String, attributes: Vec<(String, String)>) -> Self {
        Self {
            name,
            attributes,
            children: Vec::new(),
            text: String::new(),
        }
    }

    fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    fn text(&self) -> &str {
        &self.text
    }
}

fn parse_tree(xml: &str) -> Result<Element, SldError> {
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;
    let mut pending: Option<(String, Vec<(String, String)>)> = None;

    for token in xmlparser::Tokenizer::from(xml) {
        let token = token.map_err(|error| SldError::Xml(error.to_string()))?;

        match token {
            xmlparser::Token::ElementStart { local, .. } => {
                if pending.is_some() {
                    return Err(SldError::Xml("unexpected nested element start".to_owned()));
                }
                pending = Some((local.as_str().to_owned(), Vec::new()));
            }
            xmlparser::Token::Attribute { local, value, .. } => {
                let Some((_, attributes)) = pending.as_mut() else {
                    return Err(SldError::Xml("attribute outside an element".to_owned()));
                };
                attributes.push((
                    local.as_str().to_owned(),
                    unescape(value.as_str())?,
                ));
            }
            xmlparser::Token::ElementEnd { end, .. } => match end {
                xmlparser::ElementEnd::Open => {
                    let (name, attributes) = pending
                        .take()
                        .ok_or_else(|| SldError::Xml("element end without a start".to_owned()))?;
                    stack.push(Element::new(name, attributes));
                }
                xmlparser::ElementEnd::Empty => {
                    let (name, attributes) = pending
                        .take()
                        .ok_or_else(|| SldError::Xml("empty element without a start".to_owned()))?;
                    finish_element(Element::new(name, attributes), &mut stack, &mut root)?;
                }
                xmlparser::ElementEnd::Close(..) => {
                    let element = stack
                        .pop()
                        .ok_or_else(|| SldError::Xml("closing tag without an open element".to_owned()))?;
                    finish_element(element, &mut stack, &mut root)?;
                }
            },
            xmlparser::Token::Text { text } => {
                let Some(current) = stack.last_mut() else {
                    if !text.as_str().trim().is_empty() {
                        return Err(SldError::Xml("text outside the root element".to_owned()));
                    }
                    continue;
                };
                current.text.push_str(&unescape(text.as_str())?);
            }
            xmlparser::Token::Cdata { text, .. } => {
                let Some(current) = stack.last_mut() else {
                    return Err(SldError::Xml("CDATA outside the root element".to_owned()));
                };
                current.text.push_str(text.as_str());
            }
            xmlparser::Token::Declaration { .. }
            | xmlparser::Token::ProcessingInstruction { .. }
            | xmlparser::Token::Comment { .. } => {}
            xmlparser::Token::DtdStart { .. }
            | xmlparser::Token::EmptyDtd { .. }
            | xmlparser::Token::EntityDeclaration { .. }
            | xmlparser::Token::DtdEnd { .. } => {
                return Err(SldError::Unsupported("DOCTYPE declarations".to_owned()));
            }
        }
    }

    if pending.is_some() || !stack.is_empty() {
        return Err(SldError::Xml("unexpected end of document".to_owned()));
    }

    root.ok_or_else(|| SldError::Xml("the document has no root element".to_owned()))
}

fn finish_element(
    element: Element,
    stack: &mut Vec<Element>,
    root: &mut Option<Element>,
) -> Result<(), SldError> {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(element);
    } else if root.is_some() {
        return Err(SldError::Xml("the document has more than one root element".to_owned()));
    } else {
        *root = Some(element);
    }

    Ok(())
}

fn unescape(value: &str) -> Result<String, SldError> {
    if !value.contains('&') {
        return Ok(value.to_owned());
    }

    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;

    while let Some(index) = rest.find('&') {
        decoded.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        let Some(semicolon) = after.find(';') else {
            return Err(SldError::Xml("unterminated XML reference".to_owned()));
        };
        let reference = &after[..semicolon];

        match reference {
            "amp" => decoded.push('&'),
            "lt" => decoded.push('<'),
            "gt" => decoded.push('>'),
            "quot" => decoded.push('"'),
            "apos" => decoded.push('\''),
            _ if reference.starts_with('#') => {
                let code = if let Some(hex) = reference.strip_prefix("#x").or_else(|| reference.strip_prefix("#X")) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    reference[1..].parse::<u32>().ok()
                };
                let character = code
                    .and_then(char::from_u32)
                    .ok_or_else(|| SldError::Xml(format!("invalid XML character reference `&{reference};`")))?;
                decoded.push(character);
            }
            _ => {
                return Err(SldError::Unsupported(format!(
                    "XML entity reference `&{reference};`"
                )));
            }
        }

        rest = &after[semicolon + 1..];
    }

    decoded.push_str(rest);
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::builtin_style;

    fn full_style() -> StyleDefinition {
        StyleDefinition {
            rules: vec![
                StyleRule {
                    name: Some("Cities & towns".to_owned()),
                    min_scale: Some(1000.0),
                    max_scale: Some(250000.0),
                    filters: vec![
                        AttributeFilter {
                            property: "population".to_owned(),
                            operator: FilterOperator::Gte,
                            value: FilterValue::Number(1000.0),
                        },
                        AttributeFilter {
                            property: "name".to_owned(),
                            operator: FilterOperator::Eq,
                            value: FilterValue::String("A&B <C>".to_owned()),
                        },
                    ],
                    symbolizers: vec![
                        Symbolizer::Point {
                            size: 12.0,
                            shape: PointShape::Triangle,
                            fill: Some(FillStyle {
                                color: "#FF0000".to_owned(),
                                opacity: 0.5,
                            }),
                            stroke: Some(StrokeStyle {
                                color: "#00FF00".to_owned(),
                                opacity: 1.0,
                                width: 2.0,
                            }),
                        },
                        Symbolizer::Text {
                            label: LabelSource::Property {
                                property: "name".to_owned(),
                            },
                            size: 14.0,
                            fill: FillStyle {
                                color: "#000000".to_owned(),
                                opacity: 1.0,
                            },
                            halo: Some(HaloStyle {
                                color: "#FFFFFF".to_owned(),
                                opacity: 0.8,
                                width: 1.5,
                            }),
                        },
                    ],
                },
                StyleRule {
                    name: None,
                    min_scale: None,
                    max_scale: None,
                    filters: Vec::new(),
                    symbolizers: vec![
                        Symbolizer::Line {
                            stroke: StrokeStyle {
                                color: "#112233".to_owned(),
                                opacity: 0.75,
                                width: 3.0,
                            },
                        },
                        Symbolizer::Polygon {
                            fill: Some(FillStyle {
                                color: "#445566".to_owned(),
                                opacity: 0.25,
                            }),
                            stroke: None,
                        },
                    ],
                },
            ],
        }
    }

    #[test]
    fn round_trips_supported_symbolizers_and_rules() {
        let definition = full_style();
        let xml = export_sld(&definition).expect("export should succeed");
        let imported = import_sld(&xml).expect("import should succeed");

        assert_eq!(imported, definition);
    }

    #[test]
    fn round_trips_the_builtin_style() {
        let definition = builtin_style();
        let xml = export_sld(&definition).expect("export should succeed");
        let imported = import_sld(&xml).expect("import should succeed");

        assert_eq!(imported, definition);
    }

    #[test]
    fn imports_standard_sld_with_literal_label_and_short_colors() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<sld:StyledLayerDescriptor version="1.0.0"
  xmlns:sld="http://www.opengis.net/sld"
  xmlns:ogc="http://www.opengis.net/ogc">
  <sld:UserLayer>
    <sld:UserStyle>
      <sld:FeatureTypeStyle>
        <sld:Rule>
          <sld:Name>Simple</sld:Name>
          <ogc:Filter>
            <ogc:PropertyIsEqualTo>
              <ogc:PropertyName>kind</ogc:PropertyName>
              <ogc:Literal>city</ogc:Literal>
            </ogc:PropertyIsEqualTo>
          </ogc:Filter>
          <sld:PolygonSymbolizer>
            <sld:Fill>
              <sld:CssParameter name="fill">#abc</sld:CssParameter>
              <sld:CssParameter name="fill-opacity">0.5</sld:CssParameter>
            </sld:Fill>
          </sld:PolygonSymbolizer>
          <sld:TextSymbolizer>
            <sld:Label><ogc:Literal>Hello</ogc:Literal></sld:Label>
            <sld:Fill>
              <sld:CssParameter name="fill">#000</sld:CssParameter>
            </sld:Fill>
          </sld:TextSymbolizer>
        </sld:Rule>
      </sld:FeatureTypeStyle>
    </sld:UserStyle>
  </sld:UserLayer>
</sld:StyledLayerDescriptor>"#;

        let definition = import_sld(xml).expect("standard SLD should import");
        let rule = &definition.rules[0];

        assert_eq!(rule.name.as_deref(), Some("Simple"));
        assert_eq!(
            rule.filters,
            vec![AttributeFilter {
                property: "kind".to_owned(),
                operator: FilterOperator::Eq,
                value: FilterValue::String("city".to_owned()),
            }]
        );
        assert_eq!(
            rule.symbolizers[0],
            Symbolizer::Polygon {
                fill: Some(FillStyle {
                    color: "#AABBCC".to_owned(),
                    opacity: 0.5,
                }),
                stroke: None,
            }
        );
        assert!(matches!(
            &rule.symbolizers[1],
            Symbolizer::Text {
                label: LabelSource::Literal { text },
                ..
            } if text == "Hello"
        ));
    }

    #[test]
    fn rejects_unsupported_elements_and_properties() {
        let raster = r#"<StyledLayerDescriptor><UserLayer><UserStyle><FeatureTypeStyle>
            <Rule><RasterSymbolizer/></Rule>
        </FeatureTypeStyle></UserStyle></UserLayer></StyledLayerDescriptor>"#;
        let error = import_sld(raster).expect_err("raster symbolizer should fail");
        assert!(matches!(error, SldError::Unsupported(ref message) if message.contains("RasterSymbolizer")));

        let unknown_parameter = r#"<StyledLayerDescriptor><UserLayer><UserStyle><FeatureTypeStyle>
            <Rule><LineSymbolizer><Stroke>
              <CssParameter name="stroke-dasharray">5,5</CssParameter>
            </Stroke></LineSymbolizer></Rule>
        </FeatureTypeStyle></UserStyle></UserLayer></StyledLayerDescriptor>"#;
        let error = import_sld(unknown_parameter).expect_err("dash parameter should fail");
        assert!(matches!(error, SldError::Unsupported(ref message) if message.contains("stroke-dasharray")));

        let named_color = r#"<StyledLayerDescriptor><UserLayer><UserStyle><FeatureTypeStyle>
            <Rule><PolygonSymbolizer><Fill>
              <CssParameter name="fill">red</CssParameter>
            </Fill></PolygonSymbolizer></Rule>
        </FeatureTypeStyle></UserStyle></UserLayer></StyledLayerDescriptor>"#;
        let error = import_sld(named_color).expect_err("named color should fail");
        assert!(matches!(error, SldError::Unsupported(ref message) if message.contains("color")));

        let or_filter = r#"<StyledLayerDescriptor><UserLayer><UserStyle><FeatureTypeStyle>
            <Rule><Filter><Or/></Filter><LineSymbolizer><Stroke>
              <CssParameter name="stroke">#000000</CssParameter>
            </Stroke></LineSymbolizer></Rule>
        </FeatureTypeStyle></UserStyle></UserLayer></StyledLayerDescriptor>"#;
        let error = import_sld(or_filter).expect_err("or filter should fail");
        assert!(matches!(error, SldError::Unsupported(ref message) if message.contains("Or")));
    }

    #[test]
    fn rejects_malformed_and_invalid_sld() {
        assert!(matches!(import_sld("<StyledLayerDescriptor>"), Err(SldError::Xml(_))));

        let invalid_style = r#"<StyledLayerDescriptor><UserLayer><UserStyle><FeatureTypeStyle>
            <Rule><LineSymbolizer><Stroke>
              <CssParameter name="stroke">#000000</CssParameter>
              <CssParameter name="stroke-width">0</CssParameter>
            </Stroke></LineSymbolizer></Rule>
        </FeatureTypeStyle></UserStyle></UserLayer></StyledLayerDescriptor>"#;
        assert!(matches!(import_sld(invalid_style), Err(SldError::Invalid(_))));

        let mut broken = full_style();
        broken.rules.clear();
        assert!(matches!(export_sld(&broken), Err(SldError::Invalid(_))));
    }
}
