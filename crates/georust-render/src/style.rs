use std::cmp::Ordering;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// The canonical style definition shared by the registry, editor, SLD
/// conversion, and renderer. Unknown properties are rejected while parsing so
/// an unsupported style key never silently falls back to a default.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleDefinition {
    pub rules: Vec<StyleRule>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StyleRule {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub min_scale: Option<f64>,
    #[serde(default)]
    pub max_scale: Option<f64>,
    #[serde(default)]
    pub filters: Vec<AttributeFilter>,
    pub symbolizers: Vec<Symbolizer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AttributeFilter {
    pub property: String,
    pub operator: FilterOperator,
    pub value: FilterValue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FilterOperator {
    Eq,
    Ne,
    Lt,
    Lte,
    Gt,
    Gte,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FilterValue {
    Bool(bool),
    Number(f64),
    String(String),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Symbolizer {
    Point {
        size: f64,
        #[serde(default)]
        shape: PointShape,
        #[serde(default)]
        fill: Option<FillStyle>,
        #[serde(default)]
        stroke: Option<StrokeStyle>,
    },
    Line {
        stroke: StrokeStyle,
    },
    Polygon {
        #[serde(default)]
        fill: Option<FillStyle>,
        #[serde(default)]
        stroke: Option<StrokeStyle>,
    },
    Text {
        label: LabelSource,
        #[serde(default = "default_text_size")]
        size: f64,
        fill: FillStyle,
        #[serde(default)]
        halo: Option<HaloStyle>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PointShape {
    #[default]
    Circle,
    Square,
    Triangle,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FillStyle {
    pub color: String,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StrokeStyle {
    pub color: String,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    #[serde(default = "default_stroke_width")]
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HaloStyle {
    pub color: String,
    #[serde(default = "default_opacity")]
    pub opacity: f64,
    pub width: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum LabelSource {
    Property { property: String },
    Literal { text: String },
}

fn default_opacity() -> f64 {
    1.0
}

fn default_stroke_width() -> f64 {
    1.0
}

fn default_text_size() -> f64 {
    10.0
}

/// The deterministic built-in style used when a layer does not reference a
/// registered style or a WMS request asks for the layer's default while none
/// is configured.
pub fn builtin_style() -> StyleDefinition {
    StyleDefinition {
        rules: vec![StyleRule {
            name: Some("Built-in".to_owned()),
            min_scale: None,
            max_scale: None,
            filters: Vec::new(),
            symbolizers: vec![
                Symbolizer::Polygon {
                    fill: Some(FillStyle {
                        color: "#4C9970".to_owned(),
                        opacity: 170.0 / 255.0,
                    }),
                    stroke: Some(StrokeStyle {
                        color: "#266044".to_owned(),
                        opacity: 1.0,
                        width: 1.5,
                    }),
                },
                Symbolizer::Line {
                    stroke: StrokeStyle {
                        color: "#205494".to_owned(),
                        opacity: 1.0,
                        width: 2.0,
                    },
                },
                Symbolizer::Point {
                    size: 8.0,
                    shape: PointShape::Circle,
                    fill: Some(FillStyle {
                        color: "#C4302B".to_owned(),
                        opacity: 1.0,
                    }),
                    stroke: Some(StrokeStyle {
                        color: "#781815".to_owned(),
                        opacity: 1.0,
                        width: 1.0,
                    }),
                },
            ],
        }],
    }
}

impl StyleRule {
    /// Whether this rule applies at the given scale denominator and feature
    /// attributes. Shared by raster rendering and vector tile feature
    /// selection so both representations apply the same rules.
    pub fn applies(&self, scale_denominator: f64, attributes: &Map<String, Value>) -> bool {
        if let Some(min) = self.min_scale
            && scale_denominator < min
        {
            return false;
        }

        if let Some(max) = self.max_scale
            && scale_denominator > max
        {
            return false;
        }

        self.filters.iter().all(|filter| filter_matches(filter, attributes))
    }
}

impl StyleDefinition {
    /// Whether any rule in this style draws a feature with the given
    /// attributes at the scale denominator.
    pub fn matches_feature(&self, scale_denominator: f64, attributes: &Map<String, Value>) -> bool {
        self.rules
            .iter()
            .any(|rule| rule.applies(scale_denominator, attributes))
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

impl StyleDefinition {
    /// Validate the semantic constraints that serde alone cannot express.
    pub fn validate(&self) -> Result<(), String> {
        if self.rules.is_empty() {
            return Err("A style must contain at least one rule.".to_owned());
        }

        if self.rules.len() > 64 {
            return Err("A style may contain at most 64 rules.".to_owned());
        }

        for (rule_index, rule) in self.rules.iter().enumerate() {
            let prefix = format!("rules[{rule_index}]");
            validate_rule(rule, &prefix)?;
        }

        Ok(())
    }
}

fn validate_rule(rule: &StyleRule, prefix: &str) -> Result<(), String> {
    if let Some(name) = &rule.name
        && name.trim().len() > 100
    {
        return Err(format!("{prefix}.name must be at most 100 characters."));
    }

    if let Some(scale) = rule.min_scale
        && (!scale.is_finite() || scale < 0.0)
    {
        return Err(format!("{prefix}.min_scale must be a finite non-negative number."));
    }

    if let Some(scale) = rule.max_scale
        && (!scale.is_finite() || scale < 0.0)
    {
        return Err(format!("{prefix}.max_scale must be a finite non-negative number."));
    }

    if let (Some(min), Some(max)) = (rule.min_scale, rule.max_scale)
        && min > max
    {
        return Err(format!("{prefix}.min_scale cannot be greater than {prefix}.max_scale."));
    }

    if rule.filters.len() > 16 {
        return Err(format!("{prefix}.filters may contain at most 16 filters."));
    }

    for (filter_index, filter) in rule.filters.iter().enumerate() {
        let filter_prefix = format!("{prefix}.filters[{filter_index}]");
        let property = filter.property.trim();

        if property.is_empty() {
            return Err(format!("{filter_prefix}.property is required."));
        }

        if property.len() > 64 {
            return Err(format!("{filter_prefix}.property must be at most 64 characters."));
        }

        if let FilterValue::Number(value) = filter.value
            && !value.is_finite()
        {
            return Err(format!("{filter_prefix}.value must be a finite number."));
        }
    }

    if rule.symbolizers.is_empty() {
        return Err(format!("{prefix}.symbolizers must contain at least one symbolizer."));
    }

    if rule.symbolizers.len() > 16 {
        return Err(format!("{prefix}.symbolizers may contain at most 16 symbolizers."));
    }

    for (symbolizer_index, symbolizer) in rule.symbolizers.iter().enumerate() {
        validate_symbolizer(symbolizer, &format!("{prefix}.symbolizers[{symbolizer_index}]"))?;
    }

    Ok(())
}

fn validate_symbolizer(symbolizer: &Symbolizer, prefix: &str) -> Result<(), String> {
    match symbolizer {
        Symbolizer::Point { size, fill, stroke, .. } => {
            validate_size(*size, &format!("{prefix}.size"))?;
            if fill.is_none() && stroke.is_none() {
                return Err(format!("{prefix} must define a fill, a stroke, or both."));
            }
            if let Some(fill) = fill {
                validate_fill(fill, &format!("{prefix}.fill"))?;
            }
            if let Some(stroke) = stroke {
                validate_stroke(stroke, &format!("{prefix}.stroke"))?;
            }
        }
        Symbolizer::Line { stroke } => validate_stroke(stroke, &format!("{prefix}.stroke"))?,
        Symbolizer::Polygon { fill, stroke } => {
            if fill.is_none() && stroke.is_none() {
                return Err(format!("{prefix} must define a fill, a stroke, or both."));
            }
            if let Some(fill) = fill {
                validate_fill(fill, &format!("{prefix}.fill"))?;
            }
            if let Some(stroke) = stroke {
                validate_stroke(stroke, &format!("{prefix}.stroke"))?;
            }
        }
        Symbolizer::Text {
            label,
            size,
            fill,
            halo,
        } => {
            validate_size(*size, &format!("{prefix}.size"))?;
            validate_fill(fill, &format!("{prefix}.fill"))?;
            if let Some(halo) = halo {
                validate_color(&halo.color, &format!("{prefix}.halo.color"))?;
                validate_opacity(halo.opacity, &format!("{prefix}.halo.opacity"))?;
                if !halo.width.is_finite() || halo.width <= 0.0 || halo.width > 10.0 {
                    return Err(format!("{prefix}.halo.width must be greater than 0 and at most 10."));
                }
            }
            match label {
                LabelSource::Property { property } => {
                    let property = property.trim();
                    if property.is_empty() {
                        return Err(format!("{prefix}.label.property is required."));
                    }
                    if property.len() > 64 {
                        return Err(format!("{prefix}.label.property must be at most 64 characters."));
                    }
                }
                LabelSource::Literal { text } => {
                    let text = text.trim();
                    if text.is_empty() {
                        return Err(format!("{prefix}.label.text is required."));
                    }
                    if text.len() > 200 {
                        return Err(format!("{prefix}.label.text must be at most 200 characters."));
                    }
                }
            }
        }
    }

    Ok(())
}

fn validate_fill(fill: &FillStyle, prefix: &str) -> Result<(), String> {
    validate_color(&fill.color, &format!("{prefix}.color"))?;
    validate_opacity(fill.opacity, &format!("{prefix}.opacity"))
}

fn validate_stroke(stroke: &StrokeStyle, prefix: &str) -> Result<(), String> {
    validate_color(&stroke.color, &format!("{prefix}.color"))?;
    validate_opacity(stroke.opacity, &format!("{prefix}.opacity"))?;

    if !stroke.width.is_finite() || stroke.width <= 0.0 || stroke.width > 100.0 {
        return Err(format!("{prefix}.width must be greater than 0 and at most 100."));
    }

    Ok(())
}

fn validate_opacity(opacity: f64, prefix: &str) -> Result<(), String> {
    if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
        return Err(format!("{prefix} must be between 0 and 1."));
    }

    Ok(())
}

fn validate_size(size: f64, prefix: &str) -> Result<(), String> {
    if !size.is_finite() || size <= 0.0 || size > 100.0 {
        return Err(format!("{prefix} must be greater than 0 and at most 100."));
    }

    Ok(())
}

fn validate_color(value: &str, prefix: &str) -> Result<(), String> {
    if parse_hex_color(value).is_none() {
        return Err(format!("{prefix} must be a color in #RRGGBB form; got `{value}`."));
    }

    Ok(())
}

/// Parse a canonical `#RRGGBB` color into RGB bytes.
pub fn parse_hex_color(value: &str) -> Option<[u8; 3]> {
    let bytes = value.strip_prefix('#')?;

    if bytes.len() != 6 || !bytes.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }

    let red = u8::from_str_radix(&bytes[0..2], 16).ok()?;
    let green = u8::from_str_radix(&bytes[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&bytes[4..6], 16).ok()?;

    Some([red, green, blue])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unknown_properties_and_invalid_values() {
        let error = serde_json::from_str::<StyleDefinition>(
            r##"{"rules":[{"symbolizers":[{"type":"line","stroke":{"color":"#000000","width":1,"dash":"x"}}]}]}"##,
        )
        .expect_err("unknown properties should fail");
        assert!(error.to_string().contains("dash"), "{error}");

        let mut definition = builtin_style();
        definition.rules[0].symbolizers = vec![Symbolizer::Line {
            stroke: StrokeStyle {
                color: "red".to_owned(),
                opacity: 1.0,
                width: 1.0,
            },
        }];
        assert!(definition.validate().expect_err("invalid color").contains("#RRGGBB"));

        let mut definition = builtin_style();
        definition.rules[0].min_scale = Some(10.0);
        definition.rules[0].max_scale = Some(5.0);
        assert!(definition.validate().expect_err("inverted scale").contains("min_scale"));
    }

    #[test]
    fn accepts_the_builtin_style() {
        builtin_style().validate().expect("the built-in style should be valid");
    }
}
