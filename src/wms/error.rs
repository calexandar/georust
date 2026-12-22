/// A WMS request error that maps to a service exception.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WmsError {
    pub code: &'static str,
    pub message: String,
    pub locator: Option<String>,
}

impl WmsError {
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

    pub fn invalid_crs(value: &str) -> Self {
        Self {
            code: "InvalidCRS",
            message: format!("The CRS `{value}` is not supported."),
            locator: Some("CRS".to_owned()),
        }
    }

    pub fn invalid_format(value: &str) -> Self {
        Self {
            code: "InvalidFormat",
            message: format!("The format `{value}` is not supported."),
            locator: Some("FORMAT".to_owned()),
        }
    }

    pub fn layer_not_defined(value: &str) -> Self {
        Self {
            code: "LayerNotDefined",
            message: format!("The layer `{value}` does not exist or is not public."),
            locator: Some("LAYERS".to_owned()),
        }
    }

    pub fn style_not_defined(value: &str) -> Self {
        Self {
            code: "StyleNotDefined",
            message: format!("The style `{value}` is not available."),
            locator: Some("STYLES".to_owned()),
        }
    }

    pub fn layer_not_queryable(value: &str) -> Self {
        Self {
            code: "LayerNotQueryable",
            message: format!("The layer `{value}` is not in the requested LAYERS."),
            locator: Some("QUERY_LAYERS".to_owned()),
        }
    }

    pub fn raster_not_queryable(value: &str) -> Self {
        Self {
            code: "LayerNotQueryable",
            message: format!("The raster layer `{value}` does not support GetFeatureInfo."),
            locator: Some("QUERY_LAYERS".to_owned()),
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

    pub fn too_many_features() -> Self {
        Self {
            code: "InvalidParameterValue",
            message: "The requested extent contains more features than the map may render.".to_owned(),
            locator: Some("BBOX".to_owned()),
        }
    }

    pub fn timeout() -> Self {
        Self::no_applicable_code("Reading the data for this request timed out.")
    }

    /// Whether the exception is a server-side failure rather than a request
    /// error. WMS answers server failures with a 500 and request errors with a
    /// 400.
    pub fn is_server_error(&self) -> bool {
        self.code == "NoApplicableCode"
    }

    /// Render the exception as a WMS 1.3.0 service exception report.
    pub fn exception_xml(&self) -> String {
        let mut locator = String::new();

        if let Some(value) = &self.locator {
            locator = format!(" locator=\"{}\"", escape(value));
        }

        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <ServiceExceptionReport version=\"1.3.0\" xmlns=\"http://www.opengis.net/ogc\">\n\
             \x20 <ServiceException code=\"{}\"{locator}>{}</ServiceException>\n\
             </ServiceExceptionReport>\n",
            self.code,
            escape(&self.message),
        )
    }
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
