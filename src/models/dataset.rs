use laravel::db;
use laravel::model::{BelongsTo, HasMany, model};
use laravel::time::Timestamp;

use crate::geospatial::{DatasetAttribute, DatasetKind, DatasetSource, RasterInfo};
use crate::models::{Datastore, Import};

#[model]
pub struct Dataset {
    pub id: u64,
    pub datastore_id: u64,
    pub name: String,
    pub kind: DatasetKind,
    pub source: db::Json<DatasetSource>,
    pub geometry_type: Option<String>,
    pub feature_count: Option<i64>,
    pub srid: Option<i32>,
    pub crs_wkt: Option<String>,
    pub extent: Option<db::Json<[f64; 4]>>,
    #[default]
    pub attributes: db::Json<Vec<DatasetAttribute>>,
    pub raster: Option<db::Json<RasterInfo>>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub datastore: BelongsTo<Datastore>,
    #[has_many]
    pub imports: HasMany<Import>,
}
