use app::domain::layers;
use app::geospatial::FileFormat;
use app::models::{Dataset, Layer, Role};
use laravel::testing::prelude::*;

mod support;

#[laravel::test]
async fn administrators_create_a_versioned_layer_from_a_dataset(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "layer-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-layers-create").await?;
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

    let path = format!("/organizations/{}/layers", organization.id);

    app.post(&path)
        .acting_as(&admin)
        .from(&path)
        .json(json!({
            "dataset_id": dataset.id,
            "name": "City Parcels",
            "title": "City parcels",
            "abstract_text": "Parcels maintained by the city.",
            "keywords": ["parcels", "city"],
            "attribution": "City of Example",
            "bounds_min_x": -123.0,
            "bounds_min_y": 45.0,
            "bounds_max_x": -122.0,
            "bounds_max_y": 46.0,
            "output_srids": [4326, 3857],
            "exposed_attributes": ["name"],
            "default_limit": 500,
            "max_limit": 5000,
            "default_style": "parcels",
        }))
        .await
        .assert_redirect_contains("/layers/");

    let layer = Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .first()
        .await?
        .expect("the layer should be stored");

    assert_eq!(layer.name, "city_parcels");
    assert_eq!(layer.title, "City parcels");
    assert_eq!(layer.dataset_id, dataset.id);
    assert_eq!(layer.native_srid, Some(4326));
    assert_eq!(layer.output_srids.0, vec![4326, 3857]);
    assert_eq!(layer.exposed_attributes.0, vec!["name".to_owned()]);
    assert_eq!(layer.default_limit, 500);
    assert_eq!(layer.max_limit, 5_000);
    assert_eq!(layer.default_style.as_deref(), Some("parcels"));
    assert_eq!(
        layer.bounds.as_ref().map(|bounds| bounds.0),
        Some([-123.0, 45.0, -122.0, 46.0])
    );
    assert!(!layer.is_public());

    let versions = layers::versions(layer.id).await?;
    assert_eq!(versions.len(), 1);
    assert_eq!(versions[0].version, 1);
    assert_eq!(versions[0].configuration.0.title, "City parcels");

    assert!(
        support::audit_actions(organization.id)
            .await?
            .contains(&"layer.created".to_owned())
    );

    app.get(format!("/organizations/{}/layers/{}", organization.id, layer.public_id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("layers/Show")
        .equals("layer.name", "city_parcels")
        .equals("layer.native_srid", 4326)
        .has_count("versions", 1)
        .has_count("dataset.attributes", 1);

    Ok(())
}

#[laravel::test]
async fn raster_datasets_can_be_published_as_layers(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "layer-raster@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-layers-raster").await?;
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

    let path = format!("/organizations/{}/layers", organization.id);

    app.post(&path)
        .acting_as(&admin)
        .from(&path)
        .json(json!({
            "dataset_id": dataset.id,
            "name": "elevation",
            "title": "Elevation",
            "keywords": ["elevation", "raster"],
        }))
        .await
        .assert_redirect_contains("/layers/");

    let layer = Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .first()
        .await?
        .expect("the raster layer should be stored");
    assert_eq!(layer.dataset_id, dataset.id);
    assert_eq!(layer.native_srid, Some(4326));
    assert_eq!(layer.output_srids.0, vec![4326]);
    assert!(layer.exposed_attributes.0.is_empty());
    assert_eq!(
        layer.bounds.as_ref().map(|bounds| bounds.0),
        Some([-123.0, 45.0, -122.0, 46.0])
    );

    app.get(format!("/organizations/{}/layers", organization.id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("layers/Index")
        .has_count("datasets", 1)
        .equals("datasets.0.kind", "raster");

    app.get(format!("/organizations/{}/layers/{}", organization.id, layer.public_id))
        .acting_as(&admin)
        .await
        .assert_ok()
        .assert_inertia()
        .component("layers/Show")
        .equals("dataset.kind", "raster");

    Ok(())
}

#[laravel::test]
async fn layer_updates_append_a_version_and_reject_unknown_attributes(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "layer-version@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-layers-version").await?;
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

    let path = format!("/organizations/{}/layers/{}", organization.id, layer.public_id);

    app.patch(&path)
        .acting_as(&admin)
        .from(&path)
        .json(json!({
            "name": "parcels",
            "title": "Updated parcels",
            "keywords": ["parcels", "updated"],
            "output_srids": [4326],
            "exposed_attributes": ["name"],
            "default_limit": 250,
            "max_limit": 2500,
        }))
        .await
        .assert_redirect_back();

    let versions = layers::versions(layer.id).await?;
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0].version, 2);
    assert_eq!(versions[0].configuration.0.title, "Updated parcels");

    let layer = Layer::find(layer.id).await?.expect("the layer should still exist");
    assert_eq!(layer.title, "Updated parcels");
    assert_eq!(layer.default_limit, 250);

    app.patch(&path)
        .acting_as(&admin)
        .from(&path)
        .json(json!({
            "name": "parcels",
            "title": "Updated parcels",
            "output_srids": [4326],
            "exposed_attributes": ["not_a_column"],
            "default_limit": 250,
            "max_limit": 2500,
        }))
        .await
        .assert_invalid(&["exposed_attributes"]);

    assert_eq!(layers::versions(layer.id).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn published_layers_are_public_only_while_enabled(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "layer-public@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-layers-public").await?;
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
    let path = format!("/organizations/{}/layers/{}", organization.id, layer.public_id);

    app.post(format!("{path}/publications"))
        .acting_as(&admin)
        .from(&path)
        .json(json!({}))
        .await
        .assert_redirect_back();

    let layer = Layer::find(layer.id).await?.expect("the layer should exist");
    assert!(layer.is_public());
    assert!(layers::public_by_public_id(layer.public_id).await?.is_some());

    app.patch(format!("{path}/availability"))
        .acting_as(&admin)
        .from(&path)
        .json(json!({ "enabled": false }))
        .await
        .assert_redirect_back();

    let layer = Layer::find(layer.id).await?.expect("the layer should exist");
    assert!(!layer.is_public());
    assert!(layers::public_by_public_id(layer.public_id).await?.is_none());

    app.patch(format!("{path}/availability"))
        .acting_as(&admin)
        .from(&path)
        .json(json!({ "enabled": true }))
        .await
        .assert_redirect_back();

    app.delete(format!("{path}/publications"))
        .acting_as(&admin)
        .from(&path)
        .json(json!({}))
        .await
        .assert_redirect_back();

    let layer = Layer::find(layer.id).await?.expect("the layer should exist");
    assert!(layer.enabled);
    assert!(!layer.is_public());
    assert!(layers::public_by_public_id(layer.public_id).await?.is_none());

    let actions = support::audit_actions(organization.id).await?;
    assert!(actions.contains(&"layer.published".to_owned()));
    assert!(actions.contains(&"layer.disabled".to_owned()));
    assert!(actions.contains(&"layer.enabled".to_owned()));
    assert!(actions.contains(&"layer.unpublished".to_owned()));

    Ok(())
}

#[laravel::test]
async fn layer_pages_enforce_membership_and_roles(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "layer-roles-admin@example.com").await?;
    let member = support::make_user("Member", "layer-roles-member@example.com").await?;
    let outsider = support::make_user("Outsider", "layer-roles-outsider@example.com").await?;

    let organization = support::make_organization("Alpha", "alpha-layers-roles").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;
    support::add_member(&organization, &member, Role::Member).await?;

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
    let path = format!("/organizations/{}/layers/{}", organization.id, layer.public_id);

    app.get(&path)
        .acting_as(&member)
        .await
        .assert_ok()
        .assert_inertia()
        .component("layers/Show")
        .equals("can_manage", false);

    app.get(&path).acting_as(&outsider).await.assert_not_found();
    app.patch(&path)
        .acting_as(&outsider)
        .json(json!({ "name": "parcels", "title": "Hijacked" }))
        .await
        .assert_not_found();

    app.patch(&path)
        .acting_as(&member)
        .json(json!({ "name": "parcels", "title": "Member edit" }))
        .await
        .assert_forbidden();

    app.post(format!("/organizations/{}/layers", organization.id))
        .acting_as(&member)
        .json(json!({ "dataset_id": dataset.id, "name": "other", "title": "Other" }))
        .await
        .assert_forbidden();

    app.post(format!("{path}/publications"))
        .acting_as(&member)
        .json(json!({}))
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn layers_must_belong_to_the_organization_in_the_url(app: Application) -> laravel::Result<()> {
    let owner = support::make_user("Owner", "layer-owner@example.com").await?;
    let own_organization = support::make_organization("Alpha", "alpha-layers-own").await?;
    support::add_member(&own_organization, &owner, Role::Owner).await?;

    let other_organization = support::make_organization("Beta", "beta-layers-other").await?;
    let other_admin = support::make_user("Other", "layer-other-admin@example.com").await?;
    support::add_member(&other_organization, &other_admin, Role::Admin).await?;

    let datastore = support::make_file_datastore(
        &other_organization,
        "Other parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        "datastores/other-parcels.geojson",
    )
    .await?;
    let dataset = support::make_vector_dataset(&datastore, "parcels", "parcels").await?;
    let layer = support::make_layer(&other_organization, &dataset, &other_admin, "parcels").await?;

    let path = format!("/organizations/{}/layers/{}", own_organization.id, layer.public_id);

    app.get(&path).acting_as(&owner).await.assert_not_found();
    app.patch(&path)
        .acting_as(&owner)
        .json(json!({ "name": "parcels", "title": "Hijacked" }))
        .await
        .assert_not_found();
    app.delete(&path).acting_as(&owner).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_api_manages_layers_with_scoped_tokens(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "layer-api-admin@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-layers-api").await?;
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

    let (_, writer) = support::make_token(&organization, &admin, &["layers:read", "layers:write"]).await?;
    let (_, reader) = support::make_token(&organization, &admin, &["layers:read"]).await?;

    let collections = format!("/api/v1/organizations/{}/layers", organization.id);

    let created = app
        .post(&collections)
        .token(&writer)
        .json(json!({
            "dataset_id": dataset.id,
            "name": "parcels",
            "title": "Parcels",
            "output_srids": [4326],
            "exposed_attributes": ["name"],
        }))
        .await;
    created.assert_created();

    let body: serde_json::Value = created.json();
    let public_id = body["data"]["public_id"]
        .as_str()
        .expect("the API should return the public identifier")
        .to_owned();

    app.get(&collections).token(&reader).await.assert_ok();

    app.get(format!("{collections}/{public_id}"))
        .token(&reader)
        .await
        .assert_ok();

    app.post(&collections)
        .token(&reader)
        .json(json!({ "dataset_id": dataset.id, "name": "other", "title": "Other" }))
        .await
        .assert_forbidden();

    app.post(format!("{collections}/{public_id}/publications"))
        .token(&writer)
        .json(json!({}))
        .await
        .assert_ok();

    let layer = Layer::query()
        .filter(Layer::organization_id.eq(organization.id))
        .first()
        .await?
        .expect("the API should create the layer");
    assert!(layer.is_public());

    let other_organization = support::make_organization("Beta", "beta-layers-api").await?;
    let other_admin = support::make_user("Other", "layer-api-other@example.com").await?;
    support::add_member(&other_organization, &other_admin, Role::Admin).await?;
    let (_, other_token) = support::make_token(&other_organization, &other_admin, &["layers:read"]).await?;

    app.get(format!("{collections}/{public_id}"))
        .token(&other_token)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn deleting_a_layer_removes_its_configuration_history(app: Application) -> laravel::Result<()> {
    let admin = support::make_user("Admin", "layer-delete@example.com").await?;
    let organization = support::make_organization("Alpha", "alpha-layers-delete").await?;
    support::add_member(&organization, &admin, Role::Admin).await?;

    let datastore = support::make_file_datastore(
        &organization,
        "City parcels",
        "parcels.geojson",
        FileFormat::GeoJson,
        "datastores/parcels.geojson",
    )
    .await?;
    let dataset: Dataset = support::make_vector_dataset(&datastore, "parcels", "parcels").await?;
    let layer = support::make_layer(&organization, &dataset, &admin, "parcels").await?;

    app.delete(format!("/organizations/{}/layers/{}", organization.id, layer.public_id))
        .acting_as(&admin)
        .await
        .assert_redirect_contains("/layers");

    assert!(Layer::find(layer.id).await?.is_none());
    assert!(layers::versions(layer.id).await?.is_empty());
    assert!(
        support::audit_actions(organization.id)
            .await?
            .contains(&"layer.deleted".to_owned())
    );

    Ok(())
}
