use georust_raster::ColorMap;
use georust_render::StyleDefinition;
use laravel::db;
use laravel::model::{create, update};
use laravel::str::Uuid;
use laravel::validation::invalid;

use crate::domain::audit;
use crate::domain::layers as layer_domain;
use crate::geospatial::DatasetKind;
use crate::models::{Dataset, Layer, Style, StyleVersion};

/// The editable part of a style. The definition is validated before it is
/// stored so unsupported properties never reach the renderer.
#[derive(Clone, Debug)]
pub struct StyleDraft {
    pub name: String,
    pub title: String,
    pub description: Option<String>,
    pub definition: StyleDefinition,
}

pub async fn create(actor_user_id: u64, organization_id: u64, draft: StyleDraft) -> laravel::Result<Style> {
    let (name, title, description, definition) = build_definition(draft)?;
    ensure_unique_name(organization_id, &name, None).await?;

    db::transaction(async |_| {
        let style = create!(Style {
            public_id: laravel::str::uuid7(),
            organization_id,
            name: name.clone(),
            title: title.clone(),
            description: description.clone(),
            definition: db::Json(definition.clone()),
            version: 1,
        })
        .await?;

        create!(StyleVersion {
            style_id: style.id,
            version: 1,
            definition: db::Json(definition.clone()),
            created_by_user_id: Some(actor_user_id),
        })
        .await?;

        audit::record(
            actor_user_id,
            Some(organization_id),
            "style.created",
            "style",
            Some(style.public_id.to_string()),
            serde_json::json!({
                "name": style.name,
                "version": 1,
            }),
        )
        .await?;

        Ok(style)
    })
    .await
}

pub async fn update(actor_user_id: u64, style: &mut Style, draft: StyleDraft) -> laravel::Result<()> {
    let (name, title, description, definition) = build_definition(draft)?;

    if name == style.name
        && title == style.title
        && description == style.description
        && definition == style.definition.0
    {
        return Ok(());
    }

    ensure_unique_name(style.organization_id, &name, Some(style.id)).await?;
    let previous_name = style.name.clone();

    db::transaction(async |_| {
        update!(style {
            name: name.clone(),
            title: title.clone(),
            description: description.clone(),
            definition: db::Json(definition.clone()),
        })
        .await?;

        let version = next_version(style.id).await?;
        update!(style { version: version }).await?;

        create!(StyleVersion {
            style_id: style.id,
            version,
            definition: db::Json(definition.clone()),
            created_by_user_id: Some(actor_user_id),
        })
        .await?;

        if previous_name != name {
            rename_layer_defaults(style.organization_id, &previous_name, &name).await?;
        }

        super::tiles::invalidate_style_record(style).await?;

        audit::record(
            actor_user_id,
            Some(style.organization_id),
            "style.updated",
            "style",
            Some(style.public_id.to_string()),
            serde_json::json!({
                "name": style.name,
                "version": version,
            }),
        )
        .await?;

        Ok(())
    })
    .await
}

pub async fn delete(actor_user_id: u64, style: &Style) -> laravel::Result<()> {
    db::transaction(async |_| {
        clear_layer_defaults(style.organization_id, &style.name).await?;
        super::tiles::invalidate_style_record(style).await?;

        audit::record(
            actor_user_id,
            Some(style.organization_id),
            "style.deleted",
            "style",
            Some(style.public_id.to_string()),
            serde_json::json!({ "name": style.name }),
        )
        .await?;

        style.clone().delete().await?;

        Ok(())
    })
    .await
}

pub async fn versions(style_id: u64) -> laravel::Result<Vec<StyleVersion>> {
    StyleVersion::query()
        .filter(StyleVersion::style_id.eq(style_id))
        .order_by(StyleVersion::version.desc())
        .get()
        .await
}

pub async fn layer_styles(layer: &Layer) -> laravel::Result<Vec<Style>> {
    layer.styles().query().order_by(Style::name).get().await
}

pub async fn style_by_public_id(public_id: Uuid) -> laravel::Result<Option<Style>> {
    Style::query().filter(Style::public_id.eq(public_id)).first().await
}

/// Replace a layer's associated styles and choose its default style. The
/// default must be one of the associated styles so a layer never points at a
/// style it cannot render.
pub async fn set_layer_styles(
    actor_user_id: u64,
    layer: &mut Layer,
    dataset: &Dataset,
    style_ids: Vec<u64>,
    default_style: Option<String>,
) -> laravel::Result<()> {
    let mut ids = Vec::with_capacity(style_ids.len());
    for id in style_ids {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }

    if ids.len() > 64 {
        invalid!(style_ids => "A layer may reference at most 64 styles.");
    }

    let mut styles = Vec::with_capacity(ids.len());
    for id in &ids {
        let Some(style) = Style::find(*id).await? else {
            invalid!(style_ids => "One of the selected styles does not exist.");
        };

        if style.organization_id != layer.organization_id {
            invalid!(style_ids => "One of the selected styles belongs to another organization.");
        }

        styles.push(style);
    }

    let mut default_style = default_style
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());

    if dataset.kind == DatasetKind::Raster {
        if !ids.is_empty() {
            invalid!(style_ids => "Raster layers use built-in color maps instead of registered styles.");
        }

        if let Some(requested) = &default_style {
            let Some(color_map) = ColorMap::parse(requested) else {
                invalid!(default_style => "Choose a built-in color map: grayscale, viridis, or terrain.");
            };
            default_style = Some(color_map.name().to_owned());
        }
    } else if let Some(default_style) = &default_style
        && !styles.iter().any(|style| style.name == *default_style)
    {
        invalid!(default_style => "Choose an associated style as the layer default.");
    }

    layer.styles().sync(&ids).await?;
    layer_domain::set_default_style(actor_user_id, layer, dataset, default_style).await?;
    super::tiles::invalidate_layer(layer.id).await?;

    audit::record(
        actor_user_id,
        Some(layer.organization_id),
        "layer.styles_updated",
        "layer",
        Some(layer.public_id.to_string()),
        serde_json::json!({
            "name": layer.name,
            "style_ids": ids,
        }),
    )
    .await?;

    Ok(())
}

/// A resolved style together with the stable cache identity it maps to.
#[derive(Clone, Debug)]
pub struct ResolvedStyle {
    pub style_key: String,
    pub style_version: Option<i32>,
    pub definition: StyleDefinition,
}

/// Resolve a WMS or tile style name against a layer's associated styles.
/// `default` (or an empty name) selects the layer's configured default,
/// falling back to the built-in style for layers created before the style
/// registry existed.
pub fn resolve_style_identity(styles: &[Style], default_style: Option<&str>, requested: &str) -> Option<ResolvedStyle> {
    let requested = requested.trim();

    let style = if requested.is_empty() || requested.eq_ignore_ascii_case("default") {
        let Some(default_name) = default_style else {
            return Some(builtin_resolved_style());
        };

        let Some(style) = styles.iter().find(|style| style.name == default_name) else {
            return Some(builtin_resolved_style());
        };

        style
    } else {
        styles.iter().find(|style| style.name == requested)?
    };

    Some(ResolvedStyle {
        style_key: style.public_id.to_string(),
        style_version: Some(style.version),
        definition: style.definition.0.clone(),
    })
}

fn builtin_resolved_style() -> ResolvedStyle {
    ResolvedStyle {
        style_key: "builtin".to_owned(),
        style_version: None,
        definition: georust_render::builtin_style(),
    }
}

/// Resolve a WMS style name against a layer's associated styles. `default`
/// (or an empty name) selects the layer's configured default, falling back to
/// the built-in style for layers created before the style registry existed.
pub fn resolve_style(styles: &[Style], default_style: Option<&str>, requested: &str) -> Option<StyleDefinition> {
    resolve_style_identity(styles, default_style, requested).map(|style| style.definition)
}

pub fn build_definition(draft: StyleDraft) -> laravel::Result<(String, String, Option<String>, StyleDefinition)> {
    let name = normalize_name(&draft.name);
    if name.is_empty() {
        invalid!(name => "Choose a name that contains at least one letter or number.");
    }

    if name.len() > 80 {
        invalid!(name => "The style name must be at most 80 characters.");
    }

    if name == "default" {
        invalid!(name => "The style name `default` is reserved by WMS.");
    }

    let title = draft.title.trim().to_owned();
    if title.is_empty() {
        invalid!(title => "A style title is required.");
    }

    if title.len() > 255 {
        invalid!(title => "The style title must be at most 255 characters.");
    }

    let description = draft
        .description
        .map(|value| value.trim().to_owned())
        .filter(|value| !value.is_empty());

    if description.as_ref().is_some_and(|value| value.len() > 5_000) {
        invalid!(description => "The description must be at most 5,000 characters.");
    }

    if let Err(message) = draft.definition.validate() {
        invalid!(definition => message);
    }

    Ok((name, title, description, draft.definition))
}

async fn ensure_unique_name(organization_id: u64, name: &str, ignoring: Option<u64>) -> laravel::Result<()> {
    let mut query = Style::query()
        .filter(Style::organization_id.eq(organization_id))
        .filter(Style::name.eq(name));

    if let Some(ignoring) = ignoring {
        query = query.filter(Style::id.ne(ignoring));
    }

    if query.exists().await? {
        invalid!(name => "A style with this name already exists in this organization.");
    }

    Ok(())
}

async fn next_version(style_id: u64) -> laravel::Result<i32> {
    let latest = StyleVersion::query()
        .filter(StyleVersion::style_id.eq(style_id))
        .order_by(StyleVersion::version.desc())
        .first()
        .await?;

    Ok(latest.map(|version| version.version + 1).unwrap_or(1))
}

async fn rename_layer_defaults(organization_id: u64, previous: &str, next: &str) -> laravel::Result<()> {
    let layers = Layer::query()
        .filter(Layer::organization_id.eq(organization_id))
        .filter(Layer::default_style.eq(previous))
        .get()
        .await?;

    for mut layer in layers {
        update!(layer {
            default_style: Some(next.to_owned())
        })
        .await?;
    }

    Ok(())
}

async fn clear_layer_defaults(organization_id: u64, name: &str) -> laravel::Result<()> {
    let layers = Layer::query()
        .filter(Layer::organization_id.eq(organization_id))
        .filter(Layer::default_style.eq(name))
        .get()
        .await?;

    for mut layer in layers {
        update!(layer {
            default_style: None::<String>
        })
        .await?;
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
        format!("style_{name}")
    } else {
        name.to_owned()
    }
}
