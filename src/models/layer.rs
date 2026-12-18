use laravel::auth::{Access, policy};
use laravel::db;
use laravel::model::{BelongsTo, BelongsToMany, HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domain::organizations::{require_member, require_role};
use crate::models::{Dataset, Organization, Role, Style, User};

/// A point-in-time snapshot of the configuration that external services read
/// for a layer. Versions are append-only so a published configuration can be
/// audited and, later, used to invalidate cached representations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, db::Json)]
pub struct LayerConfiguration {
    pub name: String,
    pub title: String,
    pub abstract_text: Option<String>,
    pub keywords: Vec<String>,
    pub attribution: Option<String>,
    pub bounds: Option<[f64; 4]>,
    pub native_srid: Option<i32>,
    pub output_srids: Vec<i32>,
    pub exposed_attributes: Vec<String>,
    pub default_limit: i32,
    pub max_limit: i32,
    pub default_style: Option<String>,
}

#[model(route_key = "public_id")]
pub struct Layer {
    pub id: u64,
    pub public_id: Uuid,
    pub organization_id: u64,
    pub dataset_id: u64,
    pub name: String,
    pub title: String,
    pub abstract_text: Option<String>,
    #[default]
    pub keywords: db::Json<Vec<String>>,
    pub attribution: Option<String>,
    pub bounds: Option<db::Json<[f64; 4]>>,
    pub native_srid: Option<i32>,
    #[default]
    pub output_srids: db::Json<Vec<i32>>,
    #[default]
    pub exposed_attributes: db::Json<Vec<String>>,
    #[default]
    pub default_limit: i32,
    #[default]
    pub max_limit: i32,
    pub default_style: Option<String>,
    #[default]
    pub enabled: bool,
    pub published_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
    #[belongs_to]
    pub dataset: BelongsTo<Dataset>,
    #[has_many]
    pub versions: HasMany<LayerVersion>,
    #[belongs_to_many]
    pub styles: BelongsToMany<Style>,
}

impl Layer {
    /// The single gate public services must use. Disabling a layer hides it even
    /// if it was previously published.
    pub fn is_public(&self) -> bool {
        self.enabled && self.published_at.is_some()
    }

    pub fn is_published(&self) -> bool {
        self.published_at.is_some()
    }

    pub fn configuration(&self) -> LayerConfiguration {
        LayerConfiguration {
            name: self.name.clone(),
            title: self.title.clone(),
            abstract_text: self.abstract_text.clone(),
            keywords: self.keywords.0.clone(),
            attribution: self.attribution.clone(),
            bounds: self.bounds.as_ref().map(|bounds| bounds.0),
            native_srid: self.native_srid,
            output_srids: self.output_srids.0.clone(),
            exposed_attributes: self.exposed_attributes.0.clone(),
            default_limit: self.default_limit,
            max_limit: self.max_limit,
            default_style: self.default_style.clone(),
        }
    }
}

#[model]
pub struct LayerVersion {
    pub id: u64,
    pub layer_id: u64,
    pub version: i32,
    pub configuration: db::Json<LayerConfiguration>,
    pub created_by_user_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub layer: BelongsTo<Layer>,
    #[belongs_to(foreign_key = "created_by_user_id")]
    pub created_by: BelongsTo<Option<User>>,
}

pub struct LayerPolicy;

#[policy]
impl LayerPolicy {
    pub async fn create(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_role(user.id, organization.id, Role::Admin).await
    }

    pub async fn view(user: &User, layer: &Layer) -> laravel::Result<Access> {
        require_member(user.id, layer.organization_id).await
    }

    pub async fn update(user: &User, layer: &Layer) -> laravel::Result<Access> {
        require_role(user.id, layer.organization_id, Role::Admin).await
    }

    pub async fn publish(user: &User, layer: &Layer) -> laravel::Result<Access> {
        require_role(user.id, layer.organization_id, Role::Admin).await
    }

    pub async fn delete(user: &User, layer: &Layer) -> laravel::Result<Access> {
        require_role(user.id, layer.organization_id, Role::Admin).await
    }
}
