use std::fmt::Write;

use georust_geometry::Crs;

use super::error::escape;
use crate::http::handlers::ogc::PublishedRaster;

struct Axes {
    labels: &'static str,
    uoms: &'static str,
    lat_first: bool,
}

fn axes(crs: Crs) -> Axes {
    match crs {
        Crs::Epsg4326 => Axes {
            labels: "Lat Long",
            uoms: "deg deg",
            lat_first: true,
        },
        Crs::Crs84 => Axes {
            labels: "Long Lat",
            uoms: "deg deg",
            lat_first: false,
        },
        Crs::Epsg3857 => Axes {
            labels: "X Y",
            uoms: "m m",
            lat_first: false,
        },
    }
}

fn authority_pair(lat_first: bool, x: f64, y: f64) -> (f64, f64) {
    if lat_first { (y, x) } else { (x, y) }
}

/// Build the WCS 2.0.1 capabilities document for published raster layers.
pub fn capabilities_xml(rasters: &[PublishedRaster]) -> String {
    let mut xml = String::with_capacity(4096);

    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<wcs:Capabilities version=\"2.0.1\" \
         xmlns:wcs=\"http://www.opengis.net/wcs/2.0\" \
         xmlns:ows=\"http://www.opengis.net/ows/2.0\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:schemaLocation=\"http://www.opengis.net/wcs/2.0 \
         http://schemas.opengis.net/wcs/2.0/wcsAll.xsd\">\n",
    );
    xml.push_str("  <ows:ServiceIdentification>\n");
    xml.push_str("    <ows:Title>GeoRust WCS</ows:Title>\n");
    xml.push_str("    <ows:Abstract>Coverage access for published GeoRust raster layers.</ows:Abstract>\n");
    xml.push_str("    <ows:ServiceType>WCS</ows:ServiceType>\n");
    xml.push_str("    <ows:ServiceTypeVersion>2.0.1</ows:ServiceTypeVersion>\n");
    xml.push_str("  </ows:ServiceIdentification>\n");
    xml.push_str("  <ows:OperationsMetadata>\n");

    for operation in ["GetCapabilities", "DescribeCoverage", "GetCoverage"] {
        let _ = writeln!(xml, "    <ows:Operation name=\"{operation}\">");
        xml.push_str("      <ows:DCP><ows:HTTP><ows:Get xlink:href=\"/wcs\"/></ows:HTTP></ows:DCP>\n");
        xml.push_str("    </ows:Operation>\n");
    }

    xml.push_str("  </ows:OperationsMetadata>\n");
    xml.push_str("  <wcs:Contents>\n");

    for raster in rasters {
        write_coverage_summary(&mut xml, raster);
    }

    xml.push_str("  </wcs:Contents>\n");
    xml.push_str("</wcs:Capabilities>\n");

    xml
}

fn write_coverage_summary(xml: &mut String, raster: &PublishedRaster) {
    let layer = &raster.layer;
    let coverage_id = layer.public_id.to_string();

    xml.push_str("    <wcs:CoverageSummary>\n");
    let _ = writeln!(xml, "      <ows:Title>{}</ows:Title>", escape(&layer.title));

    if let Some(abstract_text) = &layer.abstract_text {
        let _ = writeln!(xml, "      <ows:Abstract>{}</ows:Abstract>", escape(abstract_text));
    }

    if let Some(extent) = raster.extent_in(Crs::Crs84) {
        xml.push_str("      <ows:WGS84BoundingBox>\n");
        let _ = writeln!(
            xml,
            "        <ows:LowerCorner>{} {}</ows:LowerCorner>",
            extent[0], extent[1]
        );
        let _ = writeln!(
            xml,
            "        <ows:UpperCorner>{} {}</ows:UpperCorner>",
            extent[2], extent[3]
        );
        xml.push_str("      </ows:WGS84BoundingBox>\n");
    }

    let _ = writeln!(xml, "      <wcs:CoverageId>{coverage_id}</wcs:CoverageId>");
    xml.push_str("      <wcs:CoverageSubtype>RectifiedGridCoverage</wcs:CoverageSubtype>\n");
    xml.push_str("    </wcs:CoverageSummary>\n");
}

/// Build the `wcs:CoverageDescriptions` document for the requested rasters.
pub fn describe_xml(rasters: &[PublishedRaster]) -> String {
    let mut xml = String::with_capacity(4096);

    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(
        "<wcs:CoverageDescriptions \
         xmlns:wcs=\"http://www.opengis.net/wcs/2.0\" \
         xmlns:gml=\"http://www.opengis.net/gml/3.2\" \
         xmlns:gmlcov=\"http://www.opengis.net/gmlcov/1.0\" \
         xmlns:swes=\"http://www.opengis.net/swes/2.0\" \
         xmlns:swe=\"http://www.opengis.net/swe/2.0\" \
         xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         xsi:schemaLocation=\"http://www.opengis.net/wcs/2.0 \
         http://schemas.opengis.net/wcs/2.0/wcsAll.xsd\">\n",
    );

    for raster in rasters {
        write_coverage_description(&mut xml, raster);
    }

    xml.push_str("</wcs:CoverageDescriptions>\n");
    xml
}

fn write_coverage_description(xml: &mut String, raster: &PublishedRaster) {
    let layer = &raster.layer;
    let coverage_id = layer.public_id.to_string();
    let crs_uri = raster.crs.uri();
    let axes = axes(raster.crs);
    let [origin_x, pixel_width, _, origin_y, _, pixel_height] = raster.layout.geo_transform;
    let extent = raster.grid_extent().unwrap_or([origin_x, origin_y, origin_x, origin_y]);
    let (lower_first, lower_second) = authority_pair(axes.lat_first, extent[0], extent[1]);
    let (upper_first, upper_second) = authority_pair(axes.lat_first, extent[2], extent[3]);
    let (origin_first, origin_second) = authority_pair(axes.lat_first, origin_x, origin_y);
    let column_vector = if axes.lat_first {
        format!("0 {pixel_width}")
    } else {
        format!("{pixel_width} 0")
    };
    let row_vector = if axes.lat_first {
        format!("{pixel_height} 0")
    } else {
        format!("0 {pixel_height}")
    };

    let _ = writeln!(
        xml,
        "  <wcs:CoverageDescription gml:id=\"coverage-{}\">",
        escape(&coverage_id)
    );

    if let Some(abstract_text) = &layer.abstract_text {
        let _ = writeln!(xml, "    <gml:description>{}</gml:description>", escape(abstract_text));
    }

    let _ = writeln!(xml, "    <gml:name>{}</gml:name>", escape(&coverage_id));
    xml.push_str("    <gml:boundedBy>\n");
    let _ = writeln!(
        xml,
        "      <gml:Envelope srsName=\"{}\" axisLabels=\"{}\" uomLabels=\"{}\" srsDimension=\"2\">",
        crs_uri, axes.labels, axes.uoms
    );
    let _ = writeln!(
        xml,
        "        <gml:lowerCorner>{lower_first} {lower_second}</gml:lowerCorner>"
    );
    let _ = writeln!(
        xml,
        "        <gml:upperCorner>{upper_first} {upper_second}</gml:upperCorner>"
    );
    xml.push_str("      </gml:Envelope>\n");
    xml.push_str("    </gml:boundedBy>\n");
    let _ = writeln!(xml, "    <wcs:CoverageId>{}</wcs:CoverageId>", escape(&coverage_id));
    xml.push_str("    <wcs:ServiceParameters>\n");
    xml.push_str("      <wcs:CoverageSubtype>RectifiedGridCoverage</wcs:CoverageSubtype>\n");
    xml.push_str("      <wcs:NativeFormat>image/tiff</wcs:NativeFormat>\n");
    xml.push_str("    </wcs:ServiceParameters>\n");
    xml.push_str("    <gmlcov:rangeType>\n");
    xml.push_str("      <swe:DataRecord>\n");

    for band in &raster.raster.bands {
        let _ = writeln!(xml, "        <swe:field name=\"band-{}\">", band.index);
        xml.push_str("          <swe:Quantity definition=\"http://www.opengis.net/def/property/OGC/0/Band\">\n");
        let _ = writeln!(
            xml,
            "            <swe:description>{}</swe:description>",
            escape(&band.data_type)
        );
        let _ = writeln!(xml, "            <swe:label>Band {}</swe:label>", band.index);
        xml.push_str("            <swe:uom code=\"1\"/>\n");

        if let Some(nodata) = band.nodata {
            xml.push_str("            <swe:nilValues>\n");
            xml.push_str("              <swe:NilValues>\n");
            let _ = writeln!(
                xml,
                "                <swe:nilValue reason=\"NoData\">{nodata}</swe:nilValue>"
            );
            xml.push_str("              </swe:NilValues>\n");
            xml.push_str("            </swe:nilValues>\n");
        }

        xml.push_str("          </swe:Quantity>\n");
        xml.push_str("        </swe:field>\n");
    }

    xml.push_str("      </swe:DataRecord>\n");
    xml.push_str("    </gmlcov:rangeType>\n");
    xml.push_str("    <gml:domainSet>\n");
    let _ = writeln!(
        xml,
        "      <gml:RectifiedGrid dimension=\"2\" gml:id=\"grid-{}\">",
        escape(&coverage_id)
    );
    xml.push_str("        <gml:limits>\n");
    xml.push_str("          <gml:GridEnvelope>\n");
    xml.push_str("            <gml:low>0 0</gml:low>\n");
    let _ = writeln!(
        xml,
        "            <gml:high>{} {}</gml:high>",
        raster.layout.width.saturating_sub(1),
        raster.layout.height.saturating_sub(1)
    );
    xml.push_str("          </gml:GridEnvelope>\n");
    xml.push_str("        </gml:limits>\n");
    let _ = writeln!(xml, "        <gml:axisLabels>{}</gml:axisLabels>", axes.labels);
    xml.push_str("        <gml:origin>\n");
    let _ = writeln!(
        xml,
        "          <gml:Point gml:id=\"origin-{}\" srsName=\"{}\">",
        escape(&coverage_id),
        crs_uri
    );
    let _ = writeln!(xml, "            <gml:pos>{origin_first} {origin_second}</gml:pos>");
    xml.push_str("          </gml:Point>\n");
    xml.push_str("        </gml:origin>\n");
    let _ = writeln!(
        xml,
        "        <gml:offsetVector srsName=\"{crs_uri}\">{column_vector}</gml:offsetVector>"
    );
    let _ = writeln!(
        xml,
        "        <gml:offsetVector srsName=\"{crs_uri}\">{row_vector}</gml:offsetVector>"
    );
    xml.push_str("      </gml:RectifiedGrid>\n");
    xml.push_str("    </gml:domainSet>\n");
    xml.push_str("  </wcs:CoverageDescription>\n");
}
