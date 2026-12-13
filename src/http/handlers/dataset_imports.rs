use laravel::inertia;
use laravel::prelude::*;

use crate::domain::imports;
use crate::http::handlers::datasets::{dataset_path, datastore_for};
use crate::models::{Dataset, Datastore, DatastorePolicy, Organization, User};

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

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    dataset: Dataset,
    Valid(form): Valid<StoreImport>,
) -> laravel::Result<Redirect> {
    let source = datastore_for(&dataset).await?;
    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &source)?;
    user.authorize(DatastorePolicy::manage, &source).await?;

    let target = Datastore::find(form.target_datastore_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &target)?;
    user.authorize(DatastorePolicy::manage, &target).await?;

    imports::create(
        user.id,
        organization.id,
        &dataset,
        &target,
        form.target_schema.as_deref(),
        form.target_table.as_deref(),
    )
    .await?;

    inertia::flash(
        "toast",
        format!("Import of {} into {} queued.", dataset.name, target.name),
    )?;

    Ok(Redirect::to(dataset_path(&organization, &dataset)))
}
