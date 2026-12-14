use laravel::inertia;
use laravel::prelude::*;

use crate::domain::layers as layer_domain;
use crate::http::handlers::layers::ensure_layer_belongs;
use crate::models::{Layer, LayerPolicy, Organization, User};

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
) -> laravel::Result<Redirect> {
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::publish, &layer).await?;

    layer_domain::publish(user.id, &mut layer).await?;

    inertia::flash("toast", format!("{} is now published.", layer.name))?;

    Ok(Redirect::back())
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
) -> laravel::Result<Redirect> {
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::publish, &layer).await?;

    layer_domain::unpublish(user.id, &mut layer).await?;

    inertia::flash("toast", format!("{} is no longer published.", layer.name))?;

    Ok(Redirect::back())
}
