use georust_tiles::{TileCoord, TileMatrixSet};
use laravel::model::update;
use laravel::queue::{Queueable, job};

use crate::domain::styles;
use crate::domain::tiles as tile_domain;
use crate::http::handlers::ogc::published_collection;
use crate::models::{Layer, TileSeed, TileSeedStatus};

/// Warms the tile cache for one layer over a bounded zoom range. Progress is
/// recorded after each tile and the job checks for cancellation between tiles.
#[derive(Queueable)]
pub struct RunTileSeed {
    pub seed_id: u64,
}

#[job(tries = 1, timeout = 1.hours())]
impl RunTileSeed {
    async fn handle(self) -> laravel::Result<()> {
        let Some(seed) = TileSeed::find(self.seed_id).await? else {
            return Ok(());
        };

        if seed.status != TileSeedStatus::Pending {
            return Ok(());
        }

        let claimed = update!(TileSeed::query()
            .filter(TileSeed::id.eq(self.seed_id))
            .filter(TileSeed::status.eq(TileSeedStatus::Pending))
        {
            status: TileSeedStatus::Running,
            error: None::<String>,
            started_at: Some(laravel::now().timestamp()),
        })
        .await?;

        if claimed == 0 {
            return Ok(());
        }

        let seed = TileSeed::find_or_fail(self.seed_id).await?;
        let Some(layer) = Layer::find(seed.layer_id).await? else {
            return fail_seed(self.seed_id, "The layer no longer exists.").await;
        };
        let Some(collection) = published_collection(layer.public_id).await? else {
            return fail_seed(self.seed_id, "The layer is no longer public.").await;
        };

        let requested_style = seed.style_name.as_deref().unwrap_or("default");
        let Some(style) =
            styles::resolve_style_identity(&collection.styles, layer.default_style.as_deref(), requested_style)
        else {
            return fail_seed(
                self.seed_id,
                &format!("The style `{requested_style}` is no longer available for this layer."),
            )
            .await;
        };

        let Some(matrix_set) = TileMatrixSet::parse(&seed.matrix_set) else {
            return fail_seed(self.seed_id, "The tile matrix set is no longer supported.").await;
        };

        let configuration_version = tile_domain::configuration_version(layer.id, style.style_version).await?;
        let total_tiles = seed.total_tiles.max(0);

        tracing::info!(
            seed_id = self.seed_id,
            layer = %layer.public_id,
            matrix_set = matrix_set.id(),
            min_zoom = seed.min_zoom,
            max_zoom = seed.max_zoom,
            total_tiles,
            style_key = %style.style_key,
            configuration_version,
            "tile seeding started"
        );

        let mut completed = 0i32;

        for zoom in seed.min_zoom.max(0) as u32..=seed.max_zoom.max(0) as u32 {
            let Some(width) = matrix_set.matrix_width(zoom) else {
                return fail_seed(self.seed_id, "The tile matrix set does not support this zoom.").await;
            };
            let Some(height) = matrix_set.matrix_height(zoom) else {
                return fail_seed(self.seed_id, "The tile matrix set does not support this zoom.").await;
            };

            for row in 0..height {
                for col in 0..width {
                    if should_stop(self.seed_id).await? {
                        tracing::info!(
                            seed_id = self.seed_id,
                            completed_tiles = completed,
                            "tile seeding cancelled"
                        );
                        return Ok(());
                    }

                    let coord = TileCoord::new(zoom, col, row);
                    if let Err(failure) =
                        tile_domain::load_or_generate(&collection, &style, matrix_set, coord, &configuration_version)
                            .await
                    {
                        return fail_seed(self.seed_id, &failure.message()).await;
                    }

                    completed += 1;
                    update!(TileSeed::query()
                        .filter(TileSeed::id.eq(self.seed_id))
                        .filter(TileSeed::status.eq(TileSeedStatus::Running))
                    {
                        completed_tiles: completed,
                    })
                    .await?;
                }
            }
        }

        update!(TileSeed::query()
            .filter(TileSeed::id.eq(self.seed_id))
            .filter(TileSeed::status.eq(TileSeedStatus::Running))
        {
            status: TileSeedStatus::Succeeded,
            completed_tiles: total_tiles,
            error: None::<String>,
            finished_at: Some(laravel::now().timestamp()),
        })
        .await?;

        tracing::info!(
            seed_id = self.seed_id,
            completed_tiles = total_tiles,
            "tile seeding finished"
        );

        Ok(())
    }
}

async fn fail_seed(seed_id: u64, message: &str) -> laravel::Result<()> {
    tracing::warn!(seed_id, error = message, "tile seeding failed");

    update!(TileSeed::query()
        .filter(TileSeed::id.eq(seed_id))
        .filter(TileSeed::status.eq(TileSeedStatus::Running))
    {
        status: TileSeedStatus::Failed,
        error: Some(message.to_owned()),
        finished_at: Some(laravel::now().timestamp()),
    })
    .await?;

    Ok(())
}

async fn should_stop(seed_id: u64) -> laravel::Result<bool> {
    Ok(TileSeed::find(seed_id)
        .await?
        .is_none_or(|seed| seed.status == TileSeedStatus::Cancelled))
}
