use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::domain::{audit, organizations as orgs, tokens};
use crate::models::{ApiToken, ApiTokenPolicy, Organization, Role, User};

pub async fn index(user: Authenticated<User>, organization: Organization) -> laravel::Result<Page> {
    user.authorize(ApiTokenPolicy::view_any, &organization).await?;

    let role = orgs::role_for(user.id, organization.id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let query = ApiToken::query()
        .filter(ApiToken::organization_id.eq(organization.id))
        .order_by(ApiToken::id.desc());

    let tokens = if role.allows(Role::Admin) {
        query.get().await?
    } else {
        query.filter(ApiToken::user_id.eq(user.id)).get().await?
    };

    let can_manage = user.can(ApiTokenPolicy::create, &organization).await?;

    Ok(inertia::render(
        "api_tokens/Index",
        props! {
            organization,
            tokens,
            can_manage,
            available_scopes => tokens::SCOPES,
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreToken {
    #[validate(required, max_length(100))]
    pub name: String,
    #[validate(
        bail,
        min_items(1),
        max_items(17),
        each(one_of([
            "organizations:read",
            "workspaces:read",
            "workspaces:write",
            "datastores:read",
            "datastores:write",
            "datasets:read",
            "imports:read",
            "imports:write",
            "layers:read",
            "layers:write",
            "styles:read",
            "styles:write",
            "tiles:read",
            "tiles:write",
            "tokens:read",
            "tokens:write",
            "audit:read"
        ]))
    )]
    pub scopes: Vec<String>,
    #[validate(min_value(1), max_value(365))]
    pub expires_in_days: Option<i64>,
}

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreToken>,
) -> laravel::Result<Redirect> {
    user.authorize(ApiTokenPolicy::create, &organization).await?;

    let (plain_text, hashed) = tokens::generate();
    let expires_at = form
        .expires_in_days
        .map(|days| laravel::now().plus(days.days()).timestamp());

    let token = create!(ApiToken {
        organization_id: organization.id,
        user_id: user.id,
        name: form.name,
        token_hash: hashed,
        scopes: db::Json(form.scopes.clone()),
        expires_at: expires_at,
    })
    .await?;

    audit::record(
        user.id,
        Some(organization.id),
        "api_token.created",
        "api_token",
        Some(token.id.to_string()),
        serde_json::json!({
            "name": token.name,
            "scopes": form.scopes,
            "expires_at": token.expires_at,
        }),
    )
    .await?;

    inertia::flash("token", plain_text)?;

    Ok(Redirect::back())
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    mut token: ApiToken,
) -> laravel::Result<Redirect> {
    ensure_token_belongs(&organization, &token)?;
    user.authorize(ApiTokenPolicy::revoke, &token).await?;

    if token.revoked_at.is_none() {
        update!(token {
            revoked_at: Some(laravel::now().timestamp())
        })
        .await?;

        audit::record(
            user.id,
            Some(organization.id),
            "api_token.revoked",
            "api_token",
            Some(token.id.to_string()),
            serde_json::json!({ "name": token.name }),
        )
        .await?;
    }

    Ok(Redirect::back())
}

pub fn ensure_token_belongs(organization: &Organization, token: &ApiToken) -> laravel::Result<()> {
    if token.organization_id == organization.id {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}
