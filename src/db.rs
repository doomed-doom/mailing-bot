use anyhow::{Context, Result};
use tokio_postgres::{Client, NoTls};

refinery::embed_migrations!();

pub async fn connect_db(database_url: &str) -> Result<Client> {
    let (db, connection) = tokio_postgres::connect(database_url, NoTls)
        .await
        .context("connecting to PostgreSQL")?;
    tokio::spawn(connection);
    Ok(db)
}

pub async fn migrate(db: &mut Client) -> Result<()> {
    const LOCK: i64 = 0x6d61696c626f7400;
    db.query_one(include_str!("../sql/migration_lock.sql"), &[&LOCK])
        .await
        .context("locking PostgreSQL migrations")?;
    let result = migrations::runner().run_async(db).await;
    let unlock = db
        .query_one(include_str!("../sql/migration_unlock.sql"), &[&LOCK])
        .await;
    result.context("applying PostgreSQL migrations")?;
    unlock.context("unlocking PostgreSQL migrations")?;
    Ok(())
}
