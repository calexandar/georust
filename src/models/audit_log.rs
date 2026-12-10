use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domain::organizations::require_member;
use crate::models::{Organization, User};

#[model]
pub struct AuditLog {
    pub id: u64,
    pub organization_id: Option<u64>,
    pub actor_user_id: Option<u64>,
    pub action: String,
    pub resource_type: String,
    pub resource_id: Option<String>,
    #[default]
    pub details: serde_json::Value,
    pub ip_address: Option<std::net::IpAddr>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Option<Organization>>,
    #[belongs_to(foreign_key = "actor_user_id")]
    pub actor: BelongsTo<Option<User>>,
}

pub struct AuditLogPolicy;

#[policy]
impl AuditLogPolicy {
    pub async fn view_any(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_member(user.id, organization.id).await
    }
}
