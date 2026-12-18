use laravel::http::{Created, Download, Json, NoContent, Response};
use laravel::prelude::*;
use laravel::validation::invalid;

use crate::domain::styles as style_domain;
use crate::http::api::Data;
use crate::http::guards;
use crate::http::handlers::styles::{
    ImportSld, PreviewStyle, StoreStyle, UpdateStyle, ensure_style_belongs, parse_definition, parse_sld,
    preview_png, sld,
};
use crate::models::{Organization, Style, StylePolicy, StyleVersion, User};

use super::ensure_token_organization;

pub async fn index(
    user: Authenticated<User>,
    organization: Organization,
) -> laravel::Result<Json<Data<Vec<Style>>>> {
    guards::require_scope("styles:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(StylePolicy::view_any, &organization).await?;

    let styles = Style::query()
        .filter(Style::organization_id.eq(organization.id))
        .order_by(Style::name)
        .get()
        .await?;

    Ok(Json(Data::new(styles)))
}

pub async fn show(
    user: Authenticated<User>,
    organization: Organization,
    style: Style,
) -> laravel::Result<Json<Data<Style>>> {
    guards::require_scope("styles:read")?;
    ensure_token_organization(organization.id)?;
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::view, &style).await?;

    Ok(Json(Data::new(style)))
}

pub async fn store(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<StoreStyle>,
) -> laravel::Result<Created<Data<Style>>> {
    guards::require_scope("styles:write")?;
    ensure_token_organization(organization.id)?;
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

    Ok(Created(Data::new(style)))
}

pub async fn update(
    user: Authenticated<User>,
    organization: Organization,
    mut style: Style,
    Valid(form): Valid<UpdateStyle>,
) -> laravel::Result<Json<Data<Style>>> {
    guards::require_scope("styles:write")?;
    ensure_token_organization(organization.id)?;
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

    let style = Style::find(style.id).await?.ok_or_else(|| laravel::abort(404))?;

    Ok(Json(Data::new(style)))
}

pub async fn destroy(
    user: Authenticated<User>,
    organization: Organization,
    style: Style,
) -> laravel::Result<NoContent> {
    guards::require_scope("styles:write")?;
    ensure_token_organization(organization.id)?;
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::delete, &style).await?;

    style_domain::delete(user.id, &style).await?;

    Ok(NoContent)
}

pub async fn versions(
    user: Authenticated<User>,
    organization: Organization,
    style: Style,
) -> laravel::Result<Json<Data<Vec<StyleVersion>>>> {
    guards::require_scope("styles:read")?;
    ensure_token_organization(organization.id)?;
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::view, &style).await?;

    Ok(Json(Data::new(style_domain::versions(style.id).await?)))
}

pub async fn preview_draft(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<PreviewStyle>,
) -> laravel::Result<Response> {
    guards::require_scope("styles:read")?;
    ensure_token_organization(organization.id)?;
    user.authorize(StylePolicy::view_any, &organization).await?;

    let Some(value) = form.definition else {
        invalid!(definition => "A style definition is required.");
    };
    let definition = parse_definition(value)?;

    preview_png(&organization, &definition, form.layer.as_deref(), None).await
}

pub async fn preview(
    user: Authenticated<User>,
    organization: Organization,
    style: Style,
    Valid(form): Valid<PreviewStyle>,
) -> laravel::Result<Response> {
    guards::require_scope("styles:read")?;
    ensure_token_organization(organization.id)?;
    ensure_style_belongs(&organization, &style)?;
    user.authorize(StylePolicy::view, &style).await?;

    let definition = match form.definition {
        Some(value) => parse_definition(value)?,
        None => style.definition.0.clone(),
    };

    preview_png(&organization, &definition, form.layer.as_deref(), Some(&style)).await
}

pub async fn export_sld(
    user: Authenticated<User>,
    organization: Organization,
    style: Style,
) -> laravel::Result<Download> {
    guards::require_scope("styles:read")?;
    ensure_token_organization(organization.id)?;
    sld(user, organization, style).await
}

pub async fn import_sld(
    user: Authenticated<User>,
    organization: Organization,
    Valid(form): Valid<ImportSld>,
) -> laravel::Result<Created<Data<Style>>> {
    guards::require_scope("styles:write")?;
    ensure_token_organization(organization.id)?;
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

    Ok(Created(Data::new(style)))
}
