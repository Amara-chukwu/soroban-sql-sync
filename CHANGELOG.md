# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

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

### Changed

- Limit CI token permissions and pin the rust-toolchain action (#51).
- Upgrade axum to 0.8, sqlx to 0.9 and thiserror to 2 (#29, #30, #31).
- Update GitHub Actions dependencies (#25, #26, #27).
