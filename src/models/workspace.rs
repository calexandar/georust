use laravel::auth::{Access, policy};
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::domain::organizations::{require_member, require_role};
use crate::models::{Organization, Role, User};

#[model]
pub struct Workspace {
    pub id: u64,
    pub organization_id: u64,
    pub name: String,
    pub slug: String,
    pub description: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
}

pub struct WorkspacePolicy;

#[policy]
impl WorkspacePolicy {
    pub async fn create(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_role(user.id, organization.id, Role::Admin).await
    }

    pub async fn view(user: &User, workspace: &Workspace) -> laravel::Result<Access> {
        require_member(user.id, workspace.organization_id).await
    }

    pub async fn update(user: &User, workspace: &Workspace) -> laravel::Result<Access> {
        require_role(user.id, workspace.organization_id, Role::Admin).await
    }

    pub async fn delete(user: &User, workspace: &Workspace) -> laravel::Result<Access> {
        require_role(user.id, workspace.organization_id, Role::Admin).await
    }
}
