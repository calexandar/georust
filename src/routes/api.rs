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

            route.get(
                "/organizations/{organization}/workspaces",
                api::workspaces::index,
            );
            route.post(
                "/organizations/{organization}/workspaces",
                api::workspaces::store,
            );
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

            route.get(
                "/organizations/{organization}/api-tokens",
                api::tokens::index,
            );
            route.post(
                "/organizations/{organization}/api-tokens",
                api::tokens::store,
            );
            route.delete(
                "/organizations/{organization}/api-tokens/{api_token}",
                api::tokens::destroy,
            );

            route.get(
                "/organizations/{organization}/audit-logs",
                api::audit_logs::index,
            );
        });
}
