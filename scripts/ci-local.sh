#!/usr/bin/env bash
# Run the ci.yml checks locally, area by area.
# Usage: ./scripts/ci-local.sh <area...>
# Areas: check fmt clippy test contract dashboard migrate docker
#   all   check fmt clippy test contract dashboard, across the whole workspace
#         (database tests run only if DATABASE_URL is set)
#   full  all + migrate (needs PostgreSQL and sqlx-cli)
#   docker  build the image (needs Docker); not part of all or full
#   fix   apply the auto-fixers (cargo fmt, clippy --fix)
# migrate uses $DATABASE_URL, or a local default matching ci.yml.
# Source of truth is .github/workflows/ci.yml. If this file disagrees with it, ci.yml wins.

set -euo pipefail

ROOT="$(git rev-parse --show-toplevel)"
DEFAULT_DB_URL="postgres://postgres:postgres@localhost:5432/soroban_sql_sync_test"
FAILED=()

step() { printf '\n\033[1;34m==> [%s] %s\033[0m\n' "$1" "$2"; }

area() {
  local name="$1"; shift
  # Not `if ( "$@" )`: bash ignores set -e inside an if condition, so a failing
  # step would be skipped and only the area's last command would count.
  local rc=0
  set +e; ( set -e; "$@" ); rc=$?; set -e
  if [ "$rc" -eq 0 ]; then
    printf '\033[1;32m[%s] PASS\033[0m\n' "$name"
  else
    printf '\033[1;31m[%s] FAIL\033[0m\n' "$name"
    FAILED+=("$name")
  fi
}

run_check()   { cd "$ROOT"; step check "cargo check --workspace --all-targets"; cargo check --workspace --all-targets; }
run_fmt()     { cd "$ROOT"; step fmt "cargo fmt --all -- --check"; cargo fmt --all -- --check; }
run_clippy()  { cd "$ROOT"; step clippy "cargo clippy --workspace --all-targets -- -D warnings"; cargo clippy --workspace --all-targets -- -D warnings; }
run_test() {
  cd "$ROOT"
  # Database tests are #[ignore]d unless DATABASE_URL points at a PostgreSQL server.
  if [ -n "${DATABASE_URL:-}" ]; then
    step test "cargo test --workspace --all-targets -- --include-ignored"; cargo test --workspace --all-targets -- --include-ignored
  else
    step test "cargo test --workspace --all-targets (database tests skipped: DATABASE_URL unset)"; cargo test --workspace --all-targets
  fi
}

run_contract() {
  cd "$ROOT"
  command -v stellar >/dev/null || {
    echo "stellar CLI not found. Install: https://developers.stellar.org/docs/tools/cli/install-cli"
    exit 1
  }
  step contract "stellar contract build --package event-emitter"; stellar contract build --package event-emitter
}

run_dashboard() {
  cd "$ROOT/dashboard"
  command -v npm >/dev/null || { echo "npm not found. Install Node 22.12+ or 24+."; exit 1; }
  step dashboard "npm ci"; npm ci
  step dashboard "npm run typecheck"; npm run typecheck
  step dashboard "npm test"; npm test
}

run_migrate() {
  cd "$ROOT"
  command -v sqlx >/dev/null || {
    echo "sqlx-cli not found. Install: cargo install sqlx-cli --no-default-features --features rustls,postgres"
    exit 1
  }
  export DATABASE_URL="${DATABASE_URL:-$DEFAULT_DB_URL}"
  step migrate "sqlx database create"; sqlx database create
  step migrate "sqlx migrate run"; sqlx migrate run
}

run_docker() {
  cd "$ROOT"
  command -v docker >/dev/null || { echo "docker not found."; exit 1; }
  step docker "docker build --tag soroban-sql-sync ."; docker build --tag soroban-sql-sync .
}

run_fix() {
  cd "$ROOT"
  step fix "cargo fmt --all"; cargo fmt --all
  step fix "cargo clippy --fix"; cargo clippy --workspace --all-targets --fix --allow-dirty --allow-staged
}

[ "$#" -gt 0 ] || { sed -n '2,12p' "$0" | sed 's/^# \{0,1\}//'; exit 2; }

for arg in "$@"; do
  case "$arg" in
    all)  for a in check fmt clippy test contract dashboard; do area "$a" "run_$a"; done ;;
    full) for a in check fmt clippy test contract dashboard migrate; do area "$a" "run_$a"; done ;;
    check|fmt|clippy|test|contract|dashboard|migrate|docker|fix) area "$arg" "run_$arg" ;;
    *) echo "Unknown area: $arg"; exit 2 ;;
  esac
done

if [ "${#FAILED[@]}" -gt 0 ]; then
  printf '\n\033[1;31mFailed: %s\033[0m\n' "${FAILED[*]}"
  exit 1
fi
printf '\n\033[1;32mAll requested areas passed.\033[0m\n'
