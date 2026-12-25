/// A WFS 2.0 request error that maps to an OWS exception report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WfsError {
    pub code: &'static str,
    pub message: String,
    pub locator: Option<String>,
}

impl WfsError {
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

    pub fn feature_type_not_found(value: &str) -> Self {
        Self::invalid(
            "TYPENAMES",
            format!("The feature type `{value}` does not exist or is not public."),
        )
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

    pub fn not_authenticated() -> Self {
        Self {
            code: "NotAuthenticated",
            message: "A valid bearer token is required for WFS transactions.".to_owned(),
            locator: Some("AUTHORIZATION".to_owned()),
        }
    }

    pub fn permission_denied(message: impl Into<String>) -> Self {
        Self {
            code: "PermissionDenied",
            message: message.into(),
            locator: None,
        }
    }

    pub fn processing_failed(message: impl Into<String>) -> Self {
        Self {
            code: "OperationProcessingFailed",
            message: message.into(),
            locator: None,
        }
    }

    pub fn invalid_xml(message: impl Into<String>) -> Self {
        Self::invalid("REQUEST", message)
    }

    /// Server-side failures answer with 500; request errors answer with 400 and
    /// authentication or authorization failures answer with 401 and 403.
    pub fn status_code(&self) -> u16 {
        match self.code {
            "NotAuthenticated" => 401,
            "PermissionDenied" => 403,
            "NoApplicableCode" => 500,
            _ => 400,
        }
    }

    pub fn is_server_error(&self) -> bool {
        self.code == "NoApplicableCode"
    }

    /// Render the error as an OWS 1.1 exception report, as WFS 2.0 requires.
    pub fn exception_xml(&self) -> String {
        let mut locator = String::new();

        if let Some(value) = &self.locator {
            locator = format!(" locator=\"{}\"", escape_xml(value));
        }

        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <ows:ExceptionReport xmlns:ows=\"http://www.opengis.net/ows/1.1\" version=\"2.0.0\">\n\
             \x20 <ows:Exception exceptionCode=\"{}\"{locator}>\n\
             \x20   <ows:ExceptionText>{}</ows:ExceptionText>\n\
             \x20 </ows:Exception>\n\
             </ows:ExceptionReport>\n",
            self.code,
            escape_xml(&self.message),
        )
    }
}

pub(crate) fn escape_xml(value: &str) -> String {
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
        let error = WfsError::invalid("TYPENAMES", "Bad <type> & name");
        let xml = error.exception_xml();

        assert_eq!(error.status_code(), 400);
        assert!(xml.contains("xmlns:ows=\"http://www.opengis.net/ows/1.1\""));
        assert!(xml.contains("exceptionCode=\"InvalidParameterValue\""));
        assert!(xml.contains("locator=\"TYPENAMES\""));
        assert!(xml.contains("Bad &lt;type&gt; &amp; name"));
        assert_eq!(WfsError::not_authenticated().status_code(), 401);
        assert_eq!(WfsError::permission_denied("no").status_code(), 403);
        assert_eq!(WfsError::no_applicable_code("no").status_code(), 500);
    }
}
