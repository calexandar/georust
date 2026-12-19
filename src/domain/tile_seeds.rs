use georust_tiles::TileMatrixSet;
use laravel::model::{create, update};
use laravel::validation::invalid;

use crate::domain::audit;
use crate::domain::styles as style_domain;
use crate::jobs::RunTileSeed;
use crate::models::{Layer, TileSeed, TileSeedStatus};

/// The largest number of tiles one seeding job may generate. Together with the
/// maximum zoom this bounds the work a queued job can perform.
pub const MAX_SEED_TILES: u64 = 10_000;

/// Input needed to queue a tile seeding job for one layer.
pub struct TileSeedDraft<'a> {
    pub style: Option<&'a str>,
    pub matrix_set: &'a str,
    pub min_zoom: i32,
    pub max_zoom: i32,
}

pub async fn create(
    actor_user_id: u64,
    organization_id: u64,
    layer: &Layer,
    draft: TileSeedDraft<'_>,
) -> laravel::Result<TileSeed> {
    if layer.organization_id != organization_id {
        return Err(laravel::abort(404));
    }

    if !layer.is_public() {
        invalid!(layer => "Publish and enable the layer before seeding tiles.");
    }

    let requested_matrix_set = draft.matrix_set.trim();
    if TileMatrixSet::parse(requested_matrix_set).is_none() {
        invalid!(matrix_set => format!("The tile matrix set `{requested_matrix_set}` is not supported."));
    }
    let matrix_set = TileMatrixSet::parse(requested_matrix_set).expect("the matrix set was validated above");

    let (min_zoom, max_zoom) = (draft.min_zoom, draft.max_zoom);
    let max_supported = i32::try_from(matrix_set.max_zoom()).unwrap_or(i32::MAX);

    if min_zoom < 0 || max_zoom < min_zoom || max_zoom > max_supported {
        invalid!(max_zoom => format!(
            "Choose a zoom range between 0 and {max_supported} with min_zoom not greater than max_zoom."
        ));
    }

    let total_tiles = matrix_set.tile_count_for_range(min_zoom as u32, max_zoom as u32);
    if total_tiles.is_none() {
        invalid!(max_zoom => "The tile zoom range is not supported.");
    }
    let total_tiles = total_tiles.expect("the zoom range was validated above");

    if total_tiles > MAX_SEED_TILES {
        invalid!(max_zoom => format!(
            "The requested zoom range contains {total_tiles} tiles; a seeding job may generate at most {MAX_SEED_TILES}."
        ));
    }

    let styles = style_domain::layer_styles(layer).await?;
    let requested_style = draft.style.map(str::trim).unwrap_or("default");
    if style_domain::resolve_style_identity(&styles, layer.default_style.as_deref(), requested_style).is_none() {
        invalid!(style => format!("The style `{requested_style}` is not available for this layer."));
    }

    let style_name = draft
        .style
        .map(str::trim)
        .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case("default"))
        .map(str::to_owned);

    if has_active_seed(layer.id).await? {
        invalid!(layer => "A tile seeding job is already queued or running for this layer.");
    }

    let seed = create!(TileSeed {
        layer_id: layer.id,
        style_name,
        matrix_set: matrix_set.id().to_owned(),
        min_zoom,
        max_zoom,
        status: TileSeedStatus::Pending,
        total_tiles: i32::try_from(total_tiles).unwrap_or(i32::MAX),
        completed_tiles: 0,
    })
    .await?;

    audit::record(
        actor_user_id,
        Some(organization_id),
        "tile_seed.created",
        "tile_seed",
        Some(seed.id.to_string()),
        serde_json::json!({
            "layer_id": layer.id,
            "matrix_set": seed.matrix_set,
            "min_zoom": seed.min_zoom,
            "max_zoom": seed.max_zoom,
            "style": seed.style_name,
            "total_tiles": seed.total_tiles,
        }),
    )
    .await?;

    RunTileSeed { seed_id: seed.id }.dispatch().await?;

    Ok(seed)
}

pub async fn cancel(actor_user_id: u64, organization_id: u64, seed: &TileSeed) -> laravel::Result<TileSeed> {
    let changed = update!(TileSeed::query()
        .filter(TileSeed::id.eq(seed.id))
        .filter(TileSeed::status.eq(TileSeedStatus::Pending) | TileSeed::status.eq(TileSeedStatus::Running))
    {
        status: TileSeedStatus::Cancelled,
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;

    if changed == 0 {
        invalid!(tile_seed => "This tile seeding job has already finished and cannot be cancelled.");
    }

    audit::record(
        actor_user_id,
        Some(organization_id),
        "tile_seed.cancelled",
        "tile_seed",
        Some(seed.id.to_string()),
        serde_json::json!({ "layer_id": seed.layer_id }),
    )
    .await?;

    TileSeed::find_or_fail(seed.id).await
}

pub async fn has_active_seed(layer_id: u64) -> laravel::Result<bool> {
    TileSeed::query()
        .filter(TileSeed::layer_id.eq(layer_id))
        .filter(TileSeed::status.eq(TileSeedStatus::Pending) | TileSeed::status.eq(TileSeedStatus::Running))
        .exists()
        .await
}
