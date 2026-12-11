use app::models::{AuditLog, Organization, OrganizationMember, Role, Workspace};
use laravel::testing::prelude::*;

mod support;

#[laravel::test]
async fn creating_an_organization_is_audited(app: Application) -> laravel::Result<()> {
    let user = support::make_user("Owner", "owner@example.com").await?;

    app.post("/organizations")
        .acting_as(&user)
        .form([("name", "Gamma"), ("slug", "gamma")])
        .await
        .assert_redirect_contains("/organizations/");

    let organization = Organization::first_where(Organization::slug.eq("gamma"))
        .await?
        .expect("the organization should be stored");

    let membership = OrganizationMember::query()
        .filter(OrganizationMember::organization_id.eq(organization.id))
        .filter(OrganizationMember::user_id.eq(user.id))
        .first()
        .await?
        .expect("the creator should be a member");

    assert_eq!(membership.role, Role::Owner);
    assert_eq!(support::audit_actions(organization.id).await?, ["organization.created"]);

    Ok(())
}

#[laravel::test]
async fn organization_updates_and_deletions_are_audited(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "owner@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &owner, Role::Owner).await?;

    app.patch(format!("/organizations/{}", organization.id))
        .acting_as(&owner)
        .form([("name", "Renamed"), ("slug", "renamed")])
        .await
        .assert_redirect();

    app.delete(format!("/organizations/{}", organization.id))
        .acting_as(&owner)
        .await
        .assert_redirect_to("/dashboard");

    let logs = AuditLog::query()
        .filter(AuditLog::actor_user_id.eq(owner.id))
        .order_by(AuditLog::id)
        .get()
        .await?;

    let actions: Vec<&str> = logs.iter().map(|log| log.action.as_str()).collect();
    assert_eq!(actions, ["organization.updated", "organization.deleted"]);

    let deleted = logs.last().expect("the deletion should be audited");
    assert_eq!(deleted.organization_id, None);
    assert_eq!(deleted.resource_type, "organization");
    assert_eq!(deleted.resource_id, Some(organization.id.to_string()));

    Ok(())
}

#[laravel::test]
async fn member_changes_are_audited(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "owner@example.com").await?;
    let invitee = support::make_user("Invitee", "invitee@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &owner, Role::Owner).await?;

    app.post(format!("/organizations/{}/members", organization.id))
        .acting_as(&owner)
        .form([("email", invitee.email.as_str()), ("role", "member")])
        .await
        .assert_redirect();

    let membership = OrganizationMember::query()
        .filter(OrganizationMember::organization_id.eq(organization.id))
        .filter(OrganizationMember::user_id.eq(invitee.id))
        .first()
        .await?
        .expect("the invitee should be added");

    app.patch(format!("/organizations/{}/members/{}", organization.id, membership.id))
        .acting_as(&owner)
        .form([("role", "admin")])
        .await
        .assert_redirect();

    app.delete(format!("/organizations/{}/members/{}", organization.id, membership.id))
        .acting_as(&owner)
        .await
        .assert_redirect();

    assert_eq!(
        support::audit_actions(organization.id).await?,
        ["member.added", "member.role_updated", "member.removed"]
    );

    Ok(())
}

#[laravel::test]
async fn workspace_changes_are_audited(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "owner@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &owner, Role::Owner).await?;

    app.post(format!("/organizations/{}/workspaces", organization.id))
        .acting_as(&owner)
        .form([("name", "City parcels"), ("slug", "city-parcels")])
        .await
        .assert_redirect_contains("/workspaces/");

    let workspace = Workspace::query()
        .filter(Workspace::organization_id.eq(organization.id))
        .first()
        .await?
        .expect("the workspace should be stored");

    app.patch(format!(
        "/organizations/{}/workspaces/{}",
        organization.id, workspace.id
    ))
    .acting_as(&owner)
    .form([("name", "Renamed parcels"), ("slug", "renamed-parcels")])
    .await
    .assert_redirect();

    app.delete(format!(
        "/organizations/{}/workspaces/{}",
        organization.id, workspace.id
    ))
    .acting_as(&owner)
    .await
    .assert_redirect();

    assert_eq!(
        support::audit_actions(organization.id).await?,
        ["workspace.created", "workspace.updated", "workspace.deleted"]
    );

    Ok(())
}

#[laravel::test]
async fn token_changes_are_audited(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    app.post(format!("/organizations/{}/api-tokens", organization.id))
        .acting_as(&admin)
        .json(json!({
            "name": "CI pipeline",
            "scopes": ["organizations:read"],
        }))
        .await
        .assert_redirect();

    let token = app::models::ApiToken::query()
        .filter(app::models::ApiToken::organization_id.eq(organization.id))
        .first()
        .await?
        .expect("the token should be stored");

    app.delete(format!("/organizations/{}/api-tokens/{}", organization.id, token.id))
        .acting_as(&admin)
        .await
        .assert_redirect();

    assert_eq!(
        support::audit_actions(organization.id).await?,
        ["api_token.created", "api_token.revoked"]
    );

    Ok(())
}

#[laravel::test]
async fn account_changes_are_audited(app: Application) -> laravel::Result<()> {
    let user = support::make_user("Taylor", "taylor@example.com").await?;

    app.patch("/settings/profile")
        .acting_as(&user)
        .form([("name", "Taylor Otwell"), ("email", "taylor.otwell@example.com")])
        .await
        .assert_redirect();

    app.patch("/settings/password")
        .acting_as(&user)
        .form([
            ("current_password", "password"),
            ("password", "new-password"),
            ("password_confirmation", "new-password"),
        ])
        .await
        .assert_redirect();

    let logs = AuditLog::query()
        .filter(AuditLog::actor_user_id.eq(user.id))
        .order_by(AuditLog::id)
        .get()
        .await?;

    let actions: Vec<&str> = logs.iter().map(|log| log.action.as_str()).collect();
    assert_eq!(actions, ["account.profile_updated", "account.password_updated"]);
    assert!(logs.iter().all(|log| log.organization_id.is_none()));

    Ok(())
}
