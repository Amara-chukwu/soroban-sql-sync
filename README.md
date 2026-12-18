# Soroban SQL Sync

[![CI](https://github.com/ExcelDsigN-tech/soroban-sql-sync/actions/workflows/ci.yml/badge.svg)](https://github.com/ExcelDsigN-tech/soroban-sql-sync/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-green.svg)](./LICENSE)

A small, self-hosted Soroban event indexer written in Rust.
Point it at a Soroban RPC endpoint and a list of contract IDs, and it writes those contracts' events into your own PostgreSQL database, where you can query them with plain SQL.

> **Status: early development.** The pipeline runs end to end: the listener reads events from the RPC, decodes them, stores them in PostgreSQL without duplicates, and the REST API serves them.
> Known gap: events with newer address types are stored as `decode_error` until the XDR upgrade ([#32](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/32)). See [ROADMAP.md](./ROADMAP.md).

## Why

Soroban RPC only keeps recent history. The public testnet RPC, for example, retains 120,960 ledgers (about 7 days), and `getEvents` cannot return anything older.
A dApp that needs event history, analytics or a dashboard has to store events itself as they happen.

Soroban SQL Sync aims to do that one job with as little setup as possible:

- **Self-hosted.** Runs next to your own Postgres. No hosted service, no API keys beyond your RPC provider.
- **Plain SQL.** Events land in ordinary tables (`ledgers`, `contract_events`, `transaction_meta`), so any SQL client, BI tool or backend can read them.
- **Configured by environment.** A database URL, an RPC URL and a list of contract IDs.

### When to use something else

| You want | Consider |
|----------|----------|
| A managed, hosted indexer | [Mercury](https://mercurydata.app), [SubQuery](https://subquery.network) |
| Full network history for analytics | SDF's [Hubble](https://developers.stellar.org/docs/data/analytics/hubble) dataset |
| Custom pipelines over full ledger history | SDF's [Composable Data Platform](https://developers.stellar.org/docs/data/indexers/build-your-own/ingest-sdk) |
| Your own contracts' events in your own Postgres, starting now | This project |

Soroban SQL Sync indexes from the moment it starts. Older events can be replayed
from Galexie ledger-close metadata with the backfill command below.

## Backfilling retained ledger data

Backfill reads ledger-close metadata straight from a
[Galexie](https://developers.stellar.org/docs/data/indexers/build-your-own/galexie)
data store, in the [SEP-54](https://github.com/stellar/stellar-protocol/blob/master/ecosystem/sep-0054.md)
layout Galexie writes. No conversion step is needed.

### Where to point `GALEXIE_DIR`

Set `GALEXIE_DIR` to the root of the store: the directory Galexie was
configured to export into, which holds `.config.json` and the partition
directories. Backfill reads from the local filesystem, so copy a store kept in
GCS or S3 down first, for example:

```bash
gcloud storage rsync --recursive gs://my-bucket/ledgers /data/galexie
# or
aws s3 sync s3://my-bucket/ledgers /data/galexie
```

Only the partitions covering the range you want to replay need to be present.

### Expected layout

```text
/data/galexie/                         <- GALEXIE_DIR
├── .config.json                       <- store manifest written by Galexie
├── FFFFFFFF--0-63999/                 <- partition: ledgers 0 to 63999
│   ├── FFFFFFFF--0.xdr.zst
│   ├── FFFFFFFE--1.xdr.zst
│   └── ...
└── FFF929FF--448000-511999/           <- partition: ledgers 448000 to 511999
    ├── FFF85EDF--500000.xdr.zst       <- ledger 500000
    └── ...
```

- Each partition directory and file name starts with `0xFFFFFFFF` minus its
  first ledger, as 8 uppercase hex digits, so newer ledgers sort first. The
  decimal ledger range follows the `--`.
- Each `.xdr.zst` file is a zstd-compressed XDR `LedgerCloseMetaBatch`. When
  Galexie is set to write more than one ledger per file, the file name carries
  the batch range, as in `FFF85EDF--500000-500063.xdr.zst`.
- The ledgers per file and files per partition are whatever the Galexie export
  used; backfill does not require particular values.

### Running it

With the same `DATABASE_URL` and `CONTRACT_IDS` used by the service, run:

```bash
GALEXIE_DIR=/data/galexie cargo run -- backfill --from 500000 --to 500100
```

`--from` and `--to` are inclusive ledger sequence numbers.

Backfill uses the same `EventRepository::store_events` path as live ingestion,
so repeating a range is safe: existing event IDs are ignored. It never writes
`sync_state`, allowing the live listener to continue from its own checkpoint.

## Stack

- Rust with the [Tokio](https://tokio.rs) async runtime
- [sqlx](https://github.com/transact-rs/sqlx) for PostgreSQL access and migrations
- [axum](https://github.com/tokio-rs/axum) for the REST API

## Docker quickstart

With Docker and Docker Compose, you need neither Rust nor PostgreSQL:

```bash
git clone https://github.com/ExcelDsigN-tech/soroban-sql-sync.git
cd soroban-sql-sync

cp .env.example .env
# Edit .env: set CONTRACT_IDS to your contracts

docker compose up --build
curl http://127.0.0.1:3000/health
```

This starts PostgreSQL 17 and the indexer, which applies the migrations. The first build compiles every dependency and takes several minutes.

The app reads `.env`, except for `DATABASE_URL` and `API_ADDR`, which Compose sets itself. Compose also reads these optional settings from `.env`:

| Variable | Default | Description |
|----------|---------|-------------|
| `API_PORT` | `3000` | Port on your machine for the REST API |
| `POSTGRES_PORT` | `5432` | Port on your machine for PostgreSQL; change it if 5432 is taken |
| `POSTGRES_PASSWORD` | `password` | Database password. Use only letters and digits, because it becomes part of a URL. It is applied when the database volume is first created |

Both ports are only reachable from your machine. `docker compose down` stops everything and keeps the data; `docker compose down --volumes` also deletes the database.

## Getting started

### Prerequisites

- Rust (latest stable)
- PostgreSQL 14+
- A Soroban RPC endpoint. `.env.example` uses SDF's public testnet RPC. For mainnet, pick a
  [provider](https://developers.stellar.org/docs/data/apis/rpc/providers).

### Setup

```bash
git clone https://github.com/ExcelDsigN-tech/soroban-sql-sync.git
cd soroban-sql-sync

cp .env.example .env
# Edit .env: DATABASE_URL, SOROBAN_RPC_URL, CONTRACT_IDS

createdb soroban_sql_sync
cargo run
```

`cargo run` connects to the database and applies the migrations in [`migrations/`](./migrations) automatically. To manage migrations by hand, install `sqlx-cli`:

```bash
cargo install sqlx-cli --no-default-features --features rustls,postgres
sqlx migrate run
```

The schema is documented in [migrations/README.md](./migrations/README.md).

### Configuration

Every setting is read from the environment by `src/config.rs`. [`.env.example`](./.env.example) is a ready-to-copy template; the table below says which values are required and what each one has to look like.

| Variable | Required | Default | Format | Example |
|----------|----------|---------|--------|---------|
| `DATABASE_URL` | Yes | — | PostgreSQL connection URL | `postgres://postgres:password@localhost:5432/soroban_sql_sync` |
| `SOROBAN_RPC_URL` | Yes | — | Soroban RPC endpoint URL | `https://soroban-testnet.stellar.org` |
| `CONTRACT_IDS` | Yes | — | Comma-separated contract IDs; whitespace is trimmed and empty entries are dropped | `CA123456789ABCDEF,CA987654321FEDCBA` |
| `API_ADDR` | No | `127.0.0.1:3000` | Socket address, `host:port` | `0.0.0.0:3000` |
| `CORS_ALLOWED_ORIGINS` | No | empty (no CORS headers) | Comma-separated browser origins, each `scheme://host[:port]` without a path, trailing slash or wildcard | `http://localhost:5173,https://dashboard.example.com` |
| `GALEXIE_DIR` | No | — | Root of a SEP-54 Galexie store (`.xdr.zst` files) | `/data/ledger-meta-store/data` |
| `RUST_LOG` | No | — | `tracing` filter level | `info` |

A missing `DATABASE_URL`, `SOROBAN_RPC_URL` or `CONTRACT_IDS` stops start-up with an error that names the variable, and `CONTRACT_IDS` must contain at least one ID; a list of only commas is rejected. `API_ADDR` must parse as a socket address and every entry in `CORS_ALLOWED_ORIGINS` must be an origin, or start-up fails.

`RUST_LOG` is listed for completeness: it is present in `.env.example`, but it has no effect until [#34](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/34) is fixed.

### Checks

Run the same checks CI runs:

```bash
./scripts/ci-local.sh all    # check, fmt, clippy, test
./scripts/ci-local.sh full   # all + migrations (needs PostgreSQL and sqlx-cli)
./scripts/ci-local.sh fix    # apply cargo fmt and clippy fixes
```

## REST API

`cargo run` runs migrations, then starts two tasks in one process:

- the **event listener**, which polls `SOROBAN_RPC_URL` every 5 seconds for events from `CONTRACT_IDS` and saves its progress in the `sync_state` table, so a restart resumes where it stopped;
- the **REST API**, an Axum server on `API_ADDR` (`127.0.0.1:3000` by default).

SIGINT (Ctrl+C) and SIGTERM (what Docker and Kubernetes send) stop both cleanly. If either task fails, the process logs the error and exits with a non-zero code.

The machine-readable description of both routes is in [`docs/openapi.yaml`](docs/openapi.yaml) (OpenAPI 3.1).

### `GET /health`

Reports the real state of the database and the event listener.

| Field | Values |
|-------|--------|
| `status` | `ok`; `degraded` when ingestion is stalled or stopped; `unavailable` when the database is |
| `database` | `connected`, or `unavailable` when it does not answer within 2 seconds |
| `ingestion` | `running`; `stalled` when the listener has not saved a checkpoint for 60 seconds, for example because the RPC is failing; `stopped` when the listener is not running |
| `latest_ledger` | Highest ledger with stored events, or `null` when there is none or the database is unavailable |

The response is `503 Service Unavailable` when the database is unavailable and `200 OK` otherwise, because stored events can still be read while ingestion is stalled. To alert on ingestion, check the `ingestion` field.

Example response:

```json
{
  "status": "ok",
  "database": "connected",
  "ingestion": "running",
  "latest_ledger": 123456
}
```

### `GET /events/:contract_id`

Returns indexed contract events from PostgreSQL.

Query parameters:

- `page` - 1-based page number, defaults to `1`
- `page_size` - items per page, defaults to `50`, maximum `500`
- `from_ledger` - optional lower ledger bound
- `to_ledger` - optional upper ledger bound
- `event_type` - optional event type filter, such as `transfer`, `mint`, `swap`, or `approve`

Example request:

```bash
curl "http://127.0.0.1:3000/events/CCONTRACT...?from_ledger=100&page=1&page_size=50&event_type=transfer"
```

Example response:

```json
{
  "contract_id": "CCONTRACT...",
  "total": 1,
  "page": 1,
  "page_size": 50,
  "events": [
    {
      "id": 1,
      "ledger_seq": 123456,
      "tx_hash": "abc123",
      "contract_id": "CCONTRACT...",
      "event_type": "transfer",
      "topics": "[\"transfer\"]",
      "data": { "amount": "10000000" },
      "created_at": "2026-01-01T00:00:00Z"
    }
  ]
}
```

### `GET /metrics`

Prometheus text format (`text/plain; version=0.0.4`), for scraping. The endpoint has no authentication, like the rest of the API; expose it only to your monitoring network.

| Metric | Type | Meaning |
|--------|------|---------|
| `soroban_sync_latest_indexed_ledger` | gauge | Latest ledger the listener has indexed. Absent until the first poll succeeds |
| `soroban_sync_rpc_latest_ledger` | gauge | Latest ledger the Soroban RPC reported. Absent until the RPC has answered |
| `soroban_sync_ingestion_lag_ledgers` | gauge | `rpc_latest_ledger` minus `latest_indexed_ledger`, never below 0. Absent while either is unknown |
| `soroban_sync_events_ingested_total` | counter | Contract events stored |
| `soroban_sync_decode_errors_total` | counter | Events whose XDR payload could not be decoded (they are still stored as `decode_error` rows) |
| `soroban_sync_rpc_errors_total` | counter | Failed Soroban RPC calls |
| `soroban_sync_http_requests_total{method,route,status}` | counter | HTTP requests per route pattern, such as `/events/{contract_id}` |
| `soroban_sync_http_request_duration_seconds{route}` | histogram | HTTP request latency, with buckets from 5 ms to 5 s |

Requests that match no route (a 404) are not counted. Counters start at zero when the process starts. A lag that keeps growing, or `soroban_sync_rpc_errors_total` rising while `soroban_sync_events_ingested_total` is flat, means ingestion is stuck.

### Errors

Error responses use a consistent JSON shape:

```json
{
  "error": "page must be greater than or equal to 1",
  "code": "bad_request"
}
```

Every response carries an `x-correlation-id` header. Send your own value in that header to trace a request through the logs.

### Calling the API from a browser

A browser app on another origin can only read the API if that origin is listed in `CORS_ALLOWED_ORIGINS`. Listed origins may send `GET` requests and read the `x-correlation-id` response header; other origins get no CORS headers. The list is empty by default. Clients that are not browsers are not affected.

## Project layout

```
src/
  main.rs        startup: config, database pool, migrations, then listener and API
  config.rs      environment configuration
  types.rs       shared event and API types
  ingest/        RPC listener and XDR decoder
  storage/       database models and queries
  api/           REST API
dashboard/       web dashboard (Vite, React, TypeScript, Tailwind); see dashboard/README.md
contracts/
  event-emitter/ sample Soroban contract that emits the canonical events
                 (its own workspace crate; see docs/event-schema.md to build it)
migrations/      SQL migrations
Dockerfile, docker-compose.yml
                 container image and local setup with PostgreSQL
docs/            event schema spec (event-schema.md)
fixtures/        sample event fixtures
scripts/         ci-local.sh, runs the CI checks locally
```

How the listener, decoder, database and API fit together is described in [ARCHITECTURE.md](./ARCHITECTURE.md).

Contracts that want their events indexed cleanly should follow the [event schema](./docs/event-schema.md).

## Contributing

Contributions are welcome.

1. Pick an open [issue](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues) and ask to be assigned before you start. If you found the issue through [Drips Wave](https://www.drips.network/wave), apply there and wait for assignment.
2. Read [CONTRIBUTING.md](./CONTRIBUTING.md) for the branch, commit and PR conventions.
3. Open a PR that references the issue with `Closes #N` and make sure CI passes.

## License

[MIT](./LICENSE)
