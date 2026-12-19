use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::domain::{audit, layers as layer_domain, styles as style_domain};
use crate::geospatial::DatasetKind;
use crate::http::handlers::datasets::datastore_for;
use crate::models::{Dataset, Datastore, Layer, LayerPolicy, Organization, OrganizationPolicy, Style, User};

pub async fn index(user: Authenticated<User>, organization: Organization) -> laravel::Result<Page> {
    user.authorize(OrganizationPolicy::view, &organization).await?;

    let layers = Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .order_by(Layer::name)
        .get()
        .await?;

    let datasets = available_datasets(organization.id).await?;
    let can_manage = user.can(LayerPolicy::create, &organization).await?;

    Ok(inertia::render(
        "layers/Index",
        props! { organization, layers, datasets, can_manage },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreLayer {
    #[validate(required)]
    pub dataset_id: u64,
    #[validate(required, max_length(80))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(max_length(5000))]
    pub abstract_text: Option<String>,
    #[validate(max_items(20), distinct, each(max_length(50)))]
    pub keywords: Option<Vec<String>>,
    #[validate(max_length(500))]
    pub attribution: Option<String>,
    pub bounds_min_x: Option<f64>,
    pub bounds_min_y: Option<f64>,
    pub bounds_max_x: Option<f64>,
    pub bounds_max_y: Option<f64>,
    #[validate(max_items(20), distinct, each(min_value(1), max_value(999_999)))]
    pub output_srids: Option<Vec<i32>>,
    #[validate(max_items(100), distinct, each(max_length(63)))]
    pub exposed_attributes: Option<Vec<String>>,
    #[validate(min_value(1), max_value(100_000))]
    pub default_limit: Option<i32>,
    #[validate(min_value(1), max_value(100_000))]
    pub max_limit: Option<i32>,
    #[validate(max_length(80))]
    pub default_style: Option<String>,
}

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreLayer>,
) -> laravel::Result<Redirect> {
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

    inertia::flash("toast", format!("Published configuration for {}.", layer.name))?;

    Ok(Redirect::to(layer_path(&organization, &layer)))
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateLayer {
    #[validate(required, max_length(80))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(max_length(5000))]
    pub abstract_text: Option<String>,
    #[validate(max_items(20), distinct, each(max_length(50)))]
    pub keywords: Option<Vec<String>>,
    #[validate(max_length(500))]
    pub attribution: Option<String>,
    pub bounds_min_x: Option<f64>,
    pub bounds_min_y: Option<f64>,
    pub bounds_max_x: Option<f64>,
    pub bounds_max_y: Option<f64>,
    #[validate(max_items(20), distinct, each(min_value(1), max_value(999_999)))]
    pub output_srids: Option<Vec<i32>>,
    #[validate(max_items(100), distinct, each(max_length(63)))]
    pub exposed_attributes: Option<Vec<String>>,
    #[validate(min_value(1), max_value(100_000))]
    pub default_limit: Option<i32>,
    #[validate(min_value(1), max_value(100_000))]
    pub max_limit: Option<i32>,
    #[validate(max_length(80))]
    pub default_style: Option<String>,
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut layer: Layer,
    Valid(form): Valid<UpdateLayer>,
) -> laravel::Result<Redirect> {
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

    inertia::flash("toast", format!("Saved a new version of {}.", layer.name))?;

    Ok(Redirect::back())
}

pub async fn show(user: Authenticated<User>, organization: Organization, layer: Layer) -> laravel::Result<Page> {
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::view, &layer).await?;

    let dataset = Dataset::find(layer.dataset_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let datastore = datastore_for(&dataset).await?;
    let versions = layer_domain::versions(layer.id).await?;
    let styles = Style::query()
        .filter(Style::organization_id.eq(organization.id))
        .order_by(Style::name)
        .get()
        .await?;
    let associated_styles = style_domain::layer_styles(&layer).await?;
    let associated_style_ids: Vec<u64> = associated_styles.iter().map(|style| style.id).collect();
    let can_manage = user.can(LayerPolicy::update, &layer).await?;

    Ok(inertia::render(
        "layers/Show",
        props! { organization, layer, dataset, datastore, versions, styles, associated_style_ids, can_manage },
    ))
}

pub async fn preview(user: Authenticated<User>, organization: Organization, layer: Layer) -> laravel::Result<Page> {
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::view, &layer).await?;

    let dataset = Dataset::find(layer.dataset_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;
    let datastore = datastore_for(&dataset).await?;

    Ok(inertia::render(
        "layers/Preview",
        props! { organization, layer, dataset, datastore },
    ))
}

pub async fn destroy(user: Authenticated<User>, organization: Organization, layer: Layer) -> laravel::Result<Redirect> {
    ensure_layer_belongs(&organization, &layer)?;
    user.authorize(LayerPolicy::delete, &layer).await?;

    audit::record(
        user.id,
        Some(organization.id),
        "layer.deleted",
        "layer",
        Some(layer.public_id.to_string()),
        serde_json::json!({ "name": layer.name, "dataset_id": layer.dataset_id }),
    )
    .await?;

    crate::domain::tiles::invalidate_layer(layer.id).await?;
    layer.delete().await?;

    Ok(Redirect::to(format!("/organizations/{}/layers", organization.id)))
}

pub async fn available_datasets(organization_id: u64) -> laravel::Result<Vec<Dataset>> {
    let datastores = Datastore::query()
        .filter(Datastore::organization_id.eq(organization_id))
        .order_by(Datastore::name)
        .get()
        .await?;

    let mut datasets = Vec::new();

    for datastore in datastores {
        let mut found = Dataset::query()
            .filter(Dataset::datastore_id.eq(datastore.id))
            .filter(Dataset::kind.eq(DatasetKind::Vector))
            .order_by(Dataset::name)
            .get()
            .await?;

        datasets.append(&mut found);
    }

    Ok(datasets)
}

pub fn layer_path(organization: &Organization, layer: &Layer) -> String {
    format!("/organizations/{}/layers/{}", organization.id, layer.public_id)
}

pub fn ensure_layer_belongs(organization: &Organization, layer: &Layer) -> laravel::Result<()> {
    if layer.organization_id == organization.id {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}

#[allow(clippy::too_many_arguments)]
pub fn layer_draft(
    name: String,
    title: String,
    abstract_text: Option<String>,
    keywords: Option<Vec<String>>,
    attribution: Option<String>,
    min_x: Option<f64>,
    min_y: Option<f64>,
    max_x: Option<f64>,
    max_y: Option<f64>,
    output_srids: Option<Vec<i32>>,
    exposed_attributes: Option<Vec<String>>,
    default_limit: Option<i32>,
    max_limit: Option<i32>,
    default_style: Option<String>,
) -> layer_domain::LayerDraft {
    let bounds = match (min_x, min_y, max_x, max_y) {
        (Some(min_x), Some(min_y), Some(max_x), Some(max_y)) => Some([min_x, min_y, max_x, max_y]),
        _ => None,
    };

    layer_domain::LayerDraft {
        name,
        title,
        abstract_text,
        keywords: keywords.unwrap_or_default(),
        attribution,
        bounds,
        output_srids: output_srids.unwrap_or_default(),
        exposed_attributes: exposed_attributes.unwrap_or_default(),
        default_limit: default_limit.unwrap_or(1_000),
        max_limit: max_limit.unwrap_or(10_000),
        default_style,
    }
}
