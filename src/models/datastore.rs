use laravel::auth::{Access, policy};
use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domain::organizations::{require_member, require_role};
use crate::geospatial::PostgisCredentials;
use crate::models::{Dataset, Organization, Role, User};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum DatastoreKind {
    Postgis,
    File,
}

#[model]
pub struct Datastore {
    pub id: u64,
    pub organization_id: u64,
    pub name: String,
    pub kind: DatastoreKind,
    #[serde(skip)]
    pub credentials: Option<Encrypted<PostgisCredentials>>,
    pub file_path: Option<String>,
    pub file_name: Option<String>,
    pub file_format: Option<String>,
    pub last_tested_at: Option<Timestamp>,
    pub last_error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub organization: BelongsTo<Organization>,
    #[has_many]
    pub datasets: HasMany<Dataset>,
}

impl Datastore {
    pub fn postgis_credentials(&self) -> Option<&PostgisCredentials> {
        if self.kind != DatastoreKind::Postgis {
            return None;
        }

        self.credentials.as_deref()
    }
}

pub struct DatastorePolicy;

#[policy]
impl DatastorePolicy {
    pub async fn create(user: &User, organization: &Organization) -> laravel::Result<Access> {
        require_role(user.id, organization.id, Role::Admin).await
    }

    pub async fn view(user: &User, datastore: &Datastore) -> laravel::Result<Access> {
        require_member(user.id, datastore.organization_id).await
    }

    pub async fn update(user: &User, datastore: &Datastore) -> laravel::Result<Access> {
        require_role(user.id, datastore.organization_id, Role::Admin).await
    }

    pub async fn delete(user: &User, datastore: &Datastore) -> laravel::Result<Access> {
        require_role(user.id, datastore.organization_id, Role::Admin).await
    }

    pub async fn manage(user: &User, datastore: &Datastore) -> laravel::Result<Access> {
        require_role(user.id, datastore.organization_id, Role::Admin).await
    }
}
