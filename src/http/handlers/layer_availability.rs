use laravel::inertia;
use laravel::prelude::*;

use crate::domain::layers as layer_domain;
use crate::http::handlers::layers::ensure_layer_belongs;
use crate::models::{Layer, LayerPolicy, Organization, User};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateAvailability {
    pub enabled: bool,
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
    Valid(form): Valid<UpdateAvailability>,
) -> laravel::Result<Redirect> {
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::update, &layer).await?;

    layer_domain::set_enabled(user.id, &mut layer, form.enabled).await?;

    inertia::flash(
        "toast",
        if layer.enabled {
            format!("{} is enabled.", layer.name)
        } else {
            format!("{} is disabled.", layer.name)
        },
    )?;

    Ok(Redirect::back())
}
