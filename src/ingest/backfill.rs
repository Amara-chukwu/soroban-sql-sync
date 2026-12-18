//! Extraction of contract events from Galexie ledger-close metadata.

use crate::{
    config::Config, ingest::galexie::GalexieStore, storage::EventRepository, types::RawEvent,
};
use anyhow::{anyhow, Context, Result};
use std::{collections::BTreeSet, path::PathBuf};
use stellar_xdr::{
    ContractEvent, ContractEventBody, LedgerCloseMeta, Limits, TransactionMeta, WriteXdr,
};

/// Event id in the format Soroban RPC's `getEvents` uses: `<TOID>-<event index>`.
///
/// The TOID packs the ledger sequence, the 1-based transaction application
/// order and the 0-based operation index (#94). The event index is 0-based
/// within its (transaction, operation) group.
pub fn event_id(ledger_seq: u32, tx_order: u32, op_index: u32, event_index: u32) -> String {
    let toid = (u64::from(ledger_seq) << 32) | (u64::from(tx_order) << 12) | u64::from(op_index);
    format!("{toid:019}-{event_index:010}")
}

/// Extracts contract events from a decoded ledger-close metadata record.
///
/// Event ids follow RPC (see [`event_id`]), so replaying a range the live
/// listener already indexed deduplicates against the unique `event_id` key.
pub fn extract_events(
    meta: &LedgerCloseMeta,
    ledger_seq: u32,
    ledger_closed_at: &str,
    contracts: &[String],
) -> Result<Vec<RawEvent>> {
    let mut events = Vec::new();
    match meta {
        LedgerCloseMeta::V0(m) => extract_transactions(
            m.tx_processing.iter(),
            |transaction| &transaction.tx_apply_processing,
            |transaction| transaction.result.transaction_hash.to_string(),
            ledger_seq,
            ledger_closed_at,
            contracts,
            &mut events,
        )?,
        LedgerCloseMeta::V1(m) => extract_transactions(
            m.tx_processing.iter(),
            |transaction| &transaction.tx_apply_processing,
            |transaction| transaction.result.transaction_hash.to_string(),
            ledger_seq,
            ledger_closed_at,
            contracts,
            &mut events,
        )?,
        LedgerCloseMeta::V2(m) => extract_transactions(
            m.tx_processing.iter(),
            |transaction| &transaction.tx_apply_processing,
            |transaction| transaction.result.transaction_hash.to_string(),
            ledger_seq,
            ledger_closed_at,
            contracts,
            &mut events,
        )?,
    }
    Ok(events)
}

/// The number in `TransactionMeta::V<n>`.
fn meta_version(meta: &TransactionMeta) -> u32 {
    match meta {
        TransactionMeta::V0(_) => 0,
        TransactionMeta::V1(_) => 1,
        TransactionMeta::V2(_) => 2,
        TransactionMeta::V3(_) => 3,
        TransactionMeta::V4(_) => 4,
    }
}

fn extract_transactions<'a, T, I, F, H>(
    transactions: I,
    tx_meta: F,
    tx_hash: H,
    ledger_seq: u32,
    ledger_closed_at: &str,
    contracts: &[String],
    output: &mut Vec<RawEvent>,
) -> Result<()>
where
    T: 'a,
    I: Iterator<Item = &'a T>,
    F: Fn(&'a T) -> &'a TransactionMeta,
    H: Fn(&'a T) -> String,
{
    let mut skipped_versions = BTreeSet::new();
    for (index, transaction) in transactions.enumerate() {
        // RPC numbers transactions by application order, starting at 1.
        let tx_order = u32::try_from(index + 1).context("transaction count exceeds u32")?;
        let meta = tx_meta(transaction);

        // Each group is (operation index, events). V4 keeps events per operation.
        // V3 has one transaction-level list, which is treated as operation 0.
        let groups: Vec<(u32, Vec<&ContractEvent>)> = match meta {
            TransactionMeta::V4(m) => m
                .operations
                .iter()
                .enumerate()
                .map(|(op_index, op)| {
                    let events: Vec<&ContractEvent> = op.events.iter().collect();
                    (op_index as u32, events)
                })
                .collect(),
            TransactionMeta::V3(m) => {
                let events: Vec<&ContractEvent> = m
                    .soroban_meta
                    .as_ref()
                    .map(|soroban| soroban.events.iter().collect::<Vec<_>>())
                    .unwrap_or_default();
                vec![(0, events)]
            }
            other => {
                skipped_versions.insert(meta_version(other));
                continue;
            }
        };

        for (op_index, events) in groups {
            // Counts every event in the group, including ones without a
            // contract id, so the index matches RPC's position numbering.
            for (event_index, event) in events.into_iter().enumerate() {
                let Some(contract_id) = event.contract_id.as_ref().map(ToString::to_string) else {
                    continue;
                };
                if !contracts
                    .iter()
                    .any(|configured| configured == &contract_id)
                {
                    continue;
                }
                let ContractEventBody::V0(body) = &event.body;
                let topics: Vec<String> = body
                    .topics
                    .iter()
                    .map(|topic| topic.to_xdr_base64(Limits::none()))
                    .collect::<std::result::Result<_, _>>()?;
                let value = body.data.to_xdr_base64(Limits::none())?;
                output.push(RawEvent {
                    event_id: event_id(ledger_seq, tx_order, op_index, event_index as u32),
                    ledger_seq: u64::from(ledger_seq),
                    ledger_closed_at: ledger_closed_at.to_string(),
                    tx_hash: tx_hash(transaction),
                    contract_id,
                    xdr_payload: serde_json::json!({ "topic": topics, "value": value }).to_string(),
                });
            }
        }
    }

    if !skipped_versions.is_empty() {
        // Pre-protocol-20 transactions have no Soroban events, so this is
        // expected for old ledgers. Logged so nothing is dropped silently.
        tracing::warn!(
            ledger_seq,
            versions = ?skipped_versions,
            "skipped transactions whose TransactionMeta version has no contract events"
        );
    }
    Ok(())
}

/// The ledger close time as RFC 3339 (`2025-01-01T00:00:00Z`), the format RPC uses.
pub fn ledger_closed_at(meta: &LedgerCloseMeta) -> Result<String> {
    let close_time = match meta {
        LedgerCloseMeta::V0(m) => m.ledger_header.header.scp_value.close_time.0,
        LedgerCloseMeta::V1(m) => m.ledger_header.header.scp_value.close_time.0,
        LedgerCloseMeta::V2(m) => m.ledger_header.header.scp_value.close_time.0,
    };
    let secs = i64::try_from(close_time).context("ledger close time out of range")?;
    let at = chrono::DateTime::from_timestamp(secs, 0)
        .ok_or_else(|| anyhow!("invalid ledger close time {close_time}"))?;
    Ok(at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

/// Replays a range of Galexie ledger-close metadata through the normal event repository.
/// This deliberately does not update the live listener checkpoint.
pub async fn run(args: &[String]) -> Result<()> {
    let (from, to) = parse_range(args)?;
    let dir = std::env::var_os("GALEXIE_DIR")
        .map(PathBuf::from)
        .ok_or_else(|| anyhow!("GALEXIE_DIR environment variable not set"))?;
    let config = Config::from_env()?;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;

    let repository = EventRepository::new(pool);
    let decoder = super::decoder::XdrDecoder::new();
    let ledgers = GalexieStore::new(dir).read_range(from, to)?;

    let found: BTreeSet<u32> = ledgers.iter().map(|(ledger, _)| *ledger).collect();
    for ledger in (from..=to).filter(|ledger| !found.contains(ledger)) {
        tracing::warn!(
            ledger,
            "no ledger metadata in the Galexie store for this ledger"
        );
    }

    for (ledger, meta) in ledgers {
        let closed_at = ledger_closed_at(&meta)?;
        let raw_events = extract_events(&meta, ledger, &closed_at, &config.contract_ids)?;
        let batch = raw_events
            .iter()
            .map(|raw| (raw.clone(), decoder.decode_non_fatal(raw)))
            .collect::<Vec<_>>();
        let stored = repository.store_events(&batch).await?;
        tracing::info!(
            ledger,
            events = raw_events.len(),
            stored,
            "backfilled ledger"
        );
    }
    Ok(())
}

fn parse_range(args: &[String]) -> Result<(u32, u32)> {
    let value = |name: &str| -> Result<u32> {
        let index = args
            .iter()
            .position(|arg| arg == name)
            .ok_or_else(|| anyhow!("missing {name}"))?;
        args.get(index + 1)
            .ok_or_else(|| anyhow!("missing value for {name}"))?
            .parse()
            .with_context(|| format!("{name} must be a ledger number"))
    };
    let from = value("--from")?;
    let to = value("--to")?;
    if from > to {
        return Err(anyhow!("--from must be less than or equal to --to"));
    }
    Ok((from, to))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn event_ids_use_the_rpc_toid_layout() {
        // ledger 1500, transaction order 3, operation 0: (1500 << 32) | (3 << 12).
        assert_eq!(event_id(1500, 3, 0, 1), "0000006442450956288-0000000001");
    }

    #[test]
    fn event_index_is_zero_based() {
        assert_eq!(event_id(1500, 3, 0, 0), "0000006442450956288-0000000000");
    }

    #[test]
    fn parses_backfill_range() {
        let args = vec!["--from".into(), "10".into(), "--to".into(), "12".into()];
        assert_eq!(parse_range(&args).unwrap(), (10, 12));
    }
}
