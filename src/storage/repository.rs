use crate::storage::models::ContractEvent;
use crate::types::{DecodedEvent, RawEvent};
use anyhow::Result;
use serde_json::Value;
use sqlx::{PgPool, Postgres, QueryBuilder};
use std::time::Duration;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EventFilters {
    pub from_ledger: Option<i64>,
    pub to_ledger: Option<i64>,
    pub event_type: Option<String>,
    pub limit: i64,
    pub offset: i64,
}

pub struct EventRepository {
    pool: PgPool,
}

/// The listener's progress, kept in the single-row `sync_state` table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyncCheckpoint {
    /// Highest ledger the listener has read events up to. A ledger is not
    /// necessarily read completely: `cursor` holds the exact position.
    pub last_ledger: u32,
    /// Opaque `getEvents` paging cursor returned with the last stored batch.
    pub cursor: Option<String>,
}

impl EventRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    pub async fn get_events_by_contract(
        &self,
        contract_id: &str,
        limit: i64,
        offset: i64,
    ) -> Result<Vec<ContractEvent>> {
        let filters = EventFilters {
            limit,
            offset,
            ..EventFilters::default()
        };

        self.get_events_by_contract_filtered(contract_id, &filters)
            .await
    }

    pub async fn get_events_by_contract_filtered(
        &self,
        contract_id: &str,
        filters: &EventFilters,
    ) -> Result<Vec<ContractEvent>> {
        let mut query = QueryBuilder::<Postgres>::new(
            r#"SELECT id, ledger_seq, tx_hash, contract_id, event_type,
                      topics, data, created_at
               FROM contract_events
               WHERE contract_id = "#,
        );
        query.push_bind(contract_id);
        push_event_filters(&mut query, filters);
        query
            .push(" ORDER BY ledger_seq DESC, id DESC LIMIT ")
            .push_bind(filters.limit)
            .push(" OFFSET ")
            .push_bind(filters.offset);

        let events = query
            .build_query_as::<ContractEvent>()
            .fetch_all(&self.pool)
            .await?;
        Ok(events)
    }

    pub async fn count_events_by_contract_filtered(
        &self,
        contract_id: &str,
        filters: &EventFilters,
    ) -> Result<i64> {
        let mut query = QueryBuilder::<Postgres>::new(
            "SELECT COUNT(*) FROM contract_events WHERE contract_id = ",
        );
        query.push_bind(contract_id);
        push_event_filters(&mut query, filters);

        let count = query
            .build_query_scalar::<i64>()
            .fetch_one(&self.pool)
            .await?;
        Ok(count)
    }

    pub async fn get_latest_ledger(&self) -> Result<Option<i64>> {
        let row: Option<i64> = sqlx::query_scalar("SELECT MAX(sequence) FROM ledgers")
            .fetch_one(&self.pool)
            .await?;
        Ok(row)
    }

    /// Checks that the database answers.
    pub async fn ping(&self) -> Result<()> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }

    /// Time since the listener last saved its checkpoint, which it does after
    /// every successful poll. Measured by the database's clock, which also
    /// wrote the timestamp.
    pub async fn checkpoint_age(&self) -> Result<Option<Duration>> {
        let seconds: Option<f64> = sqlx::query_scalar(
            "SELECT EXTRACT(EPOCH FROM NOW() - updated_at)::float8 FROM sync_state WHERE id = 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        Ok(seconds.map(|seconds| Duration::from_secs_f64(seconds.max(0.0))))
    }

    /// Reads the listener checkpoint, if one was ever saved.
    pub async fn load_checkpoint(&self) -> Result<Option<SyncCheckpoint>> {
        let row: Option<(i64, Option<String>)> =
            sqlx::query_as("SELECT last_ledger, cursor FROM sync_state WHERE id = 1")
                .fetch_optional(&self.pool)
                .await?;
        row.map(|(last_ledger, cursor)| {
            Ok(SyncCheckpoint {
                last_ledger: u32::try_from(last_ledger)?,
                cursor,
            })
        })
        .transpose()
    }

    /// Writes a batch of decoded events and their ledger rows in one
    /// transaction. Events already stored (same RPC event id) are skipped, so
    /// replaying a batch is safe. Returns how many events were newly stored.
    pub async fn store_events(&self, events: &[(RawEvent, DecodedEvent)]) -> Result<u64> {
        self.store_batch(events, None).await
    }

    /// Like [`store_events`](Self::store_events), and also saves `checkpoint`
    /// in the same transaction. Either both the events and the new position
    /// are stored or neither is, so a crash can never move the checkpoint past
    /// events that were not written.
    pub async fn store_batch(
        &self,
        events: &[(RawEvent, DecodedEvent)],
        checkpoint: Option<&SyncCheckpoint>,
    ) -> Result<u64> {
        let mut tx = self.pool.begin().await?;
        let mut stored = 0;

        for (raw, decoded) in events {
            let ledger_seq = i64::try_from(raw.ledger_seq)?;

            // getEvents gives no ledger hash, so it stays NULL.
            sqlx::query(
                r#"INSERT INTO ledgers (sequence, timestamp)
                   VALUES ($1, $2::timestamptz)
                   ON CONFLICT (sequence) DO NOTHING"#,
            )
            .bind(ledger_seq)
            .bind(&raw.ledger_closed_at)
            .execute(&mut *tx)
            .await?;

            let (topics, data) = split_topics(&decoded.data);
            stored += sqlx::query(
                r#"INSERT INTO contract_events
                       (event_id, ledger_seq, tx_hash, contract_id, event_type, topics, data)
                   VALUES ($1, $2, $3, $4, $5, $6, $7)
                   ON CONFLICT (event_id) DO NOTHING"#,
            )
            .bind(&raw.event_id)
            .bind(ledger_seq)
            .bind(&raw.tx_hash)
            .bind(&raw.contract_id)
            .bind(&decoded.event_type)
            .bind(topics)
            .bind(data)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        }

        if let Some(checkpoint) = checkpoint {
            sqlx::query(
                r#"INSERT INTO sync_state (id, last_ledger, cursor, updated_at)
                   VALUES (1, $1, $2, NOW())
                   ON CONFLICT (id) DO UPDATE
                   SET last_ledger = EXCLUDED.last_ledger,
                       cursor = EXCLUDED.cursor,
                       updated_at = NOW()"#,
            )
            .bind(i64::from(checkpoint.last_ledger))
            .bind(&checkpoint.cursor)
            .execute(&mut *tx)
            .await?;
        }

        tx.commit().await?;
        Ok(stored)
    }
}

/// The decoder returns `{topics, value}`. Topics go to the `topics` column as
/// a JSON string and the value to `data`, as documented in
/// docs/event-schema.md. Anything else (such as a `decode_error` body with the
/// error and raw payload) is stored whole in `data`.
fn split_topics(data: &Value) -> (Option<String>, &Value) {
    match (data.get("topics"), data.get("value")) {
        (Some(topics), Some(value)) => (Some(topics.to_string()), value),
        _ => (None, data),
    }
}

fn push_event_filters(query: &mut QueryBuilder<Postgres>, filters: &EventFilters) {
    if let Some(from_ledger) = filters.from_ledger {
        query.push(" AND ledger_seq >= ").push_bind(from_ledger);
    }

    if let Some(to_ledger) = filters.to_ledger {
        query.push(" AND ledger_seq <= ").push_bind(to_ledger);
    }

    if let Some(event_type) = filters.event_type.as_deref() {
        query.push(" AND event_type = ").push_bind(event_type);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ingest::decoder::XdrDecoder;

    fn raw(event_id: &str, ledger_seq: u64, payload: &str) -> RawEvent {
        RawEvent {
            event_id: event_id.to_string(),
            ledger_seq,
            ledger_closed_at: "2026-04-17T00:00:00Z".to_string(),
            tx_hash: format!("tx-{event_id}"),
            contract_id: "CCONTRACT1".to_string(),
            xdr_payload: payload.to_string(),
        }
    }

    // Database tests are ignored by default. CI runs them against PostgreSQL;
    // locally, set DATABASE_URL and run `cargo test -- --include-ignored`.
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "needs PostgreSQL: set DATABASE_URL"]
    async fn storing_a_batch_twice_keeps_one_copy_and_stores_decode_errors(pool: PgPool) {
        // Topic: Symbol("transfer"); value: U32(25).
        let transfer = serde_json::json!({
            "id": "0000000120-0000000001",
            "type": "contract",
            "topic": ["AAAADwAAAAh0cmFuc2Zlcg=="],
            "value": "AAAAAwAAABk=",
        })
        .to_string();
        let decoder = XdrDecoder::new();
        let batch: Vec<(RawEvent, DecodedEvent)> = [
            raw("0000000120-0000000001", 120, &transfer),
            raw("0000000121-0000000001", 121, "not-valid-xdr"),
        ]
        .into_iter()
        .map(|r| {
            let decoded = decoder.decode_non_fatal(&r);
            (r, decoded)
        })
        .collect();

        let repo = EventRepository::new(pool.clone());
        assert_eq!(repo.store_events(&batch).await.unwrap(), 2);
        assert_eq!(repo.store_events(&batch).await.unwrap(), 0);

        let rows: Vec<(String, String, Option<String>, Value)> = sqlx::query_as(
            "SELECT event_id, event_type, topics, data FROM contract_events ORDER BY event_id",
        )
        .fetch_all(&pool)
        .await
        .unwrap();
        assert_eq!(rows.len(), 2);

        let (_, event_type, topics, data) = &rows[0];
        assert_eq!(event_type, "transfer");
        assert_eq!(topics.as_deref(), Some(r#"["transfer"]"#));
        assert_eq!(data, &serde_json::json!(25));

        let (_, event_type, topics, data) = &rows[1];
        assert_eq!(event_type, "decode_error");
        assert_eq!(topics, &None);
        assert_eq!(data["raw_payload"], "not-valid-xdr");

        let ledgers: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ledgers WHERE hash IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(ledgers, 2);

        // The API reads what ingestion wrote.
        let filters = EventFilters {
            limit: 10,
            ..Default::default()
        };
        let events = repo
            .get_events_by_contract_filtered("CCONTRACT1", &filters)
            .await
            .unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(repo.get_latest_ledger().await.unwrap(), Some(121));
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "needs PostgreSQL: set DATABASE_URL"]
    async fn checkpoint_age_is_the_time_since_the_last_save(pool: PgPool) {
        let repo = EventRepository::new(pool.clone());
        repo.ping().await.unwrap();
        assert_eq!(repo.checkpoint_age().await.unwrap(), None);

        let checkpoint = SyncCheckpoint {
            last_ledger: 120,
            cursor: None,
        };
        repo.store_batch(&[], Some(&checkpoint)).await.unwrap();
        let age = repo.checkpoint_age().await.unwrap().unwrap();
        assert!(age < Duration::from_secs(60), "{age:?}");

        sqlx::query("UPDATE sync_state SET updated_at = NOW() - INTERVAL '10 minutes'")
            .execute(&pool)
            .await
            .unwrap();
        let age = repo.checkpoint_age().await.unwrap().unwrap();
        assert!(age >= Duration::from_secs(600), "{age:?}");
    }
}
