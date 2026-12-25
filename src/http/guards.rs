use laravel::auth::RequestGuard;
use laravel::container::singleton;
use laravel::prelude::*;

use crate::domain::tokens;
use crate::models::{ApiToken, User};

const TOKEN_ID: &str = "api_token.id";
const TOKEN_ORGANIZATION_ID: &str = "api_token.organization_id";
const TOKEN_SCOPES: &str = "api_token.scopes";

/// Authenticates management API requests with an organization-scoped bearer
/// token. Only a SHA-256 hash of the token is stored, so a database leak does
/// not expose live credentials.
#[singleton]
pub struct ApiTokenGuard;

impl RequestGuard for ApiTokenGuard {
    type User = User;

    async fn user(&self, request: &mut Request) -> laravel::Result<Option<User>> {
        authenticate_bearer(request).await
    }
}

/// Resolve an organization-scoped bearer token without going through a route
/// guard. Returns `None` for a missing, invalid, expired, or revoked token and
/// publishes the token context for callers that check scopes or organizations.
pub async fn authenticate_bearer(request: &Request) -> laravel::Result<Option<User>> {
    let Some(bearer) = request.bearer_token() else {
        return Ok(None);
    };

    let Some(token) = ApiToken::query()
        .filter(ApiToken::token_hash.eq(tokens::hash(bearer)))
        .filter(ApiToken::revoked_at.is_null())
        .filter(ApiToken::expires_at.is_null() | ApiToken::expires_at.gt(laravel::now().timestamp()))
        .first()
        .await?
    else {
        return Ok(None);
    };

    laravel::context::add_hidden(TOKEN_ID, token.id);
    laravel::context::add_hidden(TOKEN_ORGANIZATION_ID, token.organization_id);
    laravel::context::add_hidden(TOKEN_SCOPES, token.scopes.0.clone());

    User::find(token.user_id).await
}

pub fn token_id() -> laravel::Result<u64> {
    laravel::context::get_hidden(TOKEN_ID).ok_or_else(|| laravel::abort_with(401, "The API token context is missing."))
}

pub fn token_organization_id() -> laravel::Result<u64> {
    laravel::context::get_hidden(TOKEN_ORGANIZATION_ID)
        .ok_or_else(|| laravel::abort_with(401, "The API token context is missing."))
}

pub fn token_scopes() -> Vec<String> {
    laravel::context::get_hidden(TOKEN_SCOPES).unwrap_or_default()
}

pub fn token_has_scope(scope: &str) -> bool {
    token_scopes().iter().any(|granted| granted == "*" || granted == scope)
}

pub fn require_scope(scope: &str) -> laravel::Result<()> {
    if token_has_scope(scope) {
        Ok(())
    } else {
        Err(laravel::abort_with(
            403,
            format!("The API token does not have the `{scope}` scope."),
        ))
    }
}
