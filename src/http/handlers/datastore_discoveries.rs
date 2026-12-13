use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;

use crate::domain::{audit, datasets};
use crate::http::handlers::datastores::ensure_datastore_belongs;
use crate::models::{Datastore, DatastorePolicy, Organization, User};

/// Re-inspects a datastore and upserts one dataset per layer or table.
pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    mut datastore: Datastore,
) -> laravel::Result<Redirect> {
    ensure_datastore_belongs(&organization, &datastore)?;
    user.authorize(DatastorePolicy::manage, &datastore).await?;

    match datasets::inspect(&datastore).await {
        Ok(snapshots) => {
            let found = datasets::sync_snapshots(&datastore, snapshots).await?;

            update!(datastore {
                last_tested_at: Some(laravel::now()),
                last_error: None::<String>,
            })
            .await?;

            audit::record(
                user.id,
                Some(organization.id),
                "datastore.discovered",
                "datastore",
                Some(datastore.id.to_string()),
                serde_json::json!({ "datasets": found }),
            )
            .await?;

            inertia::flash("toast", format!("Discovery finished: {found} datasets."))?;
        }
        Err(error) => {
            crate::http::handlers::datastores::record_failure(&mut datastore, &error.to_string()).await?;
        }
    }

    Ok(Redirect::back())
}
