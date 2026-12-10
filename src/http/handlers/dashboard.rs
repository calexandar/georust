use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::models::{OrganizationMember, User};

#[laravel::auth::page(home)]
pub async fn show(user: Authenticated<User>) -> laravel::Result<Page> {
    let memberships = OrganizationMember::query()
        .filter(OrganizationMember::user_id.eq(user.id))
        .with(OrganizationMember::organization)
        .order_by(OrganizationMember::id)
        .get()
        .await?;

    Ok(inertia::render("Dashboard", props! { memberships }))
}
