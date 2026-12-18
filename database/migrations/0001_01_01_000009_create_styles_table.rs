use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("styles", |table| {
            table.id();
            table.uuid("public_id");
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("name").length(80);
            table.string("title");
            table.text("description").nullable();
            table.jsonb("definition");
            table.integer("version").default(1);
            table.timestamps();

            table.unique(["public_id"]);
            table.unique(["organization_id", "name"]);
            table.index(["organization_id"]);
        })
        .await?;

    tx.schema()
        .create("style_versions", |table| {
            table.id();
            table.foreign_id("style_id").constrained().cascade_on_delete();
            table.integer("version");
            table.jsonb("definition");
            table.foreign_id("created_by_user_id").nullable().references("users").null_on_delete();
            table.timestamps();

            table.unique(["style_id", "version"]);
            table.index(["style_id"]);
        })
        .await?;

    tx.schema()
        .create("layer_style", |table| {
            table.id();
            table.foreign_id("layer_id").constrained().cascade_on_delete();
            table.foreign_id("style_id").constrained().cascade_on_delete();
            table.timestamps();

            table.unique(["layer_id", "style_id"]);
            table.index(["style_id"]);
        })
        .await
}
