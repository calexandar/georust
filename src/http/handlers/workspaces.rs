use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::domain::{audit, organizations as orgs};
use crate::models::{
    Organization, OrganizationPolicy, User, Workspace, WorkspacePolicy,
};

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreWorkspace>,
) -> laravel::Result<Redirect> {
    user.authorize(WorkspacePolicy::create, &organization)
        .await?;

    let base = form.slug.as_deref().unwrap_or(&form.name);
    let slug = orgs::unique_workspace_slug(organization.id, base).await?;

    let workspace = create!(Workspace {
        organization_id: organization.id,
        name: form.name,
        slug: slug,
        description: form.description,
    })
    .await?;

    audit::record(
        user.id,
        Some(organization.id),
        "workspace.created",
        "workspace",
        Some(workspace.id.to_string()),
        serde_json::json!({ "name": workspace.name, "slug": workspace.slug }),
    )
    .await?;

    Ok(Redirect::to(format!(
        "/organizations/{}/workspaces/{}",
        organization.id, workspace.id
    )))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
    workspace: Workspace,
) -> laravel::Result<Page> {
    ensure_workspace_belongs(&organization, &workspace)?;
    user.authorize(WorkspacePolicy::view, &workspace).await?;

    let can_manage = user.can(WorkspacePolicy::update, &workspace).await?;
    let can_view_organization = user.can(OrganizationPolicy::view, &organization).await?;

    Ok(inertia::render(
        "workspaces/Show",
        props! { organization, workspace, can_manage, can_view_organization },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreWorkspace {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(alpha_dash, max_length(80))]
    pub slug: Option<String>,
    #[validate(max_length(2000))]
    pub description: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateWorkspace {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, alpha_dash, max_length(80))]
    pub slug: String,
    #[validate(max_length(2000))]
    pub description: Option<String>,
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut workspace: Workspace,
    Valid(form): Valid<UpdateWorkspace>,
) -> laravel::Result<Redirect> {
    ensure_workspace_belongs(&organization, &workspace)?;
    user.authorize(WorkspacePolicy::update, &workspace).await?;

    let slug_taken = Workspace::query()
        .filter(Workspace::organization_id.eq(organization.id))
        .filter(Workspace::slug.eq(&form.slug))
        .filter(Workspace::id.ne(workspace.id))
        .exists()
        .await?;

    if slug_taken {
        invalid!(slug => "This slug is already used by another workspace.");
    }

    update!(workspace {
        name: form.name,
        slug: form.slug,
        description: form.description,
    })
    .await?;

    audit::record(
        user.id,
        Some(organization.id),
        "workspace.updated",
        "workspace",
        Some(workspace.id.to_string()),
        serde_json::json!({ "name": workspace.name, "slug": workspace.slug }),
    )
    .await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    workspace: Workspace,
) -> laravel::Result<Redirect> {
    ensure_workspace_belongs(&organization, &workspace)?;
    user.authorize(WorkspacePolicy::delete, &workspace).await?;

    audit::record(
        user.id,
        Some(organization.id),
        "workspace.deleted",
        "workspace",
        Some(workspace.id.to_string()),
        serde_json::json!({ "name": workspace.name, "slug": workspace.slug }),
    )
    .await?;

    workspace.delete().await?;

    Ok(Redirect::to(format!("/organizations/{}", organization.id)))
}

pub fn ensure_workspace_belongs(
    organization: &Organization,
    workspace: &Workspace,
) -> laravel::Result<()> {
    if workspace.organization_id == organization.id {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}
