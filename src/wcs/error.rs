/// A WCS 2.0.1 request error that maps to an OWS exception report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WcsError {
    pub code: &'static str,
    pub message: String,
    pub locator: Option<String>,
}

impl WcsError {
    pub fn missing(locator: &str) -> Self {
        Self {
            code: "MissingParameterValue",
            message: format!("The `{locator}` parameter is required."),
            locator: Some(locator.to_owned()),
        }
    }

    pub fn invalid(locator: &str, message: impl Into<String>) -> Self {
        Self {
            code: "InvalidParameterValue",
            message: message.into(),
            locator: Some(locator.to_owned()),
        }
    }

    pub fn coverage_not_found(value: &str) -> Self {
        Self {
            code: "InvalidParameterValue",
            message: format!("The coverage `{value}` does not exist or is not public."),
            locator: Some("COVERAGEID".to_owned()),
        }
    }

    pub fn operation_not_supported(value: &str) -> Self {
        Self {
            code: "OperationNotSupported",
            message: format!("The operation `{value}` is not supported."),
            locator: Some("REQUEST".to_owned()),
        }
    }

    pub fn no_applicable_code(message: impl Into<String>) -> Self {
        Self {
            code: "NoApplicableCode",
            message: message.into(),
            locator: None,
        }
    }

    pub fn timeout() -> Self {
        Self::no_applicable_code("Reading the coverage for this request timed out.")
    }

    /// Server-side failures answer with 500; request errors answer with 400.
    pub fn is_server_error(&self) -> bool {
        self.code == "NoApplicableCode"
    }

    /// Render the error as an OWS 2.0 exception report.
    pub fn exception_xml(&self) -> String {
        let mut locator = String::new();

        if let Some(value) = &self.locator {
            locator = format!(" locator=\"{}\"", escape(value));
        }

        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <ows:ExceptionReport xmlns:ows=\"http://www.opengis.net/ows/2.0\" version=\"2.0.0\">\n\
             \x20 <ows:Exception exceptionCode=\"{}\"{locator}>\n\
             \x20   <ows:ExceptionText>{}</ows:ExceptionText>\n\
             \x20 </ows:Exception>\n\
             </ows:ExceptionReport>\n",
            self.code,
            escape(&self.message),
        )
    }
}

pub(super) fn escape(value: &str) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_ows_exception_reports() {
        let xml = WcsError::coverage_not_found("a<b").exception_xml();

        assert!(xml.contains("xmlns:ows=\"http://www.opengis.net/ows/2.0\""));
        assert!(xml.contains("exceptionCode=\"InvalidParameterValue\""));
        assert!(xml.contains("locator=\"COVERAGEID\""));
        assert!(xml.contains("a&lt;b"));
    }
}
