use laravel::auth::{Access, policy};
use laravel::db;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domain::organizations::{require_member, require_role};
use crate::models::{Organization, Role, User};

#[model]
pub struct ApiToken {
    pub id: u64,
    pub organization_id: u64,
    pub user_id: u64,
    pub name: String,
    #[serde(skip)]
    pub token_hash: String,
    #[default]
    pub scopes: db::Json<Vec<String>>,
    pub last_used_at: Option<Timestamp>,
    pub expires_at: Option<Timestamp>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl ApiToken {
    pub fn has_scope(&self, scope: &str) -> bool {
        self.scopes
            .0
            .iter()
            .any(|granted| granted == "*" || granted == scope)
    }
}

pub struct ApiTokenPolicy;

#[policy]
impl ApiTokenPolicy {
    pub async fn view_any(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_member(user.id, organization.id).await
    }

    pub async fn create(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_role(user.id, organization.id, Role::Admin).await
    }

    pub async fn revoke(user: &User, token: &ApiToken) -> laravel::Result<Access> {
        if token.user_id == user.id {
            return require_member(user.id, token.organization_id).await;
        }

        require_role(user.id, token.organization_id, Role::Admin).await
    }
}
