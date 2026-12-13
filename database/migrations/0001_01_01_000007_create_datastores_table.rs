use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("datastores", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("name");
            table.enumeration("kind", ["postgis", "file"]);
            table.text("credentials").nullable();
            table.string("file_path").nullable();
            table.string("file_name").nullable();
            table.string("file_format").nullable();
            table.timestamp("last_tested_at").nullable();
            table.text("last_error").nullable();
            table.timestamps();

            table.unique(["organization_id", "name"]);
            table.index(["organization_id"]);
        })
        .await?;

    tx.schema()
        .create("datasets", |table| {
            table.id();
            table.foreign_id("datastore_id").constrained().cascade_on_delete();
            table.string("name");
            table.enumeration("kind", ["vector", "raster"]);
            table.jsonb("source");
            table.string("geometry_type").nullable();
            table.big_integer("feature_count").nullable();
            table.integer("srid").nullable();
            table.text("crs_wkt").nullable();
            table.jsonb("extent").nullable();
            table.jsonb("attributes").default("[]");
            table.jsonb("raster").nullable();
            table.timestamps();

            table.unique(["datastore_id", "name"]);
            table.index(["datastore_id"]);
        })
        .await?;

    tx.schema()
        .create("imports", |table| {
            table.id();
            table.foreign_id("dataset_id").constrained().cascade_on_delete();
            table
                .foreign_id("target_datastore_id")
                .references("datastores")
                .cascade_on_delete();
            table
                .enumeration("status", ["pending", "running", "succeeded", "failed", "cancelled"])
                .default("pending");
            table.string("target_schema").length(63);
            table.string("target_table").length(63);
            table.integer("progress").default(0);
            table.text("error").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.index(["dataset_id", "status"]);
            table.index(["target_datastore_id"]);
        })
        .await
}
