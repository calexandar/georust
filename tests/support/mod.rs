#![allow(dead_code)]

use app::domain::tokens;
use app::models::{ApiToken, Organization, OrganizationMember, Role, User, Workspace};
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::Dates;
use laravel::time::{Timestamp, ToSpan};

pub async fn make_user(name: &str, email: &str) -> laravel::Result<User> {
    create!(User {
        name,
        email,
        password: "password",
    })
    .await
}

pub async fn make_organization(name: &str, slug: &str) -> laravel::Result<Organization> {
    create!(Organization { name, slug }).await
}

pub async fn add_member(organization: &Organization, user: &User, role: Role) -> laravel::Result<OrganizationMember> {
    create!(OrganizationMember {
        organization_id: organization.id,
        user_id: user.id,
        role,
    })
    .await
}

pub async fn make_workspace(organization: &Organization, name: &str, slug: &str) -> laravel::Result<Workspace> {
    create!(Workspace {
        organization_id: organization.id,
        name,
        slug,
    })
    .await
}

pub async fn make_token(
    organization: &Organization,
    user: &User,
    scopes: &[&str],
) -> laravel::Result<(ApiToken, String)> {
    let (plain_text, token_hash) = tokens::generate();
    let scopes = db::Json(scopes.iter().map(|scope| scope.to_string()).collect());

    let token = create!(ApiToken {
        organization_id: organization.id,
        user_id: user.id,
        name: "Test token",
        token_hash,
        scopes,
    })
    .await?;

    Ok((token, plain_text))
}

pub async fn make_expired_token(
    organization: &Organization,
    user: &User,
    scopes: &[&str],
) -> laravel::Result<(ApiToken, String)> {
    let (mut token, plain_text) = make_token(organization, user, scopes).await?;
    let expires_at = Some(timestamp_in_the_past());

    update!(token { expires_at: expires_at }).await?;

    Ok((token, plain_text))
}

pub async fn revoke_token(token: &mut ApiToken) -> laravel::Result<()> {
    let revoked_at = Some(laravel::now().timestamp());

    update!(token { revoked_at: revoked_at }).await?;

    Ok(())
}

pub async fn audit_actions(organization_id: u64) -> laravel::Result<Vec<String>> {
    use app::models::AuditLog;

    Ok(AuditLog::query()
        .filter(AuditLog::organization_id.eq(organization_id))
        .order_by(AuditLog::id)
        .get()
        .await?
        .into_iter()
        .map(|log| log.action)
        .collect())
}

pub fn timestamp_in_the_past() -> Timestamp {
    laravel::now().minus(1.hours()).timestamp()
}
