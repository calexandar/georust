use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("layers", |table| {
            table.id();
            table.uuid("public_id");
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("dataset_id").constrained().cascade_on_delete();
            table.string("name").length(80);
            table.string("title");
            table.text("abstract_text").nullable();
            table.jsonb("keywords").default("[]");
            table.string("attribution").nullable();
            table.jsonb("bounds").nullable();
            table.integer("native_srid").nullable();
            table.jsonb("output_srids").default("[]");
            table.jsonb("exposed_attributes").default("[]");
            table.integer("default_limit").default(1000);
            table.integer("max_limit").default(10000);
            table.string("default_style").nullable();
            table.boolean("enabled").default(true);
            table.timestamp("published_at").nullable();
            table.timestamps();

            table.unique(["public_id"]);
            table.unique(["organization_id", "name"]);
            table.index(["organization_id"]);
            table.index(["dataset_id"]);
        })
        .await?;

    tx.schema()
        .create("layer_versions", |table| {
            table.id();
            table.foreign_id("layer_id").constrained().cascade_on_delete();
            table.integer("version");
            table.jsonb("configuration");
            table.foreign_id("created_by_user_id").nullable().references("users").null_on_delete();
            table.timestamps();

            table.unique(["layer_id", "version"]);
            table.index(["layer_id"]);
        })
        .await
}
