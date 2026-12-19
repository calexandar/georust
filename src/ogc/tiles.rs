//! Response models for the OGC API - Tiles and tile matrix set resources.
//!
//! Tile matrix set definitions are derived from `georust-tiles` so metadata
//! and coordinate calculations always agree.

use georust_tiles::{TILE_SIZE, TileCoord, TileMatrixSet};
use serde_json::{Value, json};

use crate::ogc::Link;

pub const MVT_MEDIA_TYPE: &str = "application/vnd.mapbox-vector-tile";

/// Raw tile request query. `style` selects one of the layer's associated
/// styles; omitting it uses the layer's default style.
#[derive(Default)]
#[laravel::query]
pub struct RawTileQuery {
    pub style: Option<String>,
}

pub fn tile_matrix_set_title(set: TileMatrixSet) -> &'static str {
    match set {
        TileMatrixSet::WebMercatorQuad => "Web Mercator Quad",
        TileMatrixSet::WorldCrs84Quad => "World CRS84 Quad",
    }
}

pub fn tile_matrix_set_uri(set: TileMatrixSet) -> &'static str {
    match set {
        TileMatrixSet::WebMercatorQuad => "http://www.opengis.net/def/tilematrixset/OGC/1.0/WebMercatorQuad",
        TileMatrixSet::WorldCrs84Quad => "http://www.opengis.net/def/tilematrixset/OGC/1.0/WorldCRS84Quad",
    }
}

pub fn tile_matrix_sets_value() -> Value {
    let sets = TileMatrixSet::ALL
        .iter()
        .map(|set| {
            json!({
                "id": set.id(),
                "title": tile_matrix_set_title(*set),
                "uri": tile_matrix_set_uri(*set),
                "crs": set.crs().uri(),
                "links": [
                    Link::new(format!("/tileMatrixSets/{}", set.id()), "self")
                        .media_type("application/json")
                        .title(tile_matrix_set_title(*set)),
                ],
            })
        })
        .collect::<Vec<_>>();

    json!({
        "tileMatrixSets": sets,
        "links": [
            Link::new("/tileMatrixSets", "self").media_type("application/json"),
        ],
    })
}

pub fn tile_matrix_set_value(set: TileMatrixSet) -> Value {
    let (origin_x, origin_y) = set.origin();
    let matrices = (set.min_zoom()..=set.max_zoom())
        .filter_map(|zoom| {
            let scale_denominator = set.scale_denominator(TileCoord::new(zoom, 0, 0))?;
            let cell_size = set.cell_size(zoom)?;
            let matrix_width = set.matrix_width(zoom)?;
            let matrix_height = set.matrix_height(zoom)?;

            Some(json!({
                "id": zoom.to_string(),
                "scaleDenominator": scale_denominator,
                "cellSize": cell_size,
                "cornerOfOrigin": "topLeft",
                "pointOfOrigin": [origin_x, origin_y],
                "tileWidth": TILE_SIZE,
                "tileHeight": TILE_SIZE,
                "matrixWidth": matrix_width,
                "matrixHeight": matrix_height,
            }))
        })
        .collect::<Vec<_>>();

    json!({
        "id": set.id(),
        "title": tile_matrix_set_title(set),
        "uri": tile_matrix_set_uri(set),
        "crs": set.crs().uri(),
        "tileMatrices": matrices,
        "links": [
            Link::new(format!("/tileMatrixSets/{}", set.id()), "self").media_type("application/json"),
            Link::new("/tileMatrixSets", "parent").media_type("application/json").title("Tile matrix sets"),
        ],
    })
}

pub fn tile_url_template(collection_id: &str, set: TileMatrixSet) -> String {
    format!(
        "/collections/{collection_id}/tiles/{}/{{tileMatrix}}/{{tileRow}}/{{tileCol}}{{?style}}",
        set.id()
    )
}

pub fn tileset_value(collection_id: &str, title: &str, set: TileMatrixSet) -> Value {
    let base = format!("/collections/{collection_id}/tiles/{}", set.id());

    json!({
        "title": format!("{title} ({})", set.id()),
        "dataType": "vector",
        "crs": set.crs().uri(),
        "tileMatrixSetURI": tile_matrix_set_uri(set),
        "links": [
            Link::new(&base, "self").media_type("application/json").title("Tileset metadata"),
            Link::new(format!("/tileMatrixSets/{}", set.id()), "tiling-scheme")
                .media_type("application/json")
                .title(tile_matrix_set_title(set)),
            Link::new(tile_url_template(collection_id, set), "item")
                .media_type(MVT_MEDIA_TYPE)
                .title("Mapbox Vector Tile"),
        ],
    })
}

pub fn tilesets_value(collection_id: &str, title: &str) -> Value {
    let tilesets = TileMatrixSet::ALL
        .iter()
        .map(|set| tileset_value(collection_id, title, *set))
        .collect::<Vec<_>>();

    json!({
        "tilesets": tilesets,
        "links": [
            Link::new(format!("/collections/{collection_id}/tiles"), "self").media_type("application/json"),
            Link::new(format!("/collections/{collection_id}"), "collection")
                .media_type("application/json")
                .title(title),
            Link::new("/tileMatrixSets", "http://www.opengis.net/def/rel/ogc/1.0/tiling-schemes")
                .media_type("application/json")
                .title("Tile matrix sets"),
        ],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exposes_both_supported_tile_matrix_sets() {
        let value = tile_matrix_sets_value();
        let sets = value["tileMatrixSets"]
            .as_array()
            .expect("tile matrix sets should be an array");

        assert_eq!(sets.len(), 2);
        assert_eq!(sets[0]["id"], "WebMercatorQuad");
        assert_eq!(sets[0]["crs"], "http://www.opengis.net/def/crs/EPSG/0/3857");
        assert_eq!(sets[1]["id"], "WorldCRS84Quad");
        assert_eq!(sets[1]["crs"], "http://www.opengis.net/def/crs/OGC/1.3/CRS84");
    }

    #[test]
    fn defines_deterministic_tile_matrices_for_every_zoom() {
        let value = tile_matrix_set_value(TileMatrixSet::WorldCrs84Quad);
        let matrices = value["tileMatrices"]
            .as_array()
            .expect("tile matrices should be an array");

        assert_eq!(matrices.len(), 23);
        assert_eq!(matrices[0]["id"], "0");
        assert_eq!(matrices[0]["matrixWidth"], 2);
        assert_eq!(matrices[0]["matrixHeight"], 1);
        assert_eq!(matrices[0]["pointOfOrigin"], json!([-180.0, 90.0]));
        assert_eq!(matrices[1]["matrixWidth"], 4);
        assert_eq!(matrices[1]["matrixHeight"], 2);
    }

    #[test]
    fn tileset_links_use_z_y_x_tile_template() {
        let value = tileset_value("layer-id", "Places", TileMatrixSet::WebMercatorQuad);
        let item = value["links"]
            .as_array()
            .expect("links should be an array")
            .iter()
            .find(|link| link["rel"] == "item")
            .expect("an item link should exist");

        assert_eq!(
            item["href"],
            "/collections/layer-id/tiles/WebMercatorQuad/{tileMatrix}/{tileRow}/{tileCol}{?style}"
        );
        assert_eq!(item["type"], MVT_MEDIA_TYPE);
    }
}
