use laravel::http::{Created, Json};
use laravel::prelude::*;

use crate::domain::tile_seeds;
use crate::http::api::Data;
use crate::http::guards;
use crate::http::handlers::layers::ensure_layer_belongs;
use crate::models::{Layer, LayerPolicy, Organization, OrganizationPolicy, TileSeed, User};

use super::ensure_token_organization;

pub async fn index(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Json<Data<Vec<TileSeed>>>> {
    guards::require_scope("tiles:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(OrganizationPolicy::view, &organization).await?;

    let layers = Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .get()
        .await?;

    let mut seeds = Vec::new();
    for layer in layers {
        let mut found = TileSeed::query()
            .filter(TileSeed::layer_id.eq(layer.id))
            .order_by(TileSeed::id.desc())
            .get()
            .await?;
        seeds.append(&mut found);
    }

    seeds.sort_by_key(|seed| std::cmp::Reverse(seed.id));

    Ok(Json(Data::new(seeds)))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
    tile_seed: TileSeed,
) -> laravel::Result<Json<Data<TileSeed>>> {
    guards::require_scope("tiles:read")?;
    ensure_token_organization(organization.id)?;
    authorize_seed(user, &organization, &tile_seed).await?;

    Ok(Json(Data::new(tile_seed)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreTileSeed {
    #[validate(max_length(80))]
    pub style: Option<String>,
    #[validate(required, max_length(32))]
    pub matrix_set: String,
    #[validate(required, min_value(0), max_value(22))]
    pub min_zoom: i32,
    #[validate(required, min_value(0), max_value(22))]
    pub max_zoom: i32,
}

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    layer: Layer,
    Valid(form): Valid<StoreTileSeed>,
) -> laravel::Result<Created<Data<TileSeed>>> {
    guards::require_scope("tiles:write")?;
    ensure_token_organization(organization.id)?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::update, &layer).await?;

    let seed = tile_seeds::create(
        user.id,
        organization.id,
        &layer,
        tile_seeds::TileSeedDraft {
            style: form.style.as_deref(),
            matrix_set: &form.matrix_set,
            min_zoom: form.min_zoom,
            max_zoom: form.max_zoom,
        },
    )
    .await?;

    Ok(Created(Data::new(seed)))
}

pub async fn cancel(
    user: Authenticated<User>,
    organization: Organization,
    tile_seed: TileSeed,
) -> laravel::Result<Json<Data<TileSeed>>> {
    guards::require_scope("tiles:write")?;
    ensure_token_organization(organization.id)?;

    let layer = layer_for(&tile_seed).await?;
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::update, &layer).await?;

    let seed = tile_seeds::cancel(user.id, organization.id, &tile_seed).await?;

    Ok(Json(Data::new(seed)))
}

async fn authorize_seed(
    user: Authenticated<User>,
    organization: &Organization,
    seed: &TileSeed,
) -> laravel::Result<()> {
    let layer = layer_for(seed).await?;
    ensure_layer_belongs(organization, &layer)?;
    user.authorize(LayerPolicy::view, &layer).await
}

async fn layer_for(seed: &TileSeed) -> laravel::Result<Layer> {
    Layer::find(seed.layer_id).await?.ok_or_else(|| laravel::abort(404))
}
