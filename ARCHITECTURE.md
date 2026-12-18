# Architecture

Soroban SQL Sync is one Rust binary that does two jobs: it pulls contract events from a Soroban RPC endpoint into PostgreSQL, and it serves those events over a small REST API. This document explains how the pieces fit, what works today and which open issues change what. For setup and the API reference, see the [README](./README.md).

## Overview

```mermaid
flowchart LR
    RPC[Soroban RPC<br/>getEvents] -->|Event| L[ingest::listener<br/>EventListener]
    L -->|RawEvent| D[ingest::decoder<br/>XdrDecoder]
    D -->|DecodedEvent| W[storage::repository<br/>store_events]
    W --> PG[(PostgreSQL)]
    L -->|checkpoint| PG
    PG --> R[storage::repository<br/>EventRepository]
    R -->|EventStore trait| A[api::handlers<br/>Axum router]
    A --> C[HTTP clients<br/>curl, dashboard]
```

Ingestion runs left to right; reads run from PostgreSQL to the API. The two halves share only the database, so either can change without touching the other.

## Current state

The pipeline runs end to end: the binary runs migrations, then the listener and the API together. The listener fetches, decodes and stores events, then checkpoints, and the API serves what was stored.

| Piece | State | Issue that finishes it |
|---|---|---|
| Schema and migrations | Done | |
| RPC listener | Started by `main.rs`; stops cleanly on SIGINT and SIGTERM | |
| XDR decoder | Called on every batch; newer address types fail to decode | #32 |
| Writing events to PostgreSQL | Done, idempotent on the RPC event id | |
| Checkpointing | Done, in its own `sync_state` table | |
| REST API | Done | |

## Modules

| Path | What it does |
|---|---|
| `src/main.rs` | Loads `.env`, reads config, opens a connection pool (10 connections), runs migrations, then runs the listener and the API until SIGINT or SIGTERM. Exits non-zero if either fails |
| `src/config.rs` | `Config::from_env`: `DATABASE_URL`, `SOROBAN_RPC_URL`, `CONTRACT_IDS`, `API_ADDR`, `GALEXIE_DIR`, `CORS_ALLOWED_ORIGINS`. The `Debug` output redacts the database URL |
| `src/types.rs` | Types shared between modules: `RawEvent`, `DecodedEvent`, and the API response shapes |
| `src/ingest/listener.rs` | `EventListener`: polls `getEvents`, filters to the configured contracts, saves a checkpoint, retries with exponential backoff |
| `src/ingest/decoder.rs` | `XdrDecoder`: turns a `RawEvent`'s base64 XDR into JSON. `scval_to_json` maps each `ScVal` type |
| `src/storage/models.rs` | Row structs for the three tables |
| `src/storage/repository.rs` | `EventRepository`: `store_events` for ingestion, and the read queries the API uses, with filters built by `QueryBuilder` |
| `src/api/handlers.rs` | Router, `/health`, `/events/{contract_id}`, query validation, CORS, panic and correlation-id middleware |
| `src/api/errors.rs` | `ApiError` and its JSON error body |
| `contracts/event-emitter/` | Sample Soroban contract that emits the documented events. Its own `cdylib` crate in the Cargo workspace, so the indexer does not compile it. Build and deploy steps are in [docs/event-schema.md](./docs/event-schema.md#fixture-contract) |
| `migrations/` | sqlx migrations, applied at startup. Never edit a merged migration; add a new one |
| `Dockerfile`, `docker-compose.yml` | Multi-stage image that runs as a non-root user, and a local setup with PostgreSQL 17 |
| `scripts/ci-local.sh` | Runs the same checks as CI |

## Ingestion path

1. **Poll.** `EventListener::run` loops `poll_once` every 5 seconds, or straight away while pages come back full. Each request asks for up to 100 contract events for the configured contract IDs. Only the first request after a start uses `startLedger` (`resolve_start`): the saved cursor if its ledger is still inside the RPC's `[oldestLedger, latestLedger]` (from `getHealth`), otherwise the checkpoint ledger, or the latest ledger without a checkpoint, always clamped to that range. A checkpoint older than the retention window logs a warning naming the skipped ledgers and resumes from `oldestLedger`. Every later request pages with the `cursor` the previous response returned. After a failed poll the position is checked against the range again before it is reused.
2. **Filter.** `filter_watched_events` keeps events whose contract is in `CONTRACT_IDS` and wraps each one as a `RawEvent`. Its `xdr_payload` is a JSON envelope `{id, type, topic, value}` where `topic` and `value` are base64 XDR `ScVal`s.
3. **Checkpoint.** The response's `cursor` and the ledger it points into are saved to the single-row `sync_state` table in the same transaction as the batch (step 6). On restart the listener continues from that cursor, so a ledger with more events than one page is neither skipped nor read twice.
4. **Decode.** `XdrDecoder::decode` accepts the JSON envelope, a base64 `ContractEvent`, or a bare `ScVal`. The output is `{topics, value}` as JSON. `event_type` is the first topic if it is a string (usually the event's symbol name, such as `transfer`), otherwise `contract_event`.
5. **Failures.** RPC errors back off exponentially from 1 to 30 seconds and the loop continues. `decode_non_fatal` never fails: an event it cannot decode becomes `event_type = "decode_error"` with the error and the raw payload, so one bad event cannot stop ingestion.
6. **Write.** `EventRepository::store_batch` writes the batch and the checkpoint in one transaction: a `ledgers` row per ledger (sequence and close time; `getEvents` gives no hash, so it stays null), then each event keyed by its RPC event id with `ON CONFLICT DO NOTHING`. Topics go to `topics` as a JSON array and the value to `data`. If the write fails, the checkpoint is not saved and the batch is fetched again; events already stored are skipped.

How values are encoded (128-bit integers as decimal strings, bytes as hex, addresses as strkeys) is specified in [docs/event-schema.md](./docs/event-schema.md).

## Read path

`create_router` wraps an `EventRepository` in the `EventStore` trait. Handlers only see the trait, so route tests run against an in-memory `FakeStore` without a database.

`GET /events/{contract_id}` validates the query first (`page` at least 1, `page_size` 1 to 500, `from_ledger` not above `to_ledger`, no offset overflow), then runs a filtered select and a matching count. Every response carries an `x-correlation-id` header, taken from the request or generated, and errors use one JSON shape: `{error, code}`.

`GET /health` runs `SELECT 1` with a 2 second timeout and answers 503 if it fails. Ingestion is `stopped` when the listener is not running in this process (`ListenerStatus`), `stalled` when `sync_state.updated_at` is more than 60 seconds old, and otherwise `running`.

### Backfill and live ingestion

The `backfill` command reads Galexie ledger-close metadata, extracts events for
the configured contracts, and sends them through the same `EventRepository`
insert path as RPC ingestion. Event IDs are deterministic for their
ledger/transaction/operation/event position, and the database conflict rule
makes replaying a range idempotent. Backfill does not update `sync_state`, so it
cannot move or overwrite the live listener checkpoint.

## Database

Defined in `migrations/`; documented in [migrations/README.md](./migrations/README.md).

- `ledgers`: one row per ledger that has stored events, unique on `sequence`. `hash` is null for rows written by ingestion.
- `contract_events`: one row per event, unique on the RPC `event_id`, with decoded `data` as `JSONB`. It references `ledgers(sequence)`, so a ledger row must exist before its events are written. Indexed on contract, ledger, type and creation time.
- `transaction_meta`: reserved for per-transaction data; nothing writes to it yet.
- `sync_state`: the listener's checkpoint, one row: the RPC paging `cursor` and the `last_ledger` it points into.

## Design decisions

- **One binary, one database.** The goal is a self-hosted indexer with as little setup as possible: no queue, no cache, no second service.
- **Decode failures are data, not errors.** Losing a whole batch to one unexpected `ScVal` is worse than storing a `decode_error` row that can be reprocessed later.
- **Store JSON, not columns per event type.** Contracts define their own events, so the schema cannot know their fields. `JSONB` keeps them queryable with plain SQL.
- **The API depends on a trait, not on sqlx.** This keeps route tests fast and database-free.

## Known problems

All of these have open issues; the ones marked P0 block a working pipeline.

- More than 5 contract IDs makes every poll fail (#33).
- XDR types come from `soroban-sdk` 22, which cannot decode newer address types (#32, P0).
- Events older than the RPC's retention window (about 7 days) cannot be indexed (#40).

## Where to start

Several issues build on each other. Each one's first line says what it depends on.

- **Decoder:** #70 and #71 (under #32), then #17 and #19.
- **Dashboard (#37):** #72 first, then #73 and #75, then #74.
- **Backfill (#40):** #76, #77, #78 and #79, in that order.
- **API and docs:** #39, #45 and #46 are independent.
- **First contribution:** issues labelled `good first issue` need no knowledge of the ingestion code.
