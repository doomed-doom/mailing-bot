use std::future::Future;

use anyhow::{Context, Result, ensure};
use serde::Serialize;
use tokio_postgres::Client;

const PAGE_SIZE: usize = 50;

pub(crate) async fn record(
    db: &Client,
    profile: &[u8],
    chat: i64,
    scheduled: bool,
    send: impl Future<Output = Result<i32>>,
) -> Result<i32> {
    let id: i64 = db
        .query_one(
            include_str!("../sql/workers/begin_delivery.sql"),
            &[&profile, &chat, &scheduled],
        )
        .await
        .context("Не удалось открыть запись журнала. Сообщение не отправлено.")?
        .get(0);
    let result = send.await;
    let message_id = result.as_ref().ok().copied();
    let error = result.as_ref().err().map(ToString::to_string);
    let warning = "Не удалось записать результат отправки. Проверь чат перед повтором.";
    let changed = db
        .execute(
            include_str!("../sql/workers/finish_delivery.sql"),
            &[&id, &message_id, &error],
        )
        .await
        .context(warning)?;
    ensure!(changed == 1, warning);
    result
}

#[derive(Serialize)]
pub(crate) struct Page {
    entries: Vec<Entry>,
    next_before: Option<String>,
}

#[derive(Serialize)]
struct Entry {
    id: String,
    chat_id: String,
    scheduled: bool,
    started_at_ms: i64,
    message_id: Option<i32>,
    error: Option<String>,
}

pub(crate) async fn list(db: &Client, profile: &[u8], before: Option<i64>) -> Result<Page> {
    let rows = db
        .query(
            include_str!("../sql/workers/delivery_logs.sql"),
            &[&profile, &before.unwrap_or(i64::MAX)],
        )
        .await?;
    let entries: Vec<_> = rows
        .iter()
        .take(PAGE_SIZE)
        .map(|row| Entry {
            id: row.get::<_, i64>(0).to_string(),
            chat_id: row.get::<_, i64>(1).to_string(),
            scheduled: row.get(2),
            started_at_ms: row.get(3),
            message_id: row.get(4),
            error: row.get(5),
        })
        .collect();
    let next_before = (rows.len() > PAGE_SIZE).then(|| entries[PAGE_SIZE - 1].id.clone());
    Ok(Page {
        entries,
        next_before,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    #[ignore = "requires PostgreSQL and DATABASE_URL"]
    async fn logs_each_outcome_and_pages_by_worker() -> Result<()> {
        let url = crate::RuntimeConfig::required_env("DATABASE_URL")?;
        let mut db = crate::connect_db(&url).await?;
        crate::migrate(&mut db).await?;
        db.batch_execute(include_str!("../sql/tests/temp_delivery_logs.sql"))
            .await?;

        record(&db, b"other", 8, true, async { Ok(1) }).await?;
        assert_eq!(
            record(&db, b"worker", 42, false, async {
                let page = list(&db, b"worker", None).await?;
                assert_eq!(page.entries.len(), 1);
                let pending = &page.entries[0];
                assert!(pending.message_id.is_none() && pending.error.is_none());
                Ok(17)
            })
            .await?,
            17
        );
        assert!(
            record(&db, b"worker", 42, true, async {
                anyhow::bail!("Telegram error")
            })
            .await
            .is_err()
        );
        let page = list(&db, b"worker", None).await?;
        assert_eq!(page.entries[0].error.as_deref(), Some("Telegram error"));
        assert!(page.entries[0].scheduled);
        assert_eq!(page.entries[1].message_id, Some(17));
        assert!(!page.entries[1].scheduled);
        for _ in 0..PAGE_SIZE {
            record(&db, b"worker", 42, true, async { Ok(18) }).await?;
        }
        let page = list(&db, b"worker", None).await?;
        assert_eq!(page.entries.len(), PAGE_SIZE);
        let older = list(&db, b"worker", Some(page.next_before.unwrap().parse()?)).await?;
        assert_eq!(older.entries.len(), 2);
        assert_eq!(older.entries[1].message_id, Some(17));
        assert!(older.next_before.is_none());
        Ok(())
    }
}
