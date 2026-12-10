use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::{AuditLog, AuditLogPolicy, Organization, User};

pub async fn index(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Page> {
    user.authorize(AuditLogPolicy::view_any, &organization)
        .await?;

    let logs = AuditLog::query()
        .filter(AuditLog::organization_id.eq(organization.id))
        .with(AuditLog::actor)
        .order_by(AuditLog::id.desc())
        .limit(100)
        .get()
        .await?;

    Ok(inertia::render(
        "audit_logs/Index",
        props! { organization, logs },
    ))
}
