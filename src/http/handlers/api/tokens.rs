use laravel::db;
use laravel::http::{Created, Json, NoContent};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::domain::{audit, tokens};
use crate::http::api::Data;
use crate::http::guards;
use crate::http::handlers::api_tokens::ensure_token_belongs;
use crate::models::{ApiToken, ApiTokenPolicy, Organization, User};

use super::ensure_token_organization;

pub async fn index(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Json<Data<Vec<ApiToken>>>> {
    guards::require_scope("tokens:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(ApiTokenPolicy::view_any, &organization).await?;

    let tokens = ApiToken::query()
        .filter(ApiToken::organization_id.eq(organization.id))
        .order_by(ApiToken::id.desc())
        .get()
        .await?;

    Ok(Json(Data::new(tokens)))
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
) -> laravel::Result<Created<Data<serde_json::Value>>> {
    guards::require_scope("tokens:write")?;
    ensure_token_organization(organization.id)?;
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
            "via": "api",
        }),
    )
    .await?;

    Ok(Created(Data::new(serde_json::json!({
        "token": token,
        "plain_text_token": plain_text,
    }))))
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    mut token: ApiToken,
) -> laravel::Result<NoContent> {
    guards::require_scope("tokens:write")?;
    ensure_token_organization(organization.id)?;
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
            serde_json::json!({ "name": token.name, "via": "api" }),
        )
        .await?;
    }

    Ok(NoContent)
}
