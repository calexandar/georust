use std::fmt::Write;

use georust_geometry::{BoundingBox, Crs, Transformer};
use georust_raster::ColorMap;

use crate::http::handlers::ogc::{PublishedCollection, PublishedRaster};

/// Build the WMS 1.3.0 capabilities document for the current public layers.
pub fn capabilities_xml(collections: &[PublishedCollection], rasters: &[PublishedRaster]) -> String {
    let mut xml = String::with_capacity(4096);

    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<WMS_Capabilities version=\"1.3.0\" \
         xmlns=\"http://www.opengis.net/wms\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:schemaLocation=\"http://www.opengis.net/wms \
         http://schemas.opengis.net/wms/1.3.0/capabilities_1_3_0.xsd\">\n",
    );
    xml.push_str("  <Service>\n");
    xml.push_str("    <Name>WMS</Name>\n");
    xml.push_str("    <Title>GeoRust WMS</Title>\n");
    xml.push_str("    <Abstract>Map rendering for published GeoRust layers.</Abstract>\n");
    xml.push_str("    <OnlineResource xlink:type=\"simple\" xlink:href=\"/wms\"/>\n");
    xml.push_str("  </Service>\n");
    xml.push_str("  <Capability>\n");
    xml.push_str("    <Request>\n");
    xml.push_str("      <GetCapabilities>\n");
    xml.push_str("        <Format>text/xml</Format>\n");
    xml.push_str("        <DCPType><HTTP><Get><OnlineResource xlink:type=\"simple\" xlink:href=\"/wms\"/></Get></HTTP></DCPType>\n");
    xml.push_str("      </GetCapabilities>\n");
    xml.push_str("      <GetMap>\n");
    xml.push_str("        <Format>image/png</Format>\n");
    xml.push_str("        <DCPType><HTTP><Get><OnlineResource xlink:type=\"simple\" xlink:href=\"/wms\"/></Get></HTTP></DCPType>\n");
    xml.push_str("      </GetMap>\n");
    xml.push_str("      <GetFeatureInfo>\n");
    xml.push_str("        <Format>application/json</Format>\n");
    xml.push_str("        <DCPType><HTTP><Get><OnlineResource xlink:type=\"simple\" xlink:href=\"/wms\"/></Get></HTTP></DCPType>\n");
    xml.push_str("      </GetFeatureInfo>\n");
    xml.push_str("    </Request>\n");
    xml.push_str("    <Exception>\n");
    xml.push_str("      <Format>XML</Format>\n");
    xml.push_str("    </Exception>\n");
    xml.push_str("    <Layer>\n");
    xml.push_str("      <Title>GeoRust layers</Title>\n");

    for crs in Crs::SUPPORTED {
        let _ = writeln!(xml, "      <CRS>{}</CRS>", crs.wms_name());
    }

    enum PublishedLayer<'a> {
        Vector(&'a PublishedCollection),
        Raster(&'a PublishedRaster),
    }

    impl PublishedLayer<'_> {
        fn name(&self) -> &str {
            match self {
                Self::Vector(collection) => &collection.layer.name,
                Self::Raster(raster) => &raster.layer.name,
            }
        }
    }

    let mut layers: Vec<PublishedLayer<'_>> = collections
        .iter()
        .map(PublishedLayer::Vector)
        .chain(rasters.iter().map(PublishedLayer::Raster))
        .collect();
    layers.sort_by(|left, right| left.name().cmp(right.name()));

    for published in layers {
        match published {
            PublishedLayer::Vector(collection) => write_layer(&mut xml, collection),
            PublishedLayer::Raster(raster) => write_raster_layer(&mut xml, raster),
        }
    }

    xml.push_str("    </Layer>\n");
    xml.push_str("  </Capability>\n");
    xml.push_str("</WMS_Capabilities>\n");

    xml
}

fn write_layer(xml: &mut String, collection: &PublishedCollection) {
    let layer = &collection.layer;
    let metadata = collection.metadata();

    let _ = writeln!(xml, "      <Layer queryable=\"1\">");
    let _ = writeln!(xml, "        <Name>{}</Name>", escape(&layer.public_id.to_string()));
    let _ = writeln!(xml, "        <Title>{}</Title>", escape(&layer.title));

    if let Some(abstract_text) = &layer.abstract_text {
        let _ = writeln!(xml, "        <Abstract>{}</Abstract>", escape(abstract_text));
    }

    for crs in Crs::SUPPORTED {
        let _ = writeln!(xml, "        <CRS>{}</CRS>", crs.wms_name());
    }

    if let Some(extent) = metadata.extent {
        write_extent(xml, extent);
    }

    xml.push_str("        <Style>\n");
    xml.push_str("          <Name>default</Name>\n");
    xml.push_str("          <Title>Default</Title>\n");
    xml.push_str("        </Style>\n");

    for style in &collection.styles {
        let _ = writeln!(xml, "        <Style>");
        let _ = writeln!(xml, "          <Name>{}</Name>", escape(&style.name));
        let _ = writeln!(xml, "          <Title>{}</Title>", escape(&style.title));

        if let Some(description) = &style.description {
            let _ = writeln!(xml, "          <Abstract>{}</Abstract>", escape(description));
        }

        xml.push_str("        </Style>\n");
    }

    xml.push_str("      </Layer>\n");
}

fn write_raster_layer(xml: &mut String, raster: &PublishedRaster) {
    let layer = &raster.layer;

    let _ = writeln!(xml, "      <Layer queryable=\"0\">");
    let _ = writeln!(xml, "        <Name>{}</Name>", escape(&layer.public_id.to_string()));
    let _ = writeln!(xml, "        <Title>{}</Title>", escape(&layer.title));

    if let Some(abstract_text) = &layer.abstract_text {
        let _ = writeln!(xml, "        <Abstract>{}</Abstract>", escape(abstract_text));
    }

    for crs in Crs::SUPPORTED {
        let _ = writeln!(xml, "        <CRS>{}</CRS>", crs.wms_name());
    }

    if let Some(extent) = raster.extent_in(Crs::Crs84) {
        write_extent(xml, extent);
    }

    xml.push_str("        <Style>\n");
    xml.push_str("          <Name>default</Name>\n");
    xml.push_str("          <Title>Default</Title>\n");
    xml.push_str("        </Style>\n");

    for color_map in ColorMap::ALL {
        let _ = writeln!(xml, "        <Style>");
        let _ = writeln!(xml, "          <Name>{}</Name>", color_map.name());
        let _ = writeln!(xml, "          <Title>{}</Title>", color_map.name());
        xml.push_str("        </Style>\n");
    }

    xml.push_str("      </Layer>\n");
}

fn write_extent(xml: &mut String, extent: [f64; 4]) {
    let [min_x, min_y, max_x, max_y] = extent;

    xml.push_str("        <EX_GeographicBoundingBox>\n");
    let _ = writeln!(xml, "          <westBoundLongitude>{min_x}</westBoundLongitude>");
    let _ = writeln!(xml, "          <eastBoundLongitude>{max_x}</eastBoundLongitude>");
    let _ = writeln!(xml, "          <southBoundLatitude>{min_y}</southBoundLatitude>");
    let _ = writeln!(xml, "          <northBoundLatitude>{max_y}</northBoundLatitude>");
    xml.push_str("        </EX_GeographicBoundingBox>\n");
    if let Ok(bbox) = BoundingBox::new(min_x, min_y, max_x, max_y) {
        write_bounding_box(xml, Crs::Crs84, bbox);

        if let Ok(projected) = transform(bbox, Crs::Epsg3857) {
            write_bounding_box(xml, Crs::Epsg3857, projected);
        }

        write_bounding_box(xml, Crs::Epsg4326, bbox);
    }
}

fn write_bounding_box(xml: &mut String, crs: Crs, bbox: BoundingBox) {
    let (min_first, min_second) = crs.to_authority(bbox.min_x, bbox.min_y);
    let (max_first, max_second) = crs.to_authority(bbox.max_x, bbox.max_y);

    let _ = writeln!(
        xml,
        "        <BoundingBox CRS=\"{}\" minx=\"{min_first}\" miny=\"{min_second}\" maxx=\"{max_first}\" maxy=\"{max_second}\"/>",
        crs.wms_name()
    );
}

fn transform(bbox: BoundingBox, target: Crs) -> Result<BoundingBox, georust_geometry::TransformError> {
    Transformer::new(Crs::Crs84, target)?.transform_bounding_box(&bbox)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_xml_text() {
        assert_eq!(escape("A & B < C"), "A &amp; B &lt; C");
    }
}
