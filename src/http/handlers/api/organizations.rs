use laravel::http::Json;
use laravel::prelude::*;

use crate::http::api::Data;
use crate::http::guards;
use crate::models::{Organization, OrganizationPolicy, User};

pub async fn index(
    user: Authenticated<User>,
) -> laravel::Result<Json<Data<Vec<Organization>>>> {
    guards::require_scope("organizations:read")?;

    let organization = Organization::find_or_fail(guards::token_organization_id()?).await?;
    user.authorize(OrganizationPolicy::view, &organization)
        .await?;

    Ok(Json(Data::new(vec![organization])))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Json<Data<Organization>>> {
    guards::require_scope("organizations:read")?;
    super::ensure_token_organization(organization.id)?;
    user.authorize(OrganizationPolicy::view, &organization)
        .await?;

    Ok(Json(Data::new(organization)))
}
