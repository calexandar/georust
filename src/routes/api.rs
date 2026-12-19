use laravel::auth::Authenticate;
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::ApiTokenGuard;
use crate::http::handlers::api;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route
        .prefix("/v1")
        .middleware(Authenticate::via::<ApiTokenGuard>())
        .group(|route| {
            route.get("/me", api::me::show);

            route.get("/organizations", api::organizations::index);
            route.get("/organizations/{organization}", api::organizations::show);

            route.get("/organizations/{organization}/workspaces", api::workspaces::index);
            route.post("/organizations/{organization}/workspaces", api::workspaces::store);
            route.get(
                "/organizations/{organization}/workspaces/{workspace}",
                api::workspaces::show,
            );
            route.patch(
                "/organizations/{organization}/workspaces/{workspace}",
                api::workspaces::update,
            );
            route.delete(
                "/organizations/{organization}/workspaces/{workspace}",
                api::workspaces::destroy,
            );

            route.get("/organizations/{organization}/api-tokens", api::tokens::index);
            route.post("/organizations/{organization}/api-tokens", api::tokens::store);
            route.delete(
                "/organizations/{organization}/api-tokens/{api_token}",
                api::tokens::destroy,
            );

            route.get("/organizations/{organization}/audit-logs", api::audit_logs::index);

            route.get("/organizations/{organization}/datastores", api::datastores::index);
            route.post("/organizations/{organization}/datastores", api::datastores::store);
            route.get(
                "/organizations/{organization}/datastores/{datastore}",
                api::datastores::show,
            );
            route.delete(
                "/organizations/{organization}/datastores/{datastore}",
                api::datastores::destroy,
            );
            route.post(
                "/organizations/{organization}/datastores/{datastore}/connection-tests",
                api::datastores::test,
            );
            route.post(
                "/organizations/{organization}/datastores/{datastore}/discoveries",
                api::datastores::discover,
            );

            route.get("/organizations/{organization}/layers", api::layers::index);
            route.post("/organizations/{organization}/layers", api::layers::store);
            route.get("/organizations/{organization}/layers/{layer}", api::layers::show);
            route.patch("/organizations/{organization}/layers/{layer}", api::layers::update);
            route.delete("/organizations/{organization}/layers/{layer}", api::layers::destroy);
            route.post(
                "/organizations/{organization}/layers/{layer}/publications",
                api::layers::publish,
            );
            route.delete(
                "/organizations/{organization}/layers/{layer}/publications",
                api::layers::unpublish,
            );
            route.patch(
                "/organizations/{organization}/layers/{layer}/availability",
                api::layers::set_availability,
            );
            route.get(
                "/organizations/{organization}/layers/{layer}/styles",
                api::layer_styles::index,
            );
            route.patch(
                "/organizations/{organization}/layers/{layer}/styles",
                api::layer_styles::update,
            );

            route.get("/organizations/{organization}/styles", api::styles::index);
            route.post("/organizations/{organization}/styles", api::styles::store);
            route.post(
                "/organizations/{organization}/styles/preview",
                api::styles::preview_draft,
            );
            route.post(
                "/organizations/{organization}/styles/import-sld",
                api::styles::import_sld,
            );
            route.get("/organizations/{organization}/styles/{style}", api::styles::show);
            route.patch("/organizations/{organization}/styles/{style}", api::styles::update);
            route.delete("/organizations/{organization}/styles/{style}", api::styles::destroy);
            route.get(
                "/organizations/{organization}/styles/{style}/versions",
                api::styles::versions,
            );
            route.post(
                "/organizations/{organization}/styles/{style}/preview",
                api::styles::preview,
            );
            route.get(
                "/organizations/{organization}/styles/{style}/sld",
                api::styles::export_sld,
            );

            route.get("/organizations/{organization}/datasets", api::datasets::index);
            route.get("/organizations/{organization}/datasets/{dataset}", api::datasets::show);
            route.post(
                "/organizations/{organization}/datasets/{dataset}/imports",
                api::datasets::store_import,
            );

            route.get("/organizations/{organization}/imports", api::imports::index);
            route.get("/organizations/{organization}/imports/{import}", api::imports::show);
            route.post(
                "/organizations/{organization}/imports/{import}/cancellations",
                api::imports::cancel,
            );

            route.get("/organizations/{organization}/tile-seeds", api::tile_seeds::index);
            route.get(
                "/organizations/{organization}/tile-seeds/{tile_seed}",
                api::tile_seeds::show,
            );
            route.post(
                "/organizations/{organization}/tile-seeds/{tile_seed}/cancellations",
                api::tile_seeds::cancel,
            );
            route.post(
                "/organizations/{organization}/layers/{layer}/tile-seeds",
                api::tile_seeds::store,
            );
        });
}
