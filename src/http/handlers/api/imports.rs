use laravel::http::Json;
use laravel::prelude::*;

use crate::domain::imports;
use crate::http::api::Data;
use crate::http::guards;
use crate::http::handlers::datasets::datastore_for;
use crate::models::{Dataset, Datastore, DatastorePolicy, Import, Organization, User};

use super::ensure_token_organization;

pub async fn index(user: Authenticated<User>, organization: Organization) -> laravel::Result<Json<Data<Vec<Import>>>> {
    guards::require_scope("imports:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(crate::models::OrganizationPolicy::view, &organization)
        .await?;

    let targets = Datastore::query()
        .filter(Datastore::organization_id.eq(organization.id))
        .get()
        .await?;

    let mut imports = Vec::new();
    for target in targets {
        let mut found = Import::query()
            .filter(Import::target_datastore_id.eq(target.id))
            .order_by(Import::id.desc())
            .get()
            .await?;

        imports.append(&mut found);
    }

    imports.sort_by_key(|import| std::cmp::Reverse(import.id));

    Ok(Json(Data::new(imports)))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
    import: Import,
) -> laravel::Result<Json<Data<Import>>> {
    guards::require_scope("imports:read")?;
    ensure_token_organization(organization.id)?;
    authorize_import(user, organization, &import).await?;

    Ok(Json(Data::new(import)))
}

pub async fn cancel(
    user: Authenticated<User>,
    organization: Organization,
    import: Import,
) -> laravel::Result<Json<Data<Import>>> {
    guards::require_scope("imports:write")?;
    ensure_token_organization(organization.id)?;

    let dataset = Dataset::find(import.dataset_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let source = datastore_for(&dataset).await?;
    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &source)?;
    user.authorize(DatastorePolicy::manage, &source).await?;

    let import = imports::cancel(user.id, organization.id, &import).await?;

    Ok(Json(Data::new(import)))
}

async fn authorize_import(
    user: Authenticated<User>,
    organization: Organization,
    import: &Import,
) -> laravel::Result<()> {
    let dataset = Dataset::find(import.dataset_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let datastore = datastore_for(&dataset).await?;
    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::view, &datastore).await?;

    Ok(())
}
