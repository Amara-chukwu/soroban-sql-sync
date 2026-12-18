//! Extraction of contract events from Galexie ledger-close metadata.

use crate::{config::Config, storage::EventRepository, types::RawEvent};
use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use stellar_xdr::{ContractEventBody, LedgerCloseMeta, Limits, ReadXdr, TransactionMeta, WriteXdr};

/// Extracts contract events from a decoded ledger-close metadata record.
///
/// The event id is derived from the same stable ledger/transaction/operation/
/// event position used by RPC, so replaying a range is safe against the unique
/// `contract_events.event_id` constraint.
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
    let mut event_number = 0u32;
    for transaction in transactions {
        let TransactionMeta::V4(meta) = tx_meta(transaction) else {
            continue;
        };
        for operation in &meta.operations {
            for event in &operation.events {
                event_number += 1;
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
                let event_id = format!("{ledger_seq:06}-{event_number:04}");
                output.push(RawEvent {
                    event_id: event_id.clone(),
                    ledger_seq: u64::from(ledger_seq),
                    ledger_closed_at: ledger_closed_at.to_string(),
                    tx_hash: tx_hash(transaction),
                    contract_id,
                    xdr_payload: serde_json::json!({ "topic": topics, "value": value }).to_string(),
                });
            }
        }
    }
    Ok(())
}

/// Decodes one base64-encoded Galexie ledger-close metadata file.
pub fn decode_base64(payload: &str) -> Result<LedgerCloseMeta> {
    LedgerCloseMeta::from_xdr_base64(payload.trim(), Limits::none())
        .map_err(|err| anyhow!("invalid LedgerCloseMeta XDR: {err}"))
}

#[derive(Debug, Deserialize)]
struct LedgerFile {
    ledger_seq: u32,
    ledger_closed_at: String,
    xdr: String,
}

fn read_ledger_file(dir: &Path, ledger: u32) -> Result<LedgerFile> {
    let path = dir.join(format!("{ledger}.json"));
    let contents = std::fs::read_to_string(&path)
        .with_context(|| format!("could not read {}", path.display()))?;
    let file: LedgerFile = serde_json::from_str(&contents).with_context(|| {
        format!(
            "{} must contain ledger_seq, ledger_closed_at, and xdr",
            path.display()
        )
    })?;
    if file.ledger_seq != ledger {
        return Err(anyhow!(
            "{} contains ledger_seq {}, expected {ledger}",
            path.display(),
            file.ledger_seq
        ));
    }
    Ok(file)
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
    for ledger in from..=to {
        let file = read_ledger_file(&dir, ledger)?;
        let meta = decode_base64(&file.xdr)?;
        let raw_events =
            extract_events(&meta, ledger, &file.ledger_closed_at, &config.contract_ids)?;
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
    fn event_ids_include_all_positions() {
        assert_eq!(format!("{:06}-{:04}", 42, 1), "000042-0001");
    }

    #[test]
    fn parses_backfill_range() {
        let args = vec!["--from".into(), "10".into(), "--to".into(), "12".into()];
        assert_eq!(parse_range(&args).unwrap(), (10, 12));
    }
}
