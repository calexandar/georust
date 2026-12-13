use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::geospatial::{DatasetKind, DatasetSource};
use crate::models::{Dataset, Datastore, DatastorePolicy, Import, Organization, User};

pub async fn show(user: Authenticated<User>, organization: Organization, dataset: Dataset) -> laravel::Result<Page> {
    let datastore = datastore_for(&dataset).await?;
    crate::http::handlers::datastores::ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::view, &datastore).await?;

    let imports = Import::query()
        .filter(Import::dataset_id.eq(dataset.id))
        .order_by(Import::id.desc())
        .get()
        .await?;

    let targets = Datastore::query()
        .filter(Datastore::organization_id.eq(organization.id))
        .filter(Datastore::kind.eq(crate::models::DatastoreKind::Postgis))
        .order_by(Datastore::name)
        .get()
        .await?;

    let can_import = user.can(DatastorePolicy::manage, &datastore).await?
        && dataset.kind == DatasetKind::Vector
        && matches!(dataset.source.0, DatasetSource::File { .. })
        && !targets.is_empty();

    Ok(inertia::render(
        "datasets/Show",
        props! { organization, datastore, dataset, imports, targets, can_import },
    ))
}

pub async fn datastore_for(dataset: &Dataset) -> laravel::Result<Datastore> {
    Datastore::find(dataset.datastore_id)
        .await?
        .ok_or_else(|| laravel::abort(404))
}

pub fn dataset_path(organization: &Organization, dataset: &Dataset) -> String {
    format!("/organizations/{}/datasets/{}", organization.id, dataset.id)
}
