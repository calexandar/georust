use laravel::http::{Created, Json};
use laravel::prelude::*;

use crate::domain::imports;
use crate::http::api::Data;
use crate::http::guards;
use crate::http::handlers::datasets::datastore_for;
use crate::models::{Dataset, Datastore, DatastorePolicy, Import, Organization, User};

use super::ensure_token_organization;

pub async fn index(user: Authenticated<User>, organization: Organization) -> laravel::Result<Json<Data<Vec<Dataset>>>> {
    guards::require_scope("datasets:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(crate::models::OrganizationPolicy::view, &organization)
        .await?;

    let datastores = Datastore::query()
        .filter(Datastore::organization_id.eq(organization.id))
        .order_by(Datastore::name)
        .get()
        .await?;

    let mut datasets = Vec::new();
    for datastore in datastores {
        let mut found = Dataset::query()
            .filter(Dataset::datastore_id.eq(datastore.id))
            .order_by(Dataset::name)
            .get()
            .await?;

        datasets.append(&mut found);
    }

    Ok(Json(Data::new(datasets)))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
    dataset: Dataset,
) -> laravel::Result<Json<Data<Dataset>>> {
    guards::require_scope("datasets:read")?;
    ensure_token_organization(organization.id)?;

    let datastore = datastore_for(&dataset).await?;
    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::view, &datastore).await?;

    Ok(Json(Data::new(dataset)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreImport {
    #[validate(required)]
    pub target_datastore_id: u64,
    #[validate(max_length(63))]
    pub target_schema: Option<String>,
    #[validate(max_length(63))]
    pub target_table: Option<String>,
}

pub async fn store_import(
    user: Authenticated<User>,
    organization: Organization,
    dataset: Dataset,
    Valid(form): Valid<StoreImport>,
) -> laravel::Result<Created<Data<Import>>> {
    guards::require_scope("imports:write")?;
    ensure_token_organization(organization.id)?;

    let source = datastore_for(&dataset).await?;
    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &source)?;
    user.authorize(DatastorePolicy::manage, &source).await?;

    let target = Datastore::find(form.target_datastore_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &target)?;
    user.authorize(DatastorePolicy::manage, &target).await?;

    let import = imports::create(
        user.id,
        organization.id,
        &dataset,
        &target,
        form.target_schema.as_deref(),
        form.target_table.as_deref(),
    )
    .await?;

    Ok(Created(Data::new(import)))
}
