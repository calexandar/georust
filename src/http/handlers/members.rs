use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::domain::{audit, organizations as orgs};
use crate::models::{
    Organization, OrganizationMember, OrganizationPolicy, Role, User,
};

pub async fn index(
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

    Ok(inertia::render(
        "organizations/Members",
        props! { organization, memberships },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreMember {
    #[transform(lowercase)]
    #[validate(required, email)]
    pub email: String,
    #[serde(default)]
    pub role: Option<Role>,
}

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreMember>,
) -> laravel::Result<Redirect> {
    user.authorize(OrganizationPolicy::manage_members, &organization)
        .await?;

    let role = form.role.unwrap_or(Role::Member);
    let actor_role = actor_role(&user, &organization).await?;

    if role != Role::Member && actor_role != Role::Owner {
        laravel::abort!(403, "Only organization owners may grant admin roles.");
    }

    let Some(member_user) = User::first_where(User::email.eq(&form.email)).await? else {
        invalid!(email => "No account uses that email address.");
    };

    let existing = OrganizationMember::query()
        .filter(OrganizationMember::organization_id.eq(organization.id))
        .filter(OrganizationMember::user_id.eq(member_user.id))
        .exists()
        .await?;

    if existing {
        invalid!(email => "That person is already a member of this organization.");
    }

    let membership = create!(OrganizationMember {
        organization_id: organization.id,
        user_id: member_user.id,
        role: role,
    })
    .await?;

    audit::record(
        user.id,
        Some(organization.id),
        "member.added",
        "organization_member",
        Some(membership.id.to_string()),
        serde_json::json!({
            "user_id": member_user.id,
            "email": member_user.email,
            "role": role,
        }),
    )
    .await?;

    Ok(Redirect::back())
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMember {
    pub role: Role,
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut membership: OrganizationMember,
    Valid(form): Valid<UpdateMember>,
) -> laravel::Result<Redirect> {
    ensure_member_belongs(&organization, &membership)?;
    user.authorize(OrganizationPolicy::manage_members, &organization)
        .await?;

    let actor_role = actor_role(&user, &organization).await?;
    if actor_role != Role::Owner && (membership.role != Role::Member || form.role != Role::Member)
    {
        laravel::abort!(403, "Only organization owners may change admin roles.");
    }

    if membership.role == Role::Owner && form.role != Role::Owner {
        ensure_not_last_owner(&organization, &membership).await?;
    }

    let old_role = membership.role;
    update!(membership { role: form.role }).await?;

    audit::record(
        user.id,
        Some(organization.id),
        "member.role_updated",
        "organization_member",
        Some(membership.id.to_string()),
        serde_json::json!({
            "user_id": membership.user_id,
            "from": old_role,
            "to": membership.role,
        }),
    )
    .await?;

    Ok(Redirect::back())
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    membership: OrganizationMember,
) -> laravel::Result<Redirect> {
    ensure_member_belongs(&organization, &membership)?;
    user.authorize(OrganizationPolicy::manage_members, &organization)
        .await?;

    let actor_role = actor_role(&user, &organization).await?;
    if actor_role != Role::Owner && membership.role != Role::Member {
        laravel::abort!(403, "Only organization owners may remove administrators.");
    }

    if membership.role == Role::Owner {
        ensure_not_last_owner(&organization, &membership).await?;
    }

    let removed_user_id = membership.user_id;
    let removed_role = membership.role;

    audit::record(
        user.id,
        Some(organization.id),
        "member.removed",
        "organization_member",
        Some(membership.id.to_string()),
        serde_json::json!({ "user_id": removed_user_id, "role": removed_role }),
    )
    .await?;

    membership.delete().await?;

    Ok(Redirect::back())
}

async fn actor_role(user: &User, organization: &Organization) -> laravel::Result<Role> {
    orgs::role_for(user.id, organization.id)
        .await?
        .ok_or_else(|| laravel::abort(404))
}

async fn ensure_not_last_owner(
    organization: &Organization,
    membership: &OrganizationMember,
) -> laravel::Result<()> {
    let owners = OrganizationMember::query()
        .filter(OrganizationMember::organization_id.eq(organization.id))
        .filter(OrganizationMember::role.eq(Role::Owner))
        .count()
        .await?;

    if owners <= 1 && membership.role == Role::Owner {
        invalid!(role => "An organization must keep at least one owner.");
    }

    Ok(())
}

pub fn ensure_member_belongs(
    organization: &Organization,
    membership: &OrganizationMember,
) -> laravel::Result<()> {
    if membership.organization_id == organization.id {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}
