use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::prelude::*;

use crate::http::handlers::{
    api_tokens, audit_logs, auth, dashboard, members, organizations, settings, welcome, workspaces,
};

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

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

        route.post(
            "/organizations/{organization}/workspaces",
            workspaces::store,
        );
        route.get(
            "/organizations/{organization}/workspaces/{workspace}",
            workspaces::show,
        );
        route.patch(
            "/organizations/{organization}/workspaces/{workspace}",
            workspaces::update,
        );
        route.delete(
            "/organizations/{organization}/workspaces/{workspace}",
            workspaces::destroy,
        );

        route.get(
            "/organizations/{organization}/api-tokens",
            api_tokens::index,
        );
        route.post(
            "/organizations/{organization}/api-tokens",
            api_tokens::store,
        );
        route.delete(
            "/organizations/{organization}/api-tokens/{api_token}",
            api_tokens::destroy,
        );

        route.get(
            "/organizations/{organization}/audit-logs",
            audit_logs::index,
        );

        route.get("/settings", settings::show);
        route.patch("/settings/profile", settings::update_profile);
        route.patch("/settings/password", settings::update_password);
    });

    route.fallback(async || laravel::abort(404));
}
