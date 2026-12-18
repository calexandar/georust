use georust_render::StyleDefinition;
use laravel::auth::{Access, policy};
use laravel::db;
use laravel::model::{BelongsTo, BelongsToMany, HasMany, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;

use crate::domain::organizations::{require_member, require_role};
use crate::models::{Layer, Organization, Role, User};

#[model(route_key = "public_id")]
pub struct Style {
    pub id: u64,
    pub public_id: Uuid,
    pub organization_id: u64,
    pub name: String,
    pub title: String,
    pub description: Option<String>,
    pub definition: db::Json<StyleDefinition>,
    #[default]
    pub version: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
    #[has_many]
    pub versions: HasMany<StyleVersion>,
    #[belongs_to_many]
    pub layers: BelongsToMany<Layer>,
}

#[model]
pub struct StyleVersion {
    pub id: u64,
    pub style_id: u64,
    pub version: i32,
    pub definition: db::Json<StyleDefinition>,
    pub created_by_user_id: Option<u64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub style: BelongsTo<Style>,
    #[belongs_to(foreign_key = "created_by_user_id")]
    pub created_by: BelongsTo<Option<User>>,
}

pub struct StylePolicy;

#[policy]
impl StylePolicy {
    pub async fn create(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_role(user.id, organization.id, Role::Admin).await
    }

    pub async fn view_any(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_member(user.id, organization.id).await
    }

    pub async fn view(user: &User, style: &Style) -> laravel::Result<Access> {
        require_member(user.id, style.organization_id).await
    }

    pub async fn update(user: &User, style: &Style) -> laravel::Result<Access> {
        require_role(user.id, style.organization_id, Role::Admin).await
    }

    pub async fn delete(user: &User, style: &Style) -> laravel::Result<Access> {
        require_role(user.id, style.organization_id, Role::Admin).await
    }
}
