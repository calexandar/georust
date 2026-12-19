use laravel::model::{BelongsTo, model};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::Layer;

/// A generated vector tile stored by its full cache key. The configuration
/// version is derived from the layer configuration and resolved style so a
/// stale row is never served even before physical invalidation completes.
#[model(table = "tile_cache")]
pub struct TileCache {
    pub id: u64,
    pub layer_id: u64,
    pub style_key: String,
    pub matrix_set: String,
    pub zoom: i32,
    pub tile_row: i32,
    pub tile_col: i32,
    pub configuration_version: String,
    pub body: Vec<u8>,
    pub etag: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub layer: BelongsTo<Layer>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum TileSeedStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl TileSeedStatus {
    pub fn is_active(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }
}

/// An optional background job that warms the tile cache for a layer over a
/// bounded zoom range.
#[model(table = "tile_seed_jobs")]
pub struct TileSeed {
    pub id: u64,
    pub layer_id: u64,
    pub style_name: Option<String>,
    pub matrix_set: String,
    pub min_zoom: i32,
    pub max_zoom: i32,
    #[default]
    pub status: TileSeedStatus,
    #[default]
    pub total_tiles: i32,
    #[default]
    pub completed_tiles: i32,
    pub error: Option<String>,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub layer: BelongsTo<Layer>,
}
