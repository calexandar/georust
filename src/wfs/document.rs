//! WFS 2.0.0 XML document builders: capabilities, feature type schemas,
//! GML feature collections, and transaction responses.

use std::fmt::Write;

use georust_geometry::Crs;
use georust_postgis::FeatureRecord;
use laravel::prelude::*;

use crate::http::handlers::ogc::PublishedCollection;

use super::error::escape_xml;
use super::gml::{FES_NS, GML_NS, GEORUST_NS, OWS_NS, WFS_NS, feature_type_local, write_geometry};
use super::transaction::{TransactionOutcome, feature_fid};

const OUTPUT_FORMAT: &str = "application/gml+xml; version=3.2";

/// Options that control one WFS FeatureCollection document.
pub struct FeatureCollectionOptions<'a> {
    pub collection: &'a PublishedCollection,
    pub records: &'a [FeatureRecord],
    pub number_matched: i64,
    pub next: Option<&'a str>,
    pub srs_name: Crs,
    pub property_names: Option<&'a [String]>,
}

/// Build the WFS 2.0.0 capabilities document for the published feature types.
pub fn capabilities_xml(collections: &[PublishedCollection]) -> String {
    let mut xml = String::with_capacity(8192);

    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        xml,
        "<wfs:WFS_Capabilities version=\"2.0.0\" \
         xmlns:wfs=\"{WFS_NS}\" \
         xmlns:ows=\"{OWS_NS}\" \
         xmlns:fes=\"{FES_NS}\" \
         xmlns:gml=\"{GML_NS}\" \
         xmlns:georust=\"{GEORUST_NS}\" \
         xmlns:xlink=\"http://www.w3.org/1999/xlink\">"
    );
    xml.push_str("  <ows:ServiceIdentification>\n");
    xml.push_str("    <ows:Title>GeoRust WFS</ows:Title>\n");
    xml.push_str("    <ows:Abstract>Feature access and a bounded transactional write subset for published PostGIS layers.</ows:Abstract>\n");
    xml.push_str("    <ows:ServiceType>WFS</ows:ServiceType>\n");
    xml.push_str("    <ows:ServiceTypeVersion>2.0.0</ows:ServiceTypeVersion>\n");
    xml.push_str("  </ows:ServiceIdentification>\n");
    xml.push_str("  <ows:OperationsMetadata>\n");

    write_operation(&mut xml, "GetCapabilities", true, false);
    write_operation(&mut xml, "DescribeFeatureType", true, true);
    write_operation(&mut xml, "GetFeature", true, true);
    write_operation(&mut xml, "Transaction", false, true);

    xml.push_str("    <ows:Parameter name=\"version\">\n");
    xml.push_str("      <ows:AllowedValues><ows:Value>2.0.0</ows:Value></ows:AllowedValues>\n");
    xml.push_str("    </ows:Parameter>\n");
    xml.push_str("  </ows:OperationsMetadata>\n");
    xml.push_str("  <wfs:FeatureTypeList>\n");

    for collection in collections {
        write_feature_type(&mut xml, collection);
    }

    xml.push_str("  </wfs:FeatureTypeList>\n");
    write_filter_capabilities(&mut xml);
    xml.push_str("</wfs:WFS_Capabilities>\n");

    xml
}

fn write_operation(xml: &mut String, name: &str, get: bool, post: bool) {
    let _ = writeln!(xml, "    <ows:Operation name=\"{name}\">");
    xml.push_str("      <ows:DCP><ows:HTTP>\n");

    if get {
        xml.push_str("        <ows:Get xlink:href=\"/wfs\"/>\n");
    }
    if post {
        xml.push_str("        <ows:Post xlink:href=\"/wfs\"/>\n");
    }

    xml.push_str("      </ows:HTTP></ows:DCP>\n");

    if name == "GetFeature" {
        xml.push_str("      <ows:Parameter name=\"outputFormat\">\n");
        xml.push_str("        <ows:AllowedValues>\n");
        let _ = writeln!(xml, "          <ows:Value>{OUTPUT_FORMAT}</ows:Value>");
        xml.push_str("        </ows:AllowedValues>\n");
        xml.push_str("      </ows:Parameter>\n");
    }

    xml.push_str("    </ows:Operation>\n");
}

fn write_feature_type(xml: &mut String, collection: &PublishedCollection) {
    let layer = &collection.layer;
    let metadata = collection.metadata();

    xml.push_str("    <wfs:FeatureType>\n");
    let _ = writeln!(
        xml,
        "      <wfs:Name>{}</wfs:Name>",
        escape_xml(&super::gml::feature_type_qname(layer))
    );
    let _ = writeln!(xml, "      <wfs:Title>{}</wfs:Title>", escape_xml(&layer.title));

    if let Some(abstract_text) = &layer.abstract_text {
        let _ = writeln!(
            xml,
            "      <wfs:Abstract>{}</wfs:Abstract>",
            escape_xml(abstract_text)
        );
    }

    if !layer.keywords.0.is_empty() {
        xml.push_str("      <ows:Keywords>\n");
        for keyword in &layer.keywords.0 {
            let _ = writeln!(xml, "        <ows:Keyword>{}</ows:Keyword>", escape_xml(keyword));
        }
        xml.push_str("      </ows:Keywords>\n");
    }

    let _ = writeln!(
        xml,
        "      <wfs:DefaultCRS>{}</wfs:DefaultCRS>",
        escape_xml(Crs::Crs84.uri())
    );
    for crs in [Crs::Epsg4326, Crs::Epsg3857] {
        let _ = writeln!(xml, "      <wfs:OtherCRS>{}</wfs:OtherCRS>", escape_xml(crs.uri()));
    }

    if let Some(extent) = metadata.extent {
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

    xml.push_str("    </wfs:FeatureType>\n");
}

fn write_filter_capabilities(xml: &mut String) {
    xml.push_str("  <fes:Filter_Capabilities>\n");
    xml.push_str("    <fes:Conformance>\n");
    for name in ["ImplementsQuery", "ImplementsAdHocQuery", "ImplementsResourceId", "ImplementsMinStandardFilter", "ImplementsStandardFilter", "ImplementsMinSpatialFilter", "ImplementsSpatialFilter"] {
        let _ = writeln!(
            xml,
            "      <fes:Constraint name=\"{name}\"><ows:NoValues/><ows:DefaultValue>true</ows:DefaultValue></fes:Constraint>"
        );
    }
    xml.push_str("    </fes:Conformance>\n");
    xml.push_str("    <fes:Id_Capabilities>\n");
    xml.push_str("      <fes:ResourceIdentifier name=\"fes:ResourceId\"/>\n");
    xml.push_str("    </fes:Id_Capabilities>\n");
    xml.push_str("    <fes:Scalar_Capabilities>\n");
    xml.push_str("      <fes:LogicalOperators/>\n");
    xml.push_str("      <fes:ComparisonOperators>\n");
    for name in [
        "PropertyIsEqualTo",
        "PropertyIsNotEqualTo",
        "PropertyIsLessThan",
        "PropertyIsLessThanOrEqualTo",
        "PropertyIsGreaterThan",
        "PropertyIsGreaterThanOrEqualTo",
        "PropertyIsNull",
        "PropertyIsNil",
        "PropertyIsNotNull",
    ] {
        let _ = writeln!(xml, "        <fes:ComparisonOperator name=\"fes:{name}\"/>");
    }
    xml.push_str("      </fes:ComparisonOperators>\n");
    xml.push_str("    </fes:Scalar_Capabilities>\n");
    xml.push_str("    <fes:Spatial_Capabilities>\n");
    xml.push_str("      <fes:GeometryOperands>\n");
    xml.push_str("        <fes:GeometryOperand name=\"gml:Envelope\"/>\n");
    xml.push_str("        <fes:GeometryOperand name=\"gml:Point\"/>\n");
    xml.push_str("        <fes:GeometryOperand name=\"gml:LineString\"/>\n");
    xml.push_str("        <fes:GeometryOperand name=\"gml:Polygon\"/>\n");
    xml.push_str("      </fes:GeometryOperands>\n");
    xml.push_str("      <fes:SpatialOperators>\n");
    for name in ["BBOX", "Intersects", "Within", "Contains"] {
        let _ = writeln!(xml, "        <fes:SpatialOperator name=\"{name}\"/>");
    }
    xml.push_str("      </fes:SpatialOperators>\n");
    xml.push_str("    </fes:Spatial_Capabilities>\n");
    xml.push_str("  </fes:Filter_Capabilities>\n");
}

/// Build the GML application schema for one exposed feature type.
pub fn describe_feature_type_xml(collection: &PublishedCollection) -> String {
    let layer = &collection.layer;
    let local = feature_type_local(layer);
    let type_name = format!("{local}Type");
    let mut xml = String::with_capacity(4096);

    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        xml,
        "<xsd:schema xmlns:xsd=\"http://www.w3.org/2001/XMLSchema\" \
         xmlns:gml=\"{GML_NS}\" \
         xmlns:georust=\"{GEORUST_NS}\" \
         targetNamespace=\"{GEORUST_NS}\" elementFormDefault=\"qualified\">"
    );
    xml.push_str("  <xsd:import namespace=\"http://www.opengis.net/gml/3.2\" schemaLocation=\"http://schemas.opengis.net/gml/3.2.1/gml.xsd\"/>\n");
    let _ = writeln!(
        xml,
        "  <xsd:element name=\"{local}\" type=\"georust:{type_name}\" substitutionGroup=\"gml:AbstractFeature\"/>"
    );
    let _ = writeln!(xml, "  <xsd:complexType name=\"{type_name}\">");
    xml.push_str("    <xsd:complexContent>\n");
    xml.push_str("      <xsd:extension base=\"gml:AbstractFeatureType\">\n");
    xml.push_str("        <xsd:sequence>\n");

    for attribute in collection.feature_source.attribute_columns() {
        let xsd_type = collection
            .dataset
            .attributes
            .0
            .iter()
            .find(|candidate| &candidate.name == attribute)
            .map(|candidate| xsd_type(&candidate.field_type))
            .unwrap_or("xsd:string");
        let _ = writeln!(
            xml,
            "          <xsd:element name=\"{}\" type=\"{xsd_type}\" minOccurs=\"0\" nillable=\"true\"/>",
            escape_xml(attribute)
        );
    }

    let geometry_column = collection.feature_source.geometry_column();
    let _ = writeln!(
        xml,
        "          <xsd:element name=\"{}\" type=\"gml:GeometryPropertyType\" minOccurs=\"0\" nillable=\"true\"/>",
        escape_xml(geometry_column)
    );
    xml.push_str("        </xsd:sequence>\n");
    xml.push_str("      </xsd:extension>\n");
    xml.push_str("    </xsd:complexContent>\n");
    xml.push_str("  </xsd:complexType>\n");
    xml.push_str("</xsd:schema>\n");

    xml
}

fn xsd_type(field_type: &str) -> &'static str {
    let normalized = field_type.trim().to_ascii_lowercase();
    let normalized = normalized.rsplit(':').next().unwrap_or(normalized.as_str());

    match normalized {
        "boolean" | "bool" => "xsd:boolean",
        "smallint" | "integer" | "int" | "int2" | "int4" | "serial" | "serial4" | "short" => "xsd:int",
        "bigint" | "int8" | "bigserial" | "serial8" | "long" => "xsd:long",
        "real" | "float" | "float4" => "xsd:float",
        "double precision" | "double" | "float8" | "numeric" | "decimal" | "number" => "xsd:double",
        "date" => "xsd:date",
        "timestamp without time zone" | "timestamp with time zone" | "timestamp" | "timestamptz" => {
            "xsd:dateTime"
        }
        "time without time zone" | "time with time zone" | "time" | "timetz" => "xsd:time",
        _ => "xsd:string",
    }
}

/// Build a WFS 2.0.0 FeatureCollection with GML 3.2.1 feature members.
pub fn feature_collection_xml(options: FeatureCollectionOptions<'_>) -> String {
    let collection = options.collection;
    let layer = &collection.layer;
    let source = &collection.feature_source;
    let local = feature_type_local(layer);
    let mut xml = String::with_capacity(4096 + options.records.len() * 512);

    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let timestamp = laravel::now().strftime("%Y-%m-%dT%H:%M:%SZ").to_string();
    let _ = write!(
        xml,
        "<wfs:FeatureCollection xmlns:wfs=\"{WFS_NS}\" xmlns:gml=\"{GML_NS}\" \
         xmlns:georust=\"{GEORUST_NS}\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" \
         timeStamp=\"{}\" numberMatched=\"{}\" numberReturned=\"{}\"",
        escape_xml(&timestamp),
        options.number_matched,
        options.records.len()
    );

    if let Some(next) = options.next {
        let _ = write!(xml, " next=\"{}\"", escape_xml(next));
    }

    xml.push_str(">\n");

    for record in options.records {
        let fid = feature_fid(layer, &record.id);
        let _ = writeln!(xml, "  <wfs:member>");
        let _ = writeln!(xml, "    <georust:{local} gml:id=\"{}\">", escape_xml(&fid));

        for attribute in source.attribute_columns() {
            if !property_selected(options.property_names, attribute) {
                continue;
            }

            match record.properties.get(attribute).unwrap_or(&serde_json::Value::Null) {
                serde_json::Value::Null => {
                    let _ = writeln!(
                        xml,
                        "      <georust:{} xsi:nil=\"true\"/>",
                        escape_xml(attribute)
                    );
                }
                value => {
                    let text = match value {
                        serde_json::Value::String(text) => text.clone(),
                        other => other.to_string(),
                    };
                    let _ = writeln!(
                        xml,
                        "      <georust:{}>{}</georust:{}>",
                        escape_xml(attribute),
                        escape_xml(&text),
                        escape_xml(attribute)
                    );
                }
            }
        }

        let geometry_column = source.geometry_column();
        if property_selected(options.property_names, geometry_column) {
            if let Some(geometry) = record.geometry.as_ref() {
                let _ = writeln!(xml, "      <georust:{}>", escape_xml(geometry_column));
                write_geometry(
                    &mut xml,
                    geometry,
                    options.srs_name.uri(),
                    &fid,
                    "        ",
                );
                let _ = writeln!(xml, "      </georust:{}>", escape_xml(geometry_column));
            } else {
                let _ = writeln!(
                    xml,
                    "      <georust:{} xsi:nil=\"true\"/>",
                    escape_xml(geometry_column)
                );
            }
        }

        let _ = writeln!(xml, "    </georust:{local}>");
        let _ = writeln!(xml, "  </wfs:member>");
    }

    xml.push_str("</wfs:FeatureCollection>\n");
    xml
}

fn property_selected(property_names: Option<&[String]>, name: &str) -> bool {
    match property_names {
        None => true,
        Some(names) => names.iter().any(|candidate| candidate == name),
    }
}

/// Build the WFS 2.0.0 TransactionResponse with summary counts and inserted
/// feature ids.
pub fn transaction_response_xml(layer: &crate::models::Layer, outcome: &TransactionOutcome) -> String {
    let mut xml = String::with_capacity(1024);

    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    let _ = writeln!(
        xml,
        "<wfs:TransactionResponse version=\"2.0.0\" xmlns:wfs=\"{WFS_NS}\" xmlns:ows=\"{OWS_NS}\">"
    );
    xml.push_str("  <wfs:TransactionSummary>\n");
    let _ = writeln!(xml, "    <wfs:totalInserted>{}</wfs:totalInserted>", outcome.total_inserted());
    let _ = writeln!(xml, "    <wfs:totalUpdated>{}</wfs:totalUpdated>", outcome.total_updated);
    let _ = writeln!(xml, "    <wfs:totalReplaced>0</wfs:totalReplaced>");
    let _ = writeln!(xml, "    <wfs:totalDeleted>{}</wfs:totalDeleted>", outcome.total_deleted);
    xml.push_str("  </wfs:TransactionSummary>\n");

    if !outcome.inserted_ids.is_empty() {
        xml.push_str("  <wfs:InsertResults>\n");
        for id in &outcome.inserted_ids {
            let fid = feature_fid(layer, id);
            xml.push_str("    <wfs:Feature>\n");
            let _ = writeln!(xml, "      <wfs:FeatureId fid=\"{}\"/>", escape_xml(&fid));
            xml.push_str("    </wfs:Feature>\n");
        }
        xml.push_str("  </wfs:InsertResults>\n");
    }

    xml.push_str("</wfs:TransactionResponse>\n");
    xml
}
