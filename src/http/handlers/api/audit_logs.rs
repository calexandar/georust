use laravel::http::Json;
use laravel::pagination::Paginator;
use laravel::prelude::*;

use crate::http::guards;
use crate::models::{AuditLog, AuditLogPolicy, Organization, User};

use super::ensure_token_organization;

pub async fn index(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Json<Paginator<AuditLog>>> {
    guards::require_scope("audit:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(AuditLogPolicy::view_any, &organization)
        .await?;

    let logs = AuditLog::query()
        .filter(AuditLog::organization_id.eq(organization.id))
        .with(AuditLog::actor)
        .order_by(AuditLog::id.desc())
        .paginate(50)
        .await?;

    Ok(Json(logs))
}
