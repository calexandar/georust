use laravel::db;
use laravel::model::{create, update};
use laravel::str::Uuid;
use laravel::validation::invalid;

use crate::domain::audit;
use crate::geospatial::DatasetKind;
use crate::models::{Dataset, Datastore, Layer, LayerConfiguration, LayerVersion};

/// The editable part of a layer. The source dataset determines the native CRS
/// and the attributes a layer is allowed to expose.
#[derive(Clone, Debug, Default)]
pub struct LayerDraft {
    pub name: String,
    pub title: String,
    pub abstract_text: Option<String>,
    pub keywords: Vec<String>,
    pub attribution: Option<String>,
    pub bounds: Option<[f64; 4]>,
    pub output_srids: Vec<i32>,
    pub exposed_attributes: Vec<String>,
    pub default_limit: i32,
    pub max_limit: i32,
    pub default_style: Option<String>,
}

pub async fn create(
    actor_user_id: u64,
    organization_id: u64,
    dataset: &Dataset,
    draft: LayerDraft,
) -> laravel::Result<Layer> {
    ensure_dataset_in_organization(organization_id, dataset).await?;
    let configuration = build_configuration(dataset, draft)?;
    ensure_unique_name(organization_id, &configuration.name, None).await?;

    db::transaction(async |_| {
        let layer = create!(Layer {
            public_id: laravel::str::uuid7(),
            organization_id,
            dataset_id: dataset.id,
            name: configuration.name.clone(),
            title: configuration.title.clone(),
            abstract_text: configuration.abstract_text.clone(),
            keywords: db::Json(configuration.keywords.clone()),
            attribution: configuration.attribution.clone(),
            bounds: configuration.bounds.map(db::Json),
            native_srid: configuration.native_srid,
            output_srids: db::Json(configuration.output_srids.clone()),
            exposed_attributes: db::Json(configuration.exposed_attributes.clone()),
            default_limit: configuration.default_limit,
            max_limit: configuration.max_limit,
            default_style: configuration.default_style.clone(),
            enabled: true,
        })
        .await?;

        create!(LayerVersion {
            layer_id: layer.id,
            version: 1,
            configuration: db::Json(configuration.clone()),
            created_by_user_id: Some(actor_user_id),
        })
        .await?;

        audit::record(
            actor_user_id,
            Some(organization_id),
            "layer.created",
            "layer",
            Some(layer.public_id.to_string()),
            serde_json::json!({
                "name": layer.name,
                "dataset_id": layer.dataset_id,
                "version": 1,
            }),
        )
        .await?;

        Ok(layer)
    })
    .await
}

pub async fn update(
    actor_user_id: u64,
    layer: &mut Layer,
    dataset: &Dataset,
    draft: LayerDraft,
) -> laravel::Result<()> {
    ensure_dataset_in_organization(layer.organization_id, dataset).await?;

    if dataset.id != layer.dataset_id {
        invalid!(dataset_id => "A layer cannot be moved to another dataset.");
    }

    let configuration = build_configuration(dataset, draft)?;

    if configuration == layer.configuration() {
        return Ok(());
    }

    ensure_unique_name(layer.organization_id, &configuration.name, Some(layer.id)).await?;

    db::transaction(async |_| {
        update!(layer {
            name: configuration.name.clone(),
            title: configuration.title.clone(),
            abstract_text: configuration.abstract_text.clone(),
            keywords: db::Json(configuration.keywords.clone()),
            attribution: configuration.attribution.clone(),
            bounds: configuration.bounds.map(db::Json),
            native_srid: configuration.native_srid,
            output_srids: db::Json(configuration.output_srids.clone()),
            exposed_attributes: db::Json(configuration.exposed_attributes.clone()),
            default_limit: configuration.default_limit,
            max_limit: configuration.max_limit,
            default_style: configuration.default_style.clone(),
        })
        .await?;

        let version = next_version(layer.id).await?;

        create!(LayerVersion {
            layer_id: layer.id,
            version,
            configuration: db::Json(configuration.clone()),
            created_by_user_id: Some(actor_user_id),
        })
        .await?;

        super::tiles::invalidate_layer(layer.id).await?;

        audit::record(
            actor_user_id,
            Some(layer.organization_id),
            "layer.updated",
            "layer",
            Some(layer.public_id.to_string()),
            serde_json::json!({ "name": layer.name, "version": version }),
        )
        .await?;

        Ok(())
    })
    .await
}

pub async fn publish(actor_user_id: u64, layer: &mut Layer) -> laravel::Result<()> {
    if !layer.enabled {
        invalid!(layer => "Enable the layer before publishing it.");
    }

    if layer.published_at.is_some() {
        return Ok(());
    }

    update!(layer {
        published_at: Some(laravel::now()),
    })
    .await?;

    super::tiles::invalidate_layer(layer.id).await?;

    audit::record(
        actor_user_id,
        Some(layer.organization_id),
        "layer.published",
        "layer",
        Some(layer.public_id.to_string()),
        serde_json::json!({ "name": layer.name }),
    )
    .await
}

pub async fn unpublish(actor_user_id: u64, layer: &mut Layer) -> laravel::Result<()> {
    if layer.published_at.is_none() {
        return Ok(());
    }

    update!(layer {
        published_at: None::<laravel::time::Timestamp>,
    })
    .await?;

    super::tiles::invalidate_layer(layer.id).await?;

    audit::record(
        actor_user_id,
        Some(layer.organization_id),
        "layer.unpublished",
        "layer",
        Some(layer.public_id.to_string()),
        serde_json::json!({ "name": layer.name }),
    )
    .await
}

pub async fn set_enabled(actor_user_id: u64, layer: &mut Layer, enabled: bool) -> laravel::Result<()> {
    if layer.enabled == enabled {
        return Ok(());
    }

    update!(layer { enabled: enabled }).await?;

    super::tiles::invalidate_layer(layer.id).await?;

    audit::record(
        actor_user_id,
        Some(layer.organization_id),
        if enabled { "layer.enabled" } else { "layer.disabled" },
        "layer",
        Some(layer.public_id.to_string()),
        serde_json::json!({ "name": layer.name }),
    )
    .await
}

/// The lookup public services use. A disabled or unpublished layer is treated
/// as missing, so a stale public identifier never reveals a private layer.
pub async fn public_by_public_id(public_id: Uuid) -> laravel::Result<Option<Layer>> {
    Layer::query()
        .filter(Layer::public_id.eq(public_id))
        .filter(Layer::enabled.eq(true))
        .filter(Layer::published_at.is_not_null())
        .first()
        .await
}

/// Every layer that is currently public, ordered by name for a stable
/// collection listing.
pub async fn public_layers() -> laravel::Result<Vec<Layer>> {
    Layer::query()
        .filter(Layer::enabled.eq(true))
        .filter(Layer::published_at.is_not_null())
        .order_by(Layer::name)
        .get()
        .await
}

pub async fn set_default_style(
    actor_user_id: u64,
    layer: &mut Layer,
    dataset: &Dataset,
    default_style: Option<String>,
) -> laravel::Result<()> {
    let draft = LayerDraft {
        name: layer.name.clone(),
        title: layer.title.clone(),
        abstract_text: layer.abstract_text.clone(),
        keywords: layer.keywords.0.clone(),
        attribution: layer.attribution.clone(),
        bounds: layer.bounds.as_ref().map(|bounds| bounds.0),
        output_srids: layer.output_srids.0.clone(),
        exposed_attributes: layer.exposed_attributes.0.clone(),
        default_limit: layer.default_limit,
        max_limit: layer.max_limit,
        default_style,
    };

    update(actor_user_id, layer, dataset, draft).await
}

pub async fn versions(layer_id: u64) -> laravel::Result<Vec<LayerVersion>> {
    LayerVersion::query()
        .filter(LayerVersion::layer_id.eq(layer_id))
        .order_by(LayerVersion::version.desc())
        .get()
        .await
}

pub async fn ensure_dataset_in_organization(organization_id: u64, dataset: &Dataset) -> laravel::Result<()> {
    let datastore = Datastore::find(dataset.datastore_id)
        .await?
        .ok_or_else(|| laravel::abort(404))?;

    if datastore.organization_id == organization_id {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}

async fn next_version(layer_id: u64) -> laravel::Result<i32> {
    let latest = LayerVersion::query()
        .filter(LayerVersion::layer_id.eq(layer_id))
        .order_by(LayerVersion::version.desc())
        .first()
        .await?;

    Ok(latest.map(|version| version.version + 1).unwrap_or(1))
}

fn build_configuration(dataset: &Dataset, draft: LayerDraft) -> laravel::Result<LayerConfiguration> {
    if dataset.kind != DatasetKind::Vector {
        invalid!(dataset_id => "Only vector datasets can be published as layers.");
    }

    let name = normalize_name(&draft.name);
    if name.is_empty() {
        invalid!(name => "Choose a name that contains at least one letter or number.");
    }

    if name.len() > 63 {
        invalid!(name => "The layer name must be at most 63 characters.");
    }

    let title = draft.title.trim().to_owned();
    if title.is_empty() {
        invalid!(title => "A layer title is required.");
    }

    let abstract_text = normalize_text(draft.abstract_text);
    if abstract_text.as_ref().is_some_and(|value| value.len() > 5_000) {
        invalid!(abstract_text => "The abstract must be at most 5,000 characters.");
    }

    let keywords = normalize_list(draft.keywords);
    if keywords.len() > 20 {
        invalid!(keywords => "Choose at most 20 keywords.");
    }

    if keywords.iter().any(|keyword| keyword.len() > 50) {
        invalid!(keywords => "Each keyword must be at most 50 characters.");
    }

    let attribution = normalize_text(draft.attribution);
    if attribution.as_ref().is_some_and(|value| value.len() > 500) {
        invalid!(attribution => "The attribution must be at most 500 characters.");
    }

    let available: Vec<&str> = dataset
        .attributes
        .0
        .iter()
        .map(|attribute| attribute.name.as_str())
        .collect();
    let mut exposed_attributes = normalize_list(draft.exposed_attributes);

    if exposed_attributes.is_empty() {
        exposed_attributes = available.iter().map(|name| (*name).to_owned()).collect();
    }

    if let Some(unknown) = exposed_attributes
        .iter()
        .find(|attribute| !available.contains(&attribute.as_str()))
    {
        invalid!(exposed_attributes => format!("The dataset has no attribute named “{unknown}”."));
    }

    let native_srid = dataset.srid;
    let mut output_srids = normalize_srids(draft.output_srids);

    if output_srids.is_empty() {
        output_srids = native_srid.into_iter().collect();
    }

    if output_srids.is_empty() {
        invalid!(output_srids => "Choose at least one output CRS.");
    }

    if let Some(srid) = output_srids.iter().copied().find(|srid| !(1..=999_999).contains(srid)) {
        invalid!(output_srids => format!("EPSG:{srid} is not a valid SRID."));
    }

    let bounds = draft.bounds.or_else(|| dataset.extent.as_ref().map(|extent| extent.0));
    if let Some(bounds) = bounds {
        if !bounds.iter().all(|value| value.is_finite()) {
            invalid!(bounds => "Layer bounds must be finite numbers.");
        }

        if bounds[0] > bounds[2] || bounds[1] > bounds[3] {
            invalid!(bounds => "Layer bounds must run from minimum to maximum.");
        }
    }

    if draft.default_limit < 1 {
        invalid!(default_limit => "The default limit must be at least 1.");
    }

    if draft.max_limit < draft.default_limit {
        invalid!(max_limit => "The maximum limit cannot be lower than the default limit.");
    }

    if draft.max_limit > 100_000 {
        invalid!(max_limit => "The maximum limit must be at most 100,000.");
    }

    Ok(LayerConfiguration {
        name,
        title,
        abstract_text,
        keywords,
        attribution,
        bounds,
        native_srid,
        output_srids,
        exposed_attributes,
        default_limit: draft.default_limit,
        max_limit: draft.max_limit,
        default_style: normalize_text(draft.default_style),
    })
}

async fn ensure_unique_name(organization_id: u64, name: &str, ignoring: Option<u64>) -> laravel::Result<()> {
    let mut query = Layer::query()
        .filter(Layer::organization_id.eq(organization_id))
        .filter(Layer::name.eq(name));

    if let Some(ignoring) = ignoring {
        query = query.filter(Layer::id.ne(ignoring));
    }

    if query.exists().await? {
        invalid!(name => "A layer with this name already exists in this organization.");
    }

    Ok(())
}

fn normalize_name(raw: &str) -> String {
    let mut name = String::with_capacity(raw.len());

    for character in raw.trim().to_lowercase().chars() {
        if character.is_ascii_alphanumeric() || character == '_' || character == '-' {
            name.push(character);
        } else if !name.ends_with('_') {
            name.push('_');
        }
    }

    let name = name.trim_matches('_').trim_matches('-');

    if name.chars().next().is_some_and(|character| character.is_ascii_digit()) {
        format!("layer_{name}")
    } else {
        name.to_owned()
    }
}

fn normalize_text(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty())
}

fn normalize_list(values: Vec<String>) -> Vec<String> {
    let mut normalized = Vec::with_capacity(values.len());

    for value in values {
        let value = value.trim().to_owned();

        if !value.is_empty() && !normalized.contains(&value) {
            normalized.push(value);
        }
    }

    normalized
}

fn normalize_srids(values: Vec<i32>) -> Vec<i32> {
    let mut normalized = Vec::with_capacity(values.len());

    for value in values {
        if !normalized.contains(&value) {
            normalized.push(value);
        }
    }

    normalized
}
