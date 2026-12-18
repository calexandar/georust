use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::http::middleware::LimitUploads;
use laravel::prelude::*;

use crate::http::handlers::{
    api_tokens, audit_logs, auth, dashboard, dataset_imports, datasets, datastore_connection_tests,
    datastore_discoveries, datastores, import_cancellations, layer_availability, layer_publications, layer_styles,
    layers, members, organizations, settings, styles, welcome, workspaces,
};

pub fn routes(route: &mut Router) {
    route.get("/welcome", welcome::show);

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", auth::show_login);
        route.post("/login", auth::login);
        route.get("/register", auth::show_register);
        route.post("/register", auth::register);
    });

    route.middleware(Authenticate).group(|route| {
        route.get("/dashboard", dashboard::show);
        route.post("/logout", auth::logout);

        route.get("/organizations", organizations::index);
        route.post("/organizations", organizations::store);
        route.get("/organizations/{organization}", organizations::show);
        route.patch("/organizations/{organization}", organizations::update);
        route.delete("/organizations/{organization}", organizations::destroy);

        route.get("/organizations/{organization}/members", members::index);
        route.post("/organizations/{organization}/members", members::store);
        route.patch(
            "/organizations/{organization}/members/{organization_member}",
            members::update,
        );
        route.delete(
            "/organizations/{organization}/members/{organization_member}",
            members::destroy,
        );

        route.post("/organizations/{organization}/workspaces", workspaces::store);
        route.get("/organizations/{organization}/workspaces/{workspace}", workspaces::show);
        route.patch(
            "/organizations/{organization}/workspaces/{workspace}",
            workspaces::update,
        );
        route.delete(
            "/organizations/{organization}/workspaces/{workspace}",
            workspaces::destroy,
        );

        route.get("/organizations/{organization}/api-tokens", api_tokens::index);
        route.post("/organizations/{organization}/api-tokens", api_tokens::store);
        route.delete(
            "/organizations/{organization}/api-tokens/{api_token}",
            api_tokens::destroy,
        );

        route.get("/organizations/{organization}/audit-logs", audit_logs::index);

        route.get("/organizations/{organization}/datastores", datastores::index);
        route.post("/organizations/{organization}/datastores", datastores::store);
        route
            .post("/organizations/{organization}/datastores/files", datastores::store_file)
            .middleware(LimitUploads::megabytes(512));
        route.get("/organizations/{organization}/datastores/{datastore}", datastores::show);
        route.patch(
            "/organizations/{organization}/datastores/{datastore}",
            datastores::update,
        );
        route.delete(
            "/organizations/{organization}/datastores/{datastore}",
            datastores::destroy,
        );
        route.post(
            "/organizations/{organization}/datastores/{datastore}/connection-tests",
            datastore_connection_tests::store,
        );
        route.post(
            "/organizations/{organization}/datastores/{datastore}/discoveries",
            datastore_discoveries::store,
        );

        route.get("/organizations/{organization}/layers", layers::index);
        route.post("/organizations/{organization}/layers", layers::store);
        route.get("/organizations/{organization}/layers/{layer}", layers::show);
        route.patch("/organizations/{organization}/layers/{layer}", layers::update);
        route.delete("/organizations/{organization}/layers/{layer}", layers::destroy);
        route.get("/organizations/{organization}/layers/{layer}/preview", layers::preview);
        route.post(
            "/organizations/{organization}/layers/{layer}/publications",
            layer_publications::store,
        );
        route.delete(
            "/organizations/{organization}/layers/{layer}/publications",
            layer_publications::destroy,
        );
        route.patch(
            "/organizations/{organization}/layers/{layer}/availability",
            layer_availability::update,
        );
        route.patch(
            "/organizations/{organization}/layers/{layer}/styles",
            layer_styles::update,
        );

        route.get("/organizations/{organization}/styles", styles::index);
        route.post("/organizations/{organization}/styles", styles::store);
        route.post(
            "/organizations/{organization}/styles/preview",
            styles::preview_new,
        );
        route.post(
            "/organizations/{organization}/styles/import-sld",
            styles::import_sld,
        );
        route.get("/organizations/{organization}/styles/{style}", styles::show);
        route.patch("/organizations/{organization}/styles/{style}", styles::update);
        route.delete("/organizations/{organization}/styles/{style}", styles::destroy);
        route.post(
            "/organizations/{organization}/styles/{style}/preview",
            styles::preview,
        );
        route.get("/organizations/{organization}/styles/{style}/sld", styles::sld);

        route.get("/organizations/{organization}/datasets/{dataset}", datasets::show);
        route.post(
            "/organizations/{organization}/datasets/{dataset}/imports",
            dataset_imports::store,
        );
        route.post(
            "/organizations/{organization}/imports/{import}/cancellations",
            import_cancellations::store,
        );

        route.get("/settings", settings::show);
        route.patch("/settings/profile", settings::update_profile);
        route.patch("/settings/password", settings::update_password);
    });

    route.fallback(async || laravel::abort(404));
}
