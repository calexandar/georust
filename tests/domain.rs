use app::domain::{organizations as orgs, tokens};
use app::models::Role;
use laravel::testing::prelude::*;

mod support;

#[laravel::test]
async fn membership_roles_are_scoped_to_the_organization(_app: Application) -> laravel::Result<()> {
    let user = support::make_user("Taylor", "taylor@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    let other_organization = support::make_organization("Beta", "beta").await?;
    support::add_member(&organization, &user, Role::Admin).await?;

    assert_eq!(orgs::role_for(user.id, organization.id).await?, Some(Role::Admin));
    assert_eq!(orgs::role_for(user.id, other_organization.id).await?, None);

    Ok(())
}

#[laravel::test]
async fn require_member_hides_organizations_from_outsiders(_app: Application) -> laravel::Result<()> {
    let user = support::make_user("Taylor", "taylor@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    let other_organization = support::make_organization("Beta", "beta").await?;
    support::add_member(&organization, &user, Role::Member).await?;

    assert!(orgs::require_member(user.id, organization.id).await?.allowed());

    let access = orgs::require_member(user.id, other_organization.id).await?;
    assert!(!access.allowed());

    let error = access.authorize().unwrap_err();
    assert_eq!(error.status().as_u16(), 404);

    Ok(())
}

#[laravel::test]
async fn require_role_separates_missing_membership_from_insufficient_role(_app: Application) -> laravel::Result<()> {
    let user = support::make_user("Taylor", "taylor@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha").await?;
    let other_organization = support::make_organization("Beta", "beta").await?;
    support::add_member(&organization, &user, Role::Member).await?;

    assert!(
        orgs::require_role(user.id, organization.id, Role::Member)
            .await?
            .allowed()
    );

    let denied = orgs::require_role(user.id, organization.id, Role::Admin).await?;
    assert!(!denied.allowed());
    assert_eq!(denied.authorize().unwrap_err().status().as_u16(), 403);

    let hidden = orgs::require_role(user.id, other_organization.id, Role::Member).await?;
    assert!(!hidden.allowed());
    assert_eq!(hidden.authorize().unwrap_err().status().as_u16(), 404);

    Ok(())
}

#[laravel::test]
async fn roles_include_the_roles_below_them() {
    assert!(Role::Owner.allows(Role::Admin));
    assert!(Role::Owner.allows(Role::Member));
    assert!(Role::Admin.allows(Role::Member));
    assert!(!Role::Admin.allows(Role::Owner));
    assert!(!Role::Member.allows(Role::Admin));
}

#[laravel::test]
async fn generated_tokens_are_random_and_stored_as_sha256_hashes() {
    let (first_plain, first_hash) = tokens::generate();
    let (second_plain, second_hash) = tokens::generate();

    assert!(first_plain.starts_with("gr_"));
    assert_ne!(first_plain, second_plain);
    assert_eq!(first_hash.len(), 64);
    assert_eq!(first_hash, tokens::hash(&first_plain));
    assert_eq!(second_hash, tokens::hash(&second_plain));
    assert_ne!(first_hash, second_hash);
}

#[laravel::test]
async fn only_known_token_scopes_are_accepted() {
    assert!(tokens::is_known_scope("organizations:read"));
    assert!(tokens::is_known_scope("workspaces:write"));
    assert!(tokens::is_known_scope("audit:read"));
    assert!(tokens::is_known_scope("*"));
    assert!(!tokens::is_known_scope("organizations:write"));
    assert!(!tokens::is_known_scope(""));
}
