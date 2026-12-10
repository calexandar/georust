use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("audit_logs", |table| {
            table.id();
            table
                .foreign_id("organization_id")
                .nullable()
                .references("organizations")
                .null_on_delete();
            table
                .foreign_id("actor_user_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("action");
            table.string("resource_type");
            table.string("resource_id").nullable();
            table.jsonb("details").default("{}");
            table.ip_address("ip_address").nullable();
            table.timestamps();

            table.index(["organization_id", "created_at"]);
        })
        .await
}
