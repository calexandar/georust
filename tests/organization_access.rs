use app::models::{Organization, Role};
use laravel::testing::prelude::*;

mod support;

#[laravel::test]
async fn non_members_cannot_access_another_organization(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "owner@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &owner, Role::Owner).await?;

    let outsider = support::make_user("Outsider", "outsider@example.com").await?;
    let outsider_organization = support::make_organization("Beta", "beta").await?;
    support::add_member(&outsider_organization, &outsider, Role::Owner).await?;

    let base = format!("/organizations/{}", organization.id);

    app.get(&base).acting_as(&outsider).await.assert_not_found();
    app.get(format!("{base}/members"))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.get(format!("{base}/api-tokens"))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.get(format!("{base}/audit-logs"))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.patch(&base)
        .acting_as(&outsider)
        .form([("name", "Hijacked"), ("slug", "hijacked")])
        .await
        .assert_not_found();
    app.delete(&base).acting_as(&outsider).await.assert_not_found();
    app.post(format!("{base}/workspaces"))
        .acting_as(&outsider)
        .form([("name", "Intruder")])
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn members_can_read_but_not_manage_an_organization(app: Application) -> laravel::Result<()> {
    let member = support::make_user("Member", "member@example.com").await?;
    let admin = support::make_user("Admin", "admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &member, Role::Member).await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let workspace = support::make_workspace(&organization, "Parcels", "parcels").await?;
    let base = format!("/organizations/{}", organization.id);

    app.get(&base)
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("organizations/Show")
        .equals("can_manage", false)
        .equals("can_delete", false);

    app.get(format!("{base}/members"))
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("organizations/Members");

    app.get(format!("{base}/audit-logs"))
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("audit_logs/Index");

    app.get(format!("{base}/api-tokens"))
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("api_tokens/Index")
        .equals("can_manage", false);

    app.get(format!("{base}/workspaces/{}", workspace.id))
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("workspaces/Show")
        .equals("can_manage", false);

    app.patch(&base)
        .acting_as(&member)
        .form([("name", "Renamed"), ("slug", "renamed")])
        .await
        .assert_forbidden();

    app.delete(&base).acting_as(&member).await.assert_forbidden();

    app.post(format!("{base}/workspaces"))
        .acting_as(&member)
        .form([("name", "Private workspace")])
        .await
        .assert_forbidden();

    app.post(format!("{base}/members"))
        .acting_as(&member)
        .form([("email", "admin@example.com"), ("role", "admin")])
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn admins_can_manage_but_only_owners_can_delete(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "admin@example.com").await?;
    let invitee = support::make_user("Invitee", "invitee@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let base = format!("/organizations/{}", organization.id);

    app.patch(&base)
        .acting_as(&admin)
        .form([("name", "Alpha Renamed"), ("slug", "alpha-renamed")])
        .await
        .assert_redirect();

    let organization = Organization::find_or_fail(organization.id).await?;
    assert_eq!(organization.name, "Alpha Renamed");

    app.post(format!("{base}/workspaces"))
        .acting_as(&admin)
        .form([("name", "City parcels")])
        .await
        .assert_redirect_contains("/workspaces/");

    app.assert_database_has(
        "workspaces",
        json!({ "organization_id": organization.id, "name": "City parcels" }),
    )
    .await;

    app.post(format!("{base}/members"))
        .acting_as(&admin)
        .form([("email", invitee.email.as_str()), ("role", "member")])
        .await
        .assert_redirect();

    app.assert_database_has(
        "organization_members",
        json!({ "organization_id": organization.id, "user_id": invitee.id, "role": "member" }),
    )
    .await;

    app.post(format!("{base}/members"))
        .acting_as(&admin)
        .form([("email", "invitee@example.com"), ("role", "admin")])
        .await
        .assert_forbidden();

    app.delete(&base).acting_as(&admin).await.assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn owners_can_delete_an_organization(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "owner@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &owner, Role::Owner).await?;

    app.delete(format!("/organizations/{}", organization.id))
        .acting_as(&owner)
        .await
        .assert_redirect_to("/dashboard");

    app.assert_model_missing(&organization).await;

    Ok(())
}

#[laravel::test]
async fn workspaces_must_belong_to_the_organization_in_the_url(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "owner@example.com").await?;
    let own_organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&own_organization, &owner, Role::Owner).await?;

    let other_organization = support::make_organization("Beta", "beta").await?;
    let other_workspace = support::make_workspace(&other_organization, "Parcels", "parcels").await?;

    let path = format!(
        "/organizations/{}/workspaces/{}",
        own_organization.id, other_workspace.id
    );

    app.get(&path).acting_as(&owner).await.assert_not_found();
    app.patch(&path)
        .acting_as(&owner)
        .form([("name", "Renamed"), ("slug", "renamed")])
        .await
        .assert_not_found();
    app.delete(&path).acting_as(&owner).await.assert_not_found();

    Ok(())
}
