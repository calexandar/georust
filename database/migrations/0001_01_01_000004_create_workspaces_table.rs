use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("workspaces", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("slug");
            table.text("description").nullable();
            table.timestamps();

            table.unique(["organization_id", "slug"]);
        })
        .await
}
