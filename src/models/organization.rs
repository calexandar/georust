use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, create, factory, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domain::organizations::{require_member, require_role};
use crate::models::{ApiToken, AuditLog, User, Workspace};

/// A member's standing inside an organization. Higher roles include the
/// abilities of the roles below them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Owner,
    Admin,
    Member,
}

impl Role {
    pub fn allows(self, minimum: Role) -> bool {
        self.rank() >= minimum.rank()
    }

    fn rank(self) -> u8 {
        match self {
            Role::Member => 1,
            Role::Admin => 2,
            Role::Owner => 3,
        }
    }
}

#[model]
pub struct Organization {
    pub id: u64,
    pub name: String,
    pub slug: String,
    #[default]
    pub settings: serde_json::Value,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[has_many]
    pub members: HasMany<OrganizationMember>,
    #[has_many]
    pub workspaces: HasMany<Workspace>,
    #[has_many]
    pub api_tokens: HasMany<ApiToken>,
    #[has_many]
    pub audit_logs: HasMany<AuditLog>,
}

#[factory(Organization)]
pub struct OrganizationFactory;

impl OrganizationFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Organization> {
        create!(Organization {
            name: fake.company(),
            slug: fake.unique().slug(),
        })
    }
}

#[model]
pub struct OrganizationMember {
    pub id: u64,
    pub organization_id: u64,
    pub user_id: u64,
    #[default]
    pub role: Role,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

pub struct OrganizationPolicy;

#[policy]
impl OrganizationPolicy {
    pub async fn view(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_member(user.id, organization.id).await
    }

    pub async fn update(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_role(user.id, organization.id, Role::Admin).await
    }

    pub async fn delete(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_role(user.id, organization.id, Role::Owner).await
    }

    pub async fn manage_members(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_role(user.id, organization.id, Role::Admin).await
    }

    pub fn create(_user: &User) -> bool {
        true
    }
}
