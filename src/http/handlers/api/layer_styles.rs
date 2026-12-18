use laravel::http::Json;
use laravel::prelude::*;

use crate::domain::styles as style_domain;
use crate::http::api::Data;
use crate::http::guards;
use crate::http::handlers::layers::ensure_layer_belongs;
use crate::http::handlers::layer_styles::UpdateLayerStyles;
use crate::models::{Dataset, Layer, LayerPolicy, Organization, Style, User};

use super::ensure_token_organization;

pub async fn index(
    user: Authenticated<User>,
    organization: Organization,
    layer: Layer,
) -> laravel::Result<Json<Data<Vec<Style>>>> {
    guards::require_scope("styles:read")?;
    ensure_token_organization(organization.id)?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::view, &layer).await?;

    let styles = style_domain::layer_styles(&layer).await?;

    Ok(Json(Data::new(styles)))
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
    Valid(form): Valid<UpdateLayerStyles>,
) -> laravel::Result<Json<Data<Vec<Style>>>> {
    guards::require_scope("styles:write")?;
    ensure_token_organization(organization.id)?;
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

    let styles = style_domain::layer_styles(&layer).await?;

    Ok(Json(Data::new(styles)))
}
