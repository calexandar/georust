use laravel::prelude::*;

use crate::http::handlers::{ogc, wms};

pub fn routes(route: &mut Router) {
    route.get("/", ogc::landing::show);
    route.get("/conformance", ogc::landing::conformance);
    route.get("/api", ogc::landing::api);
    route.get("/collections", ogc::collections::index);
    route.get("/collections/{collection}", ogc::collections::show);
    route.get("/collections/{collection}/items", ogc::items::index);
    route.get("/collections/{collection}/items/{feature}", ogc::items::show);
    route.get("/wms", wms::service);
}
