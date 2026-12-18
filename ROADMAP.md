# Roadmap

Soroban SQL Sync is built in phases. Each item links to its GitHub issue. Open issues are available to contributors; ask to be assigned before starting.

## Phase 1: Foundation (done)

- [x] Core project architecture and dependency setup ([#6](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/6))
- [x] PostgreSQL schema and migrations ([#1](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/1))
- [x] CI: build, format, lint, tests and a migration check against Postgres
- [x] Contract event schema and sample emitter contract ([#5](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/5))

## Phase 2: Ingestion (in progress)

Goal: index live events from a Soroban RPC endpoint into PostgreSQL.

- [x] Soroban RPC event listener with checkpointing and retry ([#2](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/2))
- [x] XDR decoding into JSON-friendly structures ([#3](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/3))
- [x] Write decoded events to the database idempotently, so restarts do not create duplicates ([#18](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/18))
- [x] Page the listener with the RPC cursor and stay inside the RPC ledger range ([#20](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/20))
  - [x] Page getEvents with the RPC cursor ([#65](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/65))
  - [x] Keep startLedger inside the RPC ledger range ([#66](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/66))
- [x] Store the sync checkpoint in its own table ([#21](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/21))
- [x] Start the listener from the binary and handle SIGTERM ([#22](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/22))
- [ ] Decode I256, U256 and the remaining value types ([#19](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/19))
- [ ] Decoder tests against real XDR fixtures from the sample contract ([#17](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/17))
- [x] Upgrade to stellar-xdr 30 so events from the current protocol decode ([#32](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/32))
  - [x] Move to stellar-xdr 30 and stellar-rpc-client 30 ([#70](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/70))
  - [x] Decode muxed account, claimable balance and liquidity pool addresses ([#71](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/71))
- [ ] Exact strkey tests and a testnet fixture for all address types ([#111](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/111))
- [ ] Re-decode stored `decode_error` rows ([#114](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/114))
- [ ] Support more than 5 contract IDs per listener ([#33](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/33))
- [ ] Test that a failed batch write leaves the checkpoint unchanged ([#127](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/127))
- [ ] Log each ingested event at debug level without its payload ([#133](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/133))

## Phase 3: Access (in progress)

Goal: make indexed data easy to read.

- [x] REST API: `GET /health` and `GET /events/:contract_id` with pagination and filters ([#4](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/4))
- [x] `/health` reports real database and ingestion status ([#23](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/23))
- [x] Configurable CORS for browser clients ([#36](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/36))
- [ ] Web dashboard showing sync status and recent events ([#37](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/37))
  - [x] App setup with a health widget ([#72](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/72))
  - [x] Events table with contract picker and paging ([#73](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/73))
  - [x] Auto-refresh and mobile layout ([#74](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/74))
  - [x] Build the dashboard in CI ([#75](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/75))
  - [ ] Events table with contract picker and paging in the Vite app ([#109](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/109))
  - [ ] Auto-refresh and mobile layout in the Vite app ([#110](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/110))
- [ ] OpenAPI spec for the REST API ([#45](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/45))
- [ ] Route tests for the remaining `/events` validation errors ([#46](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/46))
- [ ] Return the RPC event id and ledger close time in `/events` ([#128](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/128))
- [ ] Time out slow `/events` queries ([#130](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/130))
- [ ] Limit the length and characters of `x-correlation-id` ([#131](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/131))
- [ ] Database tests for event filters, ordering and paging ([#136](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/136))

## Phase 4: Production readiness (planned)

- [ ] Backfill of history older than the RPC retention window ([#40](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/40))
  - [x] Read ledger data from a Galexie data store ([#76](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/76))
  - [x] Pull contract events out of stored ledger data ([#77](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/77))
  - [x] Backfill command over a ledger range ([#78](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/78))
  - [x] Document backfill setup ([#79](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/79))
  - [ ] Read backfill ledgers from the Galexie store ([#96](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/96))
  - [ ] Galexie reader handles one-ledger-per-file names ([#107](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/107))
  - [ ] Backfill event ids match the RPC getEvents ids ([#94](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/94))
  - [ ] Extract backfill events from pre-protocol-23 ledgers ([#95](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/95))
- [ ] Prometheus metrics endpoint ([#39](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/39))
- [x] Dockerfile and Docker Compose setup for local development ([#38](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/38))
- [ ] `RUST_LOG` controls log verbosity ([#34](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/34))
- [x] Configuration reference table in the README ([#44](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/44))
- [ ] Tests for the config error paths ([#43](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/43))
- [x] Server-appropriate release build profile ([#35](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/35))
- [ ] Load testing with many contracts ([#115](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/115))
- [ ] Composite index for the events-by-contract query ([#129](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/129))
- [ ] Poll interval, batch size and pool size from the environment ([#132](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/132))
- [ ] Publish the Docker image to GHCR on release tags ([#134](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/134))
- [ ] Check dependencies for security advisories in CI ([#135](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/135))
- [x] Sample contract in its own crate ([#16](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/16))
  - [x] Move the event emitter into its own workspace crate ([#67](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/67))
  - [x] Run CI across the whole workspace ([#68](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/68))
  - [x] Update docs for the emitter crate paths ([#69](https://github.com/ExcelDsigN-tech/soroban-sql-sync/issues/69))

Items without an issue link do not have an issue yet. They will be opened as the earlier phases land.
