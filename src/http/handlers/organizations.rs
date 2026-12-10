use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;

use crate::domain::{audit, organizations as orgs};
use crate::models::{
    Organization, OrganizationMember, OrganizationPolicy, Role, User, Workspace,
};

pub async fn index(user: Authenticated<User>) -> laravel::Result<Page> {
    let memberships = OrganizationMember::query()
        .filter(OrganizationMember::user_id.eq(user.id))
        .with(OrganizationMember::organization)
        .order_by(OrganizationMember::id)
        .get()
        .await?;

    Ok(inertia::render("organizations/Index", props! { memberships }))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreOrganization {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(alpha_dash, max_length(80))]
    pub slug: Option<String>,
}

pub async fn store(
    user: Authenticated<User>,
    Valid(form): Valid<StoreOrganization>,
) -> laravel::Result<Redirect> {
    let base = form.slug.as_deref().unwrap_or(&form.name);
    let slug = orgs::unique_organization_slug(base).await?;
    let name = form.name.clone();
    let user_id = user.id;

    let organization = db::transaction(async |_| -> laravel::Result<Organization> {
        let organization = create!(Organization {
            name: name,
            slug: slug,
        })
        .await?;

        create!(OrganizationMember {
            organization_id: organization.id,
            user_id: user_id,
            role: Role::Owner,
        })
        .await?;

        audit::record(
            user_id,
            Some(organization.id),
            "organization.created",
            "organization",
            Some(organization.id.to_string()),
            serde_json::json!({ "name": organization.name, "slug": organization.slug }),
        )
        .await?;

        Ok(organization)
    })
    .await?;

    Ok(Redirect::to(format!("/organizations/{}", organization.id)))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Page> {
    user.authorize(OrganizationPolicy::view, &organization).await?;

    let memberships = OrganizationMember::query()
        .filter(OrganizationMember::organization_id.eq(organization.id))
        .with(OrganizationMember::user)
        .order_by(OrganizationMember::id)
        .get()
        .await?;

    let workspaces = Workspace::query()
        .filter(Workspace::organization_id.eq(organization.id))
        .order_by(Workspace::name)
        .get()
        .await?;

    let can_manage = user.can(OrganizationPolicy::update, &organization).await?;
    let can_delete = user.can(OrganizationPolicy::delete, &organization).await?;

    Ok(inertia::render(
        "organizations/Show",
        props! { organization, memberships, workspaces, can_manage, can_delete },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateOrganization {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(
        required,
        alpha_dash,
        max_length(80),
        unique(Organization::slug, ignore = route("organization"))
    )]
    pub slug: String,
}

pub async fn update(
    user: Authenticated<User>,
    mut organization: Organization,
    Valid(form): Valid<UpdateOrganization>,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::update, &organization).await?;

    update!(organization {
        name: form.name,
        slug: form.slug,
    })
    .await?;

    audit::record(
        user.id,
        Some(organization.id),
        "organization.updated",
        "organization",
        Some(organization.id.to_string()),
        serde_json::json!({ "name": organization.name, "slug": organization.slug }),
    )
    .await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::delete, &organization).await?;

    audit::record(
        user.id,
        Some(organization.id),
        "organization.deleted",
        "organization",
        Some(organization.id.to_string()),
        serde_json::json!({ "name": organization.name, "slug": organization.slug }),
    )
    .await?;

    organization.delete().await?;

    Ok(Redirect::to("/dashboard"))
}
