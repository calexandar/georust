use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Dataset, Datastore};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ImportStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl ImportStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }
}

#[model]
pub struct Import {
    pub id: u64,
    pub dataset_id: u64,
    pub target_datastore_id: u64,
    #[default]
    pub status: ImportStatus,
    pub target_schema: String,
    pub target_table: String,
    #[default]
    pub progress: i32,
    pub error: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub dataset: BelongsTo<Dataset>,
    #[belongs_to]
    pub target_datastore: BelongsTo<Datastore>,
}
