# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- `Dockerfile` and `docker-compose.yml` to run the indexer and PostgreSQL 17 locally; CI builds the image and checks that the containers become healthy (#38).
- `CORS_ALLOWED_ORIGINS` lets browser apps on the listed origins call the REST API (#36).
- Web dashboard app in `dashboard/` with an indexer health widget (#72).
- CI builds the sample contract with `stellar contract build`, and runs check, clippy and test across the whole workspace (#68).

### Changed

- The release profile is tuned for a server (`opt-level = 3`, unwinding panics), and a panic in a request handler returns a 500 instead of stopping the process (#35).
- The sample event emitter is its own workspace crate, `contracts/event-emitter`, and the indexer no longer depends on `soroban-sdk` (#67, #69).
- Update serde, chrono and the GitHub Actions dependency group (#82, #84, #85).

### Fixed

- `GET /health` checks the database and the listener instead of returning fixed values, and answers 503 when the database is unavailable (#23).
- The listener pages `getEvents` with the RPC cursor, so a ledger with more events than one page is read completely, including across restarts (#65).
- The first `startLedger` is clamped to the RPC's ledger range. An empty poll no longer fails the next one, and a checkpoint older than the retention window resumes from the oldest ledger with a warning (#66).
- Docs that no longer matched the code: the CONTRIBUTING commit format and the `RUST_LOG` note in `.env.example` (#83).
- Link the split sub-issues from ROADMAP and ARCHITECTURE (#80).

## [0.1.0] - 2026-12-15

First release: the indexer reads contract events from a Soroban RPC, decodes them and stores them in PostgreSQL, and serves them through a REST API.

### Added

- Decode ingested events and store them idempotently, keyed on the RPC event id (#54).
- Run the event listener alongside the API, with clean shutdown on SIGINT and SIGTERM (#53).
- Store the sync checkpoint in its own `sync_state` table (#52).
- Nightly CI run and a nightly testnet smoke run (#56).
- CodeQL and gitleaks security scans (#50).
- `ARCHITECTURE.md` and a configuration reference table in the README (#49, #47).
- Soroban RPC event listener with checkpointing and backoff (#13).
- Soroban XDR event decoder and JSON transformation layer (#14).
- REST API for indexed event retrieval (#11).
- Canonical Soroban event schema and sample emitter contract (#10).
- PostgreSQL schema, migrations and the CI pipeline (#9, #8).
- `CHANGELOG.md`, an issue creation playbook, a private security report link and an automatic contributing footer on new issues (#59, #62, #64).

### Changed

- Limit CI token permissions and pin the rust-toolchain action (#51).
- Upgrade axum to 0.8, sqlx to 0.9 and thiserror to 2 (#29, #30, #31).
- Update GitHub Actions dependencies (#25, #26, #27, #58).
- Update thiserror and serde_json patch versions (#55, #63).

### Fixed

- Docs that no longer matched the code (#57, #60, #61).

[Unreleased]: https://github.com/ExcelDsigN-tech/soroban-sql-sync/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/ExcelDsigN-tech/soroban-sql-sync/releases/tag/v0.1.0
