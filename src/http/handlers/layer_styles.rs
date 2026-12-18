use laravel::inertia;

use laravel::prelude::*;

use crate::domain::styles as style_domain;
use crate::http::handlers::layers::ensure_layer_belongs;
use crate::models::{Dataset, Layer, LayerPolicy, Organization, User};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateLayerStyles {
    #[validate(max_items(64), distinct)]
    pub style_ids: Option<Vec<u64>>,
    #[validate(max_length(80))]
    pub default_style: Option<String>,
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
    Valid(form): Valid<UpdateLayerStyles>,
) -> laravel::Result<Redirect> {
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::update, &layer).await?;

    let dataset = Dataset::find(layer.dataset_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    style_domain::set_layer_styles(
        user.id,
        &mut layer,
        &dataset,
        form.style_ids.unwrap_or_default(),
        form.default_style,
    )
    .await?;

    inertia::flash("toast", format!("Updated styles for {}.", layer.name))?;

    Ok(Redirect::back())
}
