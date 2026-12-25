//! A small, hardened XML tree parser for WFS request bodies.
//!
//! The parser rejects DTD and entity declarations outright, resolves only the
//! five built-in entities and numeric character references, and caps input
//! size, nesting depth, element count, attribute count, child count, and text
//! volume.

use super::error::WfsError;

pub(crate) const MAX_XML_BYTES: usize = 1024 * 1024;
const MAX_XML_DEPTH: usize = 64;
const MAX_XML_ELEMENTS: usize = 20_000;
const MAX_XML_ATTRIBUTES: usize = 64;
const MAX_XML_CHILDREN: usize = 1_000;
const MAX_XML_TEXT_TOKENS: usize = 100_000;
const MAX_XML_TEXT_BYTES: usize = 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct XmlElement {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<XmlElement>,
    pub text: String,
}

impl XmlElement {
    fn new(name: String, attributes: Vec<(String, String)>) -> Self {
        Self {
            name,
            attributes,
            children: Vec::new(),
            text: String::new(),
        }
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.as_str())
    }

    pub fn child(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find(|child| child.name == name)
    }

    pub fn children_named<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a XmlElement> + 'a {
        self.children.iter().filter(move |child| child.name == name)
    }

    pub fn text_trimmed(&self) -> &str {
        self.text.trim()
    }
}

pub(crate) fn parse_xml(xml: &str) -> Result<XmlElement, WfsError> {
    if xml.len() > MAX_XML_BYTES {
        return Err(WfsError::invalid_xml(format!(
            "The XML request exceeds the {MAX_XML_BYTES}-byte limit."
        )));
    }

    let mut stack: Vec<XmlElement> = Vec::new();
    let mut root: Option<XmlElement> = None;
    let mut pending: Option<(String, Vec<(String, String)>)> = None;
    let mut elements = 0usize;
    let mut text_tokens = 0usize;
    let mut text_bytes = 0usize;

    for token in xmlparser::Tokenizer::from(xml) {
        let token = token.map_err(|error| WfsError::invalid_xml(format!("Malformed XML: {error}")))?;

        match token {
            xmlparser::Token::ElementStart { local, .. } => {
                if pending.is_some() {
                    return Err(WfsError::invalid_xml("Unexpected nested element start."));
                }
                if stack.len() >= MAX_XML_DEPTH {
                    return Err(WfsError::invalid_xml(format!(
                        "The XML document exceeds the maximum nesting depth of {MAX_XML_DEPTH}."
                    )));
                }
                elements += 1;
                if elements > MAX_XML_ELEMENTS {
                    return Err(WfsError::invalid_xml(format!(
                        "The XML document exceeds the limit of {MAX_XML_ELEMENTS} elements."
                    )));
                }
                pending = Some((local.as_str().to_owned(), Vec::new()));
            }
            xmlparser::Token::Attribute { local, value, .. } => {
                let Some((_, attributes)) = pending.as_mut() else {
                    return Err(WfsError::invalid_xml("Attribute outside an element."));
                };
                if attributes.len() >= MAX_XML_ATTRIBUTES {
                    return Err(WfsError::invalid_xml(format!(
                        "An XML element has more than {MAX_XML_ATTRIBUTES} attributes."
                    )));
                }
                attributes.push((local.as_str().to_owned(), unescape(value.as_str())?));
            }
            xmlparser::Token::ElementEnd { end, .. } => match end {
                xmlparser::ElementEnd::Open => {
                    let (name, attributes) = pending
                        .take()
                        .ok_or_else(|| WfsError::invalid_xml("Element end without a start."))?;
                    stack.push(XmlElement::new(name, attributes));
                }
                xmlparser::ElementEnd::Empty => {
                    let (name, attributes) = pending
                        .take()
                        .ok_or_else(|| WfsError::invalid_xml("Empty element without a start."))?;
                    finish_element(XmlElement::new(name, attributes), &mut stack, &mut root)?;
                }
                xmlparser::ElementEnd::Close(..) => {
                    let element = stack
                        .pop()
                        .ok_or_else(|| WfsError::invalid_xml("Closing tag without an open element."))?;
                    finish_element(element, &mut stack, &mut root)?;
                }
            },
            xmlparser::Token::Text { text } => {
                text_tokens += 1;
                if text_tokens > MAX_XML_TEXT_TOKENS {
                    return Err(WfsError::invalid_xml("The XML document has too many text nodes."));
                }
                if let Some(current) = stack.last_mut() {
                    let decoded = unescape(text.as_str())?;
                    text_bytes = text_bytes
                        .checked_add(decoded.len())
                        .ok_or_else(|| WfsError::invalid_xml("The XML text size overflowed."))?;
                    if text_bytes > MAX_XML_TEXT_BYTES {
                        return Err(WfsError::invalid_xml(format!(
                            "The XML document exceeds the {MAX_XML_TEXT_BYTES}-byte text limit."
                        )));
                    }
                    current.text.push_str(&decoded);
                } else if !text.as_str().trim().is_empty() {
                    return Err(WfsError::invalid_xml("Text outside the root element."));
                }
            }
            xmlparser::Token::Cdata { text, .. } => {
                text_tokens += 1;
                if text_tokens > MAX_XML_TEXT_TOKENS {
                    return Err(WfsError::invalid_xml("The XML document has too many text nodes."));
                }
                let Some(current) = stack.last_mut() else {
                    return Err(WfsError::invalid_xml("CDATA outside the root element."));
                };
                text_bytes = text_bytes
                    .checked_add(text.as_str().len())
                    .ok_or_else(|| WfsError::invalid_xml("The XML text size overflowed."))?;
                if text_bytes > MAX_XML_TEXT_BYTES {
                    return Err(WfsError::invalid_xml(format!(
                        "The XML document exceeds the {MAX_XML_TEXT_BYTES}-byte text limit."
                    )));
                }
                current.text.push_str(text.as_str());
            }
            xmlparser::Token::Declaration { .. }
            | xmlparser::Token::ProcessingInstruction { .. }
            | xmlparser::Token::Comment { .. } => {}
            xmlparser::Token::DtdStart { .. }
            | xmlparser::Token::EmptyDtd { .. }
            | xmlparser::Token::EntityDeclaration { .. }
            | xmlparser::Token::DtdEnd { .. } => {
                return Err(WfsError::invalid_xml(
                    "XML DTD and entity declarations are not allowed.",
                ));
            }
        }
    }

    if pending.is_some() || !stack.is_empty() {
        return Err(WfsError::invalid_xml("Unexpected end of the XML document."));
    }

    root.ok_or_else(|| WfsError::invalid_xml("The XML document has no root element."))
}

fn finish_element(
    element: XmlElement,
    stack: &mut [XmlElement],
    root: &mut Option<XmlElement>,
) -> Result<(), WfsError> {
    if let Some(parent) = stack.last_mut() {
        if parent.children.len() >= MAX_XML_CHILDREN {
            return Err(WfsError::invalid_xml(format!(
                "An XML element has more than {MAX_XML_CHILDREN} child elements."
            )));
        }
        parent.children.push(element);
    } else if root.is_some() {
        return Err(WfsError::invalid_xml(
            "The XML document has more than one root element.",
        ));
    } else {
        *root = Some(element);
    }

    Ok(())
}

fn unescape(value: &str) -> Result<String, WfsError> {
    if !value.contains('&') {
        return Ok(value.to_owned());
    }

    let mut decoded = String::with_capacity(value.len());
    let mut rest = value;

    while let Some(index) = rest.find('&') {
        decoded.push_str(&rest[..index]);
        let after = &rest[index + 1..];
        let Some(semicolon) = after.find(';') else {
            return Err(WfsError::invalid_xml("Unterminated XML reference."));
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
                let valid = code.is_some_and(|code| {
                    code == 0x9
                        || code == 0xA
                        || code == 0xD
                        || (0x20..=0xD7FF).contains(&code)
                        || (0xE000..=0xFFFD).contains(&code)
                        || (0x10000..=0x10FFFF).contains(&code)
                });
                let character = code
                    .filter(|_| valid)
                    .and_then(char::from_u32)
                    .ok_or_else(|| WfsError::invalid_xml(format!("Invalid XML character reference `&{reference};`.")))?;
                decoded.push(character);
            }
            _ => {
                return Err(WfsError::invalid_xml(format!(
                    "Unsupported XML entity reference `&{reference};`."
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

    #[test]
    fn parses_builtin_and_numeric_references() {
        let root = parse_xml(r#"<root a="x &amp; y">A &lt; B &#65; &#x42;</root>"#).unwrap();
        assert_eq!(root.attribute("a"), Some("x & y"));
        assert_eq!(root.text, "A < B A B");
    }

    #[test]
    fn rejects_dtd_entity_and_unknown_entity_references() {
        for xml in [
            "<!DOCTYPE root [<!ENTITY x \"boom\">]><root>&x;</root>",
            "<!DOCTYPE root><root/>",
            "<root>&unknown;</root>",
            "<root>&#0;</root>",
        ] {
            assert!(parse_xml(xml).is_err(), "{xml}");
        }
    }

    #[test]
    fn rejects_oversized_and_deep_documents() {
        let oversized = format!("<root>{}</root>", "x".repeat(MAX_XML_BYTES));
        assert!(parse_xml(&oversized).is_err());

        let deep = format!("{}{}", "<a>".repeat(MAX_XML_DEPTH + 1), "</a>".repeat(MAX_XML_DEPTH + 1));
        assert!(parse_xml(&deep).is_err());
    }

    #[test]
    fn escapes_xml_text_and_attributes() {
        assert_eq!(
            super::super::error::escape_xml("<a & \"b\">'c'"),
            "&lt;a &amp; &quot;b&quot;&gt;&apos;c&apos;"
        );
    }
}
