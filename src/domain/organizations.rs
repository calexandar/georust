use laravel::auth::Access;
use laravel::prelude::*;

use crate::models::{Organization, OrganizationMember, Role, Workspace};

/// Returns the user's membership in an organization, if any. Callers use this
/// to scope every organization-owned query before touching its rows.
pub async fn membership(
    user_id: u64,
    organization_id: u64,
) -> laravel::Result<Option<OrganizationMember>> {
    OrganizationMember::query()
        .filter(OrganizationMember::user_id.eq(user_id))
        .filter(OrganizationMember::organization_id.eq(organization_id))
        .first()
        .await
}

pub async fn role_for(user_id: u64, organization_id: u64) -> laravel::Result<Option<Role>> {
    Ok(membership(user_id, organization_id)
        .await?
        .map(|member| member.role))
}

pub async fn require_member(user_id: u64, organization_id: u64) -> laravel::Result<Access> {
    if membership(user_id, organization_id).await?.is_some() {
        Ok(Access::allow())
    } else {
        // Hide the organization's existence from users outside it.
        Ok(Access::deny_as_not_found())
    }
}

pub async fn require_role(
    user_id: u64,
    organization_id: u64,
    minimum: Role,
) -> laravel::Result<Access> {
    match role_for(user_id, organization_id).await? {
        None => Ok(Access::deny_as_not_found()),
        Some(role) if role.allows(minimum) => Ok(Access::allow()),
        Some(_) => Ok(Access::deny(
            "Your organization role does not allow this action.",
        )),
    }
}

pub async fn unique_organization_slug(base: &str) -> laravel::Result<String> {
    let base = slug_base(base, "organization");
    unique_slug(&base, |candidate| async move {
        Organization::query()
            .filter(Organization::slug.eq(candidate))
            .exists()
            .await
    })
    .await
}

pub async fn unique_workspace_slug(
    organization_id: u64,
    base: &str,
) -> laravel::Result<String> {
    let base = slug_base(base, "workspace");
    unique_slug(&base, |candidate| async move {
        Workspace::query()
            .filter(Workspace::organization_id.eq(organization_id))
            .filter(Workspace::slug.eq(candidate))
            .exists()
            .await
    })
    .await
}

fn slug_base(base: &str, fallback: &str) -> String {
    let slug = base.slug();
    if slug.is_empty() {
        fallback.to_owned()
    } else {
        slug
    }
}

async fn unique_slug<F, Fut>(base: &str, mut exists: F) -> laravel::Result<String>
where
    F: FnMut(String) -> Fut,
    Fut: std::future::Future<Output = laravel::Result<bool>>,
{
    if !exists(base.to_owned()).await? {
        return Ok(base.to_owned());
    }

    for _ in 0..10 {
        let candidate = format!("{base}-{}", laravel::str::random(6).to_lowercase());
        if !exists(candidate.clone()).await? {
            return Ok(candidate);
        }
    }

    Err(laravel::Error::msg("Could not generate a unique slug."))
}
