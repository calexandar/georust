use std::fmt;
use std::str::FromStr;

/// The canonical URI of OGC CRS84.
pub const CRS84_URI: &str = "http://www.opengis.net/def/crs/OGC/1.3/CRS84";

const EPSG_4326_URI: &str = "http://www.opengis.net/def/crs/EPSG/0/4326";
const EPSG_3857_URI: &str = "http://www.opengis.net/def/crs/EPSG/0/3857";

/// The order in which a CRS exposes its two horizontal axes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisOrder {
    /// First axis is easting or longitude, second is northing or latitude.
    EastingNorthing,
    /// First axis is northing or latitude, second is easting or longitude.
    NorthingEasting,
}

impl AxisOrder {
    /// Convert protocol axis order into x/y order.
    pub fn to_xy(self, first: f64, second: f64) -> (f64, f64) {
        match self {
            Self::EastingNorthing => (first, second),
            Self::NorthingEasting => (second, first),
        }
    }

    /// Convert x/y order into protocol axis order.
    pub fn to_authority(self, x: f64, y: f64) -> (f64, f64) {
        match self {
            Self::EastingNorthing => (x, y),
            Self::NorthingEasting => (y, x),
        }
    }
}

/// A coordinate reference system supported by this crate.
///
/// The registry is deliberately small: every entry has an explicit axis order
/// and a tested projection definition. Adding a CRS is a deliberate change to
/// this enum and [`Crs::SUPPORTED`], not an open-ended code lookup.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Crs {
    /// OGC:CRS84, longitude/latitude on WGS 84.
    Crs84,
    /// EPSG:4326, latitude/longitude on WGS 84.
    Epsg4326,
    /// EPSG:3857, Web Mercator easting/northing in metres.
    Epsg3857,
}

impl Crs {
    /// The supported CRSs in advertisement order. The first entry is the
    /// service default.
    pub const SUPPORTED: [Self; 3] = [Self::Crs84, Self::Epsg4326, Self::Epsg3857];

    /// The canonical OGC URI used in collection metadata and `Content-Crs`.
    pub const fn uri(self) -> &'static str {
        match self {
            Self::Crs84 => CRS84_URI,
            Self::Epsg4326 => EPSG_4326_URI,
            Self::Epsg3857 => EPSG_3857_URI,
        }
    }

    /// The WMS 1.3.0 `CRS` identifier.
    pub const fn wms_name(self) -> &'static str {
        match self {
            Self::Crs84 => "CRS:84",
            Self::Epsg4326 => "EPSG:4326",
            Self::Epsg3857 => "EPSG:3857",
        }
    }

    /// The EPSG code whose definition represents this CRS internally.
    pub const fn srid(self) -> i32 {
        match self {
            Self::Crs84 | Self::Epsg4326 => 4326,
            Self::Epsg3857 => 3857,
        }
    }

    pub const fn axis_order(self) -> AxisOrder {
        match self {
            Self::Crs84 | Self::Epsg3857 => AxisOrder::EastingNorthing,
            Self::Epsg4326 => AxisOrder::NorthingEasting,
        }
    }

    pub const fn is_geographic(self) -> bool {
        !matches!(self, Self::Epsg3857)
    }

    /// Convert axis-order coordinates into x/y coordinates.
    pub fn to_xy(self, first: f64, second: f64) -> (f64, f64) {
        self.axis_order().to_xy(first, second)
    }

    /// Convert x/y coordinates into axis-order coordinates.
    pub fn to_authority(self, x: f64, y: f64) -> (f64, f64) {
        self.axis_order().to_authority(x, y)
    }

    /// Parse an OGC CRS URI, an `urn:ogc:def:crs:` identifier, or the
    /// `EPSG:<code>` shorthand.
    ///
    /// Unknown but well-formed CRSs return [`CrsError::Unsupported`]; values
    /// that do not identify a CRS at all return [`CrsError::Malformed`].
    pub fn parse(value: &str) -> Result<Self, CrsError> {
        let value = value.trim();

        if value.is_empty() {
            return Err(CrsError::Malformed(value.to_owned()));
        }

        let normalized = value.to_ascii_lowercase();

        if normalized == "crs84"
            || normalized == "crs:84"
            || normalized == "ogc:crs84"
            || (normalized.contains("ogc") && normalized.ends_with("/crs84"))
            || (normalized.starts_with("urn:ogc:def:crs:ogc:") && normalized.ends_with(":crs84"))
        {
            return Ok(Self::Crs84);
        }

        let code = if let Some(code) = normalized.strip_prefix("epsg:") {
            Some(code)
        } else if normalized.contains("/def/crs/epsg/") || normalized.starts_with("urn:ogc:def:crs:epsg:") {
            normalized.rsplit(['/', ':']).next()
        } else {
            None
        };

        let Some(code) = code else {
            return Err(CrsError::Malformed(value.to_owned()));
        };

        let Ok(code) = code.parse::<u16>() else {
            return Err(CrsError::Malformed(value.to_owned()));
        };

        match code {
            4326 => Ok(Self::Epsg4326),
            3857 => Ok(Self::Epsg3857),
            _ => Err(CrsError::Unsupported(value.to_owned())),
        }
    }
}

impl fmt::Display for Crs {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.uri())
    }
}

impl FromStr for Crs {
    type Err = CrsError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CrsError {
    #[error("`{0}` is not a recognized CRS identifier")]
    Malformed(String),
    #[error("CRS `{0}` is not supported")]
    Unsupported(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_serializes_supported_crs_values() {
        for (value, expected) in [
            (CRS84_URI, Crs::Crs84),
            ("urn:ogc:def:crs:OGC:1.3:CRS84", Crs::Crs84),
            ("OGC:CRS84", Crs::Crs84),
            ("CRS84", Crs::Crs84),
            ("CRS:84", Crs::Crs84),
            ("EPSG:4326", Crs::Epsg4326),
            ("epsg:4326", Crs::Epsg4326),
            (EPSG_4326_URI, Crs::Epsg4326),
            ("urn:ogc:def:crs:EPSG::4326", Crs::Epsg4326),
            ("urn:ogc:def:crs:EPSG:6.6:4326", Crs::Epsg4326),
            (EPSG_3857_URI, Crs::Epsg3857),
            ("EPSG:3857", Crs::Epsg3857),
        ] {
            assert_eq!(Crs::parse(value).expect(value), expected, "{value}");
            assert_eq!(expected.to_string(), expected.uri());
        }
    }

    #[test]
    fn rejects_unsupported_and_malformed_crs_values() {
        assert!(matches!(Crs::parse("EPSG:2154"), Err(CrsError::Unsupported(_))));
        assert!(matches!(
            Crs::parse("http://example.com/crs"),
            Err(CrsError::Malformed(_))
        ));
        assert!(matches!(Crs::parse("EPSG:not-a-code"), Err(CrsError::Malformed(_))));
        assert!(matches!(Crs::parse(""), Err(CrsError::Malformed(_))));
    }

    #[test]
    fn makes_axis_order_explicit() {
        assert_eq!(Crs::Crs84.axis_order(), AxisOrder::EastingNorthing);
        assert_eq!(Crs::Epsg4326.axis_order(), AxisOrder::NorthingEasting);
        assert_eq!(Crs::Epsg3857.axis_order(), AxisOrder::EastingNorthing);

        assert_eq!(Crs::Crs84.to_xy(2.3522, 48.8566), (2.3522, 48.8566));
        assert_eq!(Crs::Epsg4326.to_xy(48.8566, 2.3522), (2.3522, 48.8566));
        assert_eq!(Crs::Epsg4326.to_authority(2.3522, 48.8566), (48.8566, 2.3522));
    }

    #[test]
    fn keeps_the_supported_registry_in_advertisement_order() {
        assert_eq!(Crs::SUPPORTED[0], Crs::Crs84);
        assert_eq!(Crs::SUPPORTED[0].uri(), CRS84_URI);
        assert_eq!(Crs::SUPPORTED.map(Crs::uri), [CRS84_URI, EPSG_4326_URI, EPSG_3857_URI]);
    }
}
