use laravel::http::Method;
use laravel::prelude::*;

use crate::http::handlers::{ogc, wcs, wfs, wms};

pub fn routes(route: &mut Router) {
    route.get("/", ogc::landing::show);
    route.get("/conformance", ogc::landing::conformance);
    route.get("/api", ogc::landing::api);
    route.get("/collections", ogc::collections::index);
    route.get("/collections/{collection}", ogc::collections::show);
    route.get("/collections/{collection}/items", ogc::items::index);
    route.get("/collections/{collection}/items/{feature}", ogc::items::show);
    route.get("/collections/{collection}/tiles", ogc::tiles::tilesets);
    route.get("/collections/{collection}/tiles/{tile_matrix_set}", ogc::tiles::tileset);
    route.get(
        "/collections/{collection}/tiles/{tile_matrix_set}/{tile_matrix}/{tile_row}/{tile_col}",
        ogc::tiles::tile,
    );
    route.get("/tileMatrixSets", ogc::tiles::matrix_sets);
    route.get("/tileMatrixSets/{tile_matrix_set}", ogc::tiles::matrix_set);
    route.get("/wms", wms::service);
    route.get("/wcs", wcs::service);
    route.on(&[Method::GET, Method::POST], "/wfs", wfs::service);
}
