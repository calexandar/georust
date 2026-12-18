use std::time::Duration;

use geo_types::{Coord, Geometry, LineString, Point, Polygon};
use georust_geometry::{BoundingBox, bounding_box, validate};
use georust_postgis::{CRS84_SRID, FeatureQuery, FeatureSource, read_features};
use georust_render::{
    MapRenderer, RenderFeature, StyleDefinition, StyledLayer, export_sld, import_sld as from_sld_xml,
};
use laravel::http::{Download, Response};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::invalid;
use serde_json::{Map, Value, json};

use crate::domain::styles as style_domain;
use crate::geospatial::{DatasetKind, DatasetSource, postgis};
use crate::models::{Dataset, Datastore, Layer, Organization, Style, StylePolicy, StyleVersion, User};

const PREVIEW_WIDTH: u32 = 512;
const PREVIEW_HEIGHT: u32 = 384;
const PREVIEW_FEATURE_LIMIT: usize = 2_000;
const PREVIEW_READ_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_SLD_BYTES: usize = 1_000_000;

pub async fn index(user: Authenticated<User>, organization: Organization) -> laravel::Result<Page> {
    user.authorize(StylePolicy::view_any, &organization).await?;

    let styles = Style::query()
        .filter(Style::organization_id.eq(organization.id))
        .order_by(Style::name)
        .get()
        .await?;
    let layers = Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .order_by(Layer::name)
        .get()
        .await?;
    let can_manage = user.can(StylePolicy::create, &organization).await?;

    Ok(inertia::render(
        "styles/Index",
        props! { organization, styles, layers, can_manage },
    ))
}

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreStyle>,
) -> laravel::Result<Redirect> {
    user.authorize(StylePolicy::create, &organization).await?;

    let definition = parse_definition(form.definition)?;
    let style = style_domain::create(
        user.id,
        organization.id,
        style_domain::StyleDraft {
            name: form.name,
            title: form.title,
            description: form.description,
            definition,
        },
    )
    .await?;

    inertia::flash("toast", format!("Saved style {}.", style.title))?;

    Ok(Redirect::to(style_path(&organization, &style)))
}

pub async fn show(user: Authenticated<User>, organization: Organization, style: Style) -> laravel::Result<Page> {
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::view, &style).await?;

    let versions = style_domain::versions(style.id).await?;
    let layers = Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .order_by(Layer::name)
        .get()
        .await?;
    let can_manage = user.can(StylePolicy::update, &style).await?;

    Ok(inertia::render(
        "styles/Show",
        props! { organization, style, versions, layers, can_manage },
    ))
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut style: Style,
    Valid(form): Valid<UpdateStyle>,
) -> laravel::Result<Redirect> {
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::update, &style).await?;

    let definition = parse_definition(form.definition)?;
    style_domain::update(
        user.id,
        &mut style,
        style_domain::StyleDraft {
            name: form.name,
            title: form.title,
            description: form.description,
            definition,
        },
    )
    .await?;

    inertia::flash("toast", format!("Saved a new version of {}.", style.name))?;

    Ok(Redirect::back())
}

pub async fn destroy(user: Authenticated<User>, organization: Organization, style: Style) -> laravel::Result<Redirect> {
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::delete, &style).await?;

    style_domain::delete(user.id, &style).await?;

    Ok(Redirect::to(format!("/organizations/{}/styles", organization.id)))
}

pub async fn preview(
    user: Authenticated<User>,
    organization: Organization,
    style: Style,
    Valid(form): Valid<PreviewStyle>,
) -> laravel::Result<Response> {
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::view, &style).await?;

    let definition = match form.definition {
        Some(value) => parse_definition(value)?,
        None => style.definition.0.clone(),
    };

    preview_png(
        &organization,
        &definition,
        form.layer.as_deref(),
        Some(&style),
    )
    .await
}

pub async fn preview_new(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<PreviewStyle>,
) -> laravel::Result<Response> {
    user.authorize(StylePolicy::create, &organization).await?;

    let Some(value) = form.definition else {
        invalid!(definition => "A style definition is required.");
    };
    let definition = parse_definition(value)?;

    preview_png(&organization, &definition, form.layer.as_deref(), None).await
}

pub async fn sld(user: Authenticated<User>, organization: Organization, style: Style) -> laravel::Result<Download> {
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::view, &style).await?;

    let xml = export_sld(&style.definition.0)
        .map_err(|error| laravel::abort_with(500, format!("The style could not be exported: {error}")))?;

    Ok(Download::new(format!("{}.sld", style.name), xml))
}

pub async fn import_sld(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<ImportSld>,
) -> laravel::Result<Redirect> {
    user.authorize(StylePolicy::create, &organization).await?;

    let definition = parse_sld(&form.xml)?;
    let style = style_domain::create(
        user.id,
        organization.id,
        style_domain::StyleDraft {
            name: form.name,
            title: form.title,
            description: form.description,
            definition,
        },
    )
    .await?;

    inertia::flash("toast", format!("Imported SLD as {}.", style.title))?;

    Ok(Redirect::to(style_path(&organization, &style)))
}

pub async fn versions(
    user: Authenticated<User>,
    organization: Organization,
    style: Style,
) -> laravel::Result<Json<Vec<StyleVersion>>> {
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::view, &style).await?;

    Ok(Json(style_domain::versions(style.id).await?))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreStyle {
    #[validate(required, max_length(80))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(max_length(5000))]
    pub description: Option<String>,
    pub definition: Value,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateStyle {
    #[validate(required, max_length(80))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(max_length(5000))]
    pub description: Option<String>,
    pub definition: Value,
}

#[laravel::input]
#[validate(authenticated)]
pub struct PreviewStyle {
    pub definition: Option<Value>,
    #[validate(max_length(80))]
    pub layer: Option<String>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct ImportSld {
    #[validate(required, max_length(80))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub title: String,
    #[validate(max_length(5000))]
    pub description: Option<String>,
    #[validate(required)]
    pub xml: String,
}

pub fn parse_definition(value: Value) -> laravel::Result<StyleDefinition> {
    let definition: StyleDefinition = match serde_json::from_value(value) {
        Ok(definition) => definition,
        Err(error) => invalid!(definition => format!("The style definition is invalid: {error}.")),
    };

    if let Err(message) = definition.validate() {
        invalid!(definition => message);
    }

    Ok(definition)
}

pub fn parse_sld(xml: &str) -> laravel::Result<StyleDefinition> {
    if xml.len() > MAX_SLD_BYTES {
        invalid!(xml => format!("The SLD document must be at most {MAX_SLD_BYTES} bytes."));
    }

    match from_sld_xml(xml) {
        Ok(definition) => Ok(definition),
        Err(error) => invalid!(xml => format!("The SLD document could not be imported: {error}.")),
    }
}

pub fn ensure_style_belongs(organization: &Organization, style: &Style) -> laravel::Result<()> {
    if style.organization_id == organization.id {
        Ok(())
    } else {
        Err(laravel::abort(404))
    }
}

pub fn style_path(organization: &Organization, style: &Style) -> String {
    format!(
        "/organizations/{}/styles/{}",
        organization.id, style.public_id
    )
}

pub async fn preview_png(
    organization: &Organization,
    definition: &StyleDefinition,
    requested_layer: Option<&str>,
    associated_style: Option<&Style>,
) -> laravel::Result<Response> {
    let layer = find_preview_layer(organization, requested_layer, associated_style).await?;
    let scene = match layer.as_ref() {
        Some(layer) => match load_layer_scene(layer).await {
            Some(scene) => scene,
            None => sample_scene(),
        },
        None => sample_scene(),
    };

    let scale_denominator = geographic_scale_denominator(scene.bbox, PREVIEW_WIDTH);
    let renderer = MapRenderer::new(
        scene.bbox,
        PREVIEW_WIDTH,
        PREVIEW_HEIGHT,
        [255, 255, 255, 255],
        scale_denominator,
    )
    .map_err(|error| laravel::abort_with(400, error.to_string()))?;
    let png = renderer
        .render_layers(&[StyledLayer {
            style: definition,
            features: &scene.features,
        }])
        .map_err(|error| {
            tracing::error!(error = %error, "style preview render failed");
            laravel::abort_with(500, "The style preview could not be rendered.")
        })?;

    Ok(Response::new(png)
        .with_header("content-type", "image/png")
        .with_header("cache-control", "no-store"))
}

async fn find_preview_layer(
    organization: &Organization,
    requested: Option<&str>,
    associated_style: Option<&Style>,
) -> laravel::Result<Option<Layer>> {
    if let Some(requested) = requested.map(str::trim).filter(|value| !value.is_empty()) {
        let Ok(public_id) = laravel::str::Uuid::parse_str(requested) else {
            invalid!(layer => "The selected preview layer is not valid.");
        };

        let layer = Layer::query()
            .filter(Layer::organization_id.eq(organization.id))
            .filter(Layer::public_id.eq(public_id))
            .first()
            .await?;

        return match layer {
            Some(layer) => Ok(Some(layer)),
            None => invalid!(layer => "The selected preview layer does not exist in this organization."),
        };
    }

    if let Some(style) = associated_style {
        let layer = style
            .layers()
            .query()
            .filter(Layer::organization_id.eq(organization.id))
            .order_by(Layer::id)
            .first()
            .await?;

        if layer.is_some() {
            return Ok(layer);
        }
    }

    Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .order_by(Layer::name)
        .first()
        .await
}

struct PreviewScene {
    features: Vec<RenderFeature>,
    bbox: BoundingBox,
}

async fn load_layer_scene(layer: &Layer) -> Option<PreviewScene> {
    let dataset = Dataset::find(layer.dataset_id).await.ok()??;

    if dataset.kind != DatasetKind::Vector {
        return None;
    }

    let DatasetSource::Postgis {
        schema,
        table,
        geometry_column,
        id_column,
    } = &dataset.source.0
    else {
        return None;
    };

    let id_column = id_column.as_deref()?;
    let datastore = Datastore::find(dataset.datastore_id).await.ok()??;
    let credentials = datastore.postgis_credentials()?.clone();
    let storage_srid = dataset.srid.or(layer.native_srid).unwrap_or(CRS84_SRID);
    let feature_source = FeatureSource::new(
        schema,
        table,
        geometry_column,
        id_column,
        &layer.exposed_attributes.0,
        storage_srid,
    )
    .ok()?;

    let mut connection = postgis::connect(&credentials).await.ok()?;
    let query = FeatureQuery::new((PREVIEW_FEATURE_LIMIT + 1) as i64, 0, None).ok()?;
    let records = tokio::time::timeout(
        PREVIEW_READ_TIMEOUT,
        read_features(&mut connection, &feature_source, &query),
    )
    .await
    .ok()?
    .ok()?;

    let mut features = Vec::new();
    let mut bounds: Option<BoundingBox> = None;

    for record in records.into_iter().take(PREVIEW_FEATURE_LIMIT) {
        let Some(geometry) = record.geometry else {
            continue;
        };

        if validate(&geometry).is_err() {
            continue;
        }

        if let Some(feature_bounds) = bounding_box(&geometry) {
            bounds = Some(match bounds {
                Some(existing) => BoundingBox::new(
                    existing.min_x.min(feature_bounds.min_x),
                    existing.min_y.min(feature_bounds.min_y),
                    existing.max_x.max(feature_bounds.max_x),
                    existing.max_y.max(feature_bounds.max_y),
                )
                .ok()?,
                None => feature_bounds,
            });
        }

        features.push(RenderFeature {
            geometry,
            attributes: record.properties,
        });
    }

    if features.is_empty() {
        return None;
    }

    let bounds = bounds?;

    Some(PreviewScene {
        features,
        bbox: pad_bbox(bounds),
    })
}

fn pad_bbox(bbox: BoundingBox) -> BoundingBox {
    let width = bbox.max_x - bbox.min_x;
    let height = bbox.max_y - bbox.min_y;
    let pad_x = if width > 0.0 { width * 0.1 } else { 0.01 };
    let pad_y = if height > 0.0 { height * 0.1 } else { 0.01 };

    BoundingBox::new(
        bbox.min_x - pad_x,
        bbox.min_y - pad_y,
        bbox.max_x + pad_x,
        bbox.max_y + pad_y,
    )
    .unwrap_or(bbox)
}

fn sample_scene() -> PreviewScene {
    let mut point_attributes = Map::new();
    point_attributes.insert("name".to_owned(), json!("Paris"));
    point_attributes.insert("kind".to_owned(), json!("city"));
    point_attributes.insert("population".to_owned(), json!(2_148_000));
    point_attributes.insert("category".to_owned(), json!("a"));

    let mut polygon_attributes = Map::new();
    polygon_attributes.insert("name".to_owned(), json!("Area A"));
    polygon_attributes.insert("kind".to_owned(), json!("area"));
    polygon_attributes.insert("population".to_owned(), json!(1_200));
    polygon_attributes.insert("category".to_owned(), json!("b"));

    let mut line_attributes = Map::new();
    line_attributes.insert("name".to_owned(), json!("River"));
    line_attributes.insert("kind".to_owned(), json!("line"));

    let point = Geometry::Point(Point::new(25.0, 50.0));
    let polygon = Geometry::Polygon(Polygon::new(
        LineString::from(vec![
            Coord { x: 55.0, y: 25.0 },
            Coord { x: 85.0, y: 25.0 },
            Coord { x: 85.0, y: 55.0 },
            Coord { x: 55.0, y: 55.0 },
            Coord { x: 55.0, y: 25.0 },
        ]),
        Vec::new(),
    ));
    let line = Geometry::LineString(LineString::from(vec![
        Coord { x: 10.0, y: 15.0 },
        Coord { x: 90.0, y: 15.0 },
    ]));

    PreviewScene {
        features: vec![
            RenderFeature {
                geometry: polygon,
                attributes: polygon_attributes,
            },
            RenderFeature {
                geometry: line,
                attributes: line_attributes,
            },
            RenderFeature {
                geometry: point,
                attributes: point_attributes,
            },
        ],
        bbox: BoundingBox::new(0.0, 0.0, 100.0, 75.0).expect("the sample extent is valid"),
    }
}

fn geographic_scale_denominator(bbox: BoundingBox, width: u32) -> f64 {
    const EARTH_RADIUS_METERS: f64 = 6_378_137.0;

    let center_latitude = ((bbox.min_y + bbox.max_y) / 2.0).to_radians();
    let longitude_span = (bbox.max_x - bbox.min_x).to_radians();
    let ground_width = longitude_span * center_latitude.cos().abs() * EARTH_RADIUS_METERS;
    let denominator = ground_width / (f64::from(width) * 0.00028);

    if denominator.is_finite() && denominator > 0.0 {
        denominator
    } else {
        10_000.0
    }
}
