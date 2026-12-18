# Soroban Event Schema

This document defines the canonical event contract between sample Soroban
contracts and the `soroban-sql-sync` decoder layer. Contracts should emit one
of the event families below and keep topic order stable so indexed rows can be
normalized into the same `DecodedEvent.event_type` values.

## Topic Rules

- Topic 0 is always the event family: `transfer`, `mint`, `swap`, or `approve`.
- Asset identifiers use canonical Stellar asset codes when available.
- Account identifiers are contract addresses serialized by the Soroban runtime.
- Amounts are signed 128-bit integer token units.
- `ScAddress` values are rendered as their strkey form: accounts (`G...`),
  contracts (`C...`), muxed accounts (`M...`), claimable balances (`B...`),
  and liquidity pools (`L...`).
- Slippage and prices are represented in basis points or integer token units;
  contracts must not emit floating point values.

## Events

### `transfer`

Emitted when value moves from one account to another.

| Topic Position | Value | Description |
|---|---|---|
| 0 | `transfer` | Event family |
| 1 | `from` | Sender address |
| 2 | `to` | Recipient address |

Payload:

```json
{
  "asset": "USDC",
  "amount": "10000000"
}
```

Decoder output:

```json
{
  "event_type": "transfer",
  "data": {
    "asset": "USDC",
    "amount": "10000000"
  }
}
```

### `mint`

Emitted when new units are issued.

| Topic Position | Value | Description |
|---|---|---|
| 0 | `mint` | Event family |
| 1 | `to` | Recipient address |

Payload:

```json
{
  "asset": "USDC",
  "amount": "50000000"
}
```

Decoder output:

```json
{
  "event_type": "mint",
  "data": {
    "asset": "USDC",
    "amount": "50000000"
  }
}
```

### `swap`

Emitted when one asset is exchanged for another.

| Topic Position | Value | Description |
|---|---|---|
| 0 | `swap` | Event family |
| 1 | `trader` | Address executing the swap |
| 2 | `asset_in` | Input asset code |
| 3 | `asset_out` | Output asset code |

Payload:

```json
{
  "amount_in": "10000000",
  "amount_out": "9960000",
  "max_slippage_bps": 50
}
```

Decoder output:

```json
{
  "event_type": "swap",
  "data": {
    "amount_in": "10000000",
    "amount_out": "9960000",
    "max_slippage_bps": 50
  }
}
```

### `approve`

Emitted when an owner approves a spender.

| Topic Position | Value | Description |
|---|---|---|
| 0 | `approve` | Event family |
| 1 | `owner` | Owner address |
| 2 | `spender` | Spender address |

Payload:

```json
{
  "asset": "USDC",
  "amount": "25000000",
  "expires_at_ledger": 1234567
}
```

Decoder output:

```json
{
  "event_type": "approve",
  "data": {
    "asset": "USDC",
    "amount": "25000000",
    "expires_at_ledger": 1234567
  }
}
```

## Fixture Contract

The sample emitter in `contracts/event-emitter/` emits each canonical event
family with the topic and payload layout above. It is its own crate in the
Cargo workspace, so the indexer binary does not compile it. Fixture metadata
lives in `fixtures/event-schema/sample-events.json` and points to Soroban test
snapshots under `contracts/event-emitter/test_snapshots/tests/`. Decoder tests
against base64 XDR payloads of these events are planned, so schema changes break
a test in the indexing layer.

### Build and test

The contract builds with the [Stellar CLI](https://developers.stellar.org/docs/tools/cli/install-cli)
and the `wasm32v1-none` target (`rustup target add wasm32v1-none`). From the
repository root:

```bash
cargo test -p event-emitter                     # the four snapshot tests
stellar contract build --package event-emitter  # writes target/wasm32v1-none/release/event_emitter.wasm
```

### Deploy to testnet and emit events

Deploying the emitter gives the indexer a contract that produces real events to
index:

```bash
# A funded testnet identity to deploy and invoke with.
stellar keys generate emitter-dev --network testnet --fund

stellar contract deploy \
  --wasm target/wasm32v1-none/release/event_emitter.wasm \
  --source-account emitter-dev \
  --network testnet \
  --alias event_emitter

# Emit a `mint` event.
stellar contract invoke --id event_emitter --source-account emitter-dev --network testnet \
  -- emit_mint --to "$(stellar keys address emitter-dev)" --asset USDC --amount 50000000
```

`stellar contract deploy` prints the contract ID (`C...`). Add it to
`CONTRACT_IDS` and the indexer picks the events up on its next poll.
