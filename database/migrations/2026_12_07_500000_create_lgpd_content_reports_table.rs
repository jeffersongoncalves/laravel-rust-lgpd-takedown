use laravel::db::AnyTransaction;

pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("lgpd_content_reports", |table| {
            table.id();
            table.string("content_type");
            table.string("content_id");
            table.string("reporter_type").nullable();
            table.string("reporter_id").nullable();
            table.string("reporter_name");
            table.string("reporter_email").index();
            table.string("reporter_role").length(20);
            table.string("category").length(30);
            table.text("description").nullable();
            table.boolean("reporter_flagged").default(false);
            table.string("status").length(10).default("open");
            table.text("decision").nullable();
            table.boolean("automated").default(false);
            table.timestamp("decided_at").nullable();
            table.timestamp("authority_reported_at").nullable();
            table.string("authority_protocol").nullable();
            table.timestamp("retain_until").nullable();
            table.timestamp("author_notified_at").nullable();
            table.timestamp("appeal_until").nullable();
            table.text("appeal").nullable();
            table.timestamp("appealed_at").nullable();
            table.text("appeal_decision").nullable();
            table.timestamp("appeal_decided_at").nullable();
            table.timestamp("restored_at").nullable();
            table.timestamp("created_at");
            table.timestamp("updated_at");
            table.index(["content_type", "content_id"]);
        })
        .await
}
