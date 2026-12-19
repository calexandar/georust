use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("tile_cache", |table| {
            table.id();
            table.foreign_id("layer_id").constrained().cascade_on_delete();
            table.string("style_key").length(80);
            table.string("matrix_set").length(32);
            table.integer("zoom");
            table.integer("tile_row");
            table.integer("tile_col");
            table.string("configuration_version").length(120);
            table.binary("body");
            table.string("etag").length(80);
            table.timestamps();

            table.unique([
                "layer_id",
                "style_key",
                "matrix_set",
                "zoom",
                "tile_row",
                "tile_col",
            ]);
            table.index(["layer_id"]);
            table.index(["layer_id", "style_key"]);
        })
        .await?;

    tx.schema()
        .create("tile_seed_jobs", |table| {
            table.id();
            table.foreign_id("layer_id").constrained().cascade_on_delete();
            table.string("style_name").length(80).nullable();
            table.string("matrix_set").length(32);
            table.integer("min_zoom");
            table.integer("max_zoom");
            table.string("status").length(20).default("pending");
            table.integer("total_tiles").default(0);
            table.integer("completed_tiles").default(0);
            table.text("error").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["layer_id"]);
            table.index(["status"]);
        })
        .await
}
