use app::models::{Organization, OrganizationMember, Role, User};
use laravel::testing::prelude::*;

mod support;

#[laravel::test]
async fn guests_are_redirected_from_the_dashboard(app: Application) {
    app.get("/dashboard").await.assert_redirect_to("/login");
}

#[laravel::test]
async fn unauthenticated_api_requests_receive_a_401(app: Application) {
    app.get("/api/v1/me").await.assert_unauthorized();
}

#[laravel::test]
async fn registering_creates_a_personal_organization_and_an_audit_entry(app: Application) -> laravel::Result<()> {
    app.post("/register")
        .form([
            ("name", "Taylor"),
            ("email", "Taylor@Example.com"),
            ("password", "secret-password"),
            ("password_confirmation", "secret-password"),
        ])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated();

    let user = User::first_where(User::email.eq("taylor@example.com"))
        .await?
        .expect("the registered user should exist");

    let membership = OrganizationMember::query()
        .filter(OrganizationMember::user_id.eq(user.id))
        .first()
        .await?
        .expect("the new user should belong to an organization");

    assert_eq!(membership.role, Role::Owner);

    let organization = Organization::find_or_fail(membership.organization_id).await?;

    assert_eq!(support::audit_actions(organization.id).await?, ["organization.created"]);

    Ok(())
}

#[laravel::test]
async fn users_can_log_in_and_out(app: Application) -> laravel::Result<()> {
    let user = support::make_user("Taylor", "taylor@example.com").await?;

    app.post("/login")
        .form([("email", "taylor@example.com"), ("password", "password")])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);

    app.post("/logout")
        .acting_as(&user)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}
