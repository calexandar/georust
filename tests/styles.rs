use app::domain::{layers as layer_domain, styles as style_domain};
use app::geospatial::FileFormat;
use app::models::{Layer, Role, Style, StyleVersion};
use georust_render::{builtin_style, export_sld};
use laravel::testing::prelude::*;
use serde_json::json;

mod support;

fn builtin_definition() -> serde_json::Value {
    serde_json::to_value(builtin_style()).expect("the built-in style should serialize")
}

fn polygon_definition(color: &str) -> serde_json::Value {
    json!({
        "rules": [{
            "name": "Areas",
            "min_scale": 1.0,
            "max_scale": 500000.0,
            "filters": [{ "property": "name", "operator": "eq", "value": "Parcels" }],
            "symbolizers": [{
                "type": "polygon",
                "fill": { "color": color, "opacity": 0.5 },
                "stroke": { "color": "#112233", "opacity": 1.0, "width": 2.0 }
            }, {
                "type": "text",
                "label": { "type": "property", "property": "name" },
                "size": 12.0,
                "fill": { "color": "#000000", "opacity": 1.0 },
                "halo": { "color": "#FFFFFF", "opacity": 1.0, "width": 1.5 }
            }]
        }]
    })
}

#[laravel::test]
async fn styles_are_validated_versioned_and_audited(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "style-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-styles").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let base = format!("/organizations/{}/styles", organization.id);

    app.post(&base)
        .acting_as(&admin)
        .from(&base)
        .json(json!({
            "name": "Road Style",
            "title": "Roads",
            "description": "A reusable road style.",
            "definition": builtin_definition(),
        }))
        .await
        .assert_redirect_contains("/styles/");

    let style = Style::query()
        .filter(Style::organization_id.eq(organization.id))
        .first()
        .await?
        .expect("the style should be stored");
    let style_path = format!("{base}/{}", style.public_id);

    assert_eq!(style.name, "road_style");
    assert_eq!(style.title, "Roads");
    assert_eq!(style.version, 1);
    assert_eq!(style.definition.0, builtin_style());

    let versions = style_domain::versions(style.id).await?;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].version, 1);
    assert_eq!(versions[0].definition.0, builtin_style());
    assert!(
        support::audit_actions(organization.id)
            .await?
            .contains(&"style.created".to_owned())
    );

    app.post(&base)
        .acting_as(&admin)
        .from(&base)
        .json(json!({
            "name": "road style",
            "title": "Duplicate",
            "definition": builtin_definition(),
        }))
        .await
        .assert_invalid(&["name"]);

    app.post(&base)
        .acting_as(&admin)
        .from(&base)
        .json(json!({
            "name": "unsupported",
            "title": "Unsupported",
            "definition": {
                "rules": [{
                    "symbolizers": [{
                        "type": "line",
                        "stroke": { "color": "#000000", "dash": "4 2" }
                    }]
                }]
            },
        }))
        .await
        .assert_invalid(&["definition"]);

    app.post(&base)
        .acting_as(&admin)
        .from(&base)
        .json(json!({
            "name": "bad-color",
            "title": "Bad color",
            "definition": {
                "rules": [{
                    "symbolizers": [{
                        "type": "line",
                        "stroke": { "color": "red", "width": 1.0 }
                    }]
                }]
            },
        }))
        .await
        .assert_invalid(&["definition"]);

    assert_eq!(
        Style::query()
            .filter(Style::organization_id.eq(organization.id))
            .get()
            .await?
            .len(),
        1
    );

    app.patch(&style_path)
        .acting_as(&admin)
        .from(&style_path)
        .json(json!({
            "name": "road_style",
            "title": "Updated roads",
            "description": "Updated description.",
            "definition": polygon_definition("#FF0000"),
        }))
        .await
        .assert_redirect_back();

    let style = Style::find(style.id).await?.expect("the style should still exist");
    assert_eq!(style.title, "Updated roads");
    assert_eq!(style.version, 2);

    let versions = style_domain::versions(style.id).await?;
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].version, 2);
    assert_eq!(versions[0].definition.0.rules[0].name.as_deref(), Some("Areas"));
    assert!(
        support::audit_actions(organization.id)
            .await?
            .contains(&"style.updated".to_owned())
    );

    app.patch(&style_path)
        .acting_as(&admin)
        .from(&style_path)
        .json(json!({
            "name": "road_style",
            "title": "Updated roads",
            "description": "Updated description.",
            "definition": polygon_definition("#FF0000"),
        }))
        .await
        .assert_redirect_back();

    assert_eq!(style_domain::versions(style.id).await?.len(), 2);

    app.get(&style_path)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("styles/Show")
        .equals("style.name", "road_style")
        .equals("can_manage", true)
        .has_count("versions", 2);

    app.delete(&style_path)
        .acting_as(&admin)
        .from(&style_path)
        .await
        .assert_redirect_to(&base);

    assert!(Style::find(style.id).await?.is_none());
    assert!(style_domain::versions(style.id).await?.is_empty());
    assert!(
        support::audit_actions(organization.id)
            .await?
            .contains(&"style.deleted".to_owned())
    );

    Ok(())
}

#[laravel::test]
async fn style_pages_enforce_membership_and_roles(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "style-roles-admin@example.com").await?;
    let member = support::make_user("Member", "style-roles-member@example.com").await?;
    let outsider = support::make_user("Outsider", "style-roles-outsider@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-styles-roles").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;
    support::add_member(&organization, &member, Role::Member).await?;

    let style = support::make_style(&organization, &admin, "roads", builtin_style()).await?;
    let base = format!("/organizations/{}/styles", organization.id);
    let style_path = format!("{base}/{}", style.public_id);

    app.get(&base)
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("styles/Index")
        .equals("can_manage", false);

    app.get(&style_path)
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("styles/Show")
        .equals("can_manage", false);

    app.post(&base)
        .acting_as(&member)
        .json(json!({
            "name": "member-style",
            "title": "Member style",
            "definition": builtin_definition(),
        }))
        .await
        .assert_forbidden();

    app.patch(&style_path)
        .acting_as(&member)
        .json(json!({
            "name": "roads",
            "title": "Member edit",
            "definition": builtin_definition(),
        }))
        .await
        .assert_forbidden();

    app.delete(&style_path).acting_as(&member).await.assert_forbidden();

    app.get(&base).acting_as(&outsider).await.assert_not_found();
    app.get(&style_path).acting_as(&outsider).await.assert_not_found();

    let other = support::make_organization("Beta", "beta-styles-roles").await?;
    let other_path = format!("/organizations/{}/styles/{}", other.id, style.public_id);
    app.get(&other_path).acting_as(&admin).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn raster_layers_use_builtin_color_map_styles(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "style-raster-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-styles-raster").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let datastore = support::make_file_datastore(
        &organization,
        "Elevation raster",
        "elevation.tif",
        FileFormat::GeoTiff,
        "datastores/elevation.tif",
    )
    .await?;
    let dataset = support::make_raster_dataset(&datastore, "elevation").await?;
    let layer = support::make_layer(&organization, &dataset, &admin, "elevation").await?;
    let vector_style = support::make_style(&organization, &admin, "roads", builtin_style()).await?;

    let layer_path = format!("/organizations/{}/layers/{}", organization.id, layer.public_id);
    let styles_path = format!("{layer_path}/styles");

    app.patch(&styles_path)
        .acting_as(&admin)
        .from(&layer_path)
        .json(json!({
            "style_ids": [],
            "default_style": "terrain",
        }))
        .await
        .assert_redirect_back();

    let stored = Layer::find(layer.id).await?.expect("the layer should exist");
    assert_eq!(stored.default_style.as_deref(), Some("terrain"));

    app.patch(&styles_path)
        .acting_as(&admin)
        .from(&layer_path)
        .json(json!({
            "style_ids": [],
            "default_style": "missing",
        }))
        .await
        .assert_invalid(&["default_style"]);

    app.patch(&styles_path)
        .acting_as(&admin)
        .from(&layer_path)
        .json(json!({
            "style_ids": [vector_style.id],
            "default_style": null,
        }))
        .await
        .assert_invalid(&["style_ids"]);

    Ok(())
}

#[laravel::test]
async fn layer_styles_are_associated_with_a_default_and_cleaned_up(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "style-layer-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-styles-layer").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let datastore = support::make_file_datastore(
        &organization,
        "City parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        "datastores/parcels.geojson",
    )
    .await?;
    let dataset = support::make_vector_dataset(&datastore, "parcels", "parcels").await?;
    let layer = support::make_layer(&organization, &dataset, &admin, "parcels").await?;
    let style_a = support::make_style(&organization, &admin, "roads", builtin_style()).await?;
    let style_b = support::make_style(&organization, &admin, "water", builtin_style()).await?;

    let other = support::make_organization("Beta", "beta-styles-layer").await?;
    let other_admin = support::make_user("Other", "style-layer-other@example.com").await?;
    support::add_member(&other, &other_admin, Role::Admin).await?;
    let foreign = support::make_style(&other, &other_admin, "foreign", builtin_style()).await?;

    let layer_path = format!("/organizations/{}/layers/{}", organization.id, layer.public_id);
    let styles_path = format!("{layer_path}/styles");

    app.patch(&styles_path)
        .acting_as(&admin)
        .from(&layer_path)
        .json(json!({
            "style_ids": [style_a.id, style_b.id],
            "default_style": "roads",
        }))
        .await
        .assert_redirect_back();

    let layer = Layer::find(layer.id).await?.expect("the layer should exist");
    assert_eq!(layer.default_style.as_deref(), Some("roads"));
    let associated = style_domain::layer_styles(&layer).await?;
    assert_eq!(
        associated.iter().map(|style| style.name.as_str()).collect::<Vec<_>>(),
        vec!["roads", "water"]
    );
    assert_eq!(layer_domain::versions(layer.id).await?.len(), 2);

    let actions = support::audit_actions(organization.id).await?;
    assert!(actions.contains(&"layer.styles_updated".to_owned()));
    assert!(actions.contains(&"layer.updated".to_owned()));

    app.patch(&styles_path)
        .acting_as(&admin)
        .from(&layer_path)
        .json(json!({
            "style_ids": [style_a.id],
            "default_style": "missing",
        }))
        .await
        .assert_invalid(&["default_style"]);

    app.patch(&styles_path)
        .acting_as(&admin)
        .from(&layer_path)
        .json(json!({
            "style_ids": [foreign.id],
            "default_style": null,
        }))
        .await
        .assert_invalid(&["style_ids"]);

    app.patch(&styles_path)
        .acting_as(&admin)
        .from(&layer_path)
        .json(json!({
            "style_ids": [style_a.id, style_b.id],
            "default_style": null,
        }))
        .await
        .assert_redirect_back();

    let layer = Layer::find(layer.id).await?.expect("the layer should exist");
    assert_eq!(layer.default_style, None);

    app.patch(&styles_path)
        .acting_as(&admin)
        .from(&layer_path)
        .json(json!({
            "style_ids": [style_a.id, style_b.id],
            "default_style": "roads",
        }))
        .await
        .assert_redirect_back();

    let style_path = format!("/organizations/{}/styles/{}", organization.id, style_a.public_id);
    app.patch(&style_path)
        .acting_as(&admin)
        .from(&style_path)
        .json(json!({
            "name": "main_road",
            "title": "Main road",
            "definition": builtin_definition(),
        }))
        .await
        .assert_redirect_back();

    let layer = Layer::find(layer.id).await?.expect("the layer should exist");
    assert_eq!(layer.default_style.as_deref(), Some("main_road"));

    app.get(&layer_path)
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("layers/Show")
        .has_count("styles", 2)
        .has_count("associated_style_ids", 2);

    app.delete(&style_path)
        .acting_as(&admin)
        .from(&layer_path)
        .await
        .assert_redirect_contains("/styles");

    let layer = Layer::find(layer.id).await?.expect("the layer should exist");
    assert_eq!(layer.default_style, None);
    let associated = style_domain::layer_styles(&layer).await?;
    assert_eq!(
        associated.iter().map(|style| style.name.as_str()).collect::<Vec<_>>(),
        vec!["water"]
    );

    Ok(())
}

#[laravel::test]
async fn pre_and_post_save_previews_and_sld_round_trip(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "style-preview@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-styles-preview").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let base = format!("/organizations/{}/styles", organization.id);
    let preview_url = format!("{base}/preview");

    let response = app
        .post(&preview_url)
        .acting_as(&admin)
        .json(json!({
            "definition": polygon_definition("#00AAFF"),
        }))
        .await;
    response.assert_ok().assert_header_contains("content-type", "image/png");
    assert!(response.text().contains("IHDR"));

    assert_eq!(
        Style::query()
            .filter(Style::organization_id.eq(organization.id))
            .get()
            .await?
            .len(),
        0
    );

    app.post(&preview_url)
        .acting_as(&admin)
        .from(&base)
        .json(json!({ "definition": { "rules": [] } }))
        .await
        .assert_invalid(&["definition"]);

    let style = support::make_style(&organization, &admin, "preview_style", builtin_style()).await?;
    let style_path = format!("{base}/{}", style.public_id);

    let response = app
        .post(format!("{style_path}/preview"))
        .acting_as(&admin)
        .json(json!({
            "definition": polygon_definition("#00AAFF"),
        }))
        .await;
    response.assert_ok().assert_header_contains("content-type", "image/png");

    let saved = Style::find(style.id).await?.expect("the style should exist");
    assert_eq!(saved.version, 1);
    assert_eq!(saved.definition.0, builtin_style());

    let response = app
        .post(format!("{style_path}/preview"))
        .acting_as(&admin)
        .json(json!({}))
        .await;
    response.assert_ok().assert_header_contains("content-type", "image/png");

    let export = app.get(format!("{style_path}/sld")).acting_as(&admin).await;
    export.assert_ok().assert_header_contains("content-disposition", ".sld");
    let xml = export.text();
    assert!(xml.contains("<StyledLayerDescriptor"));
    assert!(xml.contains("<CssParameter"));

    let imported = app
        .post(format!("{base}/import-sld"))
        .acting_as(&admin)
        .from(&base)
        .json(json!({
            "name": "imported",
            "title": "Imported style",
            "description": "Imported from SLD.",
            "xml": export_sld(&builtin_style()).expect("the built-in style should export"),
        }))
        .await;
    imported.assert_redirect_contains("/styles/");

    let imported_style = Style::query()
        .filter(Style::organization_id.eq(organization.id))
        .filter(Style::name.eq("imported"))
        .first()
        .await?
        .expect("the imported style should exist");
    assert_eq!(imported_style.version, 1);

    app.post(format!("{base}/import-sld"))
        .acting_as(&admin)
        .from(&base)
        .json(json!({
            "name": "bad-import",
            "title": "Bad import",
            "xml": "<NotSld/>",
        }))
        .await
        .assert_invalid(&["xml"]);

    Ok(())
}

#[laravel::test]
async fn management_api_styles_use_scoped_tokens_and_version_history(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "style-api-admin@example.com").await?;
    let member = support::make_user("Member", "style-api-member@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-styles-api").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;
    support::add_member(&organization, &member, Role::Member).await?;

    let (_, writer) = support::make_token(&organization, &admin, &["styles:read", "styles:write"]).await?;
    let (_, reader) = support::make_token(&organization, &admin, &["styles:read"]).await?;
    let (_, member_writer) = support::make_token(&organization, &member, &["styles:read", "styles:write"]).await?;

    let collections = format!("/api/v1/organizations/{}/styles", organization.id);

    app.get(&collections)
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_path("data", json!([]));

    let created = app
        .post(&collections)
        .token(&writer)
        .json(json!({
            "name": "roads",
            "title": "Roads",
            "description": "API style.",
            "definition": builtin_definition(),
        }))
        .await;
    created
        .assert_created()
        .assert_json_path("data.name", "roads")
        .assert_json_path("data.version", 1);

    let body = created.json();
    let public_id = body["data"]["public_id"]
        .as_str()
        .expect("the API should return the public identifier")
        .to_owned();
    let style_id = body["data"]["id"].as_u64().expect("the API should return the id");

    let style_path = format!("{collections}/{public_id}");

    app.get(&style_path).token(&reader).await.assert_ok();

    app.post(&collections)
        .token(&reader)
        .json(json!({
            "name": "read-only",
            "title": "Read only",
            "definition": builtin_definition(),
        }))
        .await
        .assert_forbidden();

    app.post(&collections)
        .token(&member_writer)
        .json(json!({
            "name": "member-style",
            "title": "Member style",
            "definition": builtin_definition(),
        }))
        .await
        .assert_forbidden();

    app.patch(&style_path)
        .token(&writer)
        .json(json!({
            "name": "roads",
            "title": "Updated roads",
            "definition": polygon_definition("#123456"),
        }))
        .await
        .assert_ok()
        .assert_json_path("data.version", 2)
        .assert_json_path("data.title", "Updated roads");

    app.get(format!("{style_path}/versions"))
        .token(&reader)
        .await
        .assert_ok()
        .assert_json_count_at("data", 2)
        .assert_json_path("data.0.version", 2)
        .assert_json_path("data.1.version", 1);

    app.post(format!("{style_path}/preview"))
        .token(&reader)
        .json(json!({}))
        .await
        .assert_ok()
        .assert_header_contains("content-type", "image/png");

    app.post(&collections)
        .token(&reader)
        .json(json!({
            "name": "preview-draft",
            "title": "Preview",
            "definition": { "rules": [] },
        }))
        .await
        .assert_forbidden();

    let export = app.get(format!("{style_path}/sld")).token(&reader).await;
    export.assert_ok().assert_header_contains("content-disposition", ".sld");
    assert!(export.text().contains("<StyledLayerDescriptor"));

    let imported = app
        .post(format!("{collections}/import-sld"))
        .token(&writer)
        .json(json!({
            "name": "imported",
            "title": "Imported",
            "xml": export_sld(&builtin_style()).expect("the built-in style should export"),
        }))
        .await;
    imported
        .assert_created()
        .assert_json_path("data.name", "imported")
        .assert_json_path("data.version", 1);

    app.post(format!("{collections}/import-sld"))
        .token(&writer)
        .json(json!({
            "name": "bad",
            "title": "Bad",
            "xml": "<StyledLayerDescriptor><Unknown/></StyledLayerDescriptor>",
        }))
        .await
        .assert_invalid(&["xml"]);

    app.delete(&style_path).token(&reader).await.assert_forbidden();
    app.delete(&style_path).token(&writer).await.assert_no_content();

    assert!(Style::find(style_id).await?.is_none());
    assert!(
        StyleVersion::query()
            .filter(StyleVersion::style_id.eq(style_id))
            .get()
            .await?
            .is_empty()
    );

    let other = support::make_organization("Beta", "beta-styles-api").await?;
    let other_admin = support::make_user("Other", "style-api-other@example.com").await?;
    support::add_member(&other, &other_admin, Role::Admin).await?;
    let (_, other_token) = support::make_token(&other, &other_admin, &["styles:read"]).await?;

    app.get(&collections).token(&other_token).await.assert_not_found();

    Ok(())
}
