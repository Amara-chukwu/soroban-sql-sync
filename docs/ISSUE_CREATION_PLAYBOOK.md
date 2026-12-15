# Issue Creation Playbook

How maintainers find, write and file issues on soroban-sql-sync. Contributors
can use the **Standard Issue** form instead. It asks for the same sections; the
maintainer adds the priority and Wave labels during triage.

## Key context

- **What it is:** an indexer that pulls Soroban contract events from a Soroban
  RPC, decodes the XDR and stores them in PostgreSQL behind a REST API.
- **Core guarantee:** every event the RPC returns for a watched contract is
  stored exactly once, and the checkpoint never moves past an event that was
  not stored.
- **Stack:** Rust (tokio, axum 0.8, sqlx 0.9), stellar-rpc-client, PostgreSQL 17.
- **Flow:** `src/ingest/listener.rs` polls `getEvents`, `src/ingest/decoder.rs`
  decodes, `src/storage/repository.rs` writes in one transaction, then the
  checkpoint in `sync_state` advances. `src/api/` serves the stored events.
  [ARCHITECTURE.md](../ARCHITECTURE.md) has the details.
- **Testing:** unit tests, route tests with `tower::ServiceExt`, and database
  tests with `#[sqlx::test]` that CI runs against PostgreSQL 17. A nightly
  smoke run indexes live testnet.
- **Issue form:** `.github/ISSUE_TEMPLATE/standard.yml`. The
  `issue-labels.yml` workflow reads its Component, Type and Severity answers
  and applies those labels.

## Analysis phase (do first)

Gather evidence and classify severity. The goal is accurate findings, not a
point total.

```bash
# 1. Dedup against existing issues, open and closed
gh issue list --state all --limit 200 --json number,title,state,labels

# 2. Confirm the labels exist before filing (create missing ones now)
gh label list --limit 100

# 3. Surface-level gaps (candidates for wave:trivial)
grep -rn "TODO\|FIXME\|XXX\|unimplemented!\|todo!" src
grep -rn "\.unwrap()\|\.expect(" src --include=*.rs | grep -v "mod tests" | head -30
cargo test --all-targets -- --list 2>/dev/null | grep -c ": test"

# 4. Depth review (genuine wave:high candidates come from here, not from grep)
#    - listener: can the cursor skip events, re-read past the RPC retention
#      window, or advance before events are stored?
#    - decoder: which ScVal and address types fall back to decode_error?
#    - repository: can a batch be half written, duplicated or lost?
#    - api: can a query be slow, unbounded or return wrong data?
#    If this pass finds few or no data-loss bugs, say so honestly; don't
#    inflate other findings to compensate.

# 5. Recent commits, for what is already in flight
git log --oneline -50
```

Confirm a bug before filing it: reproduce it with a test, a local run or the
testnet RPC, and say how in the Description.

## Issue body (non-negotiable)

Write the body in the same layout the issue form produces, so the labeling
workflow can read it and every issue looks the same.

```
### Component

{COMPONENT_OPTION}

### Description

{DESCRIPTION}

### Impact

{IMPACT}

### Suggested Fix

{SUGGESTED_FIX}

### Type

{TYPE}

### Severity

{SEVERITY_OPTION}

### Definition of Done

- [ ] {CHECKLIST_ITEM_1}
- [ ] {CHECKLIST_ITEM_2}
- [ ] {CHECKLIST_ITEM_3}
- [ ] All required CI checks pass

---

Before working on this issue, please read the [Contributing Guidelines](https://github.com/ExcelDsigN-tech/soroban-sql-sync/blob/main/CONTRIBUTING.md). Comment on the issue and wait to be assigned before you start.
All official decisions, reviews and coordination happen here on GitHub.
```

The title is `[{component}] {short description}`, for example
`[ingest] Listener fails with more than 5 contract IDs`.

### Components (use exactly one)

Copy the whole option text from the issue form into `{COMPONENT_OPTION}`.

| Prefix | Option text |
|---|---|
| `[ingest]` | `[ingest] RPC listener, XDR decoder, ingestion pipeline (src/ingest/)` |
| `[storage]` | `[storage] Database models, queries, migrations (src/storage/, migrations/)` |
| `[api]` | `[api] REST API routes, errors, middleware (src/api/)` |
| `[dashboard]` | `[dashboard] Web dashboard (dashboard/)` |
| `[contracts]` | `[contracts] Sample Soroban contracts and the event schema` |
| `[ci]` | `[ci] CI workflows and repository automation` |
| `[docs]` | `[docs] README, guides, schema and API docs` |
| `[infra]` | `[infra] Configuration, Docker, deployment` |
| `[tests]` | `[tests] Test suites, fixtures, coverage` |

### Type and severity

`{TYPE}` is one of: Bug, Feature, Enhancement, Security, Performance, Tests,
Documentation, Refactor, Chore.

`{SEVERITY_OPTION}` is the full option text:

- `Critical: indexed data is lost or corrupted, secrets leak, or the service can be taken over`
- `High: ingestion or the API is broken with no workaround, or wrong data is stored`
- `Medium: a feature is broken but has a workaround, or returns wrong non-critical data`
- `Low: cosmetic, docs, copy, minor developer experience`

### Wave complexity and priority

| Label | Points | Use for |
|---|---|---|
| `wave:high` | 200 | Data loss or corruption, core ingestion bugs, new subsystems |
| `wave:medium` | 150 | Features, test suites against real data, cross-module changes |
| `wave:trivial` | 100 | Docs, config, small tests, cosmetic fixes |

| Label | Meaning |
|---|---|
| `priority:p0` | Breaks the core guarantee. Fix before anything else |
| `priority:p1` | Blocks a common setup or a planned milestone |
| `priority:p2` | Everything else |

Add `good first issue` to `wave:trivial` issues that need no context beyond the
issue itself.

### Definition of Done (pick the set that fits, then make it specific)

- **Bug:** bug reproduced and root cause found · fix covered by a test that
  fails before it · no regression in existing tests
- **Ingestion or storage:** behavior checked against the testnet RPC or a
  recorded fixture · replaying the same events stores nothing new · new
  migrations only, existing migration files untouched
- **API:** route tests for success and every error case · README endpoint docs
  updated
- **Feature:** README or ARCHITECTURE updated · configuration documented in the
  README table and `.env.example`
- **Documentation:** docs match the code · examples run as written · links
  checked
- **Performance:** before and after numbers in the PR · no regression on the
  ingestion path
- **Always last:** All required CI checks pass

## Issue size

Keep every issue small enough for one contributor to finish and a maintainer
to review without a long back-and-forth.

- **One component.** An issue touches one component from the table above. Work
  that spans `ingest` and `api`, for example, is two issues.
- **At most 4 Definition of Done items**, plus the CI line. Needing more means
  the issue does more than one thing.
- **Split bigger work.** Open a parent tracking issue that describes the whole
  goal and lists its pieces, then one issue per piece. Add each piece as a
  [sub-issue](https://docs.github.com/en/issues/tracking-your-work-with-issues/using-issues/adding-sub-issues)
  of the parent, and say in its Description which piece must land first if
  there is an order.
- **The parent is not Wave work.** It gets the component and type labels but
  no `Stellar Wave` or `wave:` label, and it closes when its last sub-issue
  closes.
- **Size each piece on its own.** Give every sub-issue the `wave:` label its
  own work deserves, not a share of the original estimate.

Signs an issue is too big: more than one "and" in the title, a Suggested Fix
with several unrelated steps, or a Definition of Done that mixes code, a new
subsystem and docs for another component.

## Footer

Every issue ends with the footer shown in the body above, which points to the
Contributing Guidelines and the assign-first rule. The `issue-labels.yml`
workflow adds it to any new issue that lacks it, including issues filed through
the form (form text blocks are not saved into the issue body), but include it
when drafting so the reviewed draft is the final text.

## Execution

Show the drafted title, body and labels to the repository owner before filing.
Then:

```bash
gh issue create \
  --title "[{component}] {short description}" \
  --body-file issue_body.md \
  --label "{component}" \
  --label "{type}" \
  --label "severity: {severity}" \
  --label "priority:{p0|p1|p2}" \
  --label "Stellar Wave" \
  --label "wave:{trivial|medium|high}"
```

After filing, update [ROADMAP.md](../ROADMAP.md) if the issue belongs to a
milestone, and [ARCHITECTURE.md](../ARCHITECTURE.md) if other issues depend on
it.

## Sample issue (for calibration)

`[ingest] Listener fails with more than 5 contract IDs`

Labels: `ingest`, `bug`, `severity: high`, `priority:p1`, `Stellar Wave`,
`wave:medium`

```
### Component

[ingest] RPC listener, XDR decoder, ingestion pipeline (src/ingest/)

### Description

`poll_once` in `src/ingest/listener.rs` puts every `CONTRACT_IDS` entry into one `getEvents` filter. The RPC rejects that with `maximum 5 contract IDs per filter` (confirmed on testnet).

### Impact

Configuring 6 or more contracts makes every poll fail and back off forever.

### Suggested Fix

Split the IDs into chunks of 5, one filter per chunk, staying within the RPC's per-request filter limit, and use extra requests when needed. Also validate the IDs as `C...` strkeys at startup in `Config::from_env`.

### Type

Bug

### Severity

High: ingestion or the API is broken with no workaround, or wrong data is stored

### Definition of Done

- [ ] Any number of contract IDs works (unit test with 12 IDs and a mocked RPC)
- [ ] Invalid contract IDs fail at startup with a clear message
- [ ] README documents the behaviour
- [ ] All required CI checks pass
```
