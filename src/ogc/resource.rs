use georust_geometry::Crs;
use georust_postgis::FeatureRecord;
use serde::Serialize;
use serde_json::{Value, json};

use crate::ogc::CONFORMANCE;

#[derive(Clone, Debug, Serialize)]
pub struct Link {
    pub href: String,
    pub rel: String,
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
}

impl Link {
    pub fn new(href: impl Into<String>, rel: impl Into<String>) -> Self {
        Self {
            href: href.into(),
            rel: rel.into(),
            media_type: None,
            title: None,
        }
    }

    pub fn media_type(mut self, media_type: &str) -> Self {
        self.media_type = Some(media_type.to_owned());
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

#[derive(Clone, Debug)]
pub struct CollectionMetadata {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub extent: Option<[f64; 4]>,
    pub storage_srid: Option<i32>,
}

pub fn landing_value() -> Value {
    json!({
        "title": "GeoRust OGC API - Features",
        "description": "Read-only feature service for published GeoRust layers.",
        "links": [
            Link::new("/", "self").media_type("application/json"),
            Link::new("/api", "service-desc")
                .media_type("application/vnd.oai.openapi+json;version=3.0")
                .title("API definition"),
            Link::new("/conformance", "conformance").media_type("application/json"),
            Link::new("/collections", "data").media_type("application/json").title("Collections"),
            Link::new("/tileMatrixSets", "http://www.opengis.net/def/rel/ogc/1.0/tiling-schemes")
                .media_type("application/json")
                .title("Tile matrix sets"),
            Link::new("/wms", "service")
                .media_type("text/xml")
                .title("Web Map Service"),
            Link::new("/wcs", "service")
                .media_type("application/xml")
                .title("Web Coverage Service"),
        ],
    })
}

pub fn conformance_value() -> Value {
    json!({ "conformsTo": CONFORMANCE })
}

pub fn collections_value(collections: &[CollectionMetadata]) -> Value {
    json!({
        "links": [
            Link::new("/collections", "self").media_type("application/json"),
        ],
        "collections": collections
            .iter()
            .map(collection_value)
            .collect::<Vec<_>>(),
    })
}

pub fn collection_value(collection: &CollectionMetadata) -> Value {
    let links = vec![
        Link::new(format!("/collections/{}", collection.id), "self").media_type("application/json"),
        Link::new(format!("/collections/{}/items", collection.id), "items")
            .media_type("application/geo+json")
            .title("Features"),
        Link::new(format!("/collections/{}/tiles", collection.id), "tiles")
            .media_type("application/json")
            .title("Vector tiles"),
    ];
    let supported_crs = Crs::SUPPORTED.map(Crs::uri);

    let mut value = json!({
        "id": collection.id,
        "title": collection.title,
        "itemType": "feature",
        "crs": supported_crs,
        "links": links,
    });

    if let Some(description) = &collection.description {
        value["description"] = json!(description);
    }

    if !collection.keywords.is_empty() {
        value["keywords"] = json!(collection.keywords);
    }

    if let Some(extent) = collection.extent {
        value["extent"] = json!({ "spatial": { "bbox": [extent] } });
    }

    if let Some(srid) = collection.storage_srid {
        value["storageCrs"] = json!(epsg_crs(srid));
    }

    value
}

pub fn items_value(features: Vec<Value>, number_matched: i64, links: Vec<Link>) -> Value {
    let number_returned = features.len();

    json!({
        "type": "FeatureCollection",
        "features": features,
        "numberMatched": number_matched,
        "numberReturned": number_returned,
        "links": links,
    })
}

pub fn feature_value(record: &FeatureRecord, collection_id: &str) -> Value {
    let mut value = serde_json::to_value(record.to_geojson()).expect("a GeoJSON feature should serialize");
    let feature_id = encode_path_segment(&record.id);

    value["links"] = json!([
        Link::new(format!("/collections/{collection_id}/items/{feature_id}"), "self",)
            .media_type("application/geo+json"),
        Link::new(format!("/collections/{collection_id}"), "collection").media_type("application/json"),
    ]);

    value
}

pub fn epsg_crs(srid: i32) -> String {
    format!("http://www.opengis.net/def/crs/EPSG/0/{srid}")
}

fn encode_path_segment(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());

    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }

    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_collection_links_and_metadata() {
        let collection = CollectionMetadata {
            id: "layer-id".to_owned(),
            title: "Places".to_owned(),
            description: Some("Cities".to_owned()),
            keywords: vec!["city".to_owned()],
            extent: Some([-1.0, -2.0, 3.0, 4.0]),
            storage_srid: Some(4326),
        };

        let value = collection_value(&collection);

        assert_eq!(value["id"], "layer-id");
        assert_eq!(
            value["crs"],
            json!([
                "http://www.opengis.net/def/crs/OGC/1.3/CRS84",
                "http://www.opengis.net/def/crs/EPSG/0/4326",
                "http://www.opengis.net/def/crs/EPSG/0/3857",
            ])
        );
        assert_eq!(value["extent"]["spatial"]["bbox"], json!([[-1.0, -2.0, 3.0, 4.0]]));
        assert_eq!(value["storageCrs"], epsg_crs(4326));
    }

    #[test]
    fn encodes_feature_ids_in_links() {
        assert_eq!(encode_path_segment("a/b c"), "a%2Fb%20c");
    }
}
