#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT_DIR"

TMP_DB="/tmp/janus_verify_$$.db"
API_PID=""

cleanup() {
  if [[ -n "$API_PID" ]]; then
    kill "$API_PID" 2>/dev/null || true
    wait "$API_PID" 2>/dev/null || true
  fi
  rm -f "$TMP_DB" "${TMP_DB}-shm" "${TMP_DB}-wal"
}
trap cleanup EXIT

echo "[1/5] Running Rust workspace test suite (janus-core, janus-solana, janus-auditor, janus-venues, janus-api)..."
cargo test --workspace

echo "[2/5] Running Pinocchio SBF LiteSVM test suite (programs/janus-guard-tests)..."
cargo test --manifest-path programs/janus-guard-tests/Cargo.toml

echo "[3/5] Running frontend Vitest privacy engine specs, Nuxt typecheck, and Nuxt build..."
pnpm --dir frontend test
pnpm --dir frontend typecheck
pnpm --dir frontend build

echo "[4/5] Starting temporary janus-api on 127.0.0.1:18080 for negative & live endpoint gates..."
PORT=18080 JANUS_DB_PATH="$TMP_DB" cargo run -q --bin janus-api &
API_PID=$!

for _ in $(seq 1 40); do
  if curl -fsS http://127.0.0.1:18080/api/health >/dev/null 2>&1; then
    break
  fi
  sleep 0.5
done

check_code() {
  local label="$1"
  local expected="$2"
  local method="$3"
  local url="$4"
  local body="${5:-}"

  local code
  if [[ -n "$body" ]]; then
    code=$(curl -sS -o /tmp/janus_verify_resp_$$.json -w "%{http_code}" -X "$method" -H "Content-Type: application/json" -d "$body" "$url")
  else
    code=$(curl -sS -o /tmp/janus_verify_resp_$$.json -w "%{http_code}" -X "$method" "$url")
  fi
  rm -f /tmp/janus_verify_resp_$$.json

  if [[ "$code" != "$expected" ]]; then
    echo "FAIL: $label expected HTTP $expected, got HTTP $code"
    exit 1
  fi
  echo "  PASS [$code] $label"
}

echo "[5/5] Verifying live API routes and refusal gates..."
check_code "GET /api/health" 200 GET "http://127.0.0.1:18080/api/health"
check_code "Verify public /api/audit/history leak is removed" 404 GET "http://127.0.0.1:18080/api/audit/history"
check_code "Refuse real US Treasury OFAC SDN SOL address" 403 POST "http://127.0.0.1:18080/api/compliance/screen" \
  '{"wallet":"42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi"}'
check_code "Refuse OFAC SDN address on prediction order build" 403 POST "http://127.0.0.1:18080/api/predictions/order" \
  '{"venue":"world","owner_pubkey":"42RLPACwZPx3vYYmxSueqsogfynBDqXK298EDsNoyoHi","market_id":"WXUCL-26DEC082000PSAIAVIL-AVIL","is_yes":true,"is_buy":true,"deposit_amount_micro":2000000}'
check_code "Refuse direct exit back to root wallet" 403 POST "http://127.0.0.1:18080/api/compliance/exit-check" \
  '{"root_wallet":"9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD","recipient":"9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD"}'
check_code "Refuse disabled Jupiter Prediction order in World-only mode" 404 POST "http://127.0.0.1:18080/api/predictions/order" \
  '{"venue":"jupiter_prediction","owner_pubkey":"9fhQBbumKEFuXtMBDw8AaQyAjCorLGJQiS3skWZdQyQD","market_id":"POLY-3215008","is_yes":true,"is_buy":true,"deposit_amount_micro":2000000}'
check_code "GET /api/perps/markets (live Jupiter Perps + Pool Info)" 200 GET "http://127.0.0.1:18080/api/perps/markets"
check_code "GET /api/predictions/events (live World Prediction)" 200 GET "http://127.0.0.1:18080/api/predictions/events?venue=world&limit=2"
check_code "GET /api/privacy/telemetry (live Privacy Cash SOL + USDC trees)" 200 GET "http://127.0.0.1:18080/api/privacy/telemetry"

echo ""
echo "ALL JANUS VERIFICATION GATES PASSED."
