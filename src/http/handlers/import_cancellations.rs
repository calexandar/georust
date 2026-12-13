use laravel::inertia;
use laravel::prelude::*;

use crate::domain::imports;
use crate::http::handlers::datasets::{dataset_path, datastore_for};
use crate::models::{Dataset, Datastore, DatastorePolicy, Import, Organization, User};

pub async fn store(user: Authenticated<User>, organization: Organization, import: Import) -> laravel::Result<Redirect> {
    let dataset = Dataset::find(import.dataset_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let datastore = datastore_for(&dataset).await?;
    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::manage, &datastore).await?;

    imports::cancel(user.id, organization.id, &import).await?;

    inertia::flash("toast", "Import cancelled.")?;

    Ok(Redirect::to(dataset_path(&organization, &dataset)))
}

pub async fn target_for(import: &Import) -> laravel::Result<Datastore> {
    Datastore::find(import.target_datastore_id)
        .await?
        .ok_or_else(|| laravel::abort(404))
}
