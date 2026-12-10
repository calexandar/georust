use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("organizations", |table| {
            table.id();
            table.string("name");
            table.string("slug").unique();
            table.jsonb("settings").default("{}");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("organization_members", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table
                .enumeration("role", ["owner", "admin", "member"])
                .default("member");
            table.timestamps();

            table.unique(["organization_id", "user_id"]);
            table.index(["user_id"]);
        })
        .await
}
