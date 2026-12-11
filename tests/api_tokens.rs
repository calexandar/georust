use app::domain::tokens;
use app::models::{ApiToken, Role};
use laravel::testing::prelude::*;

mod support;

#[laravel::test]
async fn dashboard_token_creation_stores_only_a_hash_and_flashes_the_plain_text(
    app: Application,
) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let token_page = format!("/organizations/{}/api-tokens", organization.id);

    let response = app
        .post(&token_page)
        .acting_as(&admin)
        .from(&token_page)
        .json(json!({
            "name": "CI pipeline",
            "scopes": ["organizations:read", "workspaces:read"],
            "expires_in_days": 90,
        }))
        .await;

    response.assert_redirect_to(&token_page);

    let page = app
        .get(&token_page)
        .acting_as(&admin)
        .with_cookies_from(&response)
        .await;

    let page = page.assert_inertia();
    let plain_text = page
        .page()
        .flash
        .get("token")
        .and_then(|value| value.as_str())
        .expect("the plain-text token should be flashed")
        .to_owned();

    assert!(plain_text.starts_with("gr_"));

    let token = ApiToken::query()
        .filter(ApiToken::organization_id.eq(organization.id))
        .first()
        .await?
        .expect("the token should be stored");

    assert_eq!(token.token_hash.len(), 64);
    assert_eq!(token.token_hash, tokens::hash(&plain_text));
    assert_ne!(token.token_hash, plain_text);
    assert_eq!(
        token.scopes.0,
        ["organizations:read".to_owned(), "workspaces:read".to_owned()]
    );
    assert!(token.expires_at.is_some());

    app.assert_database_missing("api_tokens", json!({ "token_hash": plain_text }))
        .await;

    Ok(())
}

#[laravel::test]
async fn the_management_api_returns_a_new_token_once(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;
    let (_, existing_token) = support::make_token(&organization, &admin, &["tokens:write"]).await?;

    let response = app
        .post(format!("/api/v1/organizations/{}/api-tokens", organization.id))
        .token(&existing_token)
        .json(json!({
            "name": "Reporting",
            "scopes": ["organizations:read"],
        }))
        .await;

    response
        .assert_created()
        .assert_json_path("data.token.name", "Reporting")
        .assert_json_path("data.token.organization_id", organization.id)
        .assert_json_path("data.token.scopes", json!(["organizations:read"]))
        .assert_json_missing_path("data.token.token_hash");

    let plain_text = response
        .json()
        .pointer("/data/plain_text_token")
        .and_then(|value| value.as_str())
        .expect("the API should return the plain-text token once")
        .to_owned();

    assert!(plain_text.starts_with("gr_"));

    let token = ApiToken::query()
        .filter(ApiToken::organization_id.eq(organization.id))
        .filter(ApiToken::name.eq("Reporting"))
        .first()
        .await?
        .expect("the token should be stored");

    assert_eq!(token.token_hash, tokens::hash(&plain_text));
    assert_ne!(token.token_hash, plain_text);

    app.get("/api/v1/me")
        .token(&plain_text)
        .await
        .assert_ok()
        .assert_json_path("data.token.organization_id", organization.id)
        .assert_json_path("data.token.scopes", json!(["organizations:read"]))
        .assert_json_missing_path("data.token.token_hash");

    Ok(())
}

#[laravel::test]
async fn revoked_and_expired_tokens_are_rejected(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let (mut revoked, revoked_plain) = support::make_token(&organization, &admin, &["organizations:read"]).await?;
    support::revoke_token(&mut revoked).await?;

    app.get("/api/v1/me").token(&revoked_plain).await.assert_unauthorized();

    let (_, expired_plain) = support::make_expired_token(&organization, &admin, &["organizations:read"]).await?;

    app.get("/api/v1/me").token(&expired_plain).await.assert_unauthorized();

    let (_, active_plain) = support::make_token(&organization, &admin, &["organizations:read"]).await?;

    app.get("/api/v1/me").token(&active_plain).await.assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_token_cannot_access_another_organization(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "owner@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &owner, Role::Owner).await?;

    let other_organization = support::make_organization("Beta", "beta").await?;
    support::add_member(&other_organization, &owner, Role::Owner).await?;
    support::make_workspace(&other_organization, "Parcels", "parcels").await?;

    let (_, plain_text) =
        support::make_token(&organization, &owner, &["organizations:read", "workspaces:read"]).await?;

    app.get(format!("/api/v1/organizations/{}", organization.id))
        .token(&plain_text)
        .await
        .assert_ok();

    app.get(format!("/api/v1/organizations/{}", other_organization.id))
        .token(&plain_text)
        .await
        .assert_not_found();

    app.get(format!("/api/v1/organizations/{}/workspaces", other_organization.id))
        .token(&plain_text)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn token_scopes_are_enforced(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;
    let (_, plain_text) = support::make_token(&organization, &admin, &["organizations:read"]).await?;

    let base = format!("/api/v1/organizations/{}", organization.id);

    app.get(&base).token(&plain_text).await.assert_ok();
    app.get(format!("{base}/workspaces"))
        .token(&plain_text)
        .await
        .assert_forbidden();
    app.post(format!("{base}/workspaces"))
        .token(&plain_text)
        .json(json!({ "name": "Parcels" }))
        .await
        .assert_forbidden();
    app.get(format!("{base}/audit-logs"))
        .token(&plain_text)
        .await
        .assert_forbidden();
    app.get(format!("{base}/api-tokens"))
        .token(&plain_text)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn a_member_token_cannot_create_workspaces(app: Application) -> laravel::Result<()> {
    let member = support::make_user("Member", "member@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &member, Role::Member).await?;
    let (_, plain_text) = support::make_token(&organization, &member, &["workspaces:read", "workspaces:write"]).await?;

    app.post(format!("/api/v1/organizations/{}/workspaces", organization.id))
        .token(&plain_text)
        .json(json!({ "name": "Parcels" }))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn dashboard_token_revocation_marks_the_token_revoked(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;
    let (token, plain_text) = support::make_token(&organization, &admin, &["organizations:read"]).await?;

    app.delete(format!("/organizations/{}/api-tokens/{}", organization.id, token.id))
        .acting_as(&admin)
        .await
        .assert_redirect();

    let token = ApiToken::find_or_fail(token.id).await?;
    assert!(token.revoked_at.is_some());

    app.get("/api/v1/me").token(&plain_text).await.assert_unauthorized();

    Ok(())
}
