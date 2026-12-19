use laravel::http::{Created, Json, NoContent};
use laravel::prelude::*;

use crate::domain::layers as layer_domain;
use crate::http::api::Data;
use crate::http::guards;
use crate::http::handlers::layer_availability::UpdateAvailability;
use crate::http::handlers::layers::{StoreLayer, UpdateLayer, ensure_layer_belongs, layer_draft};
use crate::models::{Dataset, Layer, LayerPolicy, Organization, OrganizationPolicy, User};

use super::ensure_token_organization;

pub async fn index(user: Authenticated<User>, organization: Organization) -> laravel::Result<Json<Data<Vec<Layer>>>> {
    guards::require_scope("layers:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(OrganizationPolicy::view, &organization).await?;

    let layers = Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .order_by(Layer::name)
        .get()
        .await?;

    Ok(Json(Data::new(layers)))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
    layer: Layer,
) -> laravel::Result<Json<Data<Layer>>> {
    guards::require_scope("layers:read")?;
    ensure_token_organization(organization.id)?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::view, &layer).await?;

    Ok(Json(Data::new(layer)))
}

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreLayer>,
) -> laravel::Result<Created<Data<Layer>>> {
    guards::require_scope("layers:write")?;
    ensure_token_organization(organization.id)?;
    user.authorize(LayerPolicy::create, &organization).await?;

    let dataset = Dataset::find(form.dataset_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    let layer = layer_domain::create(
        user.id,
        organization.id,
        &dataset,
        layer_draft(
            form.name,
            form.title,
            form.abstract_text,
            form.keywords,
            form.attribution,
            form.bounds_min_x,
            form.bounds_min_y,
            form.bounds_max_x,
            form.bounds_max_y,
            form.output_srids,
            form.exposed_attributes,
            form.default_limit,
            form.max_limit,
            form.default_style,
        ),
    )
    .await?;

    Ok(Created(Data::new(layer)))
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
    Valid(form): Valid<UpdateLayer>,
) -> laravel::Result<Json<Data<Layer>>> {
    guards::require_scope("layers:write")?;
    ensure_token_organization(organization.id)?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::update, &layer).await?;

    let dataset = Dataset::find(layer.dataset_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    layer_domain::update(
        user.id,
        &mut layer,
        &dataset,
        layer_draft(
            form.name,
            form.title,
            form.abstract_text,
            form.keywords,
            form.attribution,
            form.bounds_min_x,
            form.bounds_min_y,
            form.bounds_max_x,
            form.bounds_max_y,
            form.output_srids,
            form.exposed_attributes,
            form.default_limit,
            form.max_limit,
            form.default_style,
        ),
    )
    .await?;

    let layer = Layer::find(layer.id).await?.ok_or_else(|| laravel::abort(404))?;

    Ok(Json(Data::new(layer)))
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    layer: Layer,
) -> laravel::Result<NoContent> {
    guards::require_scope("layers:write")?;
    ensure_token_organization(organization.id)?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::delete, &layer).await?;

    crate::domain::audit::record(
        user.id,
        Some(organization.id),
        "layer.deleted",
        "layer",
        Some(layer.public_id.to_string()),
        serde_json::json!({ "name": layer.name, "dataset_id": layer.dataset_id, "via": "api" }),
    )
    .await?;

    crate::domain::tiles::invalidate_layer(layer.id).await?;
    layer.delete().await?;

    Ok(NoContent)
}

pub async fn publish(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
) -> laravel::Result<Json<Data<Layer>>> {
    guards::require_scope("layers:write")?;
    ensure_token_organization(organization.id)?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::publish, &layer).await?;

    layer_domain::publish(user.id, &mut layer).await?;

    Ok(Json(Data::new(layer)))
}

pub async fn unpublish(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
) -> laravel::Result<Json<Data<Layer>>> {
    guards::require_scope("layers:write")?;
    ensure_token_organization(organization.id)?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::publish, &layer).await?;

    layer_domain::unpublish(user.id, &mut layer).await?;

    Ok(Json(Data::new(layer)))
}

pub async fn set_availability(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
    Valid(form): Valid<UpdateAvailability>,
) -> laravel::Result<Json<Data<Layer>>> {
    guards::require_scope("layers:write")?;
    ensure_token_organization(organization.id)?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::update, &layer).await?;

    layer_domain::set_enabled(user.id, &mut layer, form.enabled).await?;

    Ok(Json(Data::new(layer)))
}
